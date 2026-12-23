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
    inodes_per_group: u32,
    inode_size: usize,
    first_data_block: u32,
}

static EXT2: Mutex<Option<Ext2Fs>> = Mutex::new(None);
// Cache de blocos EXT2 (512 x 4KB = 2 MB) + cache de inodes (128): acelera leitura de libs grandes (libxul.so / GTK3)!
static EXT2_BLOCK_CACHE: Mutex<Vec<(u32, Vec<u8>)>> = Mutex::new(Vec::new());
static EXT2_BLOCK_CURSOR: Mutex<usize> = Mutex::new(0);
static EXT2_INODE_CACHE: Mutex<Vec<Ext2Inode>> = Mutex::new(Vec::new());
const MAX_CACHED_BLOCKS: usize = 512;
const MAX_CACHED_INODES: usize = 128;

fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

impl Ext2Fs {
    fn read_block(&self, block_num: u32, out: &mut [u8]) -> bool {
        if block_num == 0 || out.len() < self.block_size {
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
                let lba = part_lba + (block_num as u64) * sectors_per_block;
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
        if ino == 0 { return None; }
        {
            let ic = EXT2_INODE_CACHE.lock();
            if let Some(found) = ic.iter().find(|i| i.ino == ino) {
                return Some(found.clone());
            }
        }
        let group = (ino - 1) / self.inodes_per_group;
        let index = ((ino - 1) % self.inodes_per_group) as usize;

        let bgdt_block = self.first_data_block + 1;
        let mut blk = vec![0u8; self.block_size];
        let desc_off = (group as usize) * 32;
        let desc_blk = bgdt_block + (desc_off / self.block_size) as u32;
        if !self.read_block(desc_blk, &mut blk) { return None; }
        let in_blk_off = desc_off % self.block_size;
        if in_blk_off + 32 > self.block_size { return None; }
        let inode_table_blk = rd_u32(&blk, in_blk_off + 8);

        let byte_off = index * self.inode_size;
        let target_blk = inode_table_blk + (byte_off / self.block_size) as u32;
        let off = byte_off % self.block_size;
        if !self.read_block(target_blk, &mut blk) || off + 128 > self.block_size {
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
        if ic.len() >= MAX_CACHED_INODES {
            ic.swap_remove(0);
        }
        ic.push(inode.clone());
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

    fn read_inode_range(&self, inode: &Ext2Inode, offset: usize, dst: &mut [u8]) -> usize {
        let fsize = inode.size as usize;
        if offset >= fsize || dst.is_empty() { return 0; }
        let want = dst.len().min(fsize - offset);
        let mut done = 0usize;
        let mut blk = vec![0u8; self.block_size];
        let sectors_per_block = (self.block_size / 512) as u64;
        while done < want {
            let cur = offset + done;
            let bidx = cur / self.block_size;
            let boff = cur % self.block_size;
            let bnum = self.get_block_num(inode, bidx);
            if boff == 0 && bnum != 0 && (want - done) >= self.block_size * 2 {
                let max_run = ((want - done) / self.block_size).min(16);
                let mut run = 1usize;
                while run < max_run && self.get_block_num(inode, bidx + run) == bnum + run as u32 {
                    run += 1;
                }
                if run >= 2 {
                    let bytes = run * self.block_size;
                    match self.backend {
                        Ext2Backend::Disk { part_lba } => {
                            let lba = part_lba + (bnum as u64) * sectors_per_block;
                            if drivers::read_sectors(lba, (run as u64 * sectors_per_block) as u16, &mut dst[done..done + bytes]).is_ok() {
                                done += bytes;
                                continue;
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
                break;
            }
            done += take;
        }
        done
    }

    fn read_inode_data(&self, inode: &Ext2Inode, max_bytes: usize) -> Vec<u8> {
        let want = (inode.size as usize).min(max_bytes);
        if want == 0 { return Vec::new(); }
        let mut out = Vec::with_capacity(want);
        let mut blk = vec![0u8; self.block_size];
        let ptrs_per_blk = self.block_size / 4;

        let mut push_blk = |bnum: u32, out: &mut Vec<u8>| -> bool {
            if out.len() >= want { return false; }
            let rem = want - out.len();
            let take = rem.min(self.block_size);
            if bnum == 0 {
                out.resize(out.len() + take, 0);
            } else if self.read_block(bnum, &mut blk) {
                out.extend_from_slice(&blk[..take]);
            } else {
                return false;
            }
            out.len() < want
        };

        // 12 blocos diretos
        for i in 0..12 {
            if !push_blk(inode.i_block[i], &mut out) { return out; }
        }
        // Bloco indireto simples (i_block[12])
        if inode.i_block[12] != 0 && out.len() < want {
            let mut ind = vec![0u8; self.block_size];
            if self.read_block(inode.i_block[12], &mut ind) {
                for i in 0..ptrs_per_blk {
                    if !push_blk(rd_u32(&ind, i * 4), &mut out) { return out; }
                }
            }
        }
        // Bloco indireto duplo (i_block[13]) — suporta arquivos grandes (glibc, libgtk, etc.)
        if inode.i_block[13] != 0 && out.len() < want {
            let mut dind = vec![0u8; self.block_size];
            let mut ind = vec![0u8; self.block_size];
            if self.read_block(inode.i_block[13], &mut dind) {
                for i in 0..ptrs_per_blk {
                    let ib = rd_u32(&dind, i * 4);
                    if ib == 0 { continue; }
                    if self.read_block(ib, &mut ind) {
                        for j in 0..ptrs_per_blk {
                            if !push_blk(rd_u32(&ind, j * 4), &mut out) { return out; }
                        }
                    }
                }
            }
        }
        out
    }

    fn read_dir_entries(&self, inode: &Ext2Inode) -> Vec<(String, u32, bool)> {
        let mut res = Vec::new();
        if !inode.is_dir() { return res; }
        let data = self.read_inode_data(inode, 256 * 1024);
        let mut off = 0usize;
        while off + 8 <= data.len() {
            let ino = rd_u32(&data, off);
            let rec_len = rd_u16(&data, off + 4) as usize;
            let name_len = data[off + 6] as usize;
            let ftype = data[off + 7];
            if rec_len < 8 || off + rec_len > data.len() { break; }
            if ino != 0 && name_len > 0 && off + 8 + name_len <= data.len() {
                let name = String::from_utf8_lossy(&data[off + 8..off + 8 + name_len]).into_owned();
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
                    let b = self.read_inode_data(&cur, 256);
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
    if img.len() < 2048 {
        return false;
    }
    let sb = &img[1024..2048];
    if rd_u16(sb, 56) != EXT2_SUPER_MAGIC {
        return false;
    }
    let log_bs = rd_u32(sb, 24);
    let block_size = 1024usize << log_bs.min(4);
    let inodes_per_group = rd_u32(sb, 40).max(1);
    let first_data_block = rd_u32(sb, 20);
    let rev_level = rd_u32(sb, 76);
    let inode_size = if rev_level >= 1 { rd_u16(sb, 88).max(128) as usize } else { 128 };
    EXT2_BLOCK_CACHE.lock().clear();
    EXT2_INODE_CACHE.lock().clear();
    *EXT2.lock() = Some(Ext2Fs {
        backend: Ext2Backend::Memory(img),
        block_size,
        inodes_per_group,
        inode_size,
        first_data_block,
    });
    serial_println!(
        "[EXT2] RootFS Linux montado direto da ISO em RAM ({} MB, block={}B)!",
        img.len() / (1024 * 1024),
        block_size
    );
    true
}

pub fn mount_from_partitions(parts: &[Partition]) -> bool {
    let mut sb = [0u8; 1024];
    for p in parts {
        if drivers::read_sectors(p.first_lba + 2, 2, &mut sb).is_err() {
            continue;
        }
        if rd_u16(&sb, 56) != EXT2_SUPER_MAGIC {
            continue;
        }
        let log_bs = rd_u32(&sb, 24);
        let block_size = 1024usize << log_bs.min(4);
        let inodes_per_group = rd_u32(&sb, 40).max(1);
        let first_data_block = rd_u32(&sb, 20);
        let rev_level = rd_u32(&sb, 76);
        let inode_size = if rev_level >= 1 { rd_u16(&sb, 88).max(128) as usize } else { 128 };
        EXT2_BLOCK_CACHE.lock().clear();
        EXT2_INODE_CACHE.lock().clear();
        *EXT2.lock() = Some(Ext2Fs {
            backend: Ext2Backend::Disk { part_lba: p.first_lba },
            block_size,
            inodes_per_group,
            inode_size,
            first_data_block,
        });
        serial_println!(
            "[EXT2] RootFS Linux montado em /rootfs (Particao GPT #{}, LBA={}, block={}B)!",
            p.index, p.first_lba, block_size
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
    Some(fs.read_inode_data(&ino, max_bytes))
}

pub fn read_range(ino_num: u32, offset: usize, dst: &mut [u8]) -> usize {
    let g = EXT2.lock();
    let Some(fs) = g.as_ref() else { return 0; };
    let Some(inode) = fs.read_inode(ino_num) else { return 0; };
    fs.read_inode_range(&inode, offset, dst)
}

pub fn list_dir(path: &str) -> Option<Vec<(String, bool, u32)>> {
    let g = EXT2.lock();
    let fs = g.as_ref()?;
    let ino = fs.resolve_path(path, 0)?;
    if !ino.is_dir() { return None; }
    Some(fs.read_dir_entries(&ino).into_iter().map(|(n, id, d)| (n, d, id)).collect())
}
