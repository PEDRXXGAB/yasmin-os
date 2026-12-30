//! Read-only `.zip` and `.tar.gz` archive browser backing Explorer archive navigation.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct ArchiveEntry {
    pub name: String,
    pub uncompressed_size: u64,
    pub compressed_size: u64,
}

/// Parses ZIP Local File Headers (`PK\x03\x04`) to list archive contents without full extraction.
pub fn list_zip_entries(bytes: &[u8]) -> Result<Vec<ArchiveEntry>, &'static str> {
    let mut entries = Vec::new();
    let mut off = 0usize;
    while off.checked_add(30).is_some_and(|e| e <= bytes.len()) {
        if &bytes[off..off + 4] != b"PK\x03\x04" {
            break;
        }
        let comp_size = u32::from_le_bytes([bytes[off + 18], bytes[off + 19], bytes[off + 20], bytes[off + 21]]) as u64;
        let uncomp_size = u32::from_le_bytes([bytes[off + 22], bytes[off + 23], bytes[off + 24], bytes[off + 25]]) as u64;
        let name_len = u16::from_le_bytes([bytes[off + 26], bytes[off + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[off + 28], bytes[off + 29]]) as usize;
        let name_start = off + 30;
        let Some(name_end) = name_start.checked_add(name_len) else { break; };
        if name_end > bytes.len() {
            break;
        }
        let name = String::from_utf8_lossy(&bytes[name_start..name_end]).into_owned();
        entries.push(ArchiveEntry {
            name,
            uncompressed_size: uncomp_size,
            compressed_size: comp_size,
        });
        let Some(data_start) = name_end.checked_add(extra_len) else { break; };
        let Some(next) = data_start.checked_add(comp_size as usize) else { break; };
        off = next;
        if entries.len() >= 256 {
            break;
        }
    }
    if entries.is_empty() {
        return Err("ZIP_VAZIO_OU_INVALIDO");
    }
    Ok(entries)
}

/// Lists regular file entries inside a `.tar.gz` archive using the shared gzip/tar helpers in `deb.rs`.
pub fn list_tar_gz_entries(bytes: &[u8]) -> Result<Vec<ArchiveEntry>, &'static str> {
    let tar = crate::fs::deb::decompress_gzip(bytes)?;
    let raw = crate::fs::deb::extract_tar_entries(&tar);
    if raw.is_empty() {
        return Err("TAR_GZ_VAZIO");
    }
    Ok(raw
        .into_iter()
        .take(256)
        .map(|(name, data)| ArchiveEntry {
            name,
            uncompressed_size: data.len() as u64,
            compressed_size: data.len() as u64,
        })
        .collect())
}

/// Formats a human-readable directory listing of a `.zip` or `.tar.gz` archive for Explorer.
pub fn format_archive_listing(filename: &str, bytes: &[u8]) -> String {
    let lower = filename.to_ascii_lowercase();
    let res = if lower.ends_with(".zip") {
        list_zip_entries(bytes)
    } else {
        list_tar_gz_entries(bytes)
    };
    match res {
        Ok(list) => {
            let mut out = format!("=== {} ({} itens) ===\n", filename, list.len());
            for e in list.iter().take(40) {
                out.push_str(&format!("  {}  ({} B)\n", e.name, e.uncompressed_size));
            }
            if list.len() > 40 {
                out.push_str(&format!("  ... e mais {} item(ns)\n", list.len() - 40));
            }
            out
        }
        Err(err) => format!("Não foi possível listar '{}': {}", filename, err),
    }
}
