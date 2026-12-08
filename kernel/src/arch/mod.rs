pub mod apic;
pub mod cpuid;
pub mod gdt;
pub mod idt;
pub mod pic;
pub mod rtc;

pub fn init_cpu_tables() {
    gdt::init();
    idt::init();
}
