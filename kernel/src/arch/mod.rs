pub mod cpuid;
pub mod gdt;
pub mod idt;
pub mod pic;

pub fn init() {
    gdt::init();
    idt::init();
    pic::init();
}
