use alloc::string::{String, ToString};
use spin::Mutex;

use crate::memory::vmm;
use crate::serial_println;

#[derive(Clone)]
pub struct AcpiInfo {
    pub oem_id: String,
    pub ioapic_phys: u64,
    pub madt_cpus: usize,
    pub pm1a_cnt_blk: u16,
    pub pm1b_cnt_blk: u16,
    pub slp_typa_s5: u16,
    pub slp_typb_s5: u16,
    pub slp_typa_s3: Option<u16>,
    pub has_s5: bool,
    pub thermal_zones: usize,
    #[allow(dead_code)]
    pub valid: bool,
}

static ACPI_INFO: Mutex<Option<AcpiInfo>> = Mutex::new(None);

fn to_phys(addr: u64, hhdm: u64) -> u64 {
    if hhdm != 0 && addr >= hhdm { addr - hhdm } else { addr }
}

unsafe fn read_bytes(virt: u64, len: usize) -> &'static [u8] {
    unsafe { core::slice::from_raw_parts(virt as *const u8, len) }
}

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn rd_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off], b[off + 1], b[off + 2], b[off + 3],
        b[off + 4], b[off + 5], b[off + 6], b[off + 7],
    ])
}

/// Scan DSDT AML bytes for `_S5_` or `_S3_` package sleep type integers.
fn find_sleep_package(dsdt: &[u8], tag: &[u8; 4]) -> Option<(u16, u16)> {
    if dsdt.len() < 12 {
        return None;
    }
    let mut i = 36usize;
    while i + 8 < dsdt.len() {
        if &dsdt[i..i + 4] == tag {
            let p = i + 4;
            if dsdt[p] == 0x12 && p + 5 < dsdt.len() {
                // PackageOp (0x12), PkgLength, NumElements, SLP_TYPa, SLP_TYPb
                let mut q = p + 2;
                let mut slp_a = 0u16;
                let mut slp_b = 0u16;
                if q < dsdt.len() {
                    if dsdt[q] == 0x0A && q + 1 < dsdt.len() {
                        slp_a = dsdt[q + 1] as u16;
                        q += 2;
                    } else {
                        slp_a = dsdt[q] as u16;
                        q += 1;
                    }
                }
                if q < dsdt.len() {
                    if dsdt[q] == 0x0A && q + 1 < dsdt.len() {
                        slp_b = dsdt[q + 1] as u16;
                    } else {
                        slp_b = dsdt[q] as u16;
                    }
                }
                return Some((slp_a & 0x7, slp_b & 0x7));
            }
        }
        i += 1;
    }
    None
}

fn count_thermal_markers(aml: &[u8]) -> usize {
    let mut count = 0usize;
    let mut i = 36usize;
    while i + 4 <= aml.len() {
        if &aml[i..i + 4] == b"_TMP" || &aml[i..i + 4] == b"THRM" {
            count = count.saturating_add(1);
            i += 4;
        } else {
            i += 1;
        }
    }
    count
}

/// Faz o parse real das tabelas ACPI do UEFI: RSDP -> XSDT/RSDT -> MADT ("APIC") + FADT ("FACP")
pub fn init(rsdp_addr: u64, hhdm: u64) -> AcpiInfo {
    let fallback = AcpiInfo {
        oem_id: String::from("UEFI"),
        ioapic_phys: 0xFEC0_0000,
        madt_cpus: 1,
        pm1a_cnt_blk: 0,
        pm1b_cnt_blk: 0,
        slp_typa_s5: 5,
        slp_typb_s5: 5,
        slp_typa_s3: None,
        has_s5: false,
        thermal_zones: 0,
        valid: false,
    };

    if rsdp_addr == 0 {
        *ACPI_INFO.lock() = Some(fallback.clone());
        return fallback;
    }

    let rsdp_phys = to_phys(rsdp_addr, hhdm);
    let Some(rsdp_virt) = vmm::map_mmio_region(rsdp_phys, 64) else {
        *ACPI_INFO.lock() = Some(fallback.clone());
        return fallback;
    };

    let rsdp = unsafe { read_bytes(rsdp_virt, 36) };
    if &rsdp[0..8] != b"RSD PTR " {
        *ACPI_INFO.lock() = Some(fallback.clone());
        return fallback;
    }

    let oem_id = core::str::from_utf8(&rsdp[9..15]).unwrap_or("ACPI").trim().to_string();
    let revision = rsdp[15];
    let use_xsdt = revision >= 2 && rd_u64(rsdp, 24) != 0;
    let sdt_phys = if use_xsdt { rd_u64(rsdp, 24) } else { rd_u32(rsdp, 16) as u64 };

    let Some(sdt_hdr_virt) = vmm::map_mmio_region(sdt_phys, 64) else {
        *ACPI_INFO.lock() = Some(fallback.clone());
        return fallback;
    };
    let sdt_hdr = unsafe { read_bytes(sdt_hdr_virt, 36) };
    let sdt_len = (rd_u32(sdt_hdr, 4) as usize).clamp(36, 16384);

    let Some(sdt_virt) = vmm::map_mmio_region(sdt_phys, sdt_len) else {
        *ACPI_INFO.lock() = Some(fallback.clone());
        return fallback;
    };
    let sdt = unsafe { read_bytes(sdt_virt, sdt_len) };

    let entry_size = if use_xsdt { 8usize } else { 4usize };
    let entry_count = sdt_len.saturating_sub(36) / entry_size;

    let mut ioapic_phys = 0xFEC0_0000u64;
    let mut madt_cpus = 0usize;
    let mut found_madt = false;
    let mut pm1a_cnt_blk = 0u16;
    let mut pm1b_cnt_blk = 0u16;
    let mut slp_typa_s5 = 5u16;
    let mut slp_typb_s5 = 5u16;
    let mut slp_typa_s3: Option<u16> = None;
    let mut has_s5 = false;
    let mut thermal_zones = 0usize;

    for i in 0..entry_count {
        let off = 36 + i * entry_size;
        let tbl_phys = if use_xsdt { rd_u64(sdt, off) } else { rd_u32(sdt, off) as u64 };
        if tbl_phys == 0 { continue; }

        let Some(t_hdr_v) = vmm::map_mmio_region(tbl_phys, 64) else { continue; };
        let t_hdr = unsafe { read_bytes(t_hdr_v, 36) };
        let sig = &t_hdr[0..4];

        if sig == b"FACP" {
            let fadt_len = (rd_u32(t_hdr, 4) as usize).clamp(116, 4096);
            if let Some(fadt_v) = vmm::map_mmio_region(tbl_phys, fadt_len) {
                let fadt = unsafe { read_bytes(fadt_v, fadt_len) };
                pm1a_cnt_blk = rd_u32(fadt, 64) as u16;
                pm1b_cnt_blk = rd_u32(fadt, 68) as u16;
                let dsdt_phys = if fadt_len >= 148 && rd_u64(fadt, 140) != 0 {
                    rd_u64(fadt, 140)
                } else {
                    rd_u32(fadt, 40) as u64
                };
                if dsdt_phys != 0 {
                    if let Some(d_hdr_v) = vmm::map_mmio_region(dsdt_phys, 36) {
                        let d_hdr = unsafe { read_bytes(d_hdr_v, 36) };
                        let dsdt_len = (rd_u32(d_hdr, 4) as usize).clamp(36, 131_072);
                        if let Some(dsdt_v) = vmm::map_mmio_region(dsdt_phys, dsdt_len) {
                            let dsdt = unsafe { read_bytes(dsdt_v, dsdt_len) };
                            if let Some((a, b)) = find_sleep_package(dsdt, b"_S5_") {
                                slp_typa_s5 = a;
                                slp_typb_s5 = b;
                                has_s5 = true;
                            }
                            if let Some((a3, _)) = find_sleep_package(dsdt, b"_S3_") {
                                slp_typa_s3 = Some(a3);
                            }
                            thermal_zones = thermal_zones.saturating_add(count_thermal_markers(dsdt));
                        }
                    }
                }
            }
            continue;
        }

        if sig == b"SSDT" {
            let ssdt_len = (rd_u32(t_hdr, 4) as usize).clamp(36, 65_536);
            if let Some(ssdt_v) = vmm::map_mmio_region(tbl_phys, ssdt_len) {
                let ssdt = unsafe { read_bytes(ssdt_v, ssdt_len) };
                thermal_zones = thermal_zones.saturating_add(count_thermal_markers(ssdt));
            }
            continue;
        }

        if sig != b"APIC" {
            continue;
        }

        let madt_len = (rd_u32(t_hdr, 4) as usize).clamp(44, 16384);
        let Some(madt_v) = vmm::map_mmio_region(tbl_phys, madt_len) else { continue; };
        let madt = unsafe { read_bytes(madt_v, madt_len) };
        found_madt = true;

        let mut pos = 44usize;
        while pos + 2 <= madt_len {
            let rec_type = madt[pos];
            let rec_len = madt[pos + 1] as usize;
            if rec_len < 2 || pos + rec_len > madt_len {
                break;
            }
            match rec_type {
                // Tipo 0: Processor Local APIC
                0 if rec_len >= 8 => {
                    let flags = rd_u32(madt, pos + 4);
                    if (flags & 0x03) != 0 {
                        madt_cpus += 1;
                    }
                }
                // Tipo 9: Processor Local x2APIC (usado em KVM/OVMF modernos)
                9 if rec_len >= 16 => {
                    let flags = rd_u32(madt, pos + 8);
                    if (flags & 0x03) != 0 {
                        madt_cpus += 1;
                    }
                }
                // Tipo 1: I/O APIC (descobre endereco fisico real!)
                1 if rec_len >= 12 => {
                    let addr = rd_u32(madt, pos + 4) as u64;
                    let gsi_base = rd_u32(madt, pos + 8);
                    if gsi_base == 0 && addr != 0 {
                        ioapic_phys = addr;
                    }
                }
                _ => {}
            }
            pos += rec_len;
        }
    }

    let info = AcpiInfo {
        oem_id,
        ioapic_phys,
        madt_cpus: madt_cpus.max(1),
        pm1a_cnt_blk,
        pm1b_cnt_blk,
        slp_typa_s5,
        slp_typb_s5,
        slp_typa_s3,
        has_s5,
        thermal_zones,
        valid: found_madt,
    };

    serial_println!(
        "[ACPI] RSDP rev={} OEM='{}' | MADT={} | CPUs={} | I/O APIC={:#x} | PM1a={:#x} | S5={} | S3={:?} | TZ={}",
        revision, info.oem_id, found_madt, info.madt_cpus, info.ioapic_phys,
        info.pm1a_cnt_blk, info.has_s5, info.slp_typa_s3, info.thermal_zones
    );
    *ACPI_INFO.lock() = Some(info.clone());
    info
}

#[allow(dead_code)]
pub fn info() -> AcpiInfo {
    ACPI_INFO.lock().clone().unwrap_or(AcpiInfo {
        oem_id: String::from("UEFI"),
        ioapic_phys: 0xFEC0_0000,
        madt_cpus: 1,
        pm1a_cnt_blk: 0,
        pm1b_cnt_blk: 0,
        slp_typa_s5: 5,
        slp_typb_s5: 5,
        slp_typa_s3: None,
        has_s5: false,
        thermal_zones: 0,
        valid: false,
    })
}

/// Power off via ACPI FADT S5 (`PM1a_CNT_BLK`/`PM1b_CNT_BLK`), with QEMU/Bochs/VirtualBox fallbacks.
#[allow(dead_code)]
pub fn shutdown() -> ! {
    let acpi = info();
    serial_println!("[ACPI] Desligando sistema (S5, PM1a={:#x}, SLP_TYPa={})...", acpi.pm1a_cnt_blk, acpi.slp_typa_s5);
    x86_64::instructions::interrupts::disable();
    const SLP_EN: u16 = 1 << 13;
    unsafe {
        if acpi.pm1a_cnt_blk != 0 {
            let mut pm1a: x86_64::instructions::port::Port<u16> = x86_64::instructions::port::Port::new(acpi.pm1a_cnt_blk);
            pm1a.write((acpi.slp_typa_s5 << 10) | SLP_EN);
            if acpi.pm1b_cnt_blk != 0 {
                let mut pm1b: x86_64::instructions::port::Port<u16> = x86_64::instructions::port::Port::new(acpi.pm1b_cnt_blk);
                pm1b.write((acpi.slp_typb_s5 << 10) | SLP_EN);
            }
        }
        // Hypervisor fallbacks: QEMU (0x604), Bochs/old QEMU (0xB004), VirtualBox (0x4004)
        let mut p604: x86_64::instructions::port::Port<u16> = x86_64::instructions::port::Port::new(0x604);
        let mut pb004: x86_64::instructions::port::Port<u16> = x86_64::instructions::port::Port::new(0xB004);
        let mut p4004: x86_64::instructions::port::Port<u16> = x86_64::instructions::port::Port::new(0x4004);
        p604.write(0x2000);
        pb004.write(0x2000);
        p4004.write(0x3400);
    }
    loop {
        x86_64::instructions::hlt();
    }
}

/// Request ACPI S3 suspend-to-RAM when FADT exposes `PM1a_CNT_BLK` and DSDT defines `_S3_`.
#[allow(dead_code)]
pub fn enter_sleep_s3() -> bool {
    let acpi = info();
    let Some(slp_s3) = acpi.slp_typa_s3 else { return false; };
    if acpi.pm1a_cnt_blk == 0 {
        return false;
    }
    const SLP_EN: u16 = 1 << 13;
    serial_println!("[ACPI] Entrando em suspensao S3 (PM1a={:#x}, SLP_TYPa={})...", acpi.pm1a_cnt_blk, slp_s3);
    unsafe {
        let mut pm1a: x86_64::instructions::port::Port<u16> = x86_64::instructions::port::Port::new(acpi.pm1a_cnt_blk);
        pm1a.write((slp_s3 << 10) | SLP_EN);
    }
    true
}

/// Reinicializacao real de hardware (Controlador 8042 porta 0x64 cmd 0xFE + fallback ACPI)
pub fn reboot() -> ! {
    serial_println!("[ACPI] Reiniciando o computador via hardware reset...");
    x86_64::instructions::interrupts::disable();
    unsafe {
        let mut kbd_cmd: x86_64::instructions::port::Port<u8> = x86_64::instructions::port::Port::new(0x64);
        let mut cf9: x86_64::instructions::port::Port<u8> = x86_64::instructions::port::Port::new(0xCF9);
        cf9.write(0x06); // PCI/ICH Full Reset
        kbd_cmd.write(0xFE); // CPU Reset via 8042
    }
    loop {
        x86_64::instructions::hlt();
    }
}

/// Default standard PC HPET physical base address (used when firmware exposes HPET at 0xFED00000).
const HPET_DEFAULT_PHYS: u64 = 0xFED0_0000;
static HPET_VIRT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Maps the HPET MMIO page on first use and returns its main counter value (or `None`).
#[allow(dead_code)]
pub fn hpet_main_counter() -> Option<u64> {
    let mut virt = HPET_VIRT.load(core::sync::atomic::Ordering::Acquire);
    if virt == 0 {
        virt = vmm::map_mmio_page(HPET_DEFAULT_PHYS)?;
        HPET_VIRT.store(virt, core::sync::atomic::Ordering::Release);
        // Enable main counter (ENABLE_CNF = bit 0 in General Config Register 0x10).
        unsafe {
            let cfg = (virt + 0x10) as *mut u64;
            let cur = core::ptr::read_volatile(cfg);
            core::ptr::write_volatile(cfg, cur | 1);
        }
    }
    let val = unsafe { core::ptr::read_volatile((virt + 0xF0) as *const u64) };
    Some(val)
}

/// Returns the HPET counter tick period in femtoseconds (register 0x04..0x08).
#[allow(dead_code)]
pub fn hpet_period_fs() -> Option<u64> {
    let virt = HPET_VIRT.load(core::sync::atomic::Ordering::Acquire);
    if virt == 0 {
        return None;
    }
    let cap_hi = unsafe { core::ptr::read_volatile((virt + 0x04) as *const u32) };
    (cap_hi != 0).then_some(cap_hi as u64)
}
