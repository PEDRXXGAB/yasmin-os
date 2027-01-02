//! Driver EXT2 completo (case-sensitive + symlinks + blocos diretos/indiretos/duplamente indiretos)
//! para montar o RootFS Linux (`LINUX_ROOTFS` GPT #3) em `/rootfs` e caminhos Unix (`/lib64`, `/lib`, `/usr`, `/etc`).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

use crate::drivers;
use crate::fs::partition::Partition;
use crate::serial_println;

const EXT2_SUPER_MAGIC: u16 = 0xEF53;
const EXT2_ROOT_INO: u32 = 2;

enum Ext2Backend {
    Disk { part_lba: u64 },
    Memory(&'static [u8]),
}

struct Ext2Fs {
    backend: Ext2Backend,
    block_size: usize,
    blocks_count: u32,
    inodes_count: u32,
    group_count: u32,
    inodes_per_group: u32,
    inode_size: usize,
    first_data_block: u32,
}

#[derive(Clone, Copy)]
struct Ext2Geometry {
    block_size: usize,
    blocks_count: u32,
    inodes_count: u32,
    #[allow(dead_code)]
    blocks_per_group: u32,
    group_count: u32,
    inodes_per_group: u32,
    inode_size: usize,
    first_data_block: u32,
}

fn parse_geometry(sb: &[u8]) -> Option<Ext2Geometry> {
    if sb.len() < 1024 || rd_u16(sb, 56) != EXT2_SUPER_MAGIC {
        return None;
    }
    let log_bs = rd_u32(sb, 24);
    if log_bs > 6 { return None; }
    let block_size = 1024usize.checked_shl(log_bs)?;
    let inodes_count = rd_u32(sb, 0);
    let blocks_count = rd_u32(sb, 4);
    let first_data_block = rd_u32(sb, 20);
    let blocks_per_group = rd_u32(sb, 32);
    let inodes_per_group = rd_u32(sb, 40);
    if inodes_count < EXT2_ROOT_INO || blocks_count <= first_data_block
        || blocks_per_group == 0 || inodes_per_group == 0
    {
        return None;
    }
    let rev_level = rd_u32(sb, 76);
    let inode_size = if rev_level >= 1 { rd_u16(sb, 88) as usize } else { 128 };
    if inode_size < 128 || inode_size > block_size || inode_size % 4 != 0 {
        return None;
    }
    let groups = (u64::from(blocks_count - first_data_block)).div_ceil(u64::from(blocks_per_group));
    let group_count = u32::try_from(groups).ok()?;
    let inode_groups = u64::from(inodes_count).div_ceil(u64::from(inodes_per_group));
    if group_count == 0 || inode_groups > u64::from(group_count) { return None; }
    Some(Ext2Geometry {
        block_size,
        blocks_count,
        inodes_count,
        blocks_per_group,
        group_count,
        inodes_per_group,
        inode_size,
        first_data_block,
    })
}

use core::sync::atomic::{AtomicU64, Ordering};

static EXT2: Mutex<Option<Ext2Fs>> = Mutex::new(None);
// Cache de blocos EXT2 (512 x 4KB = 2 MB) + cache de inodes (512): acelera leitura de libs grandes (libxul.so / GTK3)!
static EXT2_BLOCK_CACHE: Mutex<Vec<(u32, Vec<u8>)>> = Mutex::new(Vec::new());
static EXT2_BLOCK_CURSOR: Mutex<usize> = Mutex::new(0);
static EXT2_INODE_CACHE: Mutex<Vec<Ext2Inode>> = Mutex::new(Vec::new());
static EXT2_INODE_CURSOR: Mutex<usize> = Mutex::new(0);
static EXT2_CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static EXT2_CACHE_MISSES: AtomicU64 = AtomicU64::new(0);
const MAX_CACHED_BLOCKS: usize = 512;
const MAX_CACHED_INODES: usize = 512;

fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[allow(dead_code)]
pub struct Ext2Status {
    pub block_size: usize,
    pub blocks_count: u32,
    pub inodes_count: u32,
    pub memory_backed: bool,
    pub writable: bool,
}

/// Returns geometry and backend status for the currently mounted EXT2 volume.
#[allow(dead_code)]
pub fn status() -> Option<Ext2Status> {
    let guard = EXT2.lock();
    let fs = guard.as_ref()?;
    let memory_backed = matches!(fs.backend, Ext2Backend::Memory(_));
    Some(Ext2Status {
        block_size: fs.block_size,
        blocks_count: fs.blocks_count,
        inodes_count: fs.inodes_count,
        memory_backed,
        writable: !memory_backed,
    })
}

/// Invalidates EXT2 block and inode caches (e.g. before unmount or after external write).
#[allow(dead_code)]
pub fn invalidate_caches() {
    EXT2_BLOCK_CACHE.lock().clear();
    EXT2_INODE_CACHE.lock().clear();
    *EXT2_BLOCK_CURSOR.lock() = 0;
    *EXT2_INODE_CURSOR.lock() = 0;
}

/// Returns `(cached_blocks, cached_inodes, hits, misses)` for EXT2 cache diagnostics.
#[allow(dead_code)]
pub fn cache_stats() -> (usize, usize, u64, u64) {
    (
        EXT2_BLOCK_CACHE.lock().len(),
        EXT2_INODE_CACHE.lock().len(),
        EXT2_CACHE_HITS.load(Ordering::Relaxed),
        EXT2_CACHE_MISSES.load(Ordering::Relaxed),
    )
}

/// Writes a single disk block directly to a disk-backed EXT2 volume with write-through caching.
#[allow(dead_code)]
pub fn write_block(block_num: u32, data: &[u8]) -> Result<(), &'static str> {
    let guard = EXT2.lock();
    let fs = guard.as_ref().ok_or("EXT2_NAO_MONTADO")?;
    let Ext2Backend::Disk { part_lba } = fs.backend else {
        return Err("EXT2_MEMORIA_SOMENTE_LEITURA");
    };
    let block_size = fs.block_size;
    if block_num == 0 || block_num >= fs.blocks_count || data.len() < block_size {
        return Err("EXT2_BLOCO_INVALIDO");
    }
    let sectors_per_block = (block_size / 512) as u16;
    let lba = part_lba.checked_add((block_num as u64).checked_mul(sectors_per_block as u64).ok_or("EXT2_OVERFLOW")?)
        .ok_or("EXT2_OVERFLOW")?;
    drivers::write_sectors(lba, sectors_per_block, &data[..block_size])?;
    drop(guard);

    let owned = data[..block_size].to_vec();
    let mut cache = EXT2_BLOCK_CACHE.lock();
    if let Some((_, entry)) = cache.iter_mut().find(|(b, _)| *b == block_num) {
        *entry = owned;
    } else if cache.len() < MAX_CACHED_BLOCKS {
        cache.push((block_num, owned));
    } else {
        let mut cur = EXT2_BLOCK_CURSOR.lock();
        let slot = *cur % MAX_CACHED_BLOCKS;
        *cur = cur.wrapping_add(1);
        cache[slot] = (block_num, owned);
    }
    // Se algum inode morar neste bloco, invalida o cache de inodes para consistencia.
    EXT2_INODE_CACHE.lock().clear();
    Ok(())
}

impl Ext2Fs {
    fn read_block(&self, block_num: u32, out: &mut [u8]) -> bool {
        if block_num == 0 || block_num >= self.blocks_count || out.len() < self.block_size {
            return false;
        }
        match self.backend {
            Ext2Backend::Memory(img) => {
                let off = (block_num as usize).checked_mul(self.block_size);
                let Some(start) = off else { return false; };
                let Some(end) = start.checked_add(self.block_size) else { return false; };
                if end > img.len() {
                    return false;
                }
                out[..self.block_size].copy_from_slice(&img[start..end]);
                true
            }
            Ext2Backend::Disk { part_lba } => {
                {
                    let cache = EXT2_BLOCK_CACHE.lock();
                    if let Some((_, data)) = cache.iter().find(|(b, _)| *b == block_num) {
                        if data.len() == self.block_size {
                            out[..self.block_size].copy_from_slice(data);
                            return true;
                        }
                    }
                }
                let sectors_per_block = (self.block_size / 512) as u64;
                let Some(lba) = (block_num as u64).checked_mul(sectors_per_block)
                    .and_then(|off| part_lba.checked_add(off)) else { return false; };
                if drivers::read_sectors(lba, sectors_per_block as u16, &mut out[..self.block_size]).is_err() {
                    return false;
                }
                let mut cache = EXT2_BLOCK_CACHE.lock();
                if cache.len() < MAX_CACHED_BLOCKS {
                    cache.push((block_num, out[..self.block_size].to_vec()));
                } else {
                    let mut cur = EXT2_BLOCK_CURSOR.lock();
                    let slot = *cur % MAX_CACHED_BLOCKS;
                    *cur = slot + 1;
                    cache[slot] = (block_num, out[..self.block_size].to_vec());
                }
                true
            }
        }
    }

    fn read_inode(&self, ino: u32) -> Option<Ext2Inode> {
        if ino == 0 || ino > self.inodes_count { return None; }
        {
            let ic = EXT2_INODE_CACHE.lock();
            if let Some(found) = ic.iter().find(|i| i.ino == ino) {
                return Some(found.clone());
            }
        }
        let group = (ino - 1) / self.inodes_per_group;
        if group >= self.group_count { return None; }
        let index = ((ino - 1) % self.inodes_per_group) as usize;

        let bgdt_block = self.first_data_block.checked_add(1)?;
        let mut blk = vec![0u8; self.block_size];
        let desc_off = (group as usize).checked_mul(32)?;
        let desc_blk = bgdt_block.checked_add(u32::try_from(desc_off / self.block_size).ok()?)?;
        if !self.read_block(desc_blk, &mut blk) { return None; }
        let in_blk_off = desc_off % self.block_size;
        if in_blk_off + 32 > self.block_size { return None; }
        let inode_table_blk = rd_u32(&blk, in_blk_off + 8);

        let byte_off = index.checked_mul(self.inode_size)?;
        let target_blk = inode_table_blk.checked_add(u32::try_from(byte_off / self.block_size).ok()?)?;
        let off = byte_off % self.block_size;
        if !self.read_block(target_blk, &mut blk) || off.checked_add(128)? > self.block_size {
            return None;
        }
        let raw = &blk[off..off + 128];
        let mode = rd_u16(raw, 0);
        let size_lo = rd_u32(raw, 4) as u64;
        let mut i_block = [0u32; 15];
        for i in 0..15 {
            i_block[i] = rd_u32(raw, 40 + i * 4);
        }
        let mut raw_blocks = [0u8; 60];
        raw_blocks.copy_from_slice(&raw[40..100]);
        let inode = Ext2Inode {
            ino,
            mode,
            size: size_lo,
            i_block,
            raw_blocks,
        };
        let mut ic = EXT2_INODE_CACHE.lock();
        if let Some(existing) = ic.iter_mut().find(|e| e.ino == ino) {
            *existing = inode.clone();
        } else if ic.len() < MAX_CACHED_INODES {
            ic.push(inode.clone());
        } else {
            let mut cur = EXT2_INODE_CURSOR.lock();
            let slot = *cur % MAX_CACHED_INODES;
            *cur = cur.wrapping_add(1);
            ic[slot] = inode.clone();
        }
        EXT2_CACHE_MISSES.fetch_add(1, Ordering::Relaxed);
        Some(inode)
    }

    // Sequential faults in libxul repeatedly consult the same indirect blocks.
    // Read just the pointer on a cache hit, without cloning the entire block.
    fn indirect_pointer(&self, block: u32, index: usize) -> u32 {
        if block == 0 || index >= self.block_size / 4 { return 0; }
        {
            let cache = EXT2_BLOCK_CACHE.lock();
            if let Some((_, data)) = cache.iter().rev().find(|(id, _)| *id == block) {
                if data.len() == self.block_size {
                    EXT2_CACHE_HITS.fetch_add(1, Ordering::Relaxed);
                    return rd_u32(data, index * 4);
                }
            }
        }
        let mut data = vec![0u8; self.block_size];
        if !self.read_block(block, &mut data) { return 0; }
        rd_u32(&data, index * 4)
    }

    fn get_block_num(&self, inode: &Ext2Inode, blk_idx: usize) -> u32 {
        let ptrs = self.block_size / 4;
        if blk_idx < 12 { return inode.i_block[blk_idx]; }
        let rem = blk_idx - 12;
        if rem < ptrs {
            return self.indirect_pointer(inode.i_block[12], rem);
        }
        let drem = rem - ptrs;
        let indirect = self.indirect_pointer(inode.i_block[13], drem / ptrs);
        self.indirect_pointer(indirect, drem % ptrs)
    }

    fn read_inode_range(&self, inode: &Ext2Inode, offset: usize, dst: &mut [u8]) -> Result<usize, ()> {
        let fsize = inode.size as usize;
        if offset >= fsize || dst.is_empty() { return Ok(0); }
        let want = dst.len().min(fsize - offset);
        let mut done = 0usize;
        let mut blk = vec![0u8; self.block_size];
        let sectors_per_block = (self.block_size / 512) as u64;
        while done < want {
            let cur = offset + done;
            let bidx = cur / self.block_size;
            let boff = cur % self.block_size;
            let bnum = self.get_block_num(inode, bidx);
            if boff == 0 && bnum != 0 && bnum < self.blocks_count && (want - done) >= self.block_size * 2 {
                let max_run = ((want - done) / self.block_size).min(16);
                let mut run = 1usize;
                while run < max_run {
                    let Some(expected) = bnum.checked_add(run as u32) else { break; };
                    let next = self.get_block_num(inode, bidx + run);
                    if next != expected || next >= self.blocks_count { break; }
                    run += 1;
                }
                if run >= 2 {
                    let bytes = run * self.block_size;
                    match self.backend {
                        Ext2Backend::Disk { part_lba } => {
                            let lba = (bnum as u64).checked_mul(sectors_per_block)
                                .and_then(|off| part_lba.checked_add(off));
                            if let Some(lba) = lba {
                                if drivers::read_sectors(lba, (run as u64 * sectors_per_block) as u16, &mut dst[done..done + bytes]).is_ok() {
                                    done += bytes;
                                    continue;
                                }
                            }
                        }
                        Ext2Backend::Memory(img) => {
                            if let Some(start) = (bnum as usize).checked_mul(self.block_size) {
                                if let Some(end) = start.checked_add(bytes) {
                                    if end <= img.len() {
                                        dst[done..done + bytes].copy_from_slice(&img[start..end]);
                                        done += bytes;
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let take = (want - done).min(self.block_size - boff);
            if bnum == 0 {
                dst[done..done + take].fill(0);
            } else if self.read_block(bnum, &mut blk) {
                dst[done..done + take].copy_from_slice(&blk[boff..boff + take]);
            } else {
                return Err(());
            }
            done += take;
        }
        Ok(done)
    }

    fn read_inode_data(&self, inode: &Ext2Inode, max_bytes: usize) -> Option<Vec<u8>> {
        let want = (inode.size as usize).min(max_bytes);
        if want == 0 { return Some(Vec::new()); }
        let mut out = Vec::new();
        out.try_reserve_exact(want).ok()?;
        let mut blk = vec![0u8; self.block_size];
        let ptrs_per_blk = self.block_size / 4;
        let mut push_blk = |bnum: u32, out: &mut Vec<u8>| -> Result<bool, ()> {
            if out.len() >= want { return Ok(false); }
            let rem = want - out.len();
            let take = rem.min(self.block_size);
            if bnum == 0 {
                out.resize(out.len() + take, 0);
            } else if self.read_block(bnum, &mut blk) {
                out.extend_from_slice(&blk[..take]);
            } else {
                return Err(());
            }
            Ok(out.len() < want)
        };

        // 12 blocos diretos
        for i in 0..12 {
            match push_blk(inode.i_block[i], &mut out) {
                Ok(true) => {}
                Ok(false) => return Some(out),
                Err(()) => return None,
            }
        }
        // Bloco indireto simples (i_block[12])
        if out.len() < want {
            if inode.i_block[12] == 0 {
                for _ in 0..ptrs_per_blk {
                    match push_blk(0, &mut out) {
                        Ok(true) => {}
                        Ok(false) => return Some(out),
                        Err(()) => return None,
                    }
                }
            } else {
                let mut ind = vec![0u8; self.block_size];
                if !self.read_block(inode.i_block[12], &mut ind) { return None; }
                for i in 0..ptrs_per_blk {
                    match push_blk(rd_u32(&ind, i * 4), &mut out) {
                        Ok(true) => {}
                        Ok(false) => return Some(out),
                        Err(()) => return None,
                    }
                }
            }
        }
        // Bloco indireto duplo (i_block[13]) — suporta arquivos grandes (glibc, libgtk, etc.)
        if out.len() < want {
            if inode.i_block[13] == 0 {
                for _ in 0..ptrs_per_blk.saturating_mul(ptrs_per_blk) {
                    match push_blk(0, &mut out) {
                        Ok(true) => {}
                        Ok(false) => return Some(out),
                        Err(()) => return None,
                    }
                }
            } else {
                let mut dind = vec![0u8; self.block_size];
                let mut ind = vec![0u8; self.block_size];
                if !self.read_block(inode.i_block[13], &mut dind) { return None; }
                for i in 0..ptrs_per_blk {
                    let ib = rd_u32(&dind, i * 4);
                    if ib == 0 {
                        for _ in 0..ptrs_per_blk {
                            match push_blk(0, &mut out) {
                                Ok(true) => {}
                                Ok(false) => return Some(out),
                                Err(()) => return None,
                            }
                        }
                        continue;
                    }
                    if self.read_block(ib, &mut ind) {
                        for j in 0..ptrs_per_blk {
                            match push_blk(rd_u32(&ind, j * 4), &mut out) {
                                Ok(true) => {}
                                Ok(false) => return Some(out),
                                Err(()) => return None,
                            }
                        }
                    } else {
                        return None;
                    }
                }
            }
        }
        if out.len() == want { Some(out) } else { None }
    }

    fn read_dir_entries(&self, inode: &Ext2Inode) -> Vec<(String, u32, bool)> {
        let mut res = Vec::new();
        if !inode.is_dir() { return res; }
        let Some(data) = self.read_inode_data(inode, 256 * 1024) else { return res; };
        let mut off = 0usize;
        while off + 8 <= data.len() {
            let ino = rd_u32(&data, off);
            let rec_len = rd_u16(&data, off + 4) as usize;
            let name_len = data[off + 6] as usize;
            let ftype = data[off + 7];
            let Some(rec_end) = off.checked_add(rec_len) else { break; };
            if rec_len < 8 || rec_len % 4 != 0 || rec_end > data.len()
                || off / self.block_size != (rec_end - 1) / self.block_size
            {
                break;
            }
            let Some(name_end) = off.checked_add(8).and_then(|start| start.checked_add(name_len)) else { break; };
            if ino != 0 && ino <= self.inodes_count && name_len > 0 && name_end <= rec_end {
                let name = String::from_utf8_lossy(&data[off + 8..name_end]).into_owned();
                if name != "." && name != ".." {
                    res.push((name, ino, ftype == 2));
                }
            }
            off += rec_len;
        }
        res
    }

    fn resolve_path(&self, raw_path: &str, depth: usize) -> Option<Ext2Inode> {
        if depth > 12 { return None; }
        let p = raw_path.strip_prefix("/rootfs").unwrap_or(raw_path);
        let mut stack: Vec<&str> = Vec::new();
        for seg in p.split('/') {
            match seg {
                "" | "." => {}
                ".." => { stack.pop(); }
                s => stack.push(s),
            }
        }
        let mut cur = self.read_inode(EXT2_ROOT_INO)?;
        for (idx, &seg) in stack.iter().enumerate() {
            if !cur.is_dir() { return None; }
            let entries = self.read_dir_entries(&cur);
            let (_, next_ino, _) = entries.into_iter().find(|(n, _, _)| n == seg)?;
            cur = self.read_inode(next_ino)?;
            if cur.is_symlink() {
                let target = if cur.size <= 60 {
                    String::from_utf8_lossy(&cur.raw_blocks[..cur.size as usize]).into_owned()
                } else {
                    let b = self.read_inode_data(&cur, 256)?;
                    String::from_utf8_lossy(&b).into_owned()
                };
                let mut combined = String::new();
                if target.starts_with('/') {
                    combined.push_str(&target);
                } else {
                    for parent in &stack[..idx] {
                        combined.push('/');
                        combined.push_str(parent);
                    }
                    combined.push('/');
                    combined.push_str(&target);
                }
                for rem in &stack[idx + 1..] {
                    combined.push('/');
                    combined.push_str(rem);
                }
                return self.resolve_path(&combined, depth + 1);
            }
        }
        Some(cur)
    }
}

#[derive(Clone)]
struct Ext2Inode {
    ino: u32,
    mode: u16,
    size: u64,
    i_block: [u32; 15],
    raw_blocks: [u8; 60],
}

impl Ext2Inode {
    fn is_dir(&self) -> bool { (self.mode & 0xF000) == 0x4000 }
    fn is_symlink(&self) -> bool { (self.mode & 0xF000) == 0xA000 }
}

pub fn mount_from_memory(img: &'static [u8]) -> bool {
    if img.len() < 2048 { return false; }
    let Some(g) = parse_geometry(&img[1024..2048]) else { return false; };
    let Some(volume_bytes) = (g.blocks_count as usize).checked_mul(g.block_size) else { return false; };
    if volume_bytes > img.len() { return false; }
    EXT2_BLOCK_CACHE.lock().clear();
    EXT2_INODE_CACHE.lock().clear();
    *EXT2.lock() = Some(Ext2Fs {
        backend: Ext2Backend::Memory(img),
        block_size: g.block_size,
        blocks_count: g.blocks_count,
        inodes_count: g.inodes_count,
        group_count: g.group_count,
        inodes_per_group: g.inodes_per_group,
        inode_size: g.inode_size,
        first_data_block: g.first_data_block,
    });
    serial_println!(
        "[EXT2] RootFS Linux montado direto da ISO em RAM ({} MB, block={}B)!",
        img.len() / (1024 * 1024),
        g.block_size
    );
    true
}

pub fn mount_from_partitions(parts: &[Partition]) -> bool {
    let mut sb = [0u8; 1024];
    for p in parts {
        let Some(sb_lba) = p.first_lba.checked_add(2) else { continue; };
        if p.last_lba < sb_lba || drivers::read_sectors(sb_lba, 2, &mut sb).is_err() {
            continue;
        }
        let Some(g) = parse_geometry(&sb) else { continue; };
        let partition_sectors = p.last_lba.checked_sub(p.first_lba).and_then(|n| n.checked_add(1));
        let Some(partition_bytes) = partition_sectors.and_then(|n| n.checked_mul(512)) else { continue; };
        let Some(volume_bytes) = (g.blocks_count as u64).checked_mul(g.block_size as u64) else { continue; };
        if volume_bytes > partition_bytes { continue; }
        EXT2_BLOCK_CACHE.lock().clear();
        EXT2_INODE_CACHE.lock().clear();
        *EXT2.lock() = Some(Ext2Fs {
            backend: Ext2Backend::Disk { part_lba: p.first_lba },
            block_size: g.block_size,
            blocks_count: g.blocks_count,
            inodes_count: g.inodes_count,
            group_count: g.group_count,
            inodes_per_group: g.inodes_per_group,
            inode_size: g.inode_size,
            first_data_block: g.first_data_block,
        });
        serial_println!(
            "[EXT2] RootFS Linux montado em /rootfs (Particao GPT #{}, LBA={}, block={}B)!",
            p.index, p.first_lba, g.block_size
        );
        return true;
    }
    false
}

pub fn is_mounted() -> bool {
    EXT2.lock().is_some()
}

pub fn stat_path(path: &str) -> Option<(bool, u64, u64)> {
    let g = EXT2.lock();
    let fs = g.as_ref()?;
    let ino = fs.resolve_path(path, 0)?;
    Some((ino.is_dir(), ino.size, ino.ino as u64))
}

pub fn read_file(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let g = EXT2.lock();
    let fs = g.as_ref()?;
    let ino = fs.resolve_path(path, 0)?;
    if ino.is_dir() { return None; }
    fs.read_inode_data(&ino, max_bytes)
}

pub fn read_range(ino_num: u32, offset: usize, dst: &mut [u8]) -> Result<usize, ()> {
    let g = EXT2.lock();
    let Some(fs) = g.as_ref() else { return Err(()); };
    let Some(inode) = fs.read_inode(ino_num) else { return Err(()); };
    fs.read_inode_range(&inode, offset, dst)
}

pub fn list_dir(path: &str) -> Option<Vec<(String, bool, u32)>> {
    let g = EXT2.lock();
    let fs = g.as_ref()?;
    let ino = fs.resolve_path(path, 0)?;
    if !ino.is_dir() { return None; }
    Some(fs.read_dir_entries(&ino).into_iter().map(|(n, id, d)| (n, d, id)).collect())
}
