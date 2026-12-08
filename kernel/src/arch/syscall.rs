use core::arch::global_asm;
use x86_64::VirtAddr;
use x86_64::registers::model_specific::{Efer, EferFlags, LStar, SFMask, Star};
use x86_64::registers::rflags::RFlags;

use crate::arch::gdt;
use crate::serial_println;
use crate::subsystems::{linux, windows};

#[repr(C, align(16))]
struct SyscallStack([u8; 4096 * 16]);

static mut SYSCALL_STACK: SyscallStack = SyscallStack([0; 4096 * 16]);

#[unsafe(no_mangle)]
static mut SYSCALL_KERNEL_RSP: u64 = 0;

#[unsafe(no_mangle)]
static mut SAVED_USER_RSP: u64 = 0;

#[unsafe(no_mangle)]
static mut RETURN_KERNEL_RSP: u64 = 0;

#[repr(C)]
pub struct SyscallRegs {
    pub rax: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub r10: u64,
    pub r8: u64,
    pub r9: u64,
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub rbp: u64,
    pub rbx: u64,
    pub r11: u64,
    pub rcx: u64,
    pub user_rsp: u64,
}

global_asm!(
    r#"
.global yasmin_enter_usermode
yasmin_enter_usermode:
    // rdi = entry_rip, rsi = user_rsp
    push rbx
    push rbp
    push r12
    push r13
    push r14
    push r15
    mov [rip + RETURN_KERNEL_RSP], rsp

    // Transicao oficial AMD64 Ring 0 -> Ring 3 via IRETQ
    // SS = 0x1B (User Data), CS = 0x23 (User Code), RFLAGS = 0x202 (IF=1)
    push 0x1B
    push rsi
    push 0x202
    push 0x23
    push rdi
    iretq

.global yasmin_exit_usermode
yasmin_exit_usermode:
    // rdi = exit_code -> retorna direto para o chamador de yasmin_enter_usermode!
    cli
    mov rax, rdi
    mov rsp, [rip + RETURN_KERNEL_RSP]
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    sti
    ret

.global yasmin_syscall_entry
yasmin_syscall_entry:
    // Entrada nativa da instrucao AMD64 SYSCALL (CPL 3 -> CPL 0)
    mov [rip + SAVED_USER_RSP], rsp
    mov rsp, [rip + SYSCALL_KERNEL_RSP]

    // Salva todos os 16 registradores (128 bytes -> alinhado em 16 bytes para SysV ABI!)
    push qword ptr [rip + SAVED_USER_RSP]
    push rcx
    push r11
    push rbx
    push rbp
    push r12
    push r13
    push r14
    push r15
    push r9
    push r8
    push r10
    push rdx
    push rsi
    push rdi
    push rax

    mov rdi, rsp
    call rust_syscall_handler

    add rsp, 8
    pop rdi
    pop rsi
    pop rdx
    pop r10
    pop r8
    pop r9
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    pop r11
    pop rcx
    pop rsp
    sysretq
"#
);

unsafe extern "C" {
    fn yasmin_enter_usermode(entry_rip: u64, user_rsp: u64) -> i64;
    fn yasmin_exit_usermode(exit_code: i64) -> !;
    fn yasmin_syscall_entry();
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_syscall_handler(regs: &SyscallRegs) -> i64 {
    let ret = if regs.rax >= windows::WIN32_SYSCALL_BASE {
        windows::handle_win32_call(regs)
    } else {
        linux::handle_syscall(regs)
    };
    // Garante IF=0 antes de restaurar RSP do usuario e executar SYSRETQ!
    x86_64::instructions::interrupts::disable();
    ret
}

pub fn init() {
    let sel = gdt::selectors();
    assert_eq!(sel.user_data.0, 0x1B);
    assert_eq!(sel.user_code.0, 0x23);

    let stack_top = (&raw const SYSCALL_STACK as u64) + (4096 * 16) as u64;
    unsafe {
        SYSCALL_KERNEL_RSP = stack_top;
        // Habilita SYSCALL/SYSRET no MSR EFER (bit 0 = SCE)
        Efer::update(|flags| *flags |= EferFlags::SYSTEM_CALL_EXTENSIONS);
    }

    Star::write(sel.user_code, sel.user_data, sel.kernel_code, sel.kernel_data)
        .expect("Falha ao configurar MSR STAR");
    LStar::write(VirtAddr::new(yasmin_syscall_entry as *const () as u64));
    SFMask::write(RFlags::INTERRUPT_FLAG);

    serial_println!(
        "[SYSCALL] AMD64 SYSCALL/SYSRET ativo! (Ring 3 CS={:#x} SS={:#x})",
        sel.user_code.0, sel.user_data.0
    );
}

pub unsafe fn enter_usermode(entry_rip: u64, user_rsp: u64) -> i64 {
    unsafe { yasmin_enter_usermode(entry_rip, user_rsp) }
}

pub fn exit_usermode(code: i64) -> ! {
    unsafe { yasmin_exit_usermode(code) }
}
