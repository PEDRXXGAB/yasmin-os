use core::arch::global_asm;
use core::cell::UnsafeCell;
use x86_64::VirtAddr;
use x86_64::registers::model_specific::{Efer, EferFlags, LStar, SFMask, Star};
use x86_64::registers::rflags::RFlags;

use crate::arch::{gdt, smp};
use crate::serial_println;
use crate::subsystems::{linux, windows};

#[repr(C, align(16))]
struct SyscallStack(UnsafeCell<[u8; 4096 * 16]>);
unsafe impl Sync for SyscallStack {}

static SYSCALL_STACK: SyscallStack = SyscallStack(UnsafeCell::new([0; 4096 * 16]));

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
.global yasmin_syscall_entry
yasmin_syscall_entry:
    // Entrada nativa AMD64 SYSCALL (CPL 3 -> CPL 0, IF=0, DF=0).
    // SMP-safe: usa PerCpuData via IA32_KERNEL_GS_BASE (gs:[0]=kernel_rsp, gs:[8]=user_rsp_scratch).
    swapgs
    mov qword ptr gs:[8], rsp
    mov rsp, qword ptr gs:[0]
    push qword ptr gs:[8]
    // Restaura GS_BASE do usuario imediatamente para manter sched/ARCH_SET_GS/yasmin_fork_return intactos.
    swapgs

    // Salva os demais registradores na pilha de kernel EXCLUSIVA do processo atual!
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
    jmp yasmin_restore_syscall
.global yasmin_fork_return
yasmin_fork_return:
    xor eax, eax
    add rsp, 8
yasmin_restore_syscall:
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
    fn yasmin_syscall_entry();
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_syscall_handler(regs: &mut SyscallRegs) -> i64 {
    let ret = if regs.rax >= windows::WIN32_SYSCALL_BASE {
        windows::handle_win32_call(regs)
    } else {
        linux::handle_syscall(regs)
    };
    // Impede retorno nao-canonico em SYSRETQ (CVE Intel x86_64: evita #GP em Ring 0 com RSP de usuario)
    const USER_CANONICAL_LIMIT: u64 = 0x0000_8000_0000_0000;
    if regs.rcx >= USER_CANONICAL_LIMIT || regs.user_rsp >= USER_CANONICAL_LIMIT {
        serial_println!(
            "[SYSCALL] BLOQUEADO: endereco nao-canonico em SYSRETQ (rcx={:#x}, rsp={:#x})",
            regs.rcx,
            regs.user_rsp
        );
        regs.rcx = 0;
        regs.user_rsp = 0;
    }
    // Garante IF=0 antes de restaurar RSP do usuario e executar SYSRETQ!
    x86_64::instructions::interrupts::disable();
    ret
}

#[inline]
pub fn set_syscall_kernel_rsp(rsp0: u64) {
    smp::set_current_kernel_rsp(rsp0);
}

pub fn default_syscall_rsp() -> u64 {
    (SYSCALL_STACK.0.get() as u64) + (4096 * 16) as u64
}

pub fn init() {
    let sel = gdt::selectors();
    assert_eq!(sel.user_data.0, 0x1B);
    assert_eq!(sel.user_code.0, 0x23);

    smp::ensure_bsp_gs_bound();
    set_syscall_kernel_rsp(default_syscall_rsp());
    unsafe {
        Efer::update(|flags| *flags |= EferFlags::SYSTEM_CALL_EXTENSIONS);
    }

    Star::write(sel.user_code, sel.user_data, sel.kernel_code, sel.kernel_data)
        .expect("Falha ao configurar MSR STAR");
    LStar::write(VirtAddr::new(yasmin_syscall_entry as *const () as u64));
    SFMask::write(RFlags::INTERRUPT_FLAG | RFlags::DIRECTION_FLAG);

    serial_println!(
        "[SYSCALL] AMD64 SYSCALL/SYSRET SMP-safe (swapgs per-CPU) ativo! (Ring 3 CS={:#x} SS={:#x})",
        sel.user_code.0, sel.user_data.0
    );
}
