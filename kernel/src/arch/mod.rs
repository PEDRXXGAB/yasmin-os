pub mod acpi;
pub mod apic;
pub mod cpu_meter;
pub mod cpuid;
pub mod gdt;
pub mod idt;
pub mod pic;
pub mod smp;
pub mod syscall;

use core::sync::atomic::{AtomicBool, Ordering};
use x86_64::registers::control::{Cr0, Cr0Flags, Cr4, Cr4Flags};

static SMAP_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Returns true when hardware `CR4.SMAP` is actively enforcing user-access isolation.
#[inline]
pub fn smap_active() -> bool {
    SMAP_ACTIVE.load(Ordering::Relaxed)
}

pub fn enable_sse() {
    let max_leaf = core::arch::x86_64::__cpuid(0).eax;
    let (has_smep, has_smap, has_umip) = if max_leaf >= 7 {
        let leaf7 = core::arch::x86_64::__cpuid_count(7, 0);
        (
            (leaf7.ebx & (1 << 7)) != 0,
            (leaf7.ebx & (1 << 20)) != 0,
            (leaf7.ecx & (1 << 2)) != 0,
        )
    } else {
        (false, false, false)
    };
    unsafe {
        Cr0::update(|f| {
            f.remove(Cr0Flags::EMULATE_COPROCESSOR);
            f.remove(Cr0Flags::TASK_SWITCHED);
            f.insert(Cr0Flags::MONITOR_COPROCESSOR);
            f.insert(Cr0Flags::WRITE_PROTECT);
        });
        Cr4::update(|f| {
            f.insert(Cr4Flags::OSFXSR);
            f.insert(Cr4Flags::OSXMMEXCPT_ENABLE);
            if has_smep {
                f.insert(Cr4Flags::SUPERVISOR_MODE_EXECUTION_PROTECTION);
            }
            if has_umip {
                f.insert(Cr4Flags::USER_MODE_INSTRUCTION_PREVENTION);
            }
        });
    }
    let _ = has_smap;
}

/// Active hardware security mitigations detected and configured at boot.
#[derive(Clone, Copy, Debug)]
pub struct CpuMitigations {
    pub wp: bool,
    pub smep: bool,
    pub smap_supported: bool,
    pub umip: bool,
    pub nx: bool,
}

/// Query current CPU mitigation state (WP/SMEP/UMIP active, SMAP reported for uaccess readiness).
pub fn cpu_mitigations() -> CpuMitigations {
    let max_leaf = core::arch::x86_64::__cpuid(0).eax;
    let (smep, smap_supported, umip) = if max_leaf >= 7 {
        let leaf7 = core::arch::x86_64::__cpuid_count(7, 0);
        (
            (leaf7.ebx & (1 << 7)) != 0,
            (leaf7.ebx & (1 << 20)) != 0,
            (leaf7.ecx & (1 << 2)) != 0,
        )
    } else {
        (false, false, false)
    };
    let nx = (core::arch::x86_64::__cpuid(0x8000_0001).edx & (1 << 20)) != 0;
    let wp = Cr0::read().contains(Cr0Flags::WRITE_PROTECT);
    let cr4 = Cr4::read();
    CpuMitigations {
        wp,
        smep: smep && cr4.contains(Cr4Flags::SUPERVISOR_MODE_EXECUTION_PROTECTION),
        smap_supported,
        umip: umip && cr4.contains(Cr4Flags::USER_MODE_INSTRUCTION_PREVENTION),
        nx,
    }
}

pub fn init_cpu_tables() {
    enable_sse();
    gdt::init();
    idt::init();
    syscall::init();
    cpu_meter::init();
    let m = cpu_mitigations();
    crate::serial_println!(
        "[SEC] CPU Mitigations: WP={} SMEP={} SMAP_CAP={} UMIP={} NX={}",
        m.wp, m.smep, m.smap_supported, m.umip, m.nx
    );
}

/// Returns `true` when CPUID advertises `PCID` (Process-Context Identifiers, ECX bit 17).
#[allow(dead_code)]
pub fn has_pcid() -> bool {
    (core::arch::x86_64::__cpuid(1).ecx & (1 << 17)) != 0
}

/// Returns `true` when `CR4.PCIDE` is actively enabled.
#[allow(dead_code)]
pub fn pcid_active() -> bool {
    Cr4::read().contains(Cr4Flags::PCID)
}

/// Bytes aleatórios criptograficamente seguros (CSPRNG do kernel semeado por RDSEED/RDRAND).
pub fn random_bytes(dst: &mut [u8]) -> bool {
    crate::rng::fill(dst);
    true
}
