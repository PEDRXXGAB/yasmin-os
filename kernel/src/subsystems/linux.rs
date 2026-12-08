use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use spin::Mutex;

use crate::arch::idt;
use crate::arch::syscall::{self, SyscallRegs};
use crate::gui::app_host::{self, AppEvent};
use crate::memory::vmm;
use crate::serial_println;

const USER_ADDR_LIMIT: u64 = 0x0000_7FFF_FFFF_F000;
const USER_STACK_BASE: u64 = 0x0000_0000_7000_0000;
const USER_STACK_SIZE: usize = 64 * 1024; // 64 KB de pilha em Ring 3

static NEXT_PID: AtomicU64 = AtomicU64::new(1000);

struct ActiveProcess {
    pid: u64,
    brk: u64,
    allocated_pages: Vec<(u64, u64)>,
    stdout: Vec<u8>,
    used_gui_window: bool,
}

static CURRENT_PROC: Mutex<Option<ActiveProcess>> = Mutex::new(None);

pub struct ExecResult {
    pub pid: u64,
    pub exit_code: i64,
    pub output: String,
    pub pages_used: usize,
    pub used_gui_window: bool,
}

fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn rd_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off], b[off + 1], b[off + 2], b[off + 3],
        b[off + 4], b[off + 5], b[off + 6], b[off + 7],
    ])
}

fn write_cstr(dst: *mut u8, max_len: usize, s: &str) {
    let bytes = s.as_bytes();
    let n = bytes.len().min(max_len.saturating_sub(1));
    unsafe {
        core::ptr::write_bytes(dst, 0, max_len);
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, n);
    }
}

/// Carrega e executa um binario ELF64 real do Linux AMD64 em Ring 3 (CPL=3)!
pub fn run_elf(name: &str, elf: &[u8]) -> Result<ExecResult, &'static str> {
    if elf.len() < 64 || &elf[0..4] != b"\x7FELF" {
        return Err("NAO E UM EXECUTAVEL ELF VALIDO");
    }
    if elf[4] != 2 || elf[5] != 1 {
        return Err("SOMENTE ELF 64-BIT LITTLE-ENDIAN SUPORTADO");
    }
    let e_machine = rd_u16(elf, 18);
    if e_machine != 62 {
        return Err("ARQUITETURA DIFERENTE DE AMD64 (X86_64)");
    }

    let e_type = rd_u16(elf, 16);
    let base_bias: u64 = if e_type == 3 { 0x0040_0000 } else { 0 }; // Suporta ET_EXEC e ET_DYN (PIE)
    let entry_rip = rd_u64(elf, 24) + base_bias;
    let phoff = rd_u64(elf, 32) as usize;
    let phentsize = rd_u16(elf, 54) as usize;
    let phnum = rd_u16(elf, 56) as usize;

    let mut allocated = Vec::new();
    let mut highest_end = 0x0040_0000u64;
    let mut loaded_segments = 0usize;

    for i in 0..phnum {
        let off = phoff + i * phentsize;
        if off + 56 > elf.len() {
            vmm::unmap_user_pages(&allocated);
            return Err("CABECALHO DE PROGRAMA ELF TRUNCADO");
        }
        let p_type = rd_u32(elf, off);
        if p_type != 1 {
            continue; // Ignora segmentos que nao sao PT_LOAD
        }

        let p_offset = rd_u64(elf, off + 8) as usize;
        let p_vaddr = rd_u64(elf, off + 16) + base_bias;
        let p_filesz = rd_u64(elf, off + 32) as usize;
        let p_memsz = rd_u64(elf, off + 40) as usize;

        if p_vaddr < 0x1000 || p_vaddr + (p_memsz as u64) >= USER_ADDR_LIMIT {
            vmm::unmap_user_pages(&allocated);
            return Err("ENDERECO VIRTUAL FORA DO ESPACO DE USUARIO");
        }
        if p_offset + p_filesz > elf.len() {
            vmm::unmap_user_pages(&allocated);
            return Err("SEGMENTO ELF FORA DO ARQUIVO");
        }

        if !vmm::map_user_range(p_vaddr, p_memsz, &mut allocated) {
            vmm::unmap_user_pages(&allocated);
            return Err("MEMORIA INSUFICIENTE PARA MAPEAR ELF");
        }

        unsafe {
            core::ptr::copy_nonoverlapping(elf.as_ptr().add(p_offset), p_vaddr as *mut u8, p_filesz);
        }

        let seg_end = (p_vaddr + (p_memsz as u64) + 0xFFF) & !0xFFF;
        if seg_end > highest_end {
            highest_end = seg_end;
        }
        loaded_segments += 1;
    }

    if loaded_segments == 0 {
        vmm::unmap_user_pages(&allocated);
        return Err("ELF SEM SEGMENTOS CARREGAVEIS (PT_LOAD)");
    }

    // Mapeia 64 KB de pilha em Ring 3
    if !vmm::map_user_range(USER_STACK_BASE, USER_STACK_SIZE, &mut allocated) {
        vmm::unmap_user_pages(&allocated);
        return Err("FALHA AO ALOCAR PILHA DE USUARIO");
    }

    // Pilha inicial Linux x86_64 ABI: [argc=0, argv=NULL, envp=NULL] alinhada em 16 bytes
    let user_rsp = USER_STACK_BASE + (USER_STACK_SIZE as u64) - 32;
    unsafe {
        let sp = user_rsp as *mut u64;
        sp.add(0).write(0); // argc = 0
        sp.add(1).write(0); // argv terminator
        sp.add(2).write(0); // envp terminator
        sp.add(3).write(0);
    }

    let pid = NEXT_PID.fetch_add(1, Ordering::Relaxed) + 1;
    let initial_brk = highest_end + 0x1000;

    *CURRENT_PROC.lock() = Some(ActiveProcess {
        pid,
        brk: initial_brk,
        allocated_pages: allocated,
        stdout: Vec::new(),
        used_gui_window: false,
    });

    serial_println!(
        "[Linux ABI] Executando '{}' (PID={}, RIP={:#x}, RSP={:#x}, BRK={:#x}) em Ring 3!",
        name, pid, entry_rip, user_rsp, initial_brk
    );

    // ENTRA EM RING 3 (CPL=3) E AGUARDA SYS_EXIT / SYS_EXIT_GROUP!
    let exit_code = unsafe { syscall::enter_usermode(entry_rip, user_rsp) };

    // Recupera saida capturada e libera 100% da memoria fisica do processo!
    let proc_state = CURRENT_PROC.lock().take();
    let (output, pages_used, used_gui_window) = if let Some(p) = proc_state {
        let count = p.allocated_pages.len();
        vmm::unmap_user_pages(&p.allocated_pages);
        let text = String::from_utf8_lossy(&p.stdout).to_string();
        (text, count, p.used_gui_window)
    } else {
        (String::new(), 0, false)
    };

    serial_println!(
        "[Linux ABI] '{}' (PID={}) finalizou com codigo {} ({} paginas liberadas).",
        name, pid, exit_code, pages_used
    );

    Ok(ExecResult {
        pid,
        exit_code,
        output,
        pages_used,
        used_gui_window,
    })
}

/// Dispatcher oficial de chamadas de sistema Linux x86_64!
pub fn handle_syscall(regs: &SyscallRegs) -> i64 {
    match regs.rax {
        // SYS_write(fd, buf, count)
        1 => {
            let fd = regs.rdi;
            let buf_ptr = regs.rsi;
            let count = (regs.rdx as usize).min(4096);
            if (fd != 1 && fd != 2) || buf_ptr == 0 || buf_ptr + (count as u64) >= USER_ADDR_LIMIT {
                return -14; // -EFAULT
            }
            let slice = unsafe { core::slice::from_raw_parts(buf_ptr as *const u8, count) };
            if let Some(ref mut proc) = *CURRENT_PROC.lock() {
                if proc.stdout.len() + slice.len() <= 16384 {
                    proc.stdout.extend_from_slice(slice);
                }
            }
            if let Ok(s) = core::str::from_utf8(slice) {
                serial_println!("[PID stdout] {}", s.trim_end());
            }
            count as i64
        }

        // SYS_brk(addr) -> alocacao dinamica de heap de programas Linux!
        12 => {
            let req = regs.rdi;
            let mut guard = CURRENT_PROC.lock();
            let Some(proc) = guard.as_mut() else { return -12; };
            if req == 0 || req <= proc.brk {
                return proc.brk as i64;
            }
            if req >= USER_STACK_BASE - 0x10_0000 {
                return proc.brk as i64;
            }
            let grow = (req - proc.brk) as usize;
            if vmm::map_user_range(proc.brk, grow, &mut proc.allocated_pages) {
                proc.brk = (req + 0xFFF) & !0xFFF;
            }
            proc.brk as i64
        }

        // SYS_getpid()
        39 => {
            CURRENT_PROC.lock().as_ref().map_or(1, |p| p.pid as i64)
        }

        // SYS_exit(code) e SYS_exit_group(code)
        60 | 231 => {
            syscall::exit_usermode(regs.rdi as i64);
        }

        // SYS_uname(struct utsname *buf)
        63 => {
            let ptr = regs.rdi;
            if ptr == 0 || ptr + 390 >= USER_ADDR_LIMIT {
                return -14;
            }
            let base = ptr as *mut u8;
            write_cstr(base, 65, "Yasmin OS (Subsistema Linux)");
            write_cstr(unsafe { base.add(65) }, 65, "yasmin-pc");
            write_cstr(unsafe { base.add(130) }, 65, "0.5.0-rust-amd64");
            write_cstr(unsafe { base.add(195) }, 65, "#1 Kernel Hibrido Independente");
            write_cstr(unsafe { base.add(260) }, 65, "x86_64");
            write_cstr(unsafe { base.add(325) }, 65, "local");
            0
        }

        // SYS_arch_prctl(code, addr)
        158 => 0,

        // SYS_clock_gettime(clk_id, struct timespec *tp)
        228 => {
            let ptr = regs.rsi;
            if ptr == 0 || ptr + 16 >= USER_ADDR_LIMIT {
                return -14;
            }
            let ticks = idt::ticks();
            let secs = (ticks / 100) as i64;
            let nsecs = ((ticks % 100) * 10_000_000) as i64;
            unsafe {
                let tp = ptr as *mut i64;
                tp.add(0).write(secs);
                tp.add(1).write(nsecs);
            }
            0
        }

        // Syscalls Graficas Yasmin para Apps Linux (.ELF) em Ring 3 (500..504)!
        500 => {
            // yasmin_win_open(title_ptr, width, height)
            let ptr = regs.rdi;
            let w = regs.rsi as usize;
            let h = regs.rdx as usize;
            let mut bytes = Vec::new();
            if ptr != 0 && ptr + 128 < USER_ADDR_LIMIT {
                for i in 0..128usize {
                    let c = unsafe { (ptr as *const u8).add(i).read() };
                    if c == 0 { break; }
                    bytes.push(c);
                }
            }
            let title = String::from_utf8_lossy(&bytes);
            if let Some(ref mut proc) = *CURRENT_PROC.lock() { proc.used_gui_window = true; }
            if app_host::open_window(&title, w, h) { 1 } else { 0 }
        }
        501 => {
            // yasmin_win_rect(x, y, w, h, rgb)
            app_host::fill_rect(regs.rdi as i32, regs.rsi as i32, regs.rdx as i32, regs.r10 as i32, regs.r8 as u32);
            0
        }
        502 => {
            // yasmin_win_text(x, y, str_ptr, px, rgb)
            let ptr = regs.rdx;
            let mut bytes = Vec::new();
            if ptr != 0 && ptr + 128 < USER_ADDR_LIMIT {
                for i in 0..128usize {
                    let c = unsafe { (ptr as *const u8).add(i).read() };
                    if c == 0 { break; }
                    bytes.push(c);
                }
            }
            let s = String::from_utf8_lossy(&bytes);
            app_host::draw_text(regs.rdi as i32, regs.rsi as i32, &s, (regs.r10 as u16).clamp(10, 32), regs.r8 as u32);
            0
        }
        503 => {
            // yasmin_win_present()
            app_host::present();
            0
        }
        504 => {
            // yasmin_win_wait_event(out_u32_3_ptr) -> [type, x, y]
            let out = regs.rdi;
            if out == 0 || out + 12 >= USER_ADDR_LIMIT { return -14; }
            let ev = app_host::pump_event();
            let (ty, x, y) = match ev {
                AppEvent::Quit => (0u32, 0u32, 0u32),
                AppEvent::MouseDown { x, y } => (1u32, x as u32, y as u32),
                AppEvent::MouseMove { x, y, .. } => (2u32, x as u32, y as u32),
                AppEvent::KeyChar(c) => (3u32, c as u32, 0u32),
            };
            unsafe {
                let p = out as *mut u32;
                p.add(0).write(ty);
                p.add(1).write(x);
                p.add(2).write(y);
            }
            ty as i64
        }

        other => {
            serial_println!("[Linux ABI] Syscall {} ainda nao implementada (retornando -ENOSYS)", other);
            -38 // -ENOSYS
        }
    }
}

pub fn format_exec_report(name: &str, res: &ExecResult) -> String {
    format!(
        "=== SUBSISTEMA LINUX ELF64 (RING 3) ===\nPrograma: {}  |  PID: {}  |  Exit: {}\nMemoria isolada: {} paginas (liberadas ao sair)\n---------------------------------------\n{}",
        name, res.pid, res.exit_code, res.pages_used, res.output
    )
}
