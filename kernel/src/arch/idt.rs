use core::arch::global_asm;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Lazy;
use x86_64::VirtAddr;
use x86_64::structures::idt::{InterruptDescriptorTable, InterruptStackFrame, PageFaultErrorCode};

use crate::arch::{apic, pic};
use crate::arch::gdt::DOUBLE_FAULT_IST_INDEX;
use crate::serial_println;

pub static TICKS: AtomicU64 = AtomicU64::new(0);
static LOGGED_PS2: AtomicBool = AtomicBool::new(false);

global_asm!(
    r#"
.global yasmin_timer_irq_entry
yasmin_timer_irq_entry:
    // Ao entrar na ISR de 64-bits (sem error code), a CPU alinhou a pilha em 16 bytes e
    // empilhou 5 qwords (40 bytes): [RIP, CS, RFLAGS, RSP, SS] -> RSP % 16 == 8.
    // Empilhando 9 registradores caller-saved (72 bytes), total = 112 bytes -> RSP % 16 == 0!
    cld
    push rax
    push rcx
    push rdx
    push rsi
    push rdi
    push r8
    push r9
    push r10
    push r11

    // CS interrompido fica em [rsp + 72 + 8] = [rsp + 80]
    mov rdi, [rsp + 80]
    call rust_timer_irq_handler

    pop r11
    pop r10
    pop r9
    pop r8
    pop rdi
    pop rsi
    pop rdx
    pop rcx
    pop rax
    iretq
"#
);

unsafe extern "C" {
    fn yasmin_timer_irq_entry();
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_timer_irq_handler(interrupted_cs: u64) {
    let now = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
    // Envia EOI ANTES de eventual troca de contexto preemptiva!
    apic::end_of_interrupt();

    // Acorda processos em sleep e aplica preempcao real quando a CPU estava em Ring 3 (CPL=3)!
    crate::sched::on_timer_tick(now, (interrupted_cs & 3) == 3);
}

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
        idt[apic::VECTOR_TIMER]
            .set_handler_addr(VirtAddr::new(yasmin_timer_irq_entry as *const () as u64));
    }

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

fn read_current_rbp() -> u64 {
    let rbp: u64;
    unsafe { core::arch::asm!("mov {}, rbp", out(reg) rbp, options(nomem, nostack)); }
    rbp
}

/// Safely walks canonical, aligned `RBP` frame pointers to capture a stack backtrace.
fn capture_backtrace(mut rbp: u64, out: &mut [u64; 12], user_mode: bool) -> usize {
    let mut count = 0usize;
    while count < out.len() {
        if rbp == 0 || (rbp & 0x7) != 0 {
            break;
        }
        let valid = if user_mode {
            crate::memory::vmm::user_range_ok(rbp, 16, false)
        } else {
            rbp >= 0xFFFF_8000_0000_0000 && rbp <= 0xFFFF_FFFF_FFFF_FFE0
        };
        if !valid {
            break;
        }
        let frame_ptr = rbp as *const u64;
        let next_rbp = unsafe { frame_ptr.read_volatile() };
        let ret_addr = unsafe { frame_ptr.add(1).read_volatile() };
        if ret_addr == 0 {
            break;
        }
        out[count] = ret_addr;
        count += 1;
        if next_rbp <= rbp {
            break;
        }
        rbp = next_rbp;
    }
    count
}

fn format_and_queue_crash_dump(name: &str, code: u64, fault_addr: u64, rip: u64, rsp: u64, bt: &[u64]) {
    let pid = crate::sched::current_pid();
    let proc_name = crate::sched::current_name();
    let mut report = alloc::format!(
        "=== YASMIN OS CRASH DUMP ===\nFault: {}\nPID: {} ({})\nErrorCode: {:#x}\nCR2: {:#x}\nRIP: {:#x}\nRSP: {:#x}\nUptime: {}s\nBacktrace ({} frames):\n",
        name, pid, proc_name, code, fault_addr, rip, rsp, uptime_seconds(), bt.len()
    );
    for (i, &addr) in bt.iter().enumerate() {
        use core::fmt::Write;
        let _ = writeln!(report, "  #{:02}: {:#018x}", i, addr);
    }
    crate::sched::enqueue_crash_dump(report);
}

fn handle_exception(name: &str, stack_frame: &InterruptStackFrame, code: u64, sig: i64) {
    let from_user = (stack_frame.code_segment.0 & 3) == 3;
    let rip = stack_frame.instruction_pointer.as_u64();
    let rsp = stack_frame.stack_pointer.as_u64();
    let mut bt = [0u64; 12];
    let bt_len = capture_backtrace(if from_user { rsp } else { read_current_rbp() }, &mut bt, from_user);
    if from_user {
        let mut insn = [0u8; 16];
        let mut n = 0usize;
        if let Some(bytes) = crate::memory::uaccess::read_bytes(rip, 16) {
            n = bytes.len().min(16);
            insn[..n].copy_from_slice(&bytes[..n]);
        }
        serial_println!(
            "[IDT] {} (ring=3) | codigo={:#x} | RIP={:#x} | RSP={:#x} | bytes={:02x?}",
            name, code, rip, rsp, &insn[..n]
        );
        format_and_queue_crash_dump(name, code, 0, rip, rsp, &bt[..bt_len]);
        // Isolamento real de falhas: encerra APENAS o processo Ring 3 infrator!
        crate::sched::fault_exit_current(name, rip, sig);
    }
    serial_println!(
        "[IDT] {} (ring=0) | codigo={:#x} | RIP={:#x} | RSP={:#x}",
        name, code, rip, rsp
    );
    for (i, &addr) in bt[..bt_len].iter().enumerate() {
        serial_println!("  [BT #{:02}] {:#018x}", i, addr);
    }
    x86_64::instructions::interrupts::disable();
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

extern "x86-interrupt" fn page_fault_handler(mut sf: InterruptStackFrame, error_code: PageFaultErrorCode) {
    use x86_64::registers::control::Cr2;
    let fault_addr = Cr2::read().map_or(0, |a| a.as_u64());
    // Copy-on-Write split on write-protection fault in user space.
    if error_code.contains(PageFaultErrorCode::PROTECTION_VIOLATION)
        && error_code.contains(PageFaultErrorCode::CAUSED_BY_WRITE)
        && crate::memory::vmm::try_handle_cow_fault(fault_addr)
    {
        return;
    }
    if !error_code.contains(PageFaultErrorCode::PROTECTION_VIOLATION)
        && fault_addr >= 0x1000
        && fault_addr < 0x0000_7FFF_FFFF_F000
        && crate::subsystems::linux::try_handle_demand_page_fault(fault_addr)
    {
        return;
    }
    let from_user = (sf.code_segment.0 & 3) == 3;
    let rip = sf.instruction_pointer.as_u64();
    let rsp = sf.stack_pointer.as_u64();
    if from_user {
        if let Some((handler, new_rsp)) = crate::subsystems::linux::build_sig_ucontext_frame(11, fault_addr, rip, rsp) {
            serial_println!(
                "[IDT] #PF->SIGSEGV (ring=3) | CR2={:#x} | RIP={:#x} | err={:?} -> handler={:#x}",
                fault_addr, rip, error_code, handler
            );
            unsafe {
                sf.as_mut().update(|frame| {
                    frame.instruction_pointer = x86_64::VirtAddr::new(handler);
                    frame.stack_pointer = x86_64::VirtAddr::new(new_rsp);
                });
            }
            return;
        }
    }
    let mut bt = [0u64; 12];
    let bt_len = capture_backtrace(if from_user { rsp } else { read_current_rbp() }, &mut bt, from_user);
    serial_println!(
        "[IDT] PAGE FAULT (ring={}) em {:#x} | erro={:#x} | RIP={:#x}",
        if from_user { 3 } else { 0 }, fault_addr, error_code.bits(), rip
    );
    if from_user {
        format_and_queue_crash_dump("PAGE FAULT (#PF)", error_code.bits(), fault_addr, rip, rsp, &bt[..bt_len]);
        crate::sched::fault_exit_current("PAGE FAULT (#PF)", rip, -11);
    }
    for (i, &addr) in bt[..bt_len].iter().enumerate() {
        serial_println!("  [BT #{:02}] {:#018x}", i, addr);
    }
    x86_64::instructions::interrupts::disable();
    loop { x86_64::instructions::hlt(); }
}

extern "x86-interrupt" fn double_fault_handler(sf: InterruptStackFrame, _code: u64) -> ! {
    serial_println!("[IDT] DOUBLE FAULT | RIP={:#x}", sf.instruction_pointer.as_u64());
    x86_64::instructions::interrupts::disable();
    loop { x86_64::instructions::hlt(); }
}
