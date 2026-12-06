use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Lazy;
use x86_64::instructions::port::Port;
use x86_64::structures::idt::{InterruptDescriptorTable, InterruptStackFrame, PageFaultErrorCode};

use crate::arch::apic;
use crate::arch::gdt::DOUBLE_FAULT_IST_INDEX;
use crate::drivers::keyboard;
use crate::serial_println;

pub static TICKS: AtomicU64 = AtomicU64::new(0);
static LOGGED_TIMER: AtomicBool = AtomicBool::new(false);
static LOGGED_KEY: AtomicBool = AtomicBool::new(false);

static IDT: Lazy<InterruptDescriptorTable> = Lazy::new(|| {
    let mut idt = InterruptDescriptorTable::new();
    idt.breakpoint.set_handler_fn(breakpoint_handler);
    idt.page_fault.set_handler_fn(page_fault_handler);
    idt.general_protection_fault.set_handler_fn(gpf_handler);
    unsafe {
        idt.double_fault
            .set_handler_fn(double_fault_handler)
            .set_stack_index(DOUBLE_FAULT_IST_INDEX);
    }

    idt[apic::VECTOR_TIMER].set_handler_fn(timer_interrupt_handler);
    idt[apic::VECTOR_KEYBOARD].set_handler_fn(keyboard_interrupt_handler);
    idt[apic::VECTOR_SPURIOUS].set_handler_fn(spurious_handler);
    idt
});

pub fn init() {
    IDT.load();
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

pub fn uptime_seconds() -> u64 {
    ticks() / 100
}

extern "x86-interrupt" fn timer_interrupt_handler(_stack_frame: InterruptStackFrame) {
    TICKS.fetch_add(1, Ordering::Relaxed);
    if !LOGGED_TIMER.swap(true, Ordering::Relaxed) {
        serial_println!("[APIC] Timer 100Hz ATIVO!");
    }
    apic::end_of_interrupt();
}

extern "x86-interrupt" fn keyboard_interrupt_handler(_stack_frame: InterruptStackFrame) {
    let mut port: Port<u8> = Port::new(0x60);
    let scancode = unsafe { port.read() };
    if !LOGGED_KEY.swap(true, Ordering::Relaxed) {
        serial_println!("[APIC] Teclado PS/2 ATIVO! (scancode={:#x})", scancode);
    }
    keyboard::handle_scancode(scancode);
    apic::end_of_interrupt();
}

extern "x86-interrupt" fn spurious_handler(_stack_frame: InterruptStackFrame) {}

extern "x86-interrupt" fn breakpoint_handler(stack_frame: InterruptStackFrame) {
    serial_println!("[IDT] Breakpoint (int3) OK em RIP={:#x}", stack_frame.instruction_pointer.as_u64());
}

extern "x86-interrupt" fn page_fault_handler(
    stack_frame: InterruptStackFrame,
    error_code: PageFaultErrorCode,
) {
    use x86_64::registers::control::Cr2;
    serial_println!(
        "[IDT] PAGE FAULT em {:?} | erro={:?} | RIP={:#x}",
        Cr2::read(),
        error_code,
        stack_frame.instruction_pointer.as_u64()
    );
    loop { x86_64::instructions::hlt(); }
}

extern "x86-interrupt" fn gpf_handler(stack_frame: InterruptStackFrame, error_code: u64) {
    serial_println!(
        "[IDT] GPF | codigo={:#x} | RIP={:#x}",
        error_code,
        stack_frame.instruction_pointer.as_u64()
    );
    loop { x86_64::instructions::hlt(); }
}

extern "x86-interrupt" fn double_fault_handler(
    stack_frame: InterruptStackFrame,
    _error_code: u64,
) -> ! {
    serial_println!("[IDT] DOUBLE FAULT | RIP={:#x}", stack_frame.instruction_pointer.as_u64());
    loop { x86_64::instructions::hlt(); }
}
