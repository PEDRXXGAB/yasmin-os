use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;

use crate::fs::{fat32, vfs};
use crate::subsystems::linux;

static DESKTOP_ENTRIES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

pub fn list_desktop_entries() -> Vec<(String, String)> {
    load_persisted_metadata();
    DESKTOP_ENTRIES.lock().clone()
}

pub fn load_persisted_metadata() {
    if !DESKTOP_ENTRIES.lock().is_empty() { return; }
    let ydir = fat32::find_entry(fat32::root_cluster(), "YASMIN")
        .filter(|e| e.is_dir)
        .map(|e| e.first_cluster)
        .unwrap_or_else(fat32::root_cluster);
    if let Some(ent) = fat32::find_entry(ydir, "DEB_PKGS.INI") {
        if let Ok(bytes) = fat32::read_complete(&ent, 16 * 1024) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                let mut entries = DESKTOP_ENTRIES.lock();
                for line in txt.lines() {
                    let mut cols = line.split('|');
                    let (Some(pkg), Some(_ver), Some(_arch), Some(execs)) = (cols.next(), cols.next(), cols.next(), cols.next()) else { continue; };
                    let first_exec = execs.split(',').next().unwrap_or("");
                    if !pkg.is_empty() && !first_exec.is_empty() && !entries.iter().any(|(n, _)| n == pkg) && entries.len() < 64 {
                        entries.push((String::from(pkg), String::from(first_exec)));
                    }
                }
            }
        }
    }
}

fn parse_desktop_file(bytes: &[u8]) {
    let Ok(txt) = core::str::from_utf8(bytes) else { return; };
    let mut name = None;
    let mut exec = None;
    for line in txt.lines() {
        if name.is_none() {
            if let Some(v) = line.strip_prefix("Name=") {
                name = Some(String::from(v.trim()));
            }
        }
        if exec.is_none() {
            if let Some(v) = line.strip_prefix("Exec=") {
                let first = v.trim().split_whitespace().next().unwrap_or("");
                if !first.is_empty() {
                    exec = Some(String::from(first));
                }
            }
        }
    }
    if let (Some(n), Some(e)) = (name, exec) {
        let mut entries = DESKTOP_ENTRIES.lock();
        if !entries.iter().any(|(en, _)| en == &n) && entries.len() < 64 {
            entries.push((n, e));
        }
    }
}

fn persist_deb_metadata(r: &DebReport) {
    let ydir = fat32::find_entry(fat32::root_cluster(), "YASMIN")
        .filter(|e| e.is_dir)
        .map(|e| e.first_cluster)
        .unwrap_or_else(fat32::root_cluster);
    let cur = fat32::find_entry(ydir, "DEB_PKGS.INI")
        .and_then(|e| fat32::read_complete(&e, 16 * 1024).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let prefix = format!("{}|", r.package);
    let mut lines: Vec<String> = cur
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(&prefix))
        .map(String::from)
        .collect();
    lines.push(format!("{}|{}|{}|{}", r.package, r.version, r.arch, r.executables.join(",")));
    let mut out = lines.join("\n");
    out.push('\n');
    let _ = fat32::save_file_exact(ydir, "DEB_PKGS.INI", out.as_bytes());
}

pub struct DebReport {
    pub package: String,
    pub version: String,
    pub arch: String,
    pub depends: String,
    pub description: String,
    pub files_installed: usize,
    pub executables: Vec<String>,
    pub maintainer_scripts: Vec<String>,
    pub skipped_unsafe_paths: usize,
    pub sha256: String,
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    let d = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in d {
        use core::fmt::Write;
        let _ = write!(out, "{:02x}", b);
    }
    out
}

/// Verify a `.deb` archive against an expected SHA-256 hex digest (constant-time via `audit.rs`).
#[allow(dead_code)]
pub fn verify_deb_sha256(bytes: &[u8], expected_hex: &str) -> bool {
    crate::subsystems::audit::verify_sha256_hex(bytes, expected_hex)
}

/// Verify a `.deb` archive against a detached ASCII-hex signature/manifest file.
#[allow(dead_code)]
pub fn verify_deb_detached_sig(deb_bytes: &[u8], sig_file: &[u8]) -> Result<(), &'static str> {
    let text = core::str::from_utf8(sig_file).map_err(|_| "SIG_ENCODING_INVALIDO")?;
    let digest_hex = text.lines().next().unwrap_or("").trim();
    if digest_hex.len() < 64 {
        crate::subsystems::audit::record("DEB", crate::sched::current_pid(), "Assinatura .deb ausente ou curta");
        return Err("DEB_ASSINATURA_INCOMPLETA");
    }
    if !verify_deb_sha256(deb_bytes, &digest_hex[..64]) {
        return Err("DEB_ASSINATURA_INVALIDA");
    }
    Ok(())
}

/// Public helper to decompress a `.gz` (gzip/deflate) stream for `.tar.gz` archives.
#[allow(dead_code)]
pub fn decompress_gzip(data: &[u8]) -> Result<Vec<u8>, &'static str> {
    gunzip(data)
}

/// Public helper to list and extract regular file entries from a POSIX ustar `.tar` buffer.
#[allow(dead_code)]
pub fn extract_tar_entries(tar: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off.checked_add(512).is_some_and(|e| e <= tar.len()) {
        let hdr = &tar[off..off + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let raw_name = cstr_trim(&hdr[0..100]);
        let size = parse_octal(&hdr[124..136]);
        let typeflag = hdr[156];
        off += 512;
        let Some(end) = off.checked_add(size) else { break; };
        if end > tar.len() {
            break;
        }
        if (typeflag == b'0' || typeflag == 0) && !raw_name.is_empty() {
            if let Some(safe) = normalize_tar_path_safe(raw_name) {
                out.push((safe, tar[off..end].to_vec()));
            }
        }
        let blocks = size.div_ceil(512).saturating_mul(512);
        let Some(next) = off.checked_add(blocks) else { break; };
        off = next;
    }
    out
}

fn gunzip(data: &[u8]) -> Result<Vec<u8>, &'static str> {
    if data.len() < 18 || data[0] != 0x1F || data[1] != 0x8B || data[2] != 0x08 {
        return Err("Formato gzip invalido (esperado .tar.gz)");
    }
    let flg = data[3];
    let mut pos = 10usize;
    if (flg & 0x04) != 0 {
        let Some(end) = pos.checked_add(2) else { return Err("Header gzip FEXTRA invalido"); };
        if end > data.len() { return Err("Header gzip FEXTRA truncado"); }
        let xlen = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        pos = end.checked_add(xlen).ok_or("Header gzip FEXTRA overflow")?;
    }
    if (flg & 0x08) != 0 {
        while pos < data.len() && data[pos] != 0 { pos += 1; }
        pos = pos.checked_add(1).ok_or("Header gzip FNAME truncado")?;
    }
    if (flg & 0x10) != 0 {
        while pos < data.len() && data[pos] != 0 { pos += 1; }
        pos = pos.checked_add(1).ok_or("Header gzip FCOMMENT truncado")?;
    }
    if (flg & 0x02) != 0 {
        pos = pos.checked_add(2).ok_or("Header gzip FHCRC truncado")?;
    }
    if pos.checked_add(8).is_none_or(|e| e > data.len()) {
        return Err("Stream deflate gzip truncado");
    }
    let deflated = &data[pos..data.len() - 8];
    miniz_oxide::inflate::decompress_to_vec(deflated)
        .map_err(|_| "Falha ao descomprimir payload deflate do .deb")
}

fn parse_ar(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, &'static str> {
    const MAGIC: &[u8] = b"!<arch>\n";
    if bytes.len() < MAGIC.len() || &bytes[..MAGIC.len()] != MAGIC {
        return Err("Arquivo nao e um pacote .deb valido (assinatura ar ausente)");
    }
    let mut out = Vec::new();
    let mut off = MAGIC.len();
    while off.checked_add(60).is_some_and(|e| e <= bytes.len()) {
        let hdr = &bytes[off..off + 60];
        if hdr[58] != 0x60 || hdr[59] != 0x0A {
            return Err("Cabecalho ar corrompido dentro do .deb");
        }
        let raw_name = core::str::from_utf8(&hdr[0..16]).unwrap_or("").trim();
        let name = raw_name.trim_end_matches('/');
        let size_str = core::str::from_utf8(&hdr[48..58]).unwrap_or("").trim();
        let size: usize = size_str.parse().map_err(|_| "Tamanho de entrada ar invalido")?;
        off += 60;
        let Some(end) = off.checked_add(size) else {
            return Err("Tamanho de entrada ar causa overflow");
        };
        if end > bytes.len() {
            return Err("Entrada ar truncada no .deb");
        }
        out.push((String::from(name), bytes[off..end].to_vec()));
        off = end;
        if (off & 1) != 0 && off < bytes.len() {
            off += 1;
        }
    }
    Ok(out)
}

fn parse_octal(field: &[u8]) -> usize {
    let mut val = 0usize;
    for &b in field {
        if b == 0 || b == b' ' {
            if val > 0 { break; }
            continue;
        }
        if (b'0'..=b'7').contains(&b) {
            val = (val << 3) | ((b - b'0') as usize);
        } else {
            break;
        }
    }
    val
}

fn cstr_trim(field: &[u8]) -> &str {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    core::str::from_utf8(&field[..end]).unwrap_or("").trim()
}

fn is_supported_deb_arch(arch: &str) -> bool {
    matches!(arch.trim(), "amd64" | "all")
}

fn normalize_tar_path_safe(raw: &str) -> Option<String> {
    if raw.contains('\0') || raw.contains('\\') {
        return None;
    }
    let mut p = raw.trim();
    while let Some(rest) = p.strip_prefix("./") {
        p = rest;
    }
    p = p.trim_start_matches('/').trim_end_matches('/');
    if p.is_empty() {
        return Some(String::from("/"));
    }
    let mut clean = Vec::new();
    for seg in p.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        clean.push(seg);
    }
    if clean.is_empty() {
        Some(String::from("/"))
    } else {
        Some(format!("/{}", clean.join("/")))
    }
}

fn parse_control_text(text: &str, report: &mut DebReport) {
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("Package:") {
            report.package = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("Version:") {
            report.version = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("Architecture:") {
            report.arch = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("Depends:") {
            report.depends = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("Description:") {
            report.description = String::from(v.trim());
        }
    }
}

fn extract_tar_control(tar: &[u8], report: &mut DebReport) {
    let mut off = 0usize;
    while off.checked_add(512).is_some_and(|e| e <= tar.len()) {
        let hdr = &tar[off..off + 512];
        if hdr.iter().all(|&b| b == 0) { break; }
        let name = cstr_trim(&hdr[0..100]);
        let clean = name.strip_prefix("./").unwrap_or(name);
        let size = parse_octal(&hdr[124..136]);
        let typeflag = hdr[156];
        off += 512;
        let Some(end) = off.checked_add(size) else { break; };
        if end > tar.len() { break; }
        if typeflag == b'0' || typeflag == 0 {
            if clean == "control" {
                if let Ok(txt) = core::str::from_utf8(&tar[off..end]) {
                    parse_control_text(txt, report);
                }
            } else if matches!(clean, "preinst" | "postinst" | "prerm" | "postrm" | "triggers" | "config") {
                if !report.maintainer_scripts.iter().any(|s| s == clean) {
                    report.maintainer_scripts.push(String::from(clean));
                }
            }
        }
        let blocks = size.div_ceil(512).saturating_mul(512);
        let Some(next) = off.checked_add(blocks) else { break; };
        off = next;
    }
}

fn extract_tar_data(tar: &[u8], report: &mut DebReport) {
    let mut off = 0usize;
    while off.checked_add(512).is_some_and(|e| e <= tar.len()) {
        let hdr = &tar[off..off + 512];
        if hdr.iter().all(|&b| b == 0) { break; }
        let raw_name = cstr_trim(&hdr[0..100]);
        let prefix = cstr_trim(&hdr[345..500]);
        let full_raw = if prefix.is_empty() {
            String::from(raw_name)
        } else {
            format!("{}/{}", prefix, raw_name)
        };
        let size = parse_octal(&hdr[124..136]);
        let typeflag = hdr[156];
        let linkname = cstr_trim(&hdr[157..257]);
        off += 512;
        let Some(end) = off.checked_add(size) else { break; };
        if end > tar.len() { break; }

        let Some(path) = normalize_tar_path_safe(&full_raw) else {
            report.skipped_unsafe_paths += 1;
            let blocks = size.div_ceil(512).saturating_mul(512);
            let Some(next) = off.checked_add(blocks) else { break; };
            off = next;
            continue;
        };

        if typeflag == b'5' {
            vfs::ramfs_mkdir_p(&path);
        } else if typeflag == b'2' && !linkname.is_empty() {
            if !linkname.contains('\0') {
                linux::register_ram_symlink(&path, linkname);
            } else {
                report.skipped_unsafe_paths += 1;
            }
        } else if (typeflag == b'0' || typeflag == 0) && path != "/" {
            let payload = &tar[off..end];
            vfs::ramfs_install_file(&path, payload);
            report.files_installed += 1;
            if path.ends_with(".desktop") {
                parse_desktop_file(payload);
            }
            let is_elf = payload.len() >= 4 && &payload[..4] == b"\x7fELF";
            let is_shebang = payload.starts_with(b"#!");
            if (is_elf || is_shebang)
                && (path.starts_with("/usr/bin/")
                    || path.starts_with("/bin/")
                    || path.starts_with("/usr/games/")
                    || path.starts_with("/opt/"))
            {
                report.executables.push(path);
            }
        }
        let blocks = size.div_ceil(512).saturating_mul(512);
        let Some(next) = off.checked_add(blocks) else { break; };
        off = next;
    }
}

pub fn install_deb(bytes: &[u8]) -> Result<DebReport, &'static str> {
    let sha256 = sha256_hex(bytes);
    let entries = parse_ar(bytes)?;
    let mut report = DebReport {
        package: String::new(),
        version: String::from("0.0"),
        arch: String::new(),
        depends: String::from("nenhuma"),
        description: String::new(),
        files_installed: 0,
        executables: Vec::new(),
        maintainer_scripts: Vec::new(),
        skipped_unsafe_paths: 0,
        sha256,
    };

    // Passo 1: validar assinatura debian-binary e ler metadados de control.tar* antes de extrair data.tar*!
    let mut data_entry: Option<(&str, &[u8])> = None;
    let mut control_found = false;
    for (name, payload) in &entries {
        if name == "debian-binary" {
            let ver = core::str::from_utf8(payload).unwrap_or("").trim();
            if !ver.starts_with("2.") {
                return Err("Versao debian-binary incompativel (esperado 2.0)");
            }
        } else if name == "control.tar.gz" {
            let tar = gunzip(payload)?;
            extract_tar_control(&tar, &mut report);
            control_found = true;
        } else if name == "control.tar" {
            extract_tar_control(payload, &mut report);
            control_found = true;
        } else if name == "control.tar.xz" || name == "control.tar.zst" {
            return Err("Metadados .tar.xz/.tar.zst: converta no host com scripts/repack_deb_gz.sh");
        } else if name == "data.tar.gz" || name == "data.tar" {
            data_entry = Some((name.as_str(), payload.as_slice()));
        } else if name == "data.tar.xz" || name == "data.tar.zst" {
            return Err("Payload .tar.xz/.tar.zst: converta no host com scripts/repack_deb_gz.sh");
        }
    }

    if !control_found {
        return Err("Pacote .deb invalido: control.tar.gz ou control.tar ausente");
    }
    if report.package.is_empty() {
        return Err("Metadados do pacote .deb incompletos (campo Package ausente)");
    }
    if report.arch.is_empty() {
        report.arch = String::from("amd64");
    }
    if !is_supported_deb_arch(&report.arch) {
        return Err("Arquitetura incompativel (Yasmin OS suporta apenas amd64 ou all)");
    }

    // Passo 2: somente apos validar metadados e arquitetura, extrair data.tar*
    let Some((dname, dpayload)) = data_entry else {
        return Err("Pacote .deb nao contem data.tar.gz nem data.tar");
    };
    if dname == "data.tar.gz" {
        let tar = gunzip(dpayload)?;
        extract_tar_data(&tar, &mut report);
    } else {
        extract_tar_data(dpayload, &mut report);
    }

    persist_deb_metadata(&report);
    crate::subsystems::audit::record(
        "DEB",
        crate::sched::current_pid(),
        &format!("{} {} sha256={}...", report.package, report.version, &report.sha256[..12.min(report.sha256.len())]),
    );
    Ok(report)
}

pub fn format_report(r: &DebReport) -> String {
    let bins = if r.executables.is_empty() {
        String::from("(nenhum binario em /usr/bin)")
    } else {
        r.executables.join(", ")
    };
    let mut out = format!(
        "Pacote .deb instalado!\nNome: {} ({})\nArquitetura: {}\nSHA-256: {}\nArquivos extraidos: {}\nExecutaveis: {}\nDependencias: {}",
        r.package, r.version, r.arch, r.sha256, r.files_installed, bins, r.depends
    );
    if !r.maintainer_scripts.is_empty() {
        out.push_str(&format!(
            "\nAviso: scripts Debian nao executados: {}",
            r.maintainer_scripts.join(", ")
        ));
    }
    if r.skipped_unsafe_paths > 0 {
        out.push_str(&format!(
            "\nAviso: {} caminho(s) inseguro(s) ignorado(s)",
            r.skipped_unsafe_paths
        ));
    }
    out
}

/// Identifies compression container format of a `.deb` `data.tar.*` payload.
#[allow(dead_code)]
pub fn detect_tar_compression(data: &[u8]) -> &'static str {
    if data.len() >= 2 && data[0] == 0x1F && data[1] == 0x8B {
        "gzip"
    } else if data.len() >= 6 && data[..6] == [0xFD, b'7', b'z', b'X', b'Z', 0x00] {
        "xz"
    } else if data.len() >= 4 && data[..4] == [0x28, 0xB5, 0x2F, 0xFD] {
        "zstd"
    } else {
        "none"
    }
}

/// Resolves missing dependencies from a `.deb` `Depends:` list against installed packages.
#[allow(dead_code)]
pub fn missing_dependencies(depends: &str) -> Vec<String> {
    parse_depends_list(depends)
        .into_iter()
        .filter(|dep| !is_deb_installed(dep))
        .collect()
}

/// Parses a Debian `Depends:` header into clean package names (stripping version constraints).
#[allow(dead_code)]
pub fn parse_depends_list(depends: &str) -> Vec<String> {
    let mut out = Vec::new();
    for item in depends.split(',') {
        let first_alt = item.split('|').next().unwrap_or("").trim();
        let pkg = first_alt.split_whitespace().next().unwrap_or("").trim();
        if !pkg.is_empty() && !pkg.eq_ignore_ascii_case("nenhuma") {
            out.push(String::from(pkg));
        }
    }
    out
}

/// Returns a formatted summary of installed `.deb` packages for the Store / package UI.
#[allow(dead_code)]
pub fn format_installed_packages_summary() -> String {
    load_persisted_metadata();
    let list = DESKTOP_ENTRIES.lock();
    if list.is_empty() {
        return String::from("Nenhum pacote .deb instalado.");
    }
    let mut out = format!("Pacotes .deb instalados ({}):\n", list.len());
    for (name, exec) in list.iter() {
        out.push_str(&format!("- {} ({})\n", name, exec));
    }
    out
}

/// Returns `true` if `pkg_name` is registered in `C:\YASMIN\DEB_PKGS.INI`.
#[allow(dead_code)]
pub fn is_deb_installed(pkg_name: &str) -> bool {
    load_persisted_metadata();
    DESKTOP_ENTRIES.lock().iter().any(|(n, _)| n.eq_ignore_ascii_case(pkg_name))
}

/// Removes a `.deb` package entry from `DEB_PKGS.INI` and the desktop launcher registry.
#[allow(dead_code)]
pub fn remove_deb(pkg_name: &str) -> Result<(), &'static str> {
    let target = pkg_name.trim();
    if target.is_empty() {
        return Err("NOME_PACOTE_VAZIO");
    }
    DESKTOP_ENTRIES.lock().retain(|(n, _)| !n.eq_ignore_ascii_case(target));
    let ydir = fat32::find_entry(fat32::root_cluster(), "YASMIN")
        .filter(|e| e.is_dir)
        .map(|e| e.first_cluster)
        .unwrap_or_else(fat32::root_cluster);
    let cur = fat32::find_entry(ydir, "DEB_PKGS.INI")
        .and_then(|e| fat32::read_complete(&e, 16 * 1024).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    let prefix = format!("{}|", target);
    let remaining: Vec<&str> = cur
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(&prefix))
        .collect();
    let mut out = remaining.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    let _ = fat32::save_file_exact(ydir, "DEB_PKGS.INI", out.as_bytes());
    crate::subsystems::audit::record("DEB", crate::sched::current_pid(), &format!("Removido pacote {}", target));
    Ok(())
}
