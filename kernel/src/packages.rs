use crate::fs::fat32;
use alloc::{format, string::String};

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
    if enable {
        let path = if file.ends_with(".EXE") {
            "C:/WINDOWS"
        } else {
            "C:/LINUX"
        };
        let folder = fat32::directory(path)?;
        fat32::find_entry(folder, file)
            .filter(|e| !e.is_dir && e.size > 0)
            .ok_or("Binario ausente")?;
    }
    let mask = if enable {
        old | (1 << index)
    } else {
        old & !(1 << index)
    };
    if mask != old {
        let mut data = String::new();
        for (i, (id, _, _)) in CATALOG.iter().enumerate() {
            if mask & (1 << i) != 0 {
                data.push_str(&format!("PKG={}\n", id));
            }
        }
        fat32::save_file_exact(fat32::directory("C:/YASMIN")?, "PKG.INI", data.as_bytes())?;
    }
    Ok(())
}
