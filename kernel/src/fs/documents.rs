//! Persistent backing for the Writer documents folder. Keep the original UTF-8
//! name in a sidecar because the guest FAT driver only creates 8.3 names.
use super::{fat32, vfs};
use alloc::{format, string::String};

pub const DIR: &str = "/home/yasmin/Documentos";
const MAX: usize = 16 * 1024 * 1024;

fn key(path: &str) -> Option<(String, String)> {
    let (dir, name) = path.rsplit_once('/')?;
    if dir != DIR || name.starts_with('.') || name.len() > 220 {
        return None;
    }
    let ext = name.rsplit_once('.')?.1.to_ascii_uppercase();
    let suffix = match ext.as_str() {
        "ODT" | "TXT" | "RTF" | "PDF" | "DOC" | "ODS" | "ODP" | "OTT" | "CSV" | "MD" | "PPT" => {
            ext.as_str()
        }
        "DOCX" => "DCX",
        "XLSX" => "XLX",
        "PPTX" => "PTX",
        "HTML" => "HTM",
        _ => return None,
    };
    let hash = name
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    Some((format!("{hash:08X}.NAM"), format!("{hash:08X}.{suffix}")))
}

fn directory() -> Result<u32, i64> {
    if let Ok(dir) = fat32::directory("C:/YASDOCS") {
        return Ok(dir);
    }
    fat32::create_dir(fat32::root_cluster(), "YASDOCS").map_err(|_| vfs::ENOSPC)?;
    fat32::directory("C:/YASDOCS").map_err(|_| vfs::ENOSPC)
}

pub fn store(path: &str, data: &[u8]) -> Result<(), i64> {
    let Some((meta, file)) = key(path) else {
        return Ok(());
    };
    let dir = directory()?;
    if let Some(ent) = fat32::find_entry(dir, &meta) {
        if fat32::read_complete(&ent, 256).ok().as_deref() != Some(path.as_bytes()) {
            return Err(vfs::EEXIST);
        }
    } else {
        if fat32::find_entry(dir, &file).is_some() {
            return Err(vfs::EEXIST);
        }
        fat32::save_file_exact(dir, &meta, path.as_bytes()).map_err(|_| vfs::ENOSPC)?;
    }
    fat32::save_file_exact(dir, &file, data).map_err(|_| vfs::ENOSPC)?;
    Ok(())
}

pub fn remove(path: &str) -> Result<(), i64> {
    let Some((meta, file)) = key(path) else {
        return Ok(());
    };
    let dir = directory()?;
    if let Some(ent) = fat32::find_entry(dir, &meta) {
        if fat32::read_complete(&ent, 256).ok().as_deref() != Some(path.as_bytes()) {
            return Err(vfs::EEXIST);
        }
        if fat32::find_entry(dir, &file).is_some() {
            fat32::remove(dir, &file, false).map_err(|_| vfs::EACCES)?;
        }
        fat32::remove(dir, &meta, false).map_err(|_| vfs::EACCES)?;
    }
    Ok(())
}

pub fn load() {
    vfs::ramfs_mkdir_p(DIR);
    let Ok(dir) = directory() else {
        return;
    };
    let Some(entries) = fat32::list_dir(dir) else {
        return;
    };
    for e in entries
        .iter()
        .filter(|e| !e.is_dir && e.name.ends_with(".NAM"))
    {
        let Ok(bytes) = fat32::read_complete(e, 256) else {
            continue;
        };
        let Ok(path) = core::str::from_utf8(&bytes) else {
            continue;
        };
        let Some((meta, file)) = key(path) else {
            continue;
        };
        if meta != e.name || path.contains(char::is_control) {
            continue;
        }
        if let Some(entry) = entries.iter().find(|d| !d.is_dir && d.name == file) {
            if let Ok(data) = fat32::read_complete(entry, MAX) {
                vfs::ramfs_install_file(path, &data);
            }
        }
    }
}
