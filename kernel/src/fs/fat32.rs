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
    pub part_lba: u64,
    sectors_per_cluster: u32,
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

fn is_valid_fat32_bpb(sec: &[u8; 512]) -> bool {
    if rd_u16(sec, 510) != 0xAA55 {
        return false;
    }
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

    // 1. Disco direto FAT32 (superfloppy, ex: disk_c.img no QEMU)
    if is_valid_fat32_bpb(&sec0) {
        return Some((0, sec0));
    }

    if rd_u16(&sec0, 510) != 0xAA55 {
        return None;
    }

    // 2. Verifica GPT (particao 0 com tipo 0xEE -> LBA 1 = "EFI PART")
    let part0_type = sec0[446 + 4];
    if part0_type == 0xEE {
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
                    if off + 128 > 512 {
                        continue;
                    }
                    if ahci::read_sectors(lba, 1, &mut table_sec).is_err() {
                        break;
                    }
                    let first_lba = rd_u64(&table_sec, off + 32);
                    if first_lba == 0 {
                        continue;
                    }
                    let mut psec = [0u8; 512];
                    if ahci::read_sectors(first_lba, 1, &mut psec).is_ok() && is_valid_fat32_bpb(&psec) {
                        return Some((first_lba, psec));
                    }
                }
            }
        }
    }

    // 3. Verifica tabela MBR padrao (4 particoes primarias)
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

        let raw_label = &bpb[71..82];
        let label = core::str::from_utf8(raw_label)
            .unwrap_or("YASMIN_C")
            .trim()
            .to_string();

        serial_println!(
            "[FAT32] Unidade C:\\ montada! Label='{}' | LBA={} | SPC={} | Root={}",
            label, part_lba, sectors_per_cluster, root_cluster
        );

        Some(Self {
            label,
            part_lba,
            sectors_per_cluster,
            fat_start_lba,
            data_start_lba,
            root_cluster,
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
        if val >= 0x0FFF_FFF8 || val < 2 {
            None
        } else {
            Some(val)
        }
    }

    pub fn list_dir(&self, start_cluster: u32) -> Vec<DirEntry> {
        let mut entries = Vec::new();
        let cluster_bytes = (self.sectors_per_cluster as usize) * 512;
        let mut buf = vec![0u8; cluster_bytes];

        let mut cur = Some(if start_cluster < 2 { self.root_cluster } else { start_cluster });
        let mut safety = 0usize;

        while let Some(c) = cur {
            safety += 1;
            if safety > 64 {
                break;
            }
            let lba = self.cluster_to_lba(c);
            if ahci::read_sectors(lba, self.sectors_per_cluster as u16, &mut buf).is_err() {
                break;
            }

            for chunk in buf.chunks_exact(32) {
                if chunk[0] == 0x00 {
                    return entries;
                }
                if chunk[0] == 0xE5 {
                    continue;
                }
                let attr = chunk[11];
                // Ignora entradas LFN (0x0F) e Volume Label (0x08)
                if attr == 0x0F || (attr & 0x08) != 0 {
                    continue;
                }

                let name = parse_83_name(&chunk[0..11]);
                if name.is_empty() || name == "." {
                    continue;
                }

                let clus_hi = rd_u16(chunk, 20) as u32;
                let clus_lo = rd_u16(chunk, 26) as u32;
                let mut first_cluster = (clus_hi << 16) | clus_lo;
                if first_cluster == 0 {
                    first_cluster = self.root_cluster;
                }
                let size = rd_u32(chunk, 28);
                let is_dir = (attr & 0x10) != 0;

                entries.push(DirEntry {
                    name,
                    is_dir,
                    size,
                    first_cluster,
                });
            }

            cur = self.next_cluster(c);
        }

        entries
    }

    pub fn find_entry(&self, dir_cluster: u32, target: &str) -> Option<DirEntry> {
        let target_up = target.trim();
        self.list_dir(dir_cluster)
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(target_up))
    }

    pub fn read_file(&self, entry: &DirEntry, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
        if entry.is_dir {
            return Err("E UM DIRETORIO, NAO UM ARQUIVO");
        }
        let target_size = (entry.size as usize).min(max_bytes);
        let mut out = Vec::with_capacity(target_size);
        let cluster_bytes = (self.sectors_per_cluster as usize) * 512;
        let mut buf = vec![0u8; cluster_bytes];

        let mut cur = Some(entry.first_cluster);
        let mut safety = 0usize;

        while let Some(c) = cur {
            if out.len() >= target_size || safety > 256 {
                break;
            }
            safety += 1;
            let lba = self.cluster_to_lba(c);
            ahci::read_sectors(lba, self.sectors_per_cluster as u16, &mut buf)?;

            let remain = target_size - out.len();
            let take = remain.min(cluster_bytes);
            out.extend_from_slice(&buf[..take]);
            cur = self.next_cluster(c);
        }

        Ok(out)
    }
}

fn parse_83_name(raw: &[u8]) -> String {
    let base = core::str::from_utf8(&raw[0..8]).unwrap_or("").trim();
    let ext = core::str::from_utf8(&raw[8..11]).unwrap_or("").trim();
    if ext.is_empty() {
        base.to_string()
    } else {
        format!("{}.{}", base, ext)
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
    let guard = VOLUME_C.lock();
    let vol = guard.as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?;
    vol.read_file(entry, max_bytes)
}
