use crate::fs::fat32;
use alloc::{format, string::String, vec::Vec};
use sha2::{Digest, Sha256};

pub const CATALOG: &[(&str, &str, &str)] = &[
    (
        "tetris",
        "TETRIS.ELF",
        "Jogo Tetris Aero Ring 3 com audio AC'97",
    ),
    (
        "velha",
        "VELHA.ELF",
        "Jogo da Velha 3x3 contra IA em Ring 3",
    ),
    (
        "space",
        "SPACE.ELF",
        "Yasmin Starfighter Arcade 2D em Ring 3",
    ),
    (
        "telnetd",
        "TELNETD.ELF",
        "Servidor de Shell Remoto TCP porta 2323",
    ),
    (
        "httpd",
        "HTTPD.ELF",
        "Painel Web Admin HTTP + API JSON porta 80",
    ),
    ("ftpd", "FTPD.ELF", "Servidor FTP (PASV/LIST/STOR) porta 21"),
    ("msn", "MSN.ELF", "Yasmin Live Messenger TCP porta 9000"),
    (
        "ray3d",
        "RAY3D.ELF",
        "Motor Grafico Wolfenstein 3D Raycaster",
    ),
    ("piano", "PIANO.ELF", "Piano Aero sintetizador Intel AC'97"),
    (
        "busybox",
        "BUSYBOX.ELF",
        "Suite Linux glibc -static (uname/grep/id)",
    ),
    ("chip8", "CHIP8.ELF", "Emulador CHIP-8"),
    ("pong", "PONGWIN.EXE", "Pong Windows"),
    ("snake", "SNAKE.ELF", "Snake Aero"),
    ("paint", "PAINT.ELF", "Yasmin Paint"),
    ("browser", "BROWSER.ELF", "Yasmin Explorer"),
];

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

fn read_pkg_binary(file: &str) -> Result<Vec<u8>, &'static str> {
    let path = if file.ends_with(".EXE") {
        "C:/WINDOWS"
    } else {
        "C:/LINUX"
    };
    let folder = fat32::directory(path)?;
    let entry = fat32::find_entry(folder, file)
        .filter(|e| !e.is_dir && e.size > 0)
        .ok_or("Binario ausente")?;
    fat32::read_complete(&entry, 8 * 1024 * 1024)
}

pub fn installed() -> Result<u32, &'static str> {
    let dir = fat32::directory("C:/YASMIN")?;
    let Some(entry) = fat32::find_entry(dir, "PKG.INI") else {
        return Ok(0);
    };
    let bytes = fat32::read_complete(&entry, 4096)?;
    let records = core::str::from_utf8(&bytes).map_err(|_| "PKG.INI invalido")?;
    let mut mask = 0;
    for id in records.lines().filter_map(|line| line.strip_prefix("PKG=")) {
        if let Some(index) = CATALOG.iter().position(|p| p.0.eq_ignore_ascii_case(id)) {
            mask |= 1 << index;
        }
    }
    Ok(mask)
}

pub fn set(index: usize, enable: bool) -> Result<(), &'static str> {
    let old = installed()?;
    let (_, file, _) = CATALOG[index];
    let mut hashes: [Option<String>; CATALOG.len()] = [const { None }; CATALOG.len()];

    if let Ok(dir) = fat32::directory("C:/YASMIN") {
        if let Some(entry) = fat32::find_entry(dir, "PKG.INI") {
            if let Ok(bytes) = fat32::read_complete(&entry, 4096) {
                if let Ok(records) = core::str::from_utf8(&bytes) {
                    for line in records.lines() {
                        if let Some(rest) = line.strip_prefix("SHA256=") {
                            if let Some((id, hex)) = rest.split_once(':') {
                                if let Some(idx) = CATALOG.iter().position(|p| p.0.eq_ignore_ascii_case(id)) {
                                    if hex.len() == 64 {
                                        hashes[idx] = Some(String::from(hex));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if enable {
        let bin = read_pkg_binary(file)?;
        let digest = sha256_hex(&bin);
        if let Some(expected) = hashes[index].as_deref() {
            if !expected.eq_ignore_ascii_case(&digest) {
                return Err("Falha de integridade SHA-256 do pacote");
            }
        }
        hashes[index] = Some(digest);
    }

    let mask = if enable {
        old | (1 << index)
    } else {
        old & !(1 << index)
    };
    if mask != old || enable {
        let mut data = String::new();
        for (i, (id, _, _)) in CATALOG.iter().enumerate() {
            if mask & (1 << i) != 0 {
                data.push_str(&format!("PKG={}\n", id));
                if let Some(ref h) = hashes[i] {
                    data.push_str(&format!("SHA256={}:{}\n", id, h));
                }
            }
        }
        fat32::save_file_exact(fat32::directory("C:/YASMIN")?, "PKG.INI", data.as_bytes())?;
    }
    Ok(())
}
