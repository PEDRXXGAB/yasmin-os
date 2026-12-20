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
    unsafe {
        Cr0::update(|f| {
            f.remove(Cr0Flags::EMULATE_COPROCESSOR);
            f.remove(Cr0Flags::TASK_SWITCHED);
            f.insert(Cr0Flags::MONITOR_COPROCESSOR);
        });
        Cr4::update(|f| {
            f.insert(Cr4Flags::OSFXSR);
            f.insert(Cr4Flags::OSXMMEXCPT_ENABLE);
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
