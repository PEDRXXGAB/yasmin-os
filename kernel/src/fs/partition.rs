//! Leitor de tabelas de particao do disco SATA: GPT (UEFI) e MBR (BIOS legado),
//! alem do modo "superfloppy" (FAT32 direto no LBA 0, sem tabela).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use spin::Mutex;

use crate::drivers;
use crate::serial_println;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scheme {
    Gpt,
    Mbr,
    Raw,
}

impl Scheme {
    pub fn label(self) -> &'static str {
        match self {
            Self::Gpt => "GPT",
            Self::Mbr => "MBR",
            Self::Raw => "RAW",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Partition {
    pub index: usize,
    pub scheme: Scheme,
    pub first_lba: u64,
    pub last_lba: u64,
    pub type_name: String,
    pub name: String,
    pub is_fat32: bool,
}

impl Partition {
    pub fn size_mb(&self) -> u64 {
        ((self.last_lba.saturating_sub(self.first_lba) + 1) * 512) / (1024 * 1024)
    }
}

static PARTITIONS: Mutex<Vec<Partition>> = Mutex::new(Vec::new());

fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn rd_u64(b: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(a)
}

pub fn is_fat32_bpb(sec: &[u8]) -> bool {
    if sec.len() < 512 || rd_u16(sec, 510) != 0xAA55 {
        return false;
    }
    let bps = rd_u16(sec, 11);
    let spc = sec[13];
    let fat_sz_16 = rd_u16(sec, 22);
    let fat_sz_32 = rd_u32(sec, 36);
    let root_clus = rd_u32(sec, 44);
    let reserved = rd_u16(sec, 14);
    let fats = sec[16];
    let total = rd_u32(sec, 32);
    bps == 512
        && spc > 0
        && spc <= 128
        && spc.is_power_of_two()
        && reserved > 0
        && (1..=2).contains(&fats)
        && fat_sz_16 == 0
        && fat_sz_32 > 0
        && total > 0
        && root_clus >= 2
}

fn probe_fat32(lba: u64) -> bool {
    let mut sec = [0u8; 512];
    drivers::read_sectors(lba, 1, &mut sec).is_ok() && is_fat32_bpb(&sec)
}

/// GUID no formato misto da Microsoft (3 primeiros campos little-endian).
fn guid_string(g: &[u8]) -> String {
    format!(
        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        rd_u32(g, 0), rd_u16(g, 4), rd_u16(g, 6),
        g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
    )
}

fn gpt_type_name(guid: &str) -> String {
    match guid {
        "C12A7328-F81F-11D2-BA4B-00A0C93EC93B" => "EFI System".to_string(),
        "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7" => "Dados Basicos (Windows/FAT)".to_string(),
        "0FC63DAF-8483-4772-8E79-3D69D8477DE4" => "Linux filesystem".to_string(),
        "21686148-6449-6E6F-744E-656564454649" => "BIOS boot".to_string(),
        "E3C9E316-0B5C-4DB8-817D-F92DF00215AE" => "Microsoft Reservada".to_string(),
        "DE94BBA4-06D1-4D40-A16A-BFD50179D6AC" => "Windows Recovery".to_string(),
        "0657FD6D-A4AB-43C4-84E5-0933C84B4F4F" => "Linux swap".to_string(),
        _ => format!("GUID {}", &guid[..8]),
    }
}

fn mbr_type_name(t: u8) -> &'static str {
    match t {
        0x01 | 0x04 | 0x06 | 0x0E => "FAT12/16",
        0x07 => "NTFS/exFAT",
        0x0B | 0x0C => "FAT32",
        0x05 | 0x0F => "Estendida",
        0x82 => "Linux swap",
        0x83 => "Linux",
        0xEE => "GPT protetora",
        0xEF => "EFI System",
        _ => "Desconhecida",
    }
}

fn scan_gpt(out: &mut Vec<Partition>) -> bool {
    let mut hdr = [0u8; 512];
    if drivers::read_sectors(1, 1, &mut hdr).is_err() || &hdr[0..8] != b"EFI PART" {
        return false;
    }
    let entries_lba = rd_u64(&hdr, 72);
    let num_entries = rd_u32(&hdr, 80).min(128) as usize;
    let entry_size = rd_u32(&hdr, 84) as usize;
    if entry_size < 128 || entry_size > 512 || 512 % entry_size != 0 {
        return false;
    }
    let per_sector = 512 / entry_size;
    let mut sec = [0u8; 512];
    let mut loaded_lba = u64::MAX;

    for i in 0..num_entries {
        let lba = entries_lba + (i / per_sector) as u64;
        if lba != loaded_lba {
            if drivers::read_sectors(lba, 1, &mut sec).is_err() {
                break;
            }
            loaded_lba = lba;
        }
        let off = (i % per_sector) * entry_size;
        let e = &sec[off..off + entry_size];
        if e[0..16].iter().all(|&b| b == 0) {
            continue;
        }
        let first_lba = rd_u64(e, 32);
        let last_lba = rd_u64(e, 40);
        let type_guid = guid_string(&e[0..16]);

        let mut name = String::new();
        for k in 0..36 {
            let ch = rd_u16(e, 56 + k * 2);
            if ch == 0 {
                break;
            }
            name.push(char::from_u32(ch as u32).unwrap_or('?'));
        }

        out.push(Partition {
            index: out.len() + 1,
            scheme: Scheme::Gpt,
            first_lba,
            last_lba,
            type_name: gpt_type_name(&type_guid),
            name,
            is_fat32: probe_fat32(first_lba),
        });
    }
    true
}

fn scan_mbr(sec0: &[u8; 512], out: &mut Vec<Partition>) {
    for i in 0..4 {
        let off = 446 + i * 16;
        let ptype = sec0[off + 4];
        if ptype == 0 || ptype == 0xEE {
            continue;
        }
        let first_lba = rd_u32(sec0, off + 8) as u64;
        let count = rd_u32(sec0, off + 12) as u64;
        if first_lba == 0 || count == 0 {
            continue;
        }
        out.push(Partition {
            index: out.len() + 1,
            scheme: Scheme::Mbr,
            first_lba,
            last_lba: first_lba + count - 1,
            type_name: mbr_type_name(ptype).to_string(),
            name: if sec0[off] == 0x80 { "ativa (boot)".to_string() } else { String::new() },
            is_fat32: probe_fat32(first_lba),
        });
    }
}

/// Varre o disco SATA e guarda a lista de particoes encontradas.
pub fn scan_disk() -> Vec<Partition> {
    let mut out = Vec::new();
    let mut sec0 = [0u8; 512];
    if drivers::read_sectors(0, 1, &mut sec0).is_err() {
        return out;
    }

    if is_fat32_bpb(&sec0) {
        // "Superfloppy": volume FAT32 sem tabela de particao (ex.: mformat direto na imagem)
        let total = rd_u32(&sec0, 32) as u64;
        out.push(Partition {
            index: 1,
            scheme: Scheme::Raw,
            first_lba: 0,
            last_lba: total.saturating_sub(1),
            type_name: "FAT32 (sem tabela)".to_string(),
            name: String::new(),
            is_fat32: true,
        });
    } else if rd_u16(&sec0, 510) == 0xAA55 {
        let protective = (0..4).any(|i| sec0[446 + i * 16 + 4] == 0xEE);
        if !(protective && scan_gpt(&mut out)) {
            scan_mbr(&sec0, &mut out);
        }
    }

    for p in &out {
        serial_println!(
            "[DISCO] {} #{}: LBA {}..{} ({} MB) | {} {}{}",
            p.scheme.label(), p.index, p.first_lba, p.last_lba, p.size_mb(),
            p.type_name, p.name, if p.is_fat32 { " [FAT32]" } else { "" }
        );
    }
    *PARTITIONS.lock() = out.clone();
    out
}

pub fn list() -> Vec<Partition> {
    PARTITIONS.lock().clone()
}
