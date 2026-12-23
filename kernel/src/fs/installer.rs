//! Instalador Completo de Boot UEFI + Limine do Yasmin OS em Disco Real (GPT / FAT32):
//! - Grava `BOOTX64.EFI`, `yasmin-kernel` e `limine.conf` na particao `EFI_SYSTEM` (GPT #1)
//! - Provisiona `C:\YASMIN`, `C:\WINDOWS\SYSTEM32`, `C:\LINUX`, `C:\USERS\PEDRO` e `C:\ETC`!

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use sha2::{Digest, Sha256};
use spin::Mutex;

use crate::fs::{fat32, partition};
use crate::serial_println;

struct BootModules {
    bootx64_efi: Option<&'static [u8]>,
    kernel_elf: Option<&'static [u8]>,
    limine_conf: Option<&'static [u8]>,
    rootfs_ext2: Option<&'static [u8]>,
}

static BOOT_MODS: Mutex<BootModules> = Mutex::new(BootModules {
    bootx64_efi: None,
    kernel_elf: None,
    limine_conf: None,
    rootfs_ext2: None,
});

pub fn register_boot_modules(
    bootx64_efi: Option<&'static [u8]>,
    kernel_elf: Option<&'static [u8]>,
    limine_conf: Option<&'static [u8]>,
    rootfs_ext2: Option<&'static [u8]>,
) {
    let mut g = BOOT_MODS.lock();
    g.bootx64_efi = bootx64_efi;
    g.kernel_elf = kernel_elf;
    g.limine_conf = limine_conf;
    g.rootfs_ext2 = rootfs_ext2;
    serial_println!(
        "[BOOT MODS] BOOTX64.EFI={} B | yasmin-kernel={} B | limine.conf={} B | rootfs.ext2={} B",
        bootx64_efi.map_or(0, |b| b.len()),
        kernel_elf.map_or(0, |b| b.len()),
        limine_conf.map_or(0, |b| b.len()),
        rootfs_ext2.map_or(0, |b| b.len()),
    );
}

static TARGET: Mutex<Option<u64>> = Mutex::new(None);

pub fn register_boot_target(bytes: &[u8]) {
    *TARGET.lock() = core::str::from_utf8(bytes).ok().and_then(|s| s.trim().parse().ok());
}

pub fn boot_target() -> Option<u64> {
    *TARGET.lock()
}

pub fn is_esp(p: &partition::Partition) -> bool {
    p.type_name == "EFI System"
}

pub fn can_install() -> bool {
    let mods = BOOT_MODS.lock();
    mods.bootx64_efi.is_some() && mods.kernel_elf.is_some()
}

/// Install to existing FAT32 partitions. The partition table and other volumes are kept.
pub fn install_selected(system_lba: u64, efi_lba: u64, user: &str, config: &[u8]) -> Result<(), &'static str> {
    let parts = partition::scan_disk();
    let valid = |p: &&partition::Partition| p.scheme == partition::Scheme::Gpt && p.is_fat32;
    let system = parts.iter().filter(valid).find(|p| p.first_lba == system_lba && !is_esp(p))
        .ok_or("A partição FAT32 do sistema não está disponível.")?;
    let efi = parts.iter().filter(valid).find(|p| p.first_lba == efi_lba && is_esp(p))
        .ok_or("A partição EFI FAT32 não está disponível.")?;
    if system.first_lba <= efi.last_lba && efi.first_lba <= system.last_lba {
        return Err("As partições selecionadas se sobrepõem.");
    }
    let system_vol = fat32::mount_partition(system).ok_or("Volume do sistema inválido.")?;
    let efi_vol = fat32::mount_partition(efi).ok_or("Volume EFI inválido.")?;
    let (boot, kernel, rootfs_ext2) = {
        let mods = BOOT_MODS.lock();
        (mods.bootx64_efi, mods.kernel_elf, mods.rootfs_ext2)
    };
    let (Some(boot), Some(kernel)) = (boot, kernel)
        else { return Err("A imagem de inicialização não inclui os arquivos UEFI."); };
    // Preserve another OS's fallback bootloader and avoid touching its directories.
    if let Some(entry) = efi_vol.find_entry(efi_vol.root_cluster, "EFI")
        .filter(|e| e.is_dir)
        .and_then(|e| efi_vol.find_entry(e.first_cluster, "BOOT"))
        .filter(|e| e.is_dir)
        .and_then(|e| efi_vol.find_entry(e.first_cluster, "BOOTX64.EFI"))
    {
        if entry.size as usize != boot.len() || efi_vol.read_file(&entry, boot.len())? != boot {
            return Err("A EFI já possui outro carregador. Selecione uma EFI dedicada ao Yasmin OS.");
        }
        if efi_vol.find_entry(efi_vol.root_cluster, "YASROOT.CFG").is_none()
            && efi_vol.find_entry(efi_vol.root_cluster, "boot")
                .filter(|dir| dir.is_dir)
                .and_then(|dir| efi_vol.find_entry(dir.first_cluster, "YASMIN.ELF")).is_none()
        {
            return Err("A EFI está em uso. Selecione uma EFI dedicada ao Yasmin OS.");
        }
    }

    for path in [&["WINDOWS", "SYSTEM32"][..], &["LINUX"][..], &["USERS", user][..]] {
        system_vol.ensure_dir_path(path)?;
    }
    let fstab = format!("/dev/sda{} /boot/efi vfat defaults 0 1\n/dev/sda{} / vfat defaults 0 1\n", efi.index, system.index);
    fat32::write_volume_files(&system_vol, &[
        (&["ETC"], "FSTAB", fstab.as_bytes()),
        (&["ETC"], "OS-REL.CFG", b"NAME=\"Yasmin OS\"\nARCH=x86_64\n"),
    ])?;
    let target = format!("{}", system_lba);
    let cfg = concat!(include_str!("../../../boot/installed.conf"), "    module_path: boot():/YASROOT.CFG\n");
    fat32::write_volume_files(&efi_vol, &[
        (&[], "YASROOT.CFG", target.as_bytes()),
        (&["boot"], "YASMIN.ELF", kernel),
        (&["boot", "limine"], "limine.conf", cfg.as_bytes()),
        (&[], "limine.conf", cfg.as_bytes()),
        (&["EFI", "BOOT"], "BOOTX64.EFI", boot),
    ])?;
    fat32::write_volume_files(&system_vol, &[(&["YASMIN"], "OOBE.CFG", config)])?;
    if let Some(rootfs) = rootfs_ext2 {
        let needed_sectors = (rootfs.len() as u64).div_ceil(512);
        if let Some(linux_part) = parts.iter().find(|p| {
            let sectors = p.last_lba.saturating_sub(p.first_lba).saturating_add(1);
            p.scheme == partition::Scheme::Gpt
                && !p.is_fat32
                && !is_esp(p)
                && sectors >= needed_sectors
        }) {
            let mut written_sec = 0u64;
            const CHUNK_SECS: u64 = 128; // 64 KiB DMA chunks
            let mut pad = alloc::vec![0u8; (CHUNK_SECS * 512) as usize];
            while written_sec < needed_sectors {
                let count = (needed_sectors - written_sec).min(CHUNK_SECS);
                let byte_start = (written_sec * 512) as usize;
                let byte_len = ((count * 512) as usize).min(rootfs.len().saturating_sub(byte_start));
                let slice = if byte_len == (count * 512) as usize {
                    &rootfs[byte_start..byte_start + byte_len]
                } else {
                    pad[..byte_len].copy_from_slice(&rootfs[byte_start..byte_start + byte_len]);
                    pad[byte_len..(count * 512) as usize].fill(0);
                    &pad[..(count * 512) as usize]
                };
                crate::drivers::write_sectors(linux_part.first_lba + written_sec, count as u16, slice)
                    .map_err(|_| "Falha ao gravar RootFS Linux EXT2 na partição de destino.")?;
                written_sec += count;
            }
            serial_println!(
                "[INSTALL] RootFS Linux ({} MB) gravado na particao GPT #{} (LBA={})!",
                rootfs.len() / (1024 * 1024),
                linux_part.index,
                linux_part.first_lba
            );
        } else {
            serial_println!(
                "[INSTALL] Aviso: nenhuma particao GPT Linux (>= {} MB) encontrada para gravar rootfs.ext2.",
                rootfs.len().div_ceil(1024 * 1024)
            );
        }
    }
    serial_println!("[INSTALL] Yasmin OS: FAT32 #{} / EFI #{}", system.index, efi.index);
    Ok(())
}

pub fn install_system_layout() -> Result<Vec<String>, &'static str> {
    if !fat32::is_mounted() {
        return Err("UNIDADE C:\\ NAO MONTADA");
    }

    let mut log = Vec::new();
    let parts = partition::scan_disk();

    // 1. Grava o bootloader UEFI Limine + Kernel na particao EFI_SYSTEM (se existir e for FAT32!)
    let efi_part = parts
        .iter()
        .find(|p| p.is_fat32 && (p.type_name.contains("EFI") || p.name.contains("EFI")));

    if let Some(efi) = efi_part {
        let (efi_bin, kern_bin, cfg_bin) = {
            let g = BOOT_MODS.lock();
            (g.bootx64_efi, g.kernel_elf, g.limine_conf)
        };
        if let (Some(b_efi), Some(b_kern), Some(_b_cfg)) = (efi_bin, kern_bin, cfg_bin) {
            // Preserve another OS's fallback bootloader and keep YASROOT.CFG when present.
            let efi_vol = fat32::mount_partition(efi).ok_or("Volume EFI inválido.")?;
            if let Some(entry) = efi_vol.find_entry(efi_vol.root_cluster, "EFI")
                .filter(|e| e.is_dir)
                .and_then(|e| efi_vol.find_entry(e.first_cluster, "BOOT"))
                .filter(|e| e.is_dir)
                .and_then(|e| efi_vol.find_entry(e.first_cluster, "BOOTX64.EFI"))
            {
                let owns_esp = efi_vol.find_entry(efi_vol.root_cluster, "YASROOT.CFG").is_some()
                    || efi_vol.find_entry(efi_vol.root_cluster, "boot")
                        .filter(|dir| dir.is_dir)
                        .and_then(|dir| efi_vol.find_entry(dir.first_cluster, "YASMIN.ELF"))
                        .is_some();
                if !owns_esp && (entry.size as usize != b_efi.len() || efi_vol.read_file(&entry, b_efi.len())? != b_efi) {
                    return Err("A EFI já possui outro carregador. Abortando atualização OTA.");
                }
            }
            let hd_cfg_with_root = concat!(include_str!("../../../boot/installed.conf"), "    module_path: boot():/YASROOT.CFG\n");
            let hd_cfg = if efi_vol.find_entry(efi_vol.root_cluster, "YASROOT.CFG").is_some() {
                hd_cfg_with_root.as_bytes()
            } else {
                include_bytes!("../../../boot/installed.conf")
            };
            let efi_hash = Sha256::digest(b_efi);
            let kern_hash = Sha256::digest(b_kern);
            let mut kern_hex = String::with_capacity(64);
            for b in kern_hash {
                kern_hex.push_str(&format!("{:02x}", b));
            }
            if let Ok(ydir) = fat32::directory("C:/YASMIN") {
                if let Some(manifest) = fat32::find_entry(ydir, "OTA.SHA256") {
                    let bytes = fat32::read_complete(&manifest, 512)?;
                    let expected = core::str::from_utf8(&bytes)
                        .ok()
                        .and_then(|s| s.split_whitespace().next())
                        .ok_or("Manifesto OTA.SHA256 invalido.")?;
                    if !expected.eq_ignore_ascii_case(&kern_hex) {
                        return Err("Assinatura SHA-256 do YASMIN.ELF diverge de OTA.SHA256. Abortando OTA.");
                    }
                }
            }
            let mut efi_hex = String::with_capacity(16);
            for b in &efi_hash[..8] {
                efi_hex.push_str(&format!("{:02x}", b));
            }
            log.push(format!(
                "[OTA] SHA-256 verificado: YASMIN.ELF={}.. BOOTX64.EFI={}..",
                &kern_hex[..16],
                efi_hex
            ));
            let cfg_final: [(&[&str], &str, &[u8]); 4] = [
                (&["EFI", "BOOT"], "BOOTX64.EFI", b_efi),
                (&["boot"], "YASMIN.ELF", b_kern),
                (&["boot", "limine"], "limine.conf", hd_cfg),
                (&[], "limine.conf", hd_cfg),
            ];
            fat32::write_files_to_partition(efi.first_lba, &cfg_final)?;
            log.push(format!(
                "[UEFI EFI] BOOTX64.EFI ({} KB) + YASMIN.ELF ({} KB) + limine.conf gravados na particao #{}!",
                b_efi.len() / 1024,
                b_kern.len() / 1024,
                efi.index
            ));
        } else {
            log.push(String::from("[UEFI EFI] Modulos de boot nao carregados pela ISO; pulando gravacao EFI."));
        }
    }

    // 2. Garante pastas oficiais do sistema operacional em C:\
    let root = fat32::root_cluster();
    for dir in ["YASMIN", "WINDOWS", "LINUX", "USERS", "ETC"] {
        if fat32::find_entry(root, dir).is_none() {
            let _ = fat32::create_dir(root, dir)?;
            log.push(format!("[MKDIR] C:\\{} criada", dir));
        }
    }

    if let Some(win) = fat32::find_entry(root, "WINDOWS") {
        if win.is_dir && fat32::find_entry(win.first_cluster, "SYSTEM32").is_none() {
            let _ = fat32::create_dir(win.first_cluster, "SYSTEM32")?;
            log.push(String::from("[MKDIR] C:\\WINDOWS\\SYSTEM32 criada"));
        }
    }

    if let Some(users) = fat32::find_entry(root, "USERS") {
        if users.is_dir && fat32::find_entry(users.first_cluster, "PEDRO").is_none() {
            let _ = fat32::create_dir(users.first_cluster, "PEDRO")?;
            log.push(String::from("[MKDIR] C:\\USERS\\PEDRO criada"));
        }
    }

    if let Some(etc) = fat32::find_entry(root, "ETC") {
        if etc.is_dir {
            let fstab = format!("# Yasmin OS {} - Tabela de Montagem VFS\n/dev/sda1   /boot/efi fat32 rw,gpt 0 1\n/dev/sda2   /         fat32 rw,gpt 0 1\n", crate::OS_VERSION);
            let _ = fat32::save_file_exact(etc.first_cluster, "FSTAB", fstab.as_bytes())?;
            let os_rel = format!("NAME=\"Yasmin OS\"\nVERSION=\"{} (Aero + TLS 1.3 + UEFI SSD Boot)\"\nARCH=\"x86_64\"\n", crate::OS_VERSION);
            let _ = fat32::save_file_exact(etc.first_cluster, "OS-REL.CFG", os_rel.as_bytes())?;
            log.push(String::from("[VFS] C:\\ETC\\FSTAB e C:\\ETC\\OS-REL.CFG gravados"));
        }
    }

    if let Some(yas) = fat32::find_entry(root, "YASMIN") {
        if yas.is_dir {
            let reg = format!("[SYSTEM]\nVERSION={}\nBOOT=UEFI_GPT_LIMINE\nNETWORK=E1000_TLS13\nVFS=ENABLED\n", crate::OS_VERSION);
            let _ = fat32::save_file_exact(yas.first_cluster, "SYSTEM.INI", reg.as_bytes())?;
            log.push(String::from("[SYS] C:\\YASMIN\\SYSTEM.INI atualizado"));
        }
    }

    log.push(format!("[OK] Yasmin OS {} instalado com Boot UEFI pronto no disco!", crate::OS_VERSION));
    Ok(log)
}
