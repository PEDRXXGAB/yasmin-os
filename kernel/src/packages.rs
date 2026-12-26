use crate::fs::fat32;
use alloc::{format, string::String, vec::Vec};
use sha2::{Digest, Sha256};

pub const CATALOG: &[(&str, &str, &str, &str)] = &[
    (
        "tetris",
        "TETRIS.ELF",
        "Jogos",
        "Jogo Tetris Aero Ring 3 com audio AC'97",
    ),
    (
        "velha",
        "VELHA.ELF",
        "Jogos",
        "Jogo da Velha 3x3 contra IA em Ring 3",
    ),
    (
        "space",
        "SPACE.ELF",
        "Jogos",
        "Yasmin Starfighter Arcade 2D em Ring 3",
    ),
    (
        "telnetd",
        "TELNETD.ELF",
        "Rede",
        "Servidor de Shell Remoto TCP porta 2323",
    ),
    (
        "httpd",
        "HTTPD.ELF",
        "Rede",
        "Painel Web Admin HTTP + API JSON porta 80",
    ),
    ("ftpd", "FTPD.ELF", "Rede", "Servidor FTP (PASV/LIST/STOR) porta 21"),
    ("msn", "MSN.ELF", "Comunicacao", "Yasmin Live Messenger TCP porta 9000"),
    (
        "ray3d",
        "RAY3D.ELF",
        "Jogos",
        "Motor Grafico Wolfenstein 3D Raycaster",
    ),
    ("piano", "PIANO.ELF", "Midia", "Piano Aero sintetizador Intel AC'97"),
    (
        "busybox",
        "BUSYBOX.ELF",
        "Ferramentas",
        "Suite Linux glibc -static (uname/grep/id)",
    ),
    ("chip8", "CHIP8.ELF", "Jogos", "Emulador CHIP-8"),
    ("pong", "PONGWIN.EXE", "Jogos", "Pong Windows"),
    ("snake", "SNAKE.ELF", "Jogos", "Snake Aero"),
    ("paint", "PAINT.ELF", "Criatividade", "Yasmin Paint"),
    ("browser", "BROWSER.ELF", "Internet", "Yasmin Explorer"),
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
    let (_, file, _, _) = CATALOG[index];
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
        for (i, (id, _, _, _)) in CATALOG.iter().enumerate() {
            if mask & (1 << i) != 0 {
                data.push_str(&format!("PKG={}\n", id));
                if let Some(ref h) = hashes[i] {
                    data.push_str(&format!("SHA256={}:{}\n", id, h));
                }
            }
        }
        let ydir = fat32::directory("C:/YASMIN")?;
        if let Some(entry) = fat32::find_entry(ydir, "PKG.INI") {
            if let Ok(old) = fat32::read_complete(&entry, 4096) {
                let _ = fat32::save_file_exact(ydir, "PKG.BAK", &old);
            }
        }
        if let Err(error) = fat32::save_file_exact(ydir, "PKG.INI", data.as_bytes()) {
            if let Some(backup) = fat32::find_entry(ydir, "PKG.BAK") {
                if let Ok(old) = fat32::read_complete(&backup, 4096) {
                    let _ = fat32::save_file_exact(ydir, "PKG.INI", &old);
                }
            }
            return Err(error);
        }
    }
    Ok(())
}
