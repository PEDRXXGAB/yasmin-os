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
const WIN_STUB_BASE: u64 = 0x0000_0000_6FFF_0000;
const WIN_STACK_BASE: u64 = 0x0000_0000_7100_0000;
const WIN_STACK_SIZE: usize = 64 * 1024;
const WIN_HEAP_START: u64 = 0x0000_0000_7200_0000;

pub const WIN32_SYSCALL_BASE: u64 = 0x0001_0000;

const OP_EXIT_PROCESS: u32 = 0x0001_0001;
const OP_GET_STD_HANDLE: u32 = 0x0001_0002;
const OP_WRITE_FILE: u32 = 0x0001_0003;
const OP_GET_CURRENT_PID: u32 = 0x0001_0004;
const OP_GET_TICK_COUNT: u32 = 0x0001_0005;
const OP_VIRTUAL_ALLOC: u32 = 0x0001_0006;
const OP_VIRTUAL_FREE: u32 = 0x0001_0007;
const OP_GET_COMPUTER_NAME: u32 = 0x0001_0008;
const OP_GET_VERSION: u32 = 0x0001_0009;
const OP_MESSAGE_BOX_A: u32 = 0x0001_000A;
// USER32.dll + GDI32.dll (Janelas Graficas Aero Reais em Ring 3!)
const OP_CREATE_WINDOW_EX_A: u32 = 0x0001_0010;
const OP_GET_MESSAGE_A: u32 = 0x0001_0011;
const OP_UPDATE_WINDOW: u32 = 0x0001_0012;
const OP_CREATE_SOLID_BRUSH: u32 = 0x0001_0013;
const OP_FILL_RECT: u32 = 0x0001_0014;
const OP_SET_TEXT_COLOR: u32 = 0x0001_0015;
const OP_TEXT_OUT_A: u32 = 0x0001_0016;
const OP_SET_PIXEL: u32 = 0x0001_0017;
const OP_RETURN_ONE: u32 = 0x0001_0018;
const OP_UNKNOWN_API: u32 = 0x0001_00FF;

static NEXT_WIN_PID: AtomicU64 = AtomicU64::new(2000);

#[derive(Clone)]
pub struct WinMessageBox {
    pub title: String,
    pub text: String,
    #[allow(dead_code)]
    pub flags: u32,
}

struct ActiveWinProc {
    pid: u64,
    heap_cursor: u64,
    allocated_pages: Vec<(u64, u64)>,
    stdout: Vec<u8>,
    resolved_imports: usize,
    message_box: Option<WinMessageBox>,
    used_gui_window: bool,
    text_color_rgb: u32,
}

static CURRENT_WIN_PROC: Mutex<Option<ActiveWinProc>> = Mutex::new(None);

pub struct WinExecResult {
    pub pid: u64,
    pub exit_code: i64,
    pub output: String,
    pub pages_used: usize,
    pub imports_resolved: usize,
    pub message_box: Option<WinMessageBox>,
    pub used_gui_window: bool,
}

fn rd_u16(b: &[u8], off: usize) -> u16 { u16::from_le_bytes([b[off], b[off + 1]]) }
fn rd_u32(b: &[u8], off: usize) -> u32 { u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }
fn rd_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off], b[off + 1], b[off + 2], b[off + 3],
        b[off + 4], b[off + 5], b[off + 6], b[off + 7],
    ])
}

fn bgr_to_rgb(bgr: u32) -> u32 {
    let r = bgr & 0xFF;
    let g = (bgr >> 8) & 0xFF;
    let b = (bgr >> 16) & 0xFF;
    (r << 16) | (g << 8) | b
}

unsafe fn read_cstr(ptr: *const u8, max_len: usize) -> String {
    let mut bytes = Vec::new();
    for i in 0..max_len {
        let c = unsafe { ptr.add(i).read() };
        if c == 0 { break; }
        bytes.push(c);
    }
    String::from_utf8_lossy(&bytes).to_string()
}

fn write_win32_stub(base: u64, slot: usize, op_id: u32) -> u64 {
    let addr = base + (slot as u64) * 16;
    let mut code = [0x90u8; 16];
    code[0] = 0x49; code[1] = 0x89; code[2] = 0xCA; // mov r10, rcx
    code[3] = 0xB8;                                 // mov eax, op_id
    code[4..8].copy_from_slice(&op_id.to_le_bytes());
    code[8] = 0x0F; code[9] = 0x05;                 // syscall
    code[10] = 0xC3;                                // ret
    unsafe { core::ptr::copy_nonoverlapping(code.as_ptr(), addr as *mut u8, 16); }
    addr
}

fn resolve_win32_op(name: &str) -> u32 {
    match name {
        "ExitProcess" => OP_EXIT_PROCESS,
        "GetStdHandle" => OP_GET_STD_HANDLE,
        "WriteFile" | "WriteConsoleA" => OP_WRITE_FILE,
        "GetCurrentProcessId" => OP_GET_CURRENT_PID,
        "GetTickCount" | "GetTickCount64" => OP_GET_TICK_COUNT,
        "VirtualAlloc" => OP_VIRTUAL_ALLOC,
        "VirtualFree" => OP_VIRTUAL_FREE,
        "GetComputerNameA" => OP_GET_COMPUTER_NAME,
        "GetVersion" => OP_GET_VERSION,
        "MessageBoxA" => OP_MESSAGE_BOX_A,
        "CreateWindowExA" => OP_CREATE_WINDOW_EX_A,
        "GetMessageA" => OP_GET_MESSAGE_A,
        "UpdateWindow" | "ReleaseDC" | "EndPaint" => OP_UPDATE_WINDOW,
        "CreateSolidBrush" => OP_CREATE_SOLID_BRUSH,
        "FillRect" => OP_FILL_RECT,
        "SetTextColor" => OP_SET_TEXT_COLOR,
        "TextOutA" => OP_TEXT_OUT_A,
        "SetPixel" => OP_SET_PIXEL,
        "ShowWindow" | "GetDC" | "BeginPaint" | "DeleteObject" | "TranslateMessage" | "DispatchMessageA" | "SetBkMode" => OP_RETURN_ONE,
        _ => OP_UNKNOWN_API,
    }
}

pub fn run_pe(name: &str, pe: &[u8]) -> Result<WinExecResult, &'static str> {
    if pe.len() < 0x80 || &pe[0..2] != b"MZ" { return Err("NAO E UM .EXE VALIDO"); }
    let e_lfanew = rd_u32(pe, 0x3C) as usize;
    if e_lfanew + 0x108 > pe.len() || &pe[e_lfanew..e_lfanew + 4] != b"PE\0\0" { return Err("CABECALHO PE INVALIDO"); }

    let coff = e_lfanew + 4;
    if rd_u16(pe, coff) != 0x8664 { return Err("SOMENTE .EXE 64 BITS SUPORTADO"); }
    let num_sections = rd_u16(pe, coff + 2) as usize;
    let opt_size = rd_u16(pe, coff + 16) as usize;

    let opt = coff + 20;
    if rd_u16(pe, opt) != 0x020B { return Err("NAO E PE32+"); }

    let entry_rva = rd_u32(pe, opt + 16) as u64;
    let image_base = rd_u64(pe, opt + 24);
    let size_of_image = rd_u32(pe, opt + 56) as usize;
    let size_of_headers = rd_u32(pe, opt + 60) as usize;
    let import_rva = rd_u32(pe, opt + 120) as u64;

    if image_base < 0x1000 || image_base + (size_of_image as u64) >= USER_ADDR_LIMIT {
        return Err("IMAGEBASE FORA DO ESPACO DE USUARIO");
    }

    let mut allocated = Vec::new();
    if !vmm::map_user_range(image_base, size_of_image, &mut allocated) {
        vmm::unmap_user_pages(&allocated);
        return Err("MEMORIA INSUFICIENTE");
    }

    let hdr_copy = size_of_headers.min(pe.len()).min(size_of_image);
    unsafe { core::ptr::copy_nonoverlapping(pe.as_ptr(), image_base as *mut u8, hdr_copy); }

    let sec_table = opt + opt_size;
    for i in 0..num_sections {
        let s = sec_table + i * 40;
        if s + 40 > pe.len() { break; }
        let virt_addr = rd_u32(pe, s + 12) as u64;
        let raw_size = rd_u32(pe, s + 16) as usize;
        let raw_ptr = rd_u32(pe, s + 20) as usize;
        if raw_size > 0 && raw_ptr + raw_size <= pe.len() && (virt_addr as usize) + raw_size <= size_of_image {
            unsafe {
                core::ptr::copy_nonoverlapping(pe.as_ptr().add(raw_ptr), (image_base + virt_addr) as *mut u8, raw_size);
            }
        }
    }

    if !vmm::map_user_range(WIN_STUB_BASE, 4096, &mut allocated) {
        vmm::unmap_user_pages(&allocated);
        return Err("FALHA STUBS WIN32");
    }
    let exit_fallback_stub = write_win32_stub(WIN_STUB_BASE, 0, OP_EXIT_PROCESS);
    let mut next_stub_slot = 1usize;
    let mut resolved_imports = 0usize;

    if import_rva != 0 && (import_rva as usize) < size_of_image {
        let mut desc_off = import_rva;
        for _ in 0..32 {
            let desc_ptr = (image_base + desc_off) as *const u32;
            let orig_first_thunk = unsafe { desc_ptr.add(0).read() } as u64;
            let name_rva = unsafe { desc_ptr.add(3).read() } as u64;
            let first_thunk = unsafe { desc_ptr.add(4).read() } as u64;
            if orig_first_thunk == 0 && name_rva == 0 && first_thunk == 0 { break; }

            let dll_name = unsafe { read_cstr((image_base + name_rva) as *const u8, 64) };
            let ilt_rva = if orig_first_thunk != 0 { orig_first_thunk } else { first_thunk };
            let iat_rva = first_thunk;

            let mut idx = 0u64;
            loop {
                let lookup = unsafe { ((image_base + ilt_rva + idx * 8) as *const u64).read() };
                if lookup == 0 { break; }
                if (lookup & (1u64 << 63)) == 0 {
                    let fn_name = unsafe { read_cstr((image_base + (lookup & 0x7FFF_FFFF) + 2) as *const u8, 64) };
                    let op = resolve_win32_op(&fn_name);
                    let stub_addr = write_win32_stub(WIN_STUB_BASE, next_stub_slot, op);
                    next_stub_slot += 1;
                    unsafe { ((image_base + iat_rva + idx * 8) as *mut u64).write(stub_addr); }
                    serial_println!("[Win32 IAT] {}!{} -> {:#x}", dll_name, fn_name, stub_addr);
                    resolved_imports += 1;
                }
                idx += 1;
                if next_stub_slot >= 250 { break; }
            }
            desc_off += 20;
        }
    }

    if !vmm::map_user_range(WIN_STACK_BASE, WIN_STACK_SIZE, &mut allocated) {
        vmm::unmap_user_pages(&allocated);
        return Err("FALHA PILHA WIN32");
    }
    let user_rsp = WIN_STACK_BASE + (WIN_STACK_SIZE as u64) - 40;
    unsafe { (user_rsp as *mut u64).write(exit_fallback_stub); }

    let entry_rip = image_base + entry_rva;
    let pid = NEXT_WIN_PID.fetch_add(1, Ordering::Relaxed) + 1;

    *CURRENT_WIN_PROC.lock() = Some(ActiveWinProc {
        pid,
        heap_cursor: WIN_HEAP_START,
        allocated_pages: allocated,
        stdout: Vec::new(),
        resolved_imports,
        message_box: None,
        used_gui_window: false,
        text_color_rgb: 0x00122436,
    });

    serial_println!("[Win32 PE64] Executando '{}' (PID={}, IAT={}) em Ring 3!", name, pid, resolved_imports);
    let exit_code = unsafe { syscall::enter_usermode(entry_rip, user_rsp) };

    let proc_state = CURRENT_WIN_PROC.lock().take();
    let (output, pages_used, imports_resolved, message_box, used_gui_window) = if let Some(p) = proc_state {
        let count = p.allocated_pages.len();
        vmm::unmap_user_pages(&p.allocated_pages);
        (String::from_utf8_lossy(&p.stdout).to_string(), count, p.resolved_imports, p.message_box, p.used_gui_window)
    } else {
        (String::new(), 0, 0, None, false)
    };

    serial_println!("[Win32 PE64] '{}' (PID={}) encerrado (exit={}, {} paginas livres).", name, pid, exit_code, pages_used);
    Ok(WinExecResult { pid, exit_code, output, pages_used, imports_resolved, message_box, used_gui_window })
}

pub fn handle_win32_call(regs: &SyscallRegs) -> i64 {
    match regs.rax as u32 {
        OP_EXIT_PROCESS => syscall::exit_usermode(regs.r10 as i32 as i64),
        OP_RETURN_ONE => 1,

        OP_GET_STD_HANDLE => match regs.r10 as i32 { -11 => 1, -12 => 2, -10 => 0, _ => -1 },

        OP_WRITE_FILE => {
            let buf_ptr = regs.rdx;
            let count = (regs.r8 as u32 as usize).min(4096);
            let written_ptr = regs.r9;
            if buf_ptr == 0 || buf_ptr + (count as u64) >= USER_ADDR_LIMIT { return 0; }
            let slice = unsafe { core::slice::from_raw_parts(buf_ptr as *const u8, count) };
            if let Some(ref mut proc) = *CURRENT_WIN_PROC.lock() {
                if proc.stdout.len() + slice.len() <= 16384 { proc.stdout.extend_from_slice(slice); }
            }
            if written_ptr != 0 && written_ptr + 4 < USER_ADDR_LIMIT {
                unsafe { (written_ptr as *mut u32).write(count as u32); }
            }
            1
        }

        OP_GET_CURRENT_PID => CURRENT_WIN_PROC.lock().as_ref().map_or(2000, |p| p.pid as i64),
        OP_GET_TICK_COUNT => (idt::ticks() * 10) as i64,

        OP_VIRTUAL_ALLOC => {
            let size = (regs.rdx as usize).max(4096).min(1024 * 1024);
            let mut guard = CURRENT_WIN_PROC.lock();
            let Some(proc) = guard.as_mut() else { return 0; };
            let addr = proc.heap_cursor;
            if vmm::map_user_range(addr, size, &mut proc.allocated_pages) {
                proc.heap_cursor = (addr + size as u64 + 0xFFF) & !0xFFF;
                addr as i64
            } else { 0 }
        }

        OP_VIRTUAL_FREE => 1,

        OP_GET_COMPUTER_NAME => {
            let dst = regs.r10;
            let len_ptr = regs.rdx;
            let name = b"YASMIN-PC\0";
            if dst != 0 && dst + (name.len() as u64) < USER_ADDR_LIMIT {
                unsafe { core::ptr::copy_nonoverlapping(name.as_ptr(), dst as *mut u8, name.len()); }
                if len_ptr != 0 && len_ptr + 4 < USER_ADDR_LIMIT {
                    unsafe { (len_ptr as *mut u32).write(9); }
                }
                1
            } else { 0 }
        }

        OP_GET_VERSION => 0x1772_0006,

        OP_MESSAGE_BOX_A => {
            let text_ptr = regs.rdx;
            let title_ptr = regs.r8;
            let flags = regs.r9 as u32;
            let text = if text_ptr != 0 && text_ptr + 512 < USER_ADDR_LIMIT {
                unsafe { read_cstr(text_ptr as *const u8, 512) }
            } else { String::from("(sem mensagem)") };
            let title = if title_ptr != 0 && title_ptr + 128 < USER_ADDR_LIMIT {
                unsafe { read_cstr(title_ptr as *const u8, 128) }
            } else { String::from("Mensagem Windows") };
            if let Some(ref mut proc) = *CURRENT_WIN_PROC.lock() {
                proc.message_box = Some(WinMessageBox { title, text, flags });
            }
            1
        }

        // USER32!CreateWindowExA -> abre janela Aero Glass real no Desktop!
        OP_CREATE_WINDOW_EX_A => {
            let title_ptr = regs.r8;
            let title = if title_ptr != 0 && title_ptr + 128 < USER_ADDR_LIMIT {
                unsafe { read_cstr(title_ptr as *const u8, 128) }
            } else { String::from("App Windows Ring 3") };

            let (mut w, mut h) = (300usize, 370usize);
            if regs.user_rsp + 72 < USER_ADDR_LIMIT {
                let req_w = unsafe { ((regs.user_rsp + 56) as *const i32).read() };
                let req_h = unsafe { ((regs.user_rsp + 64) as *const i32).read() };
                if req_w > 120 && req_w < 800 { w = req_w as usize; }
                if req_h > 100 && req_h < 600 { h = req_h as usize; }
            }

            if let Some(ref mut proc) = *CURRENT_WIN_PROC.lock() {
                proc.used_gui_window = true;
            }
            if app_host::open_window(&title, w, h) { 1 } else { 0 }
        }

        // USER32!GetMessageA(&msg, hwnd, 0, 0) -> bombeia o Desktop Vista e entrega cliques/teclas ao .EXE!
        OP_GET_MESSAGE_A => {
            let msg_ptr = regs.r10;
            if msg_ptr == 0 || msg_ptr + 48 >= USER_ADDR_LIMIT { return 0; }
            let ev = app_host::pump_event();
            let (msg_id, wparam, lparam, ret) = match ev {
                AppEvent::Quit => (0x0012u32, 0u64, 0u64, 0i64), // WM_QUIT
                AppEvent::MouseDown { x, y } => (0x0201u32, 1u64, ((y as u64) << 16) | (x as u64), 1i64), // WM_LBUTTONDOWN
                AppEvent::MouseMove { x, y, left_down } => (0x0200u32, if left_down { 1 } else { 0 }, ((y as u64) << 16) | (x as u64), 1i64),
                AppEvent::KeyChar(c) => (0x0102u32, c as u64, 0u64, 1i64), // WM_CHAR
            };
            unsafe {
                let p = msg_ptr as *mut u8;
                core::ptr::write_bytes(p, 0, 48);
                (p as *mut u64).write(1);              // hwnd = 1
                (p.add(8) as *mut u32).write(msg_id);  // message
                (p.add(16) as *mut u64).write(wparam); // wParam
                (p.add(24) as *mut u64).write(lparam); // lParam
            }
            ret
        }

        OP_UPDATE_WINDOW => {
            app_host::present();
            1
        }

        OP_CREATE_SOLID_BRUSH => (0x5500_0000u64 | (regs.r10 & 0x00FF_FFFF)) as i64,

        OP_FILL_RECT => {
            let rc_ptr = regs.rdx;
            let brush = regs.r8 as u32;
            if rc_ptr == 0 || rc_ptr + 16 >= USER_ADDR_LIMIT { return 0; }
            let (l, t, r, b) = unsafe {
                let p = rc_ptr as *const i32;
                (p.add(0).read(), p.add(1).read(), p.add(2).read(), p.add(3).read())
            };
            let rgb = bgr_to_rgb(brush & 0x00FF_FFFF);
            app_host::fill_rect(l, t, r - l, b - t, rgb);
            1
        }

        OP_SET_TEXT_COLOR => {
            let rgb = bgr_to_rgb(regs.rdx as u32);
            if let Some(ref mut proc) = *CURRENT_WIN_PROC.lock() {
                proc.text_color_rgb = rgb;
            }
            0
        }

        OP_TEXT_OUT_A => {
            let x = regs.rdx as i32;
            let y = regs.r8 as i32;
            let s_ptr = regs.r9;
            let len = if regs.user_rsp + 48 < USER_ADDR_LIMIT {
                (unsafe { ((regs.user_rsp + 40) as *const i32).read() }).clamp(0, 128) as usize
            } else { 0 };
            if s_ptr == 0 || len == 0 || s_ptr + (len as u64) >= USER_ADDR_LIMIT { return 0; }
            let slice = unsafe { core::slice::from_raw_parts(s_ptr as *const u8, len) };
            let txt = String::from_utf8_lossy(slice);
            let rgb = CURRENT_WIN_PROC.lock().as_ref().map_or(0x00102030, |p| p.text_color_rgb);
            app_host::draw_text(x, y, &txt, 18, rgb);
            1
        }

        OP_SET_PIXEL => {
            app_host::put_pixel(regs.rdx as i32, regs.r8 as i32, bgr_to_rgb(regs.r9 as u32));
            1
        }

        _ => {
            serial_println!("[Win32] API nao mapeada (op={:#x})", regs.rax);
            0
        }
    }
}

pub fn format_exec_report(name: &str, res: &WinExecResult) -> String {
    format!(
        "=== SUBSISTEMA WINDOWS PE64 (RING 3) ===\nExecutavel: {}  |  PID: {}  |  Exit: {}\nIAT Win32: {} funcoes  |  {} paginas liberadas\n----------------------------------------\n{}",
        name, res.pid, res.exit_code, res.imports_resolved, res.pages_used, res.output
    )
}
