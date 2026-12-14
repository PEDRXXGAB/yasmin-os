use super::fat32::{self, DirEntry};
use alloc::{format, string::String, vec::Vec};

fn directory() -> Result<u32, &'static str> {
    if fat32::directory("C:/RECYCLE").is_err() {
        fat32::create_dir(fat32::root_cluster(), "RECYCLE")?;
    }
    fat32::directory("C:/RECYCLE")
}

pub fn trash(parent: u32, path: &str, entry: &DirEntry) -> Result<String, &'static str> {
    let bin = directory()?;
    let bytes = fat32::read_complete(entry, 8 * 1024 * 1024)?;
    let path = format!("{}/{}", path.trim_end_matches(['\\', '/']), entry.name);
    let mut data = Vec::new();
    data.try_reserve_exact(8 + path.len() + bytes.len())
        .map_err(|_| "Memoria insuficiente")?;
    data.extend_from_slice(b"YTR1");
    data.extend_from_slice(&(path.len() as u32).to_le_bytes());
    data.extend_from_slice(path.as_bytes());
    data.extend_from_slice(&bytes);
    let mut seq = crate::arch::idt::ticks() as u32;
    loop {
        let key = format!("{:08X}.DEL", seq);
        if fat32::find_entry(bin, &key).is_none() {
            fat32::save_file_exact(bin, &key, &data)?;
            fat32::remove(parent, &entry.name, false)?;
            return Ok(key);
        }
        seq = seq.wrapping_add(1);
    }
}

fn unpack(data: &[u8]) -> Option<(&str, &[u8])> {
    if !data.starts_with(b"YTR1") {
        return None;
    }
    let len = u32::from_le_bytes(data.get(4..8)?.try_into().ok()?) as usize;
    let path = core::str::from_utf8(data.get(8..8 + len)?).ok()?;
    Some((path, data.get(8 + len..)?))
}
pub fn label(entry: &DirEntry) -> String {
    if entry.name.ends_with(".DEL") {
        if let Ok(header) = fat32::read_file(entry, 1024) {
            if let Some((path, _)) = unpack(&header) {
                return String::from(path);
            }
        }
    }
    entry.name.clone()
}
pub fn restore(key: &str) -> Result<(), &'static str> {
    let bin = directory()?;
    let entry = fat32::find_entry(bin, key).ok_or("Arquivo ausente na lixeira")?;
    let data = fat32::read_complete(&entry, 8 * 1024 * 1024 + 4096)?;
    let legacy = format!("C:/{}", key);
    let (path, bytes) = if key.ends_with(".DEL") && data.starts_with(b"YTR1") {
        unpack(&data).ok_or("Registro da lixeira invalido")?
    } else {
        (legacy.as_str(), data.as_slice())
    };
    let (dir, name) = fat32::file_location(path)?;
    if fat32::find_entry(dir, name).is_some() {
        return Err("Ja existe um arquivo no destino");
    }
    fat32::save_file_exact(dir, name, bytes)?;
    fat32::remove(bin, key, false)
}
