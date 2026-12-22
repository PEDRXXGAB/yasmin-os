pub mod acpi;
pub mod apic;
pub mod cpu_meter;
pub mod cpuid;
pub mod gdt;
pub mod idt;
pub mod pic;
pub mod smp;
pub mod syscall;

use x86_64::registers::control::{Cr0, Cr0Flags, Cr4, Cr4Flags};

pub fn enable_sse() {
    let max_leaf = core::arch::x86_64::__cpuid(0).eax;
    let (has_smep, has_umip) = if max_leaf >= 7 {
        let leaf7 = core::arch::x86_64::__cpuid_count(7, 0);
        ((leaf7.ebx & (1 << 7)) != 0, (leaf7.ecx & (1 << 2)) != 0)
    } else {
        (false, false)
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
}

pub fn init_cpu_tables() {
    enable_sse();
    gdt::init();
    idt::init();
    syscall::init();
    cpu_meter::init();
}

/// Bytes aleatórios criptograficamente seguros (CSPRNG do kernel semeado por RDSEED/RDRAND).
pub fn random_bytes(dst: &mut [u8]) -> bool {
    crate::rng::fill(dst);
    true
}
