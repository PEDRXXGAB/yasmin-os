use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

use crate::drivers::ahci;
use crate::serial_println;

#[derive(Clone, Debug)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u32,
    pub first_cluster: u32,
}

pub struct Fat32Volume {
    pub label: String,
    #[allow(dead_code)]
    pub part_lba: u64,
    sectors_per_cluster: u32,
    num_fats: u64,
    fat_size_32: u64,
    fat_start_lba: u64,
    data_start_lba: u64,
    pub root_cluster: u32,
}

fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn rd_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off], b[off + 1], b[off + 2], b[off + 3],
        b[off + 4], b[off + 5], b[off + 6], b[off + 7],
    ])
}

fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    let bytes = v.to_le_bytes();
    b[off] = bytes[0];
    b[off + 1] = bytes[1];
}

fn wr_u32(b: &mut [u8], off: usize, v: u32) {
    let bytes = v.to_le_bytes();
    b[off..off + 4].copy_from_slice(&bytes);
}

fn is_valid_fat32_bpb(sec: &[u8; 512]) -> bool {
    if rd_u16(sec, 510) != 0xAA55 { return false; }
    let bps = rd_u16(sec, 11);
    let spc = sec[13];
    let fat_sz_16 = rd_u16(sec, 22);
    let fat_sz_32 = rd_u32(sec, 36);
    let root_clus = rd_u32(sec, 44);
    bps == 512 && spc > 0 && spc.is_power_of_two() && fat_sz_16 == 0 && fat_sz_32 > 0 && root_clus >= 2
}

fn find_fat32_partition() -> Option<(u64, [u8; 512])> {
    let mut sec0 = [0u8; 512];
    ahci::read_sectors(0, 1, &mut sec0).ok()?;

    if is_valid_fat32_bpb(&sec0) {
        return Some((0, sec0));
    }
    if rd_u16(&sec0, 510) != 0xAA55 {
        return None;
    }

    if sec0[446 + 4] == 0xEE {
        let mut gpt_hdr = [0u8; 512];
        if ahci::read_sectors(1, 1, &mut gpt_hdr).is_ok() && &gpt_hdr[0..8] == b"EFI PART" {
            let entries_lba = rd_u64(&gpt_hdr, 72);
            let num_entries = rd_u32(&gpt_hdr, 80).min(32);
            let entry_size = rd_u32(&gpt_hdr, 84) as usize;
            if entry_size >= 128 {
                let mut table_sec = [0u8; 512];
                for i in 0..num_entries {
                    let byte_off = (i as usize) * entry_size;
                    let lba = entries_lba + (byte_off / 512) as u64;
                    let off = byte_off % 512;
                    if off + 128 > 512 { continue; }
                    if ahci::read_sectors(lba, 1, &mut table_sec).is_err() { break; }
                    let first_lba = rd_u64(&table_sec, off + 32);
                    if first_lba == 0 { continue; }
                    let mut psec = [0u8; 512];
                    if ahci::read_sectors(first_lba, 1, &mut psec).is_ok() && is_valid_fat32_bpb(&psec) {
                        return Some((first_lba, psec));
                    }
                }
            }
        }
    }

    for i in 0..4 {
        let off = 446 + i * 16;
        let ptype = sec0[off + 4];
        if ptype == 0x0B || ptype == 0x0C || ptype == 0xEF {
            let first_lba = rd_u32(&sec0, off + 8) as u64;
            let mut psec = [0u8; 512];
            if first_lba > 0 && ahci::read_sectors(first_lba, 1, &mut psec).is_ok() && is_valid_fat32_bpb(&psec) {
                return Some((first_lba, psec));
            }
        }
    }
    None
}

fn format_83_name(input: &str) -> ([u8; 11], String) {
    let clean_in = input.split(" (").next().unwrap_or(input).trim();
    let (raw_base, raw_ext) = match clean_in.rfind('.') {
        Some(pos) => (&clean_in[..pos], &clean_in[pos + 1..]),
        None => (clean_in, "TXT"),
    };

    let mut out = [b' '; 11];
    let mut b_len = 0usize;
    for ch in raw_base.chars() {
        let u = ch.to_ascii_uppercase();
        if (u.is_ascii_alphanumeric() || u == '_' || u == '-') && b_len < 8 {
            out[b_len] = u as u8;
            b_len += 1;
        }
    }
    if b_len == 0 {
        out[0..4].copy_from_slice(b"NOTA");
    }

    let mut e_len = 0usize;
    for ch in raw_ext.chars() {
        let u = ch.to_ascii_uppercase();
        if u.is_ascii_alphanumeric() && e_len < 3 {
            out[8 + e_len] = u as u8;
            e_len += 1;
        }
    }
    if e_len == 0 {
        out[8..11].copy_from_slice(b"TXT");
    }

    let display = parse_83_name(&out);
    (out, display)
}

fn parse_83_name(raw: &[u8]) -> String {
    let base = core::str::from_utf8(&raw[0..8]).unwrap_or("").trim();
    let ext = core::str::from_utf8(&raw[8..11]).unwrap_or("").trim();
    if ext.is_empty() { base.to_string() } else { format!("{}.{}", base, ext) }
}

impl Fat32Volume {
    fn mount() -> Option<Self> {
        let (part_lba, bpb) = find_fat32_partition()?;
        let sectors_per_cluster = bpb[13] as u32;
        let reserved_sectors = rd_u16(&bpb, 14) as u64;
        let num_fats = bpb[16] as u64;
        let fat_size_32 = rd_u32(&bpb, 36) as u64;
        let root_cluster = rd_u32(&bpb, 44);

        let fat_start_lba = part_lba + reserved_sectors;
        let data_start_lba = fat_start_lba + num_fats * fat_size_32;

        let label = core::str::from_utf8(&bpb[71..82]).unwrap_or("YASMIN_C").trim().to_string();
        serial_println!(
            "[FAT32] Unidade C:\\ montada (R/W)! Label='{}' | LBA={} | SPC={} | FATs={}",
            label, part_lba, sectors_per_cluster, num_fats
        );

        Some(Self {
            label, part_lba, sectors_per_cluster, num_fats, fat_size_32,
            fat_start_lba, data_start_lba, root_cluster,
        })
    }

    fn cluster_to_lba(&self, cluster: u32) -> u64 {
        self.data_start_lba + ((cluster as u64).saturating_sub(2)) * (self.sectors_per_cluster as u64)
    }

    fn next_cluster(&self, cluster: u32) -> Option<u32> {
        let fat_offset = (cluster as u64) * 4;
        let fat_sector = self.fat_start_lba + (fat_offset / 512);
        let ent_offset = (fat_offset % 512) as usize;

        let mut sec = [0u8; 512];
        ahci::read_sectors(fat_sector, 1, &mut sec).ok()?;
        let val = rd_u32(&sec, ent_offset) & 0x0FFF_FFFF;
        if val >= 0x0FFF_FFF8 || val < 2 { None } else { Some(val) }
    }

    fn write_fat_entry(&self, cluster: u32, value: u32) -> Result<(), &'static str> {
        let fat_offset = (cluster as u64) * 4;
        let sec_rel = fat_offset / 512;
        let ent_off = (fat_offset % 512) as usize;

        let mut sec = [0u8; 512];
        for f in 0..self.num_fats {
            let lba = self.fat_start_lba + f * self.fat_size_32 + sec_rel;
            ahci::read_sectors(lba, 1, &mut sec)?;
            let old = rd_u32(&sec, ent_off);
            let new_val = (old & 0xF000_0000) | (value & 0x0FFF_FFFF);
            wr_u32(&mut sec, ent_off, new_val);
            ahci::write_sectors(lba, 1, &sec)?;
        }
        Ok(())
    }

    fn alloc_cluster(&self, hint: u32) -> Result<u32, &'static str> {
        let max_sectors = self.fat_size_32.min(512);
        let start_sec = ((hint as u64) * 4) / 512;
        let mut sec = [0u8; 512];

        for s in start_sec..max_sectors {
            ahci::read_sectors(self.fat_start_lba + s, 1, &mut sec)?;
            for i in 0..128 {
                let clus = (s as u32) * 128 + (i as u32);
                if clus < 2 { continue; }
                let val = rd_u32(&sec, i * 4) & 0x0FFF_FFFF;
                if val == 0 {
                    self.write_fat_entry(clus, 0x0FFF_FFFF)?;
                    return Ok(clus);
                }
            }
        }
        Err("DISCO FAT32 CHEIO")
    }

    fn free_chain(&self, start: u32) {
        let mut cur = Some(start);
        for _ in 0..512 {
            let Some(c) = cur else { break; };
            if c < 2 { break; }
            let next = self.next_cluster(c);
            let _ = self.write_fat_entry(c, 0);
            cur = next;
        }
    }

    /// Grava (cria ou sobrescreve) um arquivo real na pasta `dir_cluster` do disco SATA FAT32!
    pub fn write_file_in_dir(&self, dir_cluster: u32, filename: &str, data: &[u8]) -> Result<String, &'static str> {
        let (raw_83, display_name) = format_83_name(filename);
        let cluster_bytes = (self.sectors_per_cluster as usize) * 512;
        let needed = data.len().max(1).div_ceil(cluster_bytes);

        // 1. Aloca cadeia de clusters nova e grava os dados primeiro (seguro contra queda!)
        let mut clusters = Vec::with_capacity(needed);
        let mut hint = 2u32;
        for _ in 0..needed {
            match self.alloc_cluster(hint) {
                Ok(c) => {
                    hint = c + 1;
                    clusters.push(c);
                }
                Err(e) => {
                    for &c in &clusters { let _ = self.write_fat_entry(c, 0); }
                    return Err(e);
                }
            }
        }
        for i in 0..(clusters.len().saturating_sub(1)) {
            self.write_fat_entry(clusters[i], clusters[i + 1])?;
        }
        let first_clus = clusters[0];

        let mut cbuf = vec![0u8; cluster_bytes];
        for (i, &c) in clusters.iter().enumerate() {
            cbuf.fill(0);
            let start = i * cluster_bytes;
            if start < data.len() {
                let end = (start + cluster_bytes).min(data.len());
                cbuf[..(end - start)].copy_from_slice(&data[start..end]);
            }
            ahci::write_sectors(self.cluster_to_lba(c), self.sectors_per_cluster as u16, &cbuf)?;
        }

        // 2. Atualiza entrada existente ou cria nova entrada 32-byte no diretorio
        let target_dir = if dir_cluster < 2 { self.root_cluster } else { dir_cluster };
        let mut dir_buf = vec![0u8; cluster_bytes];
        let mut cur = Some(target_dir);
        let mut free_slot: Option<(u32, usize)> = None;

        for _ in 0..32 {
            let Some(dc) = cur else { break; };
            let dlba = self.cluster_to_lba(dc);
            ahci::read_sectors(dlba, self.sectors_per_cluster as u16, &mut dir_buf)?;

            for slot in (0..cluster_bytes).step_by(32) {
                let first_b = dir_buf[slot];
                if first_b == 0x00 {
                    if free_slot.is_none() { free_slot = Some((dc, slot)); }
                    cur = None;
                    break;
                }
                if first_b == 0xE5 {
                    if free_slot.is_none() { free_slot = Some((dc, slot)); }
                    continue;
                }
                let attr = dir_buf[slot + 11];
                if attr == 0x0F || (attr & 0x08) != 0 || (attr & 0x10) != 0 {
                    continue;
                }
                if &dir_buf[slot..slot + 11] == &raw_83 {
                    // Sobrescreve arquivo existente e libera os clusters antigos!
                    let old_clus = ((rd_u16(&dir_buf, slot + 20) as u32) << 16) | (rd_u16(&dir_buf, slot + 26) as u32);
                    dir_buf[slot + 11] = 0x20;
                    wr_u16(&mut dir_buf, slot + 20, (first_clus >> 16) as u16);
                    wr_u16(&mut dir_buf, slot + 26, (first_clus & 0xFFFF) as u16);
                    wr_u32(&mut dir_buf, slot + 28, data.len() as u32);
                    ahci::write_sectors(dlba, self.sectors_per_cluster as u16, &dir_buf)?;
                    if old_clus >= 2 && old_clus != first_clus {
                        self.free_chain(old_clus);
                    }
                    serial_println!("[FAT32] Arquivo '{}' atualizado no disco ({} bytes)!", display_name, data.len());
                    return Ok(display_name);
                }
            }
            if cur.is_some() {
                cur = self.next_cluster(dc);
            }
        }

        // Cria nova entrada no primeiro slot livre encontrado
        let Some((dc, slot)) = free_slot else {
            self.free_chain(first_clus);
            return Err("DIRETORIO FAT32 SEM SLOTS LIVRES");
        };

        let dlba = self.cluster_to_lba(dc);
        ahci::read_sectors(dlba, self.sectors_per_cluster as u16, &mut dir_buf)?;
        let was_end = dir_buf[slot] == 0x00;
        dir_buf[slot..slot + 32].fill(0);
        dir_buf[slot..slot + 11].copy_from_slice(&raw_83);
        dir_buf[slot + 11] = 0x20; // ATTR_ARCHIVE
        wr_u16(&mut dir_buf, slot + 20, (first_clus >> 16) as u16);
        wr_u16(&mut dir_buf, slot + 26, (first_clus & 0xFFFF) as u16);
        wr_u32(&mut dir_buf, slot + 28, data.len() as u32);
        if was_end && slot + 32 < cluster_bytes {
            dir_buf[slot + 32] = 0x00;
        }
        ahci::write_sectors(dlba, self.sectors_per_cluster as u16, &dir_buf)?;

        serial_println!("[FAT32] Novo arquivo '{}' gravado no disco ({} bytes)!", display_name, data.len());
        Ok(display_name)
    }

    pub fn list_dir(&self, start_cluster: u32) -> Vec<DirEntry> {
        let mut entries = Vec::new();
        let cluster_bytes = (self.sectors_per_cluster as usize) * 512;
        let mut buf = vec![0u8; cluster_bytes];

        let mut cur = Some(if start_cluster < 2 { self.root_cluster } else { start_cluster });
        for _ in 0..64 {
            let Some(c) = cur else { break; };
            if ahci::read_sectors(self.cluster_to_lba(c), self.sectors_per_cluster as u16, &mut buf).is_err() {
                break;
            }
            for chunk in buf.chunks_exact(32) {
                if chunk[0] == 0x00 { return entries; }
                if chunk[0] == 0xE5 { continue; }
                let attr = chunk[11];
                if attr == 0x0F || (attr & 0x08) != 0 { continue; }
                let name = parse_83_name(&chunk[0..11]);
                if name.is_empty() || name == "." { continue; }
                let mut first_cluster = ((rd_u16(chunk, 20) as u32) << 16) | (rd_u16(chunk, 26) as u32);
                if first_cluster == 0 { first_cluster = self.root_cluster; }
                entries.push(DirEntry {
                    name,
                    is_dir: (attr & 0x10) != 0,
                    size: rd_u32(chunk, 28),
                    first_cluster,
                });
            }
            cur = self.next_cluster(c);
        }
        entries
    }

    pub fn find_entry(&self, dir_cluster: u32, target: &str) -> Option<DirEntry> {
        let t = target.trim();
        self.list_dir(dir_cluster).into_iter().find(|e| e.name.eq_ignore_ascii_case(t))
    }

    pub fn read_file(&self, entry: &DirEntry, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
        if entry.is_dir { return Err("E UM DIRETORIO"); }
        let target_size = (entry.size as usize).min(max_bytes);
        let mut out = Vec::with_capacity(target_size);
        let cluster_bytes = (self.sectors_per_cluster as usize) * 512;
        let mut buf = vec![0u8; cluster_bytes];

        let mut cur = Some(entry.first_cluster);
        for _ in 0..256 {
            let Some(c) = cur else { break; };
            if out.len() >= target_size { break; }
            ahci::read_sectors(self.cluster_to_lba(c), self.sectors_per_cluster as u16, &mut buf)?;
            let take = (target_size - out.len()).min(cluster_bytes);
            out.extend_from_slice(&buf[..take]);
            cur = self.next_cluster(c);
        }
        Ok(out)
    }
}

static VOLUME_C: Mutex<Option<Fat32Volume>> = Mutex::new(None);

pub fn init_drive_c() -> Option<(String, u32)> {
    let vol = Fat32Volume::mount()?;
    let info = (vol.label.clone(), vol.root_cluster);
    *VOLUME_C.lock() = Some(vol);
    Some(info)
}

pub fn volume_label() -> Option<String> {
    VOLUME_C.lock().as_ref().map(|v| v.label.clone())
}

pub fn root_cluster() -> u32 {
    VOLUME_C.lock().as_ref().map_or(2, |v| v.root_cluster)
}

pub fn list_dir(cluster: u32) -> Option<Vec<DirEntry>> {
    VOLUME_C.lock().as_ref().map(|v| v.list_dir(cluster))
}

pub fn find_entry(cluster: u32, name: &str) -> Option<DirEntry> {
    VOLUME_C.lock().as_ref().and_then(|v| v.find_entry(cluster, name))
}

pub fn read_file(entry: &DirEntry, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    VOLUME_C.lock().as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?.read_file(entry, max_bytes)
}

pub fn save_file(dir_cluster: u32, filename: &str, data: &[u8]) -> Result<String, &'static str> {
    VOLUME_C.lock().as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?.write_file_in_dir(dir_cluster, filename, data)
}
