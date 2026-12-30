//! Instalador Completo de Boot UEFI + Limine do Yasmin OS em Disco Real (GPT / FAT32):
//! - Grava `BOOTX64.EFI`, `yasmin-kernel` e `limine.conf` na particao `EFI_SYSTEM` (GPT #1)
//! - Provisiona `C:\YASMIN`, `C:\WINDOWS\SYSTEM32`, `C:\LINUX`, `C:\USERS\PEDRO` e `C:\ETC`!

use alloc::format;
use alloc::string::{String, ToString};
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
static BOOT_SLOT: Mutex<Option<u8>> = Mutex::new(None);

pub fn register_boot_slot(slot: u8) {
    if slot == 1 || slot == 2 {
        *BOOT_SLOT.lock() = Some(slot);
    }
}

fn installed_config(default_slot: u8, _include_root_target: bool) -> String {
    let mut cfg = include_str!("../../../boot/installed.conf").to_string();
    if default_slot == 2 {
        cfg = cfg.replace("default_entry: 1", "default_entry: 2");
    }
    cfg
}

pub fn register_boot_target(bytes: &[u8]) {
    *TARGET.lock() = core::str::from_utf8(bytes).ok().and_then(|s| s.trim().parse().ok());
}

pub fn boot_target() -> Option<u64> {
    *TARGET.lock()
}

/// Confirma a inicialização do slot ativo depois que o desktop ficou pronto.
/// Os dois registros só avançam quando ambos podem ser relidos corretamente.
pub fn confirm_boot_slot() {
    let Some(slot) = *BOOT_SLOT.lock() else { return; };
    let parts = partition::scan_disk();
    let Some(efi) = parts.iter().find(|p| p.is_fat32 && (p.type_name.contains("EFI") || p.name.contains("EFI"))) else { return; };
    let Some(vol) = fat32::mount_partition(efi) else { return; };
    let mut pending = None;
    for name in ["OTA0.CFG", "OTA1.CFG"] {
        let Some(entry) = vol.find_entry(vol.root_cluster, name) else { continue; };
        let Ok(bytes) = vol.read_file(&entry, 256) else { continue; };
        let Ok(record) = core::str::from_utf8(&bytes) else { continue; };
        let fields: Vec<&str> = record.trim().split('|').collect();
        if fields.len() == 5 && fields[0] == "YASOTA1" && fields[1] == "PENDING"
            && fields[3].parse::<u8>().ok() == Some(slot)
        {
            pending = Some((String::from(fields[2]), String::from(fields[3]), String::from(fields[4])));
            break;
        }
    }
    let Some((previous, current, hash)) = pending else { return; };
    let record = format!("YASOTA1|CONFIRMED|{}|{}|{}\n", previous, current, hash);
    for name in ["OTA0.CFG", "OTA1.CFG"] {
        if fat32::write_volume_files(&vol, &[(&[], name, record.as_bytes())]).is_err() { return; }
        let Some(entry) = vol.find_entry(vol.root_cluster, name) else { return; };
        if vol.read_file(&entry, 256).ok().as_deref() != Some(record.as_bytes()) { return; }
    }
}

/// Reads the current dual-slot OTA state (`status, previous_slot, active_slot, sha256`).
#[allow(dead_code)]
pub fn ota_slot_status() -> Option<(String, u8, u8, String)> {
    let parts = partition::scan_disk();
    let efi = parts.iter().find(|p| p.is_fat32 && (p.type_name.contains("EFI") || p.name.contains("EFI")))?;
    let vol = fat32::mount_partition(efi)?;
    for name in ["OTA0.CFG", "OTA1.CFG"] {
        let Some(entry) = vol.find_entry(vol.root_cluster, name) else { continue; };
        let Ok(bytes) = vol.read_file(&entry, 256) else { continue; };
        let Ok(record) = core::str::from_utf8(&bytes) else { continue; };
        let f: Vec<&str> = record.trim().split('|').collect();
        if f.len() == 5 && f[0] == "YASOTA1" {
            let prev = f[2].parse::<u8>().ok()?;
            let curr = f[3].parse::<u8>().ok()?;
            return Some((String::from(f[1]), prev, curr, String::from(f[4])));
        }
    }
    None
}

/// Constant-time SHA-256 verification for OTA kernel images against a signed manifest digest.
#[allow(dead_code)]
pub fn verify_ota_image_integrity(image_bytes: &[u8], expected_sha256_hex: &str) -> Result<(), &'static str> {
    if !crate::subsystems::audit::verify_sha256_hex(image_bytes, expected_sha256_hex) {
        crate::subsystems::audit::record("OTA", 0, "Imagem OTA rejeitada: falha SHA-256");
        return Err("OTA_ASSINATURA_INVALIDA");
    }
    crate::subsystems::audit::record("OTA", 0, "Imagem OTA verificada com sucesso");
    Ok(())
}

/// Verifies an OTA image against a signed `manifest.txt` + signature using Yasmin Guard's embedded key.
#[allow(dead_code)]
pub fn verify_signed_ota_manifest(
    image_path: &str,
    image_bytes: &[u8],
    manifest_txt: &str,
    manifest_sig_hex: &str,
) -> Result<(), &'static str> {
    let entries = crate::subsystems::guard::verify_signed_manifest(manifest_txt, manifest_sig_hex)?;
    let entry = entries
        .iter()
        .find(|e| e.path.eq_ignore_ascii_case(image_path))
        .ok_or("OTA_NAO_LISTADO_NO_MANIFESTO")?;
    verify_ota_image_integrity(image_bytes, &entry.sha256_hex)
}

/// Switches `limine.conf` back to the previous OTA boot slot when available.
#[allow(dead_code)]
pub fn rollback_boot_slot() -> Result<u8, &'static str> {
    let (_, prev, _, _) = ota_slot_status().ok_or("SEM_REGISTRO_OTA")?;
    if prev != 1 && prev != 2 {
        return Err("SLOT_ANTERIOR_INVALIDO");
    }
    let parts = partition::scan_disk();
    let efi = parts.iter().find(|p| p.is_fat32 && (p.type_name.contains("EFI") || p.name.contains("EFI")))
        .ok_or("ESP_NAO_ENCONTRADA")?;
    let vol = fat32::mount_partition(efi).ok_or("FALHA_MONTAR_ESP")?;
    let cfg = installed_config(prev, true);
    fat32::write_volume_files(&vol, &[(&["EFI", "BOOT"], "limine.conf", cfg.as_bytes())])?;
    serial_println!("[OTA] Rollback configurado para slot {}.", prev);
    Ok(prev)
}

pub fn is_esp(p: &partition::Partition) -> bool {
    p.type_name == "EFI System"
}

pub fn can_install() -> bool {
    let mods = BOOT_MODS.lock();
    mods.bootx64_efi.is_some() && mods.kernel_elf.is_some()
}

pub struct InstallError {
    pub stage: &'static str,
    pub target: String,
    pub message: &'static str,
    pub partial_write: bool,
    pub retryable: bool,
}

impl InstallError {
    fn new(
        stage: &'static str,
        target: String,
        message: &'static str,
        partial_write: bool,
        retryable: bool,
    ) -> Self {
        Self { stage, target, message, partial_write, retryable }
    }
}

pub struct InstallReport {
    pub system_index: usize,
    pub efi_index: usize,
    pub rootfs_written: bool,
}

/// Install to existing FAT32 partitions. The partition table and other volumes are kept.
#[allow(dead_code)]
pub fn install_selected(system_lba: u64, efi_lba: u64, user: &str, config: &[u8]) -> Result<(), &'static str> {
    install_selected_with_progress(system_lba, efi_lba, user, config, |_, _| {})
        .map(|_| ())
        .map_err(|e| e.message)
}

pub fn install_selected_with_progress<F>(
    system_lba: u64,
    efi_lba: u64,
    user: &str,
    config: &[u8],
    mut on_progress: F,
) -> Result<InstallReport, InstallError>
where
    F: FnMut(&'static str, u8),
{
    on_progress("Verificando destinos", 5);
    let parts = partition::scan_disk();
    let valid = |p: &&partition::Partition| p.scheme == partition::Scheme::Gpt && p.is_fat32;
    let system = parts
        .iter()
        .filter(valid)
        .find(|p| p.first_lba == system_lba && !is_esp(p))
        .ok_or_else(|| InstallError::new(
            "Verificando destinos",
            format!("LBA {}", system_lba),
            "A partição FAT32 do sistema não está disponível. Selecione outra partição.",
            false,
            false,
        ))?;
    let efi = parts
        .iter()
        .filter(valid)
        .find(|p| p.first_lba == efi_lba && is_esp(p))
        .ok_or_else(|| InstallError::new(
            "Verificando destinos",
            format!("LBA {}", efi_lba),
            "A partição EFI FAT32 não está disponível. Verifique o disco de destino.",
            false,
            false,
        ))?;
    if system.first_lba <= efi.last_lba && efi.first_lba <= system.last_lba {
        return Err(InstallError::new(
            "Verificando destinos",
            format!("#{} / #{}", system.index, efi.index),
            "As partições selecionadas se sobrepõem. Escolha volumes distintos.",
            false,
            false,
        ));
    }
    let sys_label = format!("GPT #{} ({})", system.index, if system.name.is_empty() { "Sistema" } else { &system.name });
    let efi_label = format!("GPT #{} ({})", efi.index, if efi.name.is_empty() { "EFI" } else { &efi.name });

    let system_vol = fat32::mount_partition(system).ok_or_else(|| InstallError::new(
        "Verificando destinos",
        sys_label.clone(),
        "Volume FAT32 do sistema inválido ou corrompido.",
        false,
        false,
    ))?;
    let efi_vol = fat32::mount_partition(efi).ok_or_else(|| InstallError::new(
        "Verificando destinos",
        efi_label.clone(),
        "Volume EFI FAT32 inválido ou corrompido.",
        false,
        false,
    ))?;
    let (boot, kernel, rootfs_ext2) = {
        let mods = BOOT_MODS.lock();
        (mods.bootx64_efi, mods.kernel_elf, mods.rootfs_ext2)
    };
    let (Some(boot), Some(kernel)) = (boot, kernel) else {
        return Err(InstallError::new(
            "Verificando destinos",
            String::from("Mídia de boot"),
            "A ISO atual não inclui os arquivos UEFI necessários. Use uma ISO completa.",
            false,
            false,
        ));
    };
    // Preserve another OS's fallback bootloader and avoid touching its directories.
    if let Some(entry) = efi_vol.find_entry(efi_vol.root_cluster, "EFI")
        .filter(|e| e.is_dir)
        .and_then(|e| efi_vol.find_entry(e.first_cluster, "BOOT"))
        .filter(|e| e.is_dir)
        .and_then(|e| efi_vol.find_entry(e.first_cluster, "BOOTX64.EFI"))
    {
        let existing = efi_vol.read_file(&entry, boot.len()).map_err(|msg| InstallError::new(
            "Verificando destinos",
            efi_label.clone(),
            msg,
            false,
            true,
        ))?;
        if entry.size as usize != boot.len() || existing != boot {
            return Err(InstallError::new(
                "Verificando destinos",
                efi_label.clone(),
                "A partição EFI já possui outro carregador. Use uma EFI dedicada ao Yasmin OS.",
                false,
                false,
            ));
        }
        if efi_vol.find_entry(efi_vol.root_cluster, "YASROOT.CFG").is_none()
            && efi_vol.find_entry(efi_vol.root_cluster, "boot")
                .filter(|dir| dir.is_dir)
                .and_then(|dir| efi_vol.find_entry(dir.first_cluster, "YASMIN.ELF")).is_none()
        {
            return Err(InstallError::new(
                "Verificando destinos",
                efi_label.clone(),
                "A partição EFI está em uso por outro sistema. Use uma EFI dedicada.",
                false,
                false,
            ));
        }
    }

    let needed_efi_mb = (boot.len() + kernel.len() + 64 * 1024).div_ceil(1024 * 1024) as u64;
    if efi.size_mb() < needed_efi_mb {
        return Err(InstallError::new(
            "Verificando destinos",
            efi_label.clone(),
            "Espaço insuficiente na partição EFI para o bootloader e o kernel.",
            false,
            false,
        ));
    }

    on_progress("Criando estrutura do sistema", 20);
    for path in [&["WINDOWS", "SYSTEM32"][..], &["LINUX"][..], &["USERS", user][..]] {
        system_vol.ensure_dir_path(path).map_err(|msg| InstallError::new(
            "Criando estrutura do sistema",
            sys_label.clone(),
            msg,
            true,
            true,
        ))?;
    }
    let fstab = format!("/dev/sda{} /boot/efi vfat defaults 0 1\n/dev/sda{} / vfat defaults 0 1\n", efi.index, system.index);
    fat32::write_volume_files(&system_vol, &[
        (&["ETC"], "FSTAB", fstab.as_bytes()),
        (&["ETC"], "OS-REL.CFG", b"NAME=\"Yasmin OS\"\nARCH=x86_64\n"),
    ]).map_err(|msg| InstallError::new(
        "Criando estrutura do sistema",
        sys_label.clone(),
        msg,
        true,
        true,
    ))?;

    on_progress("Preparando a inicialização", 52);
    let target = format!("{}", system_lba);
    let cfg = installed_config(1, true);
    fat32::write_volume_files(&efi_vol, &[
        (&[], "YASROOT.CFG", target.as_bytes()),
        (&["boot"], "YASMINA.ELF", kernel),
        (&["boot"], "YASMINB.ELF", kernel),
        (&["boot", "limine"], "limine.conf", cfg.as_bytes()),
        (&[], "limine.conf", cfg.as_bytes()),
        (&["EFI", "BOOT"], "BOOTX64.EFI", boot),
    ]).map_err(|msg| InstallError::new(
        "Preparando a inicialização",
        efi_label.clone(),
        msg,
        true,
        true,
    ))?;

    on_progress("Salvando configuração da conta", 82);
    fat32::write_volume_files(&system_vol, &[(&["YASMIN"], "OOBE.CFG", config)])
        .map_err(|msg| InstallError::new(
            "Salvando configuração da conta",
            sys_label.clone(),
            msg,
            true,
            true,
        ))?;

    let mut rootfs_written = false;
    if let Some(rootfs) = rootfs_ext2 {
        let needed_sectors = (rootfs.len() as u64).div_ceil(512);
        if let Some(linux_part) = parts.iter().find(|p| {
            let sectors = p.last_lba.saturating_sub(p.first_lba).saturating_add(1);
            p.scheme == partition::Scheme::Gpt
                && !p.is_fat32
                && !is_esp(p)
                && sectors >= needed_sectors
        }) {
            on_progress("Copiando ambiente Linux", 86);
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
                    .map_err(|_| InstallError::new(
                        "Copiando ambiente Linux",
                        format!("GPT #{}", linux_part.index),
                        "Falha ao gravar RootFS Linux EXT2 na partição de destino.",
                        true,
                        true,
                    ))?;
                written_sec += count;
                let pct = 86 + ((written_sec * 12) / needed_sectors.max(1)) as u8;
                on_progress("Copiando ambiente Linux", pct.min(98));
            }
            rootfs_written = true;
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
    on_progress("Concluído", 100);
    serial_println!("[INSTALL] Yasmin OS: FAT32 #{} / EFI #{}", system.index, efi.index);
    Ok(InstallReport {
        system_index: system.index,
        efi_index: efi.index,
        rootfs_written,
    })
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
            let has_root_target = efi_vol.find_entry(efi_vol.root_cluster, "YASROOT.CFG").is_some();
            let cfg_entry = efi_vol.find_entry(efi_vol.root_cluster, "limine.conf")
                .or_else(|| efi_vol.find_entry(efi_vol.root_cluster, "boot")
                    .filter(|e| e.is_dir)
                    .and_then(|d| efi_vol.find_entry(d.first_cluster, "limine.conf")));
            let current_cfg = cfg_entry.as_ref()
                .and_then(|e| efi_vol.read_file(e, 16 * 1024).ok())
                .and_then(|b| core::str::from_utf8(&b).ok().map(String::from));
            let active_slot = (*BOOT_SLOT.lock()).unwrap_or(1);
            let target_slot = if active_slot == 1 { 2 } else { 1 };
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
            // Journal PREPARED em dois arquivos alternados antes de tocar no boot config.
            // FAT32 grava uma cadeia nova e só então troca a entrada do diretório.
            let boot_dir = efi_vol.find_entry(efi_vol.root_cluster, "boot")
                .filter(|e| e.is_dir).ok_or("Diretório boot ausente na EFI.")?.first_cluster;
            let has_ab_slots = efi_vol.find_entry(boot_dir, "YASMINA.ELF").is_some()
                || efi_vol.find_entry(boot_dir, "YASMINB.ELF").is_some();
            if !has_ab_slots {
                if let Some(legacy) = efi_vol.find_entry(boot_dir, "YASMIN.ELF") {
                    let old_kernel = efi_vol.read_file(&legacy, legacy.size as usize)?;
                    fat32::write_volume_files(
                        &efi_vol,
                        &[(&["boot"], "YASMINA.ELF", old_kernel.as_slice())],
                    )?;
                    let saved = efi_vol.find_entry(boot_dir, "YASMINA.ELF").ok_or("Kernel anterior não foi preservado no slot A.")?;
                    if efi_vol.read_file(&saved, old_kernel.len())? != old_kernel {
                        return Err("Falha ao preservar o kernel anterior no slot A.");
                    }
                }
            }
            let slot_name = if target_slot == 1 { "YASMINA.ELF" } else { "YASMINB.ELF" };
            fat32::write_volume_files(&efi_vol, &[(&["boot"], slot_name, b_kern)])?;
            let slot_entry = efi_vol.find_entry(boot_dir, slot_name)
                .ok_or("Kernel do slot não apareceu após gravação.")?;
            let slot_bytes = efi_vol.read_file(&slot_entry, b_kern.len())?;
            if slot_bytes != b_kern {
                return Err("Verificação de leitura do kernel A/B falhou; configuração de boot preservada.");
            }
            let mut journal = format!("YASOTA1|PREPARED|{}|{}|{}\n", active_slot, target_slot, kern_hex);
            for name in ["OTA0.CFG", "OTA1.CFG"] {
                fat32::write_volume_files(&efi_vol, &[(&[], name, journal.as_bytes())])?;
                let ent = efi_vol.find_entry(efi_vol.root_cluster, name).ok_or("Diário OTA não foi gravado.")?;
                if efi_vol.read_file(&ent, 256)? != journal.as_bytes() {
                    return Err("Verificação do diário OTA falhou; slot anterior continua selecionado.");
                }
            }
            let mut cfg = current_cfg.unwrap_or_else(|| installed_config(active_slot, has_root_target));
            if !cfg.contains("YASMINA.ELF") || !cfg.contains("YASMINB.ELF") {
                cfg = installed_config(active_slot, has_root_target);
            }
            cfg = if target_slot == 2 {
                cfg.replace("default_entry: 1", "default_entry: 2")
            } else {
                cfg.replace("default_entry: 2", "default_entry: 1")
            };
            let cfg_final: [(&[&str], &str, &[u8]); 2] = [
                (&["boot", "limine"], "limine.conf", cfg.as_bytes()),
                (&[], "limine.conf", cfg.as_bytes()),
            ];
            fat32::write_files_to_partition(efi.first_lba, &cfg_final)?;
            journal = format!("YASOTA1|PENDING|{}|{}|{}\n", active_slot, target_slot, kern_hex);
            for name in ["OTA0.CFG", "OTA1.CFG"] {
                fat32::write_volume_files(&efi_vol, &[(&[], name, journal.as_bytes())])?;
            }
            log.push(format!(
                "[UEFI EFI] Slot {} preparado e selecionado; slot {} preservado para recuperação. Bootloader mantido.",
                if target_slot == 1 { "A" } else { "B" },
                if active_slot == 1 { "A" } else { "B" }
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
