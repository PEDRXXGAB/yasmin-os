use alloc::string::{String, ToString};
use spin::Mutex;

use crate::memory::vmm;
use crate::serial_println;

#[derive(Clone)]
pub struct AcpiInfo {
    pub oem_id: String,
    pub ioapic_phys: u64,
    pub madt_cpus: usize,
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

/// Faz o parse real das tabelas ACPI do UEFI: RSDP -> XSDT/RSDT -> MADT ("APIC")
pub fn init(rsdp_addr: u64, hhdm: u64) -> AcpiInfo {
    let fallback = AcpiInfo {
        oem_id: String::from("UEFI"),
        ioapic_phys: 0xFEC0_0000,
        madt_cpus: 1,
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

    for i in 0..entry_count {
        let off = 36 + i * entry_size;
        let tbl_phys = if use_xsdt { rd_u64(sdt, off) } else { rd_u32(sdt, off) as u64 };
        if tbl_phys == 0 { continue; }

        let Some(t_hdr_v) = vmm::map_mmio_region(tbl_phys, 64) else { continue; };
        let t_hdr = unsafe { read_bytes(t_hdr_v, 36) };
        if &t_hdr[0..4] != b"APIC" {
            continue;
        }

        let madt_len = (rd_u32(t_hdr, 4) as usize).clamp(44, 16384);
        let Some(madt_v) = vmm::map_mmio_region(tbl_phys, madt_len) else { break; };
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
        break;
    }

    let info = AcpiInfo {
        oem_id,
        ioapic_phys,
        madt_cpus: madt_cpus.max(1),
        valid: found_madt,
    };

    serial_println!(
        "[ACPI] RSDP rev={} OEM='{}' | MADT={} | CPUs={} | I/O APIC={:#x}",
        revision, info.oem_id, found_madt, info.madt_cpus, info.ioapic_phys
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
        valid: false,
    })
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
