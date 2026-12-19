//! Suporte a deteccao e leitura de sistemas de arquivos adicionais:
//! ext2 (Linux) e exFAT (pendrives/SD grandes), alem de suporte a unidade D:\.

use alloc::format;
use alloc::string::String;
use spin::Mutex;

use crate::drivers;
use crate::serial_println;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExtraFsKind {
    Ext2,
    ExFat,
    Fat32Secondary,
}

#[derive(Clone, Debug)]
pub struct ExtraVolume {
    pub kind: ExtraFsKind,
    pub label: String,
    pub start_lba: u64,
    pub size_mb: u64,
}

static DRIVE_D: Mutex<Option<ExtraVolume>> = Mutex::new(None);

/// Verifica se um setor LBA contem um superbloco ext2 (offset +1024, magic 0xEF53)
pub fn probe_ext2(part_lba: u64) -> Option<ExtraVolume> {
    let mut sb = [0u8; 1024];
    drivers::read_sectors(part_lba + 2, 2, &mut sb).ok()?;
    let magic = u16::from_le_bytes([sb[56], sb[57]]);
    if magic != 0xEF53 {
        return None;
    }
    let blocks = u32::from_le_bytes([sb[4], sb[5], sb[6], sb[7]]) as u64;
    let log_bs = u32::from_le_bytes([sb[24], sb[25], sb[26], sb[27]]).min(4);
    let bs = 1024u64 << log_bs;
    let label_raw = &sb[120..136];
    let end = label_raw.iter().position(|&b| b == 0).unwrap_or(16);
    let lbl = core::str::from_utf8(&label_raw[..end]).unwrap_or("LINUX_EXT2").trim();
    let label = if lbl.is_empty() { String::from("LINUX_EXT2") } else { String::from(lbl) };
    Some(ExtraVolume {
        kind: ExtraFsKind::Ext2,
        label,
        start_lba: part_lba,
        size_mb: (blocks * bs) / (1024 * 1024),
    })
}

/// Verifica se um setor LBA contem um VBR exFAT ("EXFAT   " no offset 3..11)
pub fn probe_exfat(part_lba: u64) -> Option<ExtraVolume> {
    let mut vbr = [0u8; 512];
    drivers::read_sectors(part_lba, 1, &mut vbr).ok()?;
    if &vbr[3..11] != b"EXFAT   " {
        return None;
    }
    let vol_len = u64::from_le_bytes([
        vbr[72], vbr[73], vbr[74], vbr[75], vbr[76], vbr[77], vbr[78], vbr[79],
    ]);
    let bps_shift = vbr[108].clamp(9, 12);
    let bps = 1u64 << bps_shift;
    Some(ExtraVolume {
        kind: ExtraFsKind::ExFat,
        label: String::from("EXFAT_VOL"),
        start_lba: part_lba,
        size_mb: (vol_len * bps) / (1024 * 1024),
    })
}

pub fn register_drive_d(vol: ExtraVolume) {
    serial_println!(
        "[FS] Unidade D:\\ montada ({:?})! Label='{}' | LBA={} | {} MB",
        vol.kind, vol.label, vol.start_lba, vol.size_mb
    );
    *DRIVE_D.lock() = Some(vol);
}

#[allow(dead_code)]
pub fn drive_d_info() -> Option<ExtraVolume> {
    DRIVE_D.lock().clone()
}

pub fn drive_d_summary() -> String {
    match DRIVE_D.lock().as_ref() {
        Some(v) => format!("D:\\ {} ({:?}, {} MB)", v.label, v.kind, v.size_mb),
        None => String::from("D:\\ (Nenhum pendrive USB ou disco secundário conectado)"),
    }
}
