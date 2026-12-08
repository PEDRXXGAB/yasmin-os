use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Lazy;
use x86_64::structures::idt::{InterruptDescriptorTable, InterruptStackFrame, PageFaultErrorCode};

use crate::arch::{apic, pic, syscall};
use crate::arch::gdt::DOUBLE_FAULT_IST_INDEX;
use crate::serial_println;

pub static TICKS: AtomicU64 = AtomicU64::new(0);
static LOGGED_PS2: AtomicBool = AtomicBool::new(false);

static IDT: Lazy<InterruptDescriptorTable> = Lazy::new(|| {
    let mut idt = InterruptDescriptorTable::new();
    idt.divide_error.set_handler_fn(divide_error_handler);
    idt.breakpoint.set_handler_fn(breakpoint_handler);
    idt.invalid_opcode.set_handler_fn(invalid_opcode_handler);
    idt.device_not_available.set_handler_fn(device_not_avail_handler);
    idt.segment_not_present.set_handler_fn(seg_not_present_handler);
    idt.stack_segment_fault.set_handler_fn(stack_seg_handler);
    idt.general_protection_fault.set_handler_fn(gpf_handler);
    idt.page_fault.set_handler_fn(page_fault_handler);
    idt.simd_floating_point.set_handler_fn(simd_fp_handler);
    unsafe {
        idt.double_fault
            .set_handler_fn(double_fault_handler)
            .set_stack_index(DOUBLE_FAULT_IST_INDEX);
    }

    idt[apic::VECTOR_TIMER].set_handler_fn(timer_interrupt_handler);
    idt[apic::VECTOR_KEYBOARD].set_handler_fn(ps2_interrupt_handler);
    idt[apic::VECTOR_MOUSE].set_handler_fn(ps2_interrupt_handler);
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
    apic::end_of_interrupt();
}

extern "x86-interrupt" fn ps2_interrupt_handler(_stack_frame: InterruptStackFrame) {
    if !LOGGED_PS2.swap(true, Ordering::Relaxed) {
        serial_println!("[APIC] Interrupcao PS/2 recebida!");
    }
    pic::drain_pending_to_drivers();
    apic::end_of_interrupt();
}

extern "x86-interrupt" fn spurious_handler(_stack_frame: InterruptStackFrame) {}

extern "x86-interrupt" fn breakpoint_handler(stack_frame: InterruptStackFrame) {
    serial_println!("[IDT] Breakpoint OK em RIP={:#x}", stack_frame.instruction_pointer.as_u64());
}

fn handle_exception(name: &str, stack_frame: &InterruptStackFrame, code: u64, sig: i64) {
    let from_user = (stack_frame.code_segment.0 & 3) == 3;
    serial_println!(
        "[IDT] {} (ring={}) | codigo={:#x} | RIP={:#x}",
        name, if from_user { 3 } else { 0 }, code, stack_frame.instruction_pointer.as_u64()
    );
    if from_user {
        syscall::exit_usermode(sig);
    }
    loop { x86_64::instructions::hlt(); }
}

extern "x86-interrupt" fn divide_error_handler(sf: InterruptStackFrame) {
    handle_exception("DIVIDE ERROR (#DE)", &sf, 0, -8);
}

extern "x86-interrupt" fn invalid_opcode_handler(sf: InterruptStackFrame) {
    handle_exception("INVALID OPCODE (#UD)", &sf, 0, -4);
}

extern "x86-interrupt" fn device_not_avail_handler(sf: InterruptStackFrame) {
    handle_exception("DEVICE NOT AVAILABLE (#NM)", &sf, 0, -4);
}

extern "x86-interrupt" fn seg_not_present_handler(sf: InterruptStackFrame, code: u64) {
    handle_exception("SEGMENT NOT PRESENT (#NP)", &sf, code, -11);
}

extern "x86-interrupt" fn stack_seg_handler(sf: InterruptStackFrame, code: u64) {
    handle_exception("STACK SEGMENT FAULT (#SS)", &sf, code, -11);
}

extern "x86-interrupt" fn simd_fp_handler(sf: InterruptStackFrame) {
    handle_exception("SIMD FP EXCEPTION (#XM)", &sf, 0, -8);
}

extern "x86-interrupt" fn gpf_handler(sf: InterruptStackFrame, code: u64) {
    handle_exception("GENERAL PROTECTION FAULT (#GP)", &sf, code, -11);
}

extern "x86-interrupt" fn page_fault_handler(sf: InterruptStackFrame, error_code: PageFaultErrorCode) {
    use x86_64::registers::control::Cr2;
    let from_user = (sf.code_segment.0 & 3) == 3;
    serial_println!(
        "[IDT] PAGE FAULT (ring={}) em {:?} | erro={:?} | RIP={:#x}",
        if from_user { 3 } else { 0 }, Cr2::read(), error_code, sf.instruction_pointer.as_u64()
    );
    if from_user {
        syscall::exit_usermode(-11);
    }
    loop { x86_64::instructions::hlt(); }
}

extern "x86-interrupt" fn double_fault_handler(sf: InterruptStackFrame, _code: u64) -> ! {
    serial_println!("[IDT] DOUBLE FAULT | RIP={:#x}", sf.instruction_pointer.as_u64());
    loop { x86_64::instructions::hlt(); }
}
