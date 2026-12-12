//! Instalador Completo de Boot UEFI + Limine do Yasmin OS em Disco Real (GPT / FAT32):
//! - Grava `BOOTX64.EFI`, `yasmin-kernel` e `limine.conf` na particao `EFI_SYSTEM` (GPT #1)
//! - Provisiona `C:\YASMIN`, `C:\WINDOWS\SYSTEM32`, `C:\LINUX`, `C:\USERS\PEDRO` e `C:\ETC`!

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;

use crate::fs::{fat32, partition};
use crate::serial_println;

struct BootModules {
    bootx64_efi: Option<&'static [u8]>,
    kernel_elf: Option<&'static [u8]>,
    limine_conf: Option<&'static [u8]>,
}

static BOOT_MODS: Mutex<BootModules> = Mutex::new(BootModules {
    bootx64_efi: None,
    kernel_elf: None,
    limine_conf: None,
});

pub fn register_boot_modules(
    bootx64_efi: Option<&'static [u8]>,
    kernel_elf: Option<&'static [u8]>,
    limine_conf: Option<&'static [u8]>,
) {
    let mut g = BOOT_MODS.lock();
    g.bootx64_efi = bootx64_efi;
    g.kernel_elf = kernel_elf;
    g.limine_conf = limine_conf;
    serial_println!(
        "[BOOT MODS] BOOTX64.EFI={} B | yasmin-kernel={} B | limine.conf={} B",
        bootx64_efi.map_or(0, |b| b.len()),
        kernel_elf.map_or(0, |b| b.len()),
        limine_conf.map_or(0, |b| b.len()),
    );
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
            let hd_cfg = b"timeout: 2\n\n/Yasmin OS v1.5 (SSD/HD UEFI)\n    protocol: limine\n    path: boot():/boot/YASMIN.ELF\n    module_path: boot():/EFI/BOOT/BOOTX64.EFI\n    module_path: boot():/boot/YASMIN.ELF\n    module_path: boot():/boot/limine/limine.conf\n";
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
            let fstab = b"# Yasmin OS v1.5 - Tabela de Montagem VFS\n/dev/sda1   /boot/efi fat32 rw,gpt 0 1\n/dev/sda2   /         fat32 rw,gpt 0 1\n";
            let _ = fat32::save_file_exact(etc.first_cluster, "FSTAB", fstab)?;
            let os_rel = b"NAME=\"Yasmin OS\"\nVERSION=\"1.5 (Aero + TLS 1.3 + UEFI SSD Boot)\"\nARCH=\"x86_64\"\n";
            let _ = fat32::save_file_exact(etc.first_cluster, "OS-REL.CFG", os_rel)?;
            log.push(String::from("[VFS] C:\\ETC\\FSTAB e C:\\ETC\\OS-REL.CFG gravados"));
        }
    }

    if let Some(yas) = fat32::find_entry(root, "YASMIN") {
        if yas.is_dir {
            let reg = b"[SYSTEM]\nVERSION=1.5\nBOOT=UEFI_GPT_LIMINE\nNETWORK=E1000_TLS13\nVFS=ENABLED\n";
            let _ = fat32::save_file_exact(yas.first_cluster, "SYSTEM.INI", reg)?;
            log.push(String::from("[SYS] C:\\YASMIN\\SYSTEM.INI atualizado"));
        }
    }

    log.push(String::from("[OK] Yasmin OS v1.5 instalado com Boot UEFI pronto no disco!"));
    Ok(log)
}
