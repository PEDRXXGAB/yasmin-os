use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use x86_64::instructions::interrupts;

use crate::arch::idt;
use crate::arch::syscall::SyscallRegs;
use crate::fs::vfs::{
    self, FileHandle, O_CREAT, O_EXCL, O_RDONLY, O_RDWR, O_TRUNC, O_WRONLY, ReadPoll, WritePoll,
};
use crate::gui::app_host::{self, AppEvent};
use crate::memory::{uaccess, vmm};
use crate::net;
use crate::sched::{self, ProcKind, ReapedProc};
use crate::serial_println;

const USER_ADDR_LIMIT: u64 = 0x0000_7FFF_FFFF_F000;
const WIN_STUB_BASE: u64 = 0x0000_0000_6FFF_0000;
const WIN_STUB_SIZE: usize = 4 * 4096;
const WIN_CMDLINE_ADDR: u64 = WIN_STUB_BASE + 0x0E00;
const DYN_STUB_SLOT_START: usize = 900;
const DYN_STUB_SLOT_MAX: usize = 1024;
// Tabela isolada por processo (CR3): (cr3, next_slot, cache (op_id -> stub_addr)).
static DYN_STUB_CURSORS: spin::Mutex<Vec<(u64, usize, Vec<(u32, u64)>)>> = spin::Mutex::new(Vec::new());

fn alloc_dyn_stub_for_current(op: u32) -> Option<u64> {
    let cr3 = vmm::current_cr3();
    let mut table = DYN_STUB_CURSORS.lock();
    let entry = if let Some(pos) = table.iter().position(|(c, _, _)| *c == cr3) {
        &mut table[pos]
    } else {
        if table.len() >= 128 {
            table.remove(0);
        }
        table.push((cr3, DYN_STUB_SLOT_START, Vec::new()));
        let last = table.len() - 1;
        &mut table[last]
    };
    if let Some((_, addr)) = entry.2.iter().find(|(cached_op, _)| *cached_op == op) {
        return Some(*addr);
    }
    if entry.1 >= DYN_STUB_SLOT_MAX {
        return None;
    }
    let slot = entry.1;
    entry.1 += 1;
    let addr = write_win32_stub(WIN_STUB_BASE, slot, op);
    entry.2.push((op, addr));
    Some(addr)
}

#[inline]
fn advance_stub_slot(slot: &mut usize) {
    *slot += 1;
    // Pula 0x0E00..0x1000 onde moram WIN_CMDLINE_ADDR e o boot_stub de DllMain.
    if *slot == 220 {
        *slot = 256;
    }
}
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
const OP_SLEEP: u32 = 0x0001_000B;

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
const OP_PEEK_MESSAGE_A: u32 = 0x0001_0019;

// KERNEL32.dll VFS File & Directory APIs (v1.1!)
const OP_CREATE_FILE_A: u32 = 0x0001_0020;
const OP_READ_FILE: u32 = 0x0001_0021;
const OP_CLOSE_HANDLE: u32 = 0x0001_0022;
const OP_SET_FILE_POINTER: u32 = 0x0001_0023;
const OP_GET_FILE_SIZE: u32 = 0x0001_0024;
const OP_DELETE_FILE_A: u32 = 0x0001_0025;
const OP_CREATE_DIR_A: u32 = 0x0001_0026;
const OP_REMOVE_DIR_A: u32 = 0x0001_0027;
const OP_GET_CURRENT_DIR_A: u32 = 0x0001_0028;
const OP_SET_CURRENT_DIR_A: u32 = 0x0001_0029;
const OP_GET_COMMAND_LINE_A: u32 = 0x0001_002A;

// WS2_32.DLL (Winsock TCP/IP para .EXE em Ring 3!)
const OP_WSA_STARTUP: u32 = 0x0001_0030;
const OP_WSA_CLEANUP: u32 = 0x0001_0031;
const OP_WINSOCK_SOCKET: u32 = 0x0001_0032;
const OP_WINSOCK_CONNECT: u32 = 0x0001_0033;
const OP_WINSOCK_SEND: u32 = 0x0001_0034;
const OP_WINSOCK_RECV: u32 = 0x0001_0035;
const OP_WINSOCK_CLOSE: u32 = 0x0001_0036;
const OP_HTONS: u32 = 0x0001_0037;
const OP_INET_ADDR: u32 = 0x0001_0038;

const OP_REG_OPEN_KEY: u32 = 0x0001_0040;
const OP_REG_SET_VALUE_A: u32 = 0x0001_0041;
const OP_REG_QUERY_VALUE_A: u32 = 0x0001_0042;
const OP_REG_CLOSE_KEY: u32 = 0x0001_0043;
const OP_MESSAGE_BOX_W: u32 = 0x0001_0044;
const OP_LOAD_LIBRARY: u32 = 0x0001_0045;
const OP_GET_PROC_ADDRESS: u32 = 0x0001_0046;
const OP_CREATE_FILE_W: u32 = 0x0001_0047;
const OP_ELLIPSE: u32 = 0x0001_0048;
const OP_RECTANGLE: u32 = 0x0001_0049;
const OP_GET_WINDOW_RECT: u32 = 0x0001_004A;
const OP_GET_TEXT_EXTENT: u32 = 0x0001_004B;
const OP_REG_DELETE_VALUE: u32 = 0x0001_004C;
const OP_REG_ENUM_VALUE: u32 = 0x0001_004D;
const OP_BITBLT: u32 = 0x0001_004E;
const OP_CREATE_THREAD: u32 = 0x0001_004F;
const OP_SET_DIBITS: u32 = 0x0001_0050;
const OP_GET_ENV_VAR: u32 = 0x0001_0051;
const OP_SET_ENV_VAR: u32 = 0x0001_0052;
const OP_EXPAND_ENV: u32 = 0x0001_0053;
const OP_GET_SYSTEM_METRICS: u32 = 0x0001_0054;
const OP_GET_DEVICE_CAPS: u32 = 0x0001_0055;
const OP_GET_MODULE_FILENAME: u32 = 0x0001_0056;
const OP_GET_TEMP_PATH: u32 = 0x0001_0057;
const OP_GET_FULL_PATH: u32 = 0x0001_0058;
const OP_GET_LAST_ERROR: u32 = 0x0001_0059;
const OP_SET_LAST_ERROR: u32 = 0x0001_005A;
const OP_GET_CURRENT_THREAD_ID: u32 = 0x0001_005B;
const OP_WAIT_FOR_SINGLE_OBJECT: u32 = 0x0001_005C;
const OP_EXIT_THREAD: u32 = 0x0001_005D;
const OP_TLS_ALLOC: u32 = 0x0001_005E;
const OP_TLS_SET_VALUE: u32 = 0x0001_005F;
const OP_TLS_GET_VALUE: u32 = 0x0001_0060;
const OP_TLS_FREE: u32 = 0x0001_0061;
const OP_INIT_CRITICAL_SECTION: u32 = 0x0001_0062;
const OP_ENTER_CRITICAL_SECTION: u32 = 0x0001_0063;
const OP_LEAVE_CRITICAL_SECTION: u32 = 0x0001_0064;
const OP_DELETE_CRITICAL_SECTION: u32 = 0x0001_0065;
const OP_VIRTUAL_PROTECT: u32 = 0x0001_0066;
const OP_UNKNOWN_API: u32 = 0x0001_00FF;

const WIN_THREAD_TRAMPOLINE_ADDR: u64 = WIN_STUB_BASE + 0x0F80;
const WIN_THREAD_HANDLE_BASE: u64 = 0x4000_0000;
const WIN_ERROR_SUCCESS: u32 = 0;
const WIN_ERROR_INVALID_HANDLE: u32 = 6;
const WIN_ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const WIN_ERROR_INVALID_PARAMETER: u32 = 87;
const WIN_ERROR_NO_MORE_ITEMS: u32 = 259;
const WIN_ERROR_INVALID_ADDRESS: u32 = 487;
const WIN_ERROR_NOACCESS: u32 = 998;
const WAIT_OBJECT_0: i64 = 0;
const WAIT_TIMEOUT: i64 = 0x0000_0102;
const WAIT_FAILED: i64 = 0xFFFF_FFFF;
const TLS_OUT_OF_INDEXES: i64 = 0xFFFF_FFFF;
const TLS_MAX_SLOTS: usize = 64;

struct WinThreadObj {
    tid: u64,
    cr3: u64,
    alive: bool,
    exited: bool,
    exit_code: u32,
    handle_refs: usize,
    waiters: Vec<u64>,
}

struct WinThreadHandle {
    handle: u64,
    cr3: u64,
    tid: u64,
}

struct TlsProcessState {
    cr3: u64,
    allocated: [bool; TLS_MAX_SLOTS],
    generation: [u32; TLS_MAX_SLOTS],
}

struct TlsThreadState {
    tid: u64,
    cr3: u64,
    slots: [(u32, u64); TLS_MAX_SLOTS],
}

struct CriticalSectionObj {
    cr3: u64,
    ptr: u64,
    owner_tid: u64,
    recursion: u32,
    waiters: Vec<u64>,
}

struct WinSyncState {
    next_handle: u64,
    thread_objs: Vec<WinThreadObj>,
    thread_handles: Vec<WinThreadHandle>,
    tls_procs: Vec<TlsProcessState>,
    tls_threads: Vec<TlsThreadState>,
    crit_sections: Vec<CriticalSectionObj>,
    logged_unknown: Vec<String>,
}

impl WinSyncState {
    const fn new() -> Self {
        Self {
            next_handle: 1,
            thread_objs: Vec::new(),
            thread_handles: Vec::new(),
            tls_procs: Vec::new(),
            tls_threads: Vec::new(),
            crit_sections: Vec::new(),
            logged_unknown: Vec::new(),
        }
    }
}

static WIN_SYNC: spin::Mutex<WinSyncState> = spin::Mutex::new(WinSyncState::new());

fn log_unknown_api_once(label: &str) {
    let should_log = {
        let mut st = WIN_SYNC.lock();
        if st.logged_unknown.iter().any(|s| s == label) {
            false
        } else {
            if st.logged_unknown.len() < 128 {
                st.logged_unknown.push(String::from(label));
            }
            true
        }
    };
    if should_log {
        serial_println!("[Win32] API nao implementada (1a ocorrencia): {}", label);
    }
}

pub fn notify_thread_exit(tid: u64, exit_code: i64) {
    let waiters_to_wake = {
        let mut st = WIN_SYNC.lock();
        st.tls_threads.retain(|t| t.tid != tid);
        let mut wake = Vec::new();
        if let Some(pos) = st.thread_objs.iter().position(|o| o.tid == tid) {
            let obj = &mut st.thread_objs[pos];
            obj.alive = false;
            obj.exited = true;
            obj.exit_code = exit_code as u32;
            wake = core::mem::take(&mut obj.waiters);
            if obj.handle_refs == 0 {
                st.thread_objs.swap_remove(pos);
            }
        }
        wake
    };
    for w in waiters_to_wake {
        sched::wake_object_waiter(w);
    }
}

pub fn cleanup_win32_process(cr3: u64) {
    let waiters_to_wake = {
        let mut st = WIN_SYNC.lock();
        let mut wake = Vec::new();
        st.thread_handles.retain(|h| h.cr3 != cr3);
        st.thread_objs.retain(|o| {
            if o.cr3 == cr3 {
                wake.extend_from_slice(&o.waiters);
                false
            } else {
                true
            }
        });
        st.tls_procs.retain(|p| p.cr3 != cr3);
        st.tls_threads.retain(|t| t.cr3 != cr3);
        st.crit_sections.retain(|cs| {
            if cs.cr3 == cr3 {
                wake.extend_from_slice(&cs.waiters);
                false
            } else {
                true
            }
        });
        wake
    };
    for w in waiters_to_wake {
        sched::wake_object_waiter(w);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportStatus {
    Implemented,
    Simulated,
    Missing,
}

fn classify_win32_api(name: &str) -> ImportStatus {
    let op = resolve_win32_op(name);
    match op {
        OP_UNKNOWN_API => ImportStatus::Missing,
        OP_RETURN_ONE | OP_VIRTUAL_FREE | OP_LOAD_LIBRARY | OP_REG_OPEN_KEY | OP_REG_CLOSE_KEY => {
            ImportStatus::Simulated
        }
        OP_VIRTUAL_ALLOC if name == "HeapAlloc" => ImportStatus::Simulated,
        OP_EXIT_PROCESS if name == "PostQuitMessage" => ImportStatus::Simulated,
        OP_BITBLT | OP_GET_WINDOW_RECT | OP_GET_TEXT_EXTENT | OP_CREATE_SOLID_BRUSH => {
            ImportStatus::Simulated
        }
        _ => ImportStatus::Implemented,
    }
}

static WIN_ENV: spin::Mutex<Vec<(String, String)>> = spin::Mutex::new(Vec::new());

fn ensure_win_env(env: &mut Vec<(String, String)>) {
    if !env.is_empty() { return; }
    for (k, v) in [
        ("WINDIR", "C:\\WINDOWS"),
        ("SystemRoot", "C:\\WINDOWS"),
        ("USERPROFILE", "C:\\USERS\\PEDRO"),
        ("TEMP", "C:\\TEMP"),
        ("TMP", "C:\\TEMP"),
        ("PATH", "C:\\WINDOWS\\SYSTEM32;C:\\WINDOWS"),
        ("OS", "Windows_NT"),
        ("COMPUTERNAME", "YASMIN-PC"),
    ] {
        env.push((String::from(k), String::from(v)));
    }
}

static NEXT_WIN_PID: AtomicU64 = AtomicU64::new(2000);
static WIN_REGISTRY: spin::Mutex<Vec<(String, String)>> = spin::Mutex::new(Vec::new());

fn read_utf16_user(ptr: u64, max_chars: usize) -> Option<String> {
    if ptr == 0 { return None; }
    let mut out = String::new();
    for i in 0..max_chars {
        let b = uaccess::read_bytes(ptr + (i * 2) as u64, 2)?;
        let code = u16::from_le_bytes([b[0], b[1]]);
        if code == 0 { break; }
        if let Some(ch) = char::from_u32(code as u32) {
            out.push(ch);
        }
    }
    Some(out)
}

fn ensure_registry_loaded(reg: &mut Vec<(String, String)>) {
    if !reg.is_empty() { return; }
    reg.push((String::from("Version"), format!("Yasmin OS {} (NT 6.0 Aero)", crate::OS_VERSION)));
    reg.push((String::from("Edition"), String::from("Ultimate Aero Hybrid")));
    if crate::fs::fat32::is_mounted() {
        let root = crate::fs::fat32::root_cluster();
        if let Some(wdir) = crate::fs::fat32::find_entry(root, "WINDOWS").filter(|e| e.is_dir) {
            if let Some(rf) = crate::fs::fat32::find_entry(wdir.first_cluster, "REGISTRY.INI") {
                if let Ok(bytes) = crate::fs::fat32::read_file(&rf, 8192) {
                    if let Ok(txt) = core::str::from_utf8(&bytes) {
                        for line in txt.lines() {
                            if let Some(eq) = line.find('=') {
                                let k = line[..eq].trim();
                                let v = line[eq + 1..].trim();
                                if !k.is_empty() {
                                    if let Some(e) = reg.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(k)) {
                                        e.1 = String::from(v);
                                    } else {
                                        reg.push((String::from(k), String::from(v)));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn save_registry_disk(reg: &[(String, String)]) {
    if !crate::fs::fat32::is_mounted() { return; }
    let root = crate::fs::fat32::root_cluster();
    let wdir = match crate::fs::fat32::find_entry(root, "WINDOWS") {
        Some(e) if e.is_dir => e.first_cluster,
        _ => {
            let _ = crate::fs::fat32::create_dir(root, "WINDOWS");
            crate::fs::fat32::find_entry(root, "WINDOWS").map(|d| d.first_cluster).unwrap_or(root)
        }
    };
    let mut txt = String::from("[HKLM\\SOFTWARE\\YASMIN]\n");
    for (k, v) in reg {
        txt.push_str(k);
        txt.push('=');
        txt.push_str(v);
        txt.push('\n');
    }
    let _ = crate::fs::fat32::save_file_exact(wdir, "REGISTRY.INI", txt.as_bytes());
}

pub fn registry_list() -> Vec<String> {
    let mut reg = WIN_REGISTRY.lock();
    ensure_registry_loaded(&mut reg);
    reg.iter().map(|(k, v)| format!("HKLM\\SOFTWARE\\Yasmin\\{} = {}", k, v)).collect()
}

pub fn probe_pe(name: &str, pe: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if pe.len() < 0x80 || &pe[0..2] != b"MZ" {
        out.push(format!("[winprobe] '{}' nao e um executavel PE valido (sem assinatura MZ).", name));
        return out;
    }
    let pe_off = rd_u32(pe, 0x3C) as usize;
    if pe_off + 24 > pe.len() || &pe[pe_off..pe_off + 4] != b"PE\0\0" {
        out.push(format!("[winprobe] '{}' cabecalho PE corrompido.", name));
        return out;
    }
    let machine = rd_u16(pe, pe_off + 4);
    let num_sec = rd_u16(pe, pe_off + 6) as usize;
    let opt_sz = rd_u16(pe, pe_off + 20) as usize;
    let opt_off = pe_off + 24;
    let magic = if opt_off + 2 <= pe.len() { rd_u16(pe, opt_off) } else { 0 };
    let arch = match (machine, magic) {
        (0x8664, 0x020B) => "x86_64 (PE32+ 64-bit - COMPATIVEIS!)",
        (0x014C, 0x010B) => "x86 (PE32 32-bit - requer WoW64)",
        _ => "Outra arquitetura",
    };
    let subsys = if opt_off + 70 <= pe.len() {
        match rd_u16(pe, opt_off + 68) {
            2 => "Windows GUI",
            3 => "Windows Console",
            _ => "Outro",
        }
    } else {
        "Desconhecido"
    };
    out.push(format!("=== winprobe: {} ({} KB) ===", name, pe.len() / 1024));
    out.push(format!("Arquitetura: {} | Subsistema: {} | Secoes: {}", arch, subsys, num_sec));

    // Import Directory RVA (PE32+ offset 120, PE32 offset 104)
    let dd_off = opt_off + if magic == 0x020B { 120 } else { 104 };
    if dd_off + 8 > pe.len() { return out; }
    let imp_rva = rd_u32(pe, dd_off) as u64;
    if imp_rva == 0 {
        out.push(String::from("Imports: Nenhuma DLL importada."));
        return out;
    }

    let sec_off = opt_off + opt_sz;
    let rva_to_off = |rva: u64| -> Option<usize> {
        for s in 0..num_sec {
            let so = sec_off + s * 40;
            if so + 40 > pe.len() { break; }
            let vsz = rd_u32(pe, so + 8) as u64;
            let va = rd_u32(pe, so + 12) as u64;
            let rsz = rd_u32(pe, so + 16) as u64;
            let raw = rd_u32(pe, so + 20) as u64;
            let span = vsz.max(rsz);
            if rva >= va && rva < va + span {
                return Some((raw + (rva - va)) as usize);
            }
        }
        None
    };

    let mut implemented = 0usize;
    let mut simulated = 0usize;
    let mut missing = 0usize;
    let mut external = 0usize;
    let mut dlls = Vec::new();
    let mut details = Vec::new();
    let Some(mut imp_off) = rva_to_off(imp_rva) else { return out; };
    while imp_off + 20 <= pe.len() {
        let orig_thunk = rd_u32(pe, imp_off) as u64;
        let name_rva = rd_u32(pe, imp_off + 12) as u64;
        let first_thunk = rd_u32(pe, imp_off + 16) as u64;
        if name_rva == 0 { break; }
        let dname = if let Some(no) = rva_to_off(name_rva) {
            let end = pe[no..].iter().position(|&b| b == 0).unwrap_or(0).min(64);
            String::from_utf8_lossy(&pe[no..no + end]).to_string()
        } else {
            String::from("(dll?)")
        };
        let is_builtin = is_builtin_win32_dll(&dname);
        dlls.push(if is_builtin { dname.clone() } else { format!("{}[ext]", dname) });
        let thunk_rva = if orig_thunk != 0 { orig_thunk } else { first_thunk };
        if let Some(mut to) = rva_to_off(thunk_rva) {
            let stride = if magic == 0x020B { 8 } else { 4 };
            while to + stride <= pe.len() {
                let val = if stride == 8 { rd_u64(pe, to) } else { rd_u32(pe, to) as u64 };
                if val == 0 { break; }
                let is_ord = if stride == 8 { (val >> 63) != 0 } else { (val >> 31) != 0 };
                if !is_builtin {
                    external += 1;
                    if details.len() < 24 {
                        if is_ord {
                            details.push(format!("  [EXT] {}!#{}", dname, val & 0xFFFF));
                        } else if let Some(ho) = rva_to_off((val & 0x7FFF_FFFF) + 2) {
                            let end = pe[ho..].iter().position(|&b| b == 0).unwrap_or(0).min(64);
                            let fname = core::str::from_utf8(&pe[ho..ho + end]).unwrap_or("?");
                            details.push(format!("  [EXT] {}!{}", dname, fname));
                        }
                    }
                } else if is_ord {
                    missing += 1;
                    if details.len() < 24 {
                        details.push(format!("  [AUS] {}!#{} (ordinal)", dname, val & 0xFFFF));
                    }
                } else if let Some(ho) = rva_to_off((val & 0x7FFF_FFFF) + 2) {
                    let end = pe[ho..].iter().position(|&b| b == 0).unwrap_or(0).min(64);
                    let fname = core::str::from_utf8(&pe[ho..ho + end]).unwrap_or("");
                    match classify_win32_api(fname) {
                        ImportStatus::Implemented => implemented += 1,
                        ImportStatus::Simulated => {
                            simulated += 1;
                            if details.len() < 24 {
                                details.push(format!("  [SIM] {}!{}", dname, fname));
                            }
                        }
                        ImportStatus::Missing => {
                            missing += 1;
                            if details.len() < 24 {
                                details.push(format!("  [AUS] {}!{}", dname, fname));
                            }
                        }
                    }
                }
                to += stride;
            }
        }
        imp_off += 20;
    }
    out.push(format!("DLLs ({}): {}", dlls.len(), dlls.join(", ")));
    out.push(format!(
        "APIs: {} impl | {} sim/parcial | {} ausentes | {} ext(verificar)",
        implemented, simulated, missing, external
    ));
    out.extend(details);
    out
}

#[derive(Clone)]
pub struct WinMessageBox {
    pub title: String,
    pub text: String,
    #[allow(dead_code)]
    pub flags: u32,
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

unsafe fn read_cstr_raw(ptr: *const u8, max_len: usize) -> String {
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
        "ReadFile" | "ReadConsoleA" => OP_READ_FILE,
        "CreateFileA" => OP_CREATE_FILE_A,
        "CreateFileW" => OP_CREATE_FILE_W,
        "LoadLibraryA" | "LoadLibraryW" | "LoadLibraryExA" | "LoadLibraryExW" => OP_LOAD_LIBRARY,
        "GetProcAddress" => OP_GET_PROC_ADDRESS,
        "RegOpenKeyExA" | "RegOpenKeyExW" | "RegCreateKeyExA" | "RegCreateKeyExW" => OP_REG_OPEN_KEY,
        "RegSetValueExA" | "RegSetValueExW" => OP_REG_SET_VALUE_A,
        "RegQueryValueExA" | "RegQueryValueExW" => OP_REG_QUERY_VALUE_A,
        "RegCloseKey" => OP_REG_CLOSE_KEY,
        "MessageBoxA" => OP_MESSAGE_BOX_A,
        "MessageBoxW" => OP_MESSAGE_BOX_W,
        "CloseHandle" => OP_CLOSE_HANDLE,
        "SetFilePointer" => OP_SET_FILE_POINTER,
        "GetFileSize" => OP_GET_FILE_SIZE,
        "DeleteFileA" => OP_DELETE_FILE_A,
        "CreateDirectoryA" => OP_CREATE_DIR_A,
        "RemoveDirectoryA" => OP_REMOVE_DIR_A,
        "GetCurrentDirectoryA" => OP_GET_CURRENT_DIR_A,
        "SetCurrentDirectoryA" => OP_SET_CURRENT_DIR_A,
        "GetCommandLineA" => OP_GET_COMMAND_LINE_A,
        "GetCurrentProcessId" => OP_GET_CURRENT_PID,
        "GetTickCount" | "GetTickCount64" => OP_GET_TICK_COUNT,
        "VirtualAlloc" => OP_VIRTUAL_ALLOC,
        "VirtualFree" => OP_VIRTUAL_FREE,
        "GetComputerNameA" => OP_GET_COMPUTER_NAME,
        "GetVersion" => OP_GET_VERSION,
        "Sleep" => OP_SLEEP,
        "CreateWindowExA" => OP_CREATE_WINDOW_EX_A,
        "GetMessageA" => OP_GET_MESSAGE_A,
        "PeekMessageA" => OP_PEEK_MESSAGE_A,
        "UpdateWindow" | "ReleaseDC" | "EndPaint" | "FlushFileBuffers" => OP_UPDATE_WINDOW,
        "CreateSolidBrush" => OP_CREATE_SOLID_BRUSH,
        "FillRect" => OP_FILL_RECT,
        "SetTextColor" => OP_SET_TEXT_COLOR,
        "TextOutA" => OP_TEXT_OUT_A,
        "SetPixel" => OP_SET_PIXEL,
        "Ellipse" => OP_ELLIPSE,
        "Rectangle" => OP_RECTANGLE,
        "GetWindowRect" => OP_GET_WINDOW_RECT,
        "GetTextExtentPoint32A" | "GetTextExtentPoint32W" => OP_GET_TEXT_EXTENT,
        "MoveWindow" | "CreateCompatibleDC" | "CreateCompatibleBitmap" | "SelectObject"
        | "CreateFontA" | "CreateFontW" | "StretchBlt"
        | "CreateDialogParamA" | "DialogBoxParamA"
        | "ShowWindow" | "GetDC" | "BeginPaint" | "DeleteObject" | "TranslateMessage" | "DispatchMessageA"
        | "SetBkMode" | "RegisterClassA" | "RegisterClassExA" | "LoadCursorA" | "LoadIconA"
        | "GetModuleHandleA" | "GetModuleHandleW" | "GetProcessHeap" | "HeapFree"
        | "QueryPerformanceCounter" | "QueryPerformanceFrequency"
        | "PlaySoundA" | "SetTimer" | "KillTimer"
        | "CoInitialize" | "CoInitializeEx" | "CoUninitialize" => OP_RETURN_ONE,
        "InitializeCriticalSection" => OP_INIT_CRITICAL_SECTION,
        "EnterCriticalSection" => OP_ENTER_CRITICAL_SECTION,
        "LeaveCriticalSection" => OP_LEAVE_CRITICAL_SECTION,
        "DeleteCriticalSection" => OP_DELETE_CRITICAL_SECTION,
        "GetCurrentThreadId" => OP_GET_CURRENT_THREAD_ID,
        "VirtualProtect" => OP_VIRTUAL_PROTECT,
        "TlsAlloc" => OP_TLS_ALLOC,
        "TlsSetValue" => OP_TLS_SET_VALUE,
        "TlsGetValue" => OP_TLS_GET_VALUE,
        "TlsFree" => OP_TLS_FREE,
        "WaitForSingleObject" => OP_WAIT_FOR_SINGLE_OBJECT,
        "ExitThread" => OP_EXIT_THREAD,
        "HeapAlloc" => OP_VIRTUAL_ALLOC,
        "PostQuitMessage" => OP_EXIT_PROCESS,
        "BitBlt" => OP_BITBLT,
        "CreateThread" => OP_CREATE_THREAD,
        "SetDIBitsToDevice" | "CreateDIBSection" => OP_SET_DIBITS,
        "GetEnvironmentVariableA" => OP_GET_ENV_VAR,
        "SetEnvironmentVariableA" => OP_SET_ENV_VAR,
        "ExpandEnvironmentStringsA" => OP_EXPAND_ENV,
        "GetSystemMetrics" => OP_GET_SYSTEM_METRICS,
        "GetDeviceCaps" => OP_GET_DEVICE_CAPS,
        "GetModuleFileNameA" => OP_GET_MODULE_FILENAME,
        "GetTempPathA" => OP_GET_TEMP_PATH,
        "GetFullPathNameA" => OP_GET_FULL_PATH,
        "FindClose" | "SystemParametersInfoA" | "SystemParametersInfoW" => OP_RETURN_ONE,
        "RegDeleteValueA" | "RegDeleteValueW" => OP_REG_DELETE_VALUE,
        "RegEnumValueA" | "RegEnumKeyExA" => OP_REG_ENUM_VALUE,
        "GetLastError" => OP_GET_LAST_ERROR,
        "SetLastError" => OP_SET_LAST_ERROR,
        "DefWindowProcA" | "IsDebuggerPresent"
        | "GetKeyState" | "GetAsyncKeyState" => OP_UNKNOWN_API,
        "WSAStartup" => OP_WSA_STARTUP,
        "WSACleanup" => OP_WSA_CLEANUP,
        "socket" => OP_WINSOCK_SOCKET,
        "connect" => OP_WINSOCK_CONNECT,
        "send" => OP_WINSOCK_SEND,
        "recv" => OP_WINSOCK_RECV,
        "closesocket" => OP_WINSOCK_CLOSE,
        "htons" => OP_HTONS,
        "inet_addr" => OP_INET_ADDR,
        _ => OP_UNKNOWN_API,
    }
}

pub fn spawn_pe(name: &str, pe: &[u8], launched_from_shell: bool) -> Result<u64, &'static str> {
    let args = [name];
    spawn_pe_with_env(name, pe, &args, "/", None, launched_from_shell)
}

struct LoadedDll {
    name_upper: String,
    base: u64,
    size_of_image: usize,
    export_rva: u64,
    entry_rva: u64,
}

fn is_builtin_win32_dll(name: &str) -> bool {
    let u = name.to_ascii_uppercase();
    u == "KERNEL32.DLL"
        || u == "USER32.DLL"
        || u == "GDI32.DLL"
        || u == "ADVAPI32.DLL"
        || u == "WS2_32.DLL"
        || u == "MSVCRT.DLL"
        || u == "UCRTBASE.DLL"
        || u == "SHELL32.DLL"
        || u == "WINMM.DLL"
        || u == "COMCTL32.DLL"
        || u == "OLE32.DLL"
        || u == "SHLWAPI.DLL"
        || u == "NTDLL.DLL"
        || u.starts_with("API-MS-WIN-")
}

fn load_dll_bytes(cwd: &str, dll_name: &str) -> Option<Vec<u8>> {
    let candidates = [
        format!("{}/{}", cwd.trim_end_matches('/'), dll_name),
        format!("/WINDOWS/SYSTEM32/{}", dll_name),
        format!("/WINDOWS/{}", dll_name),
    ];
    for path in &candidates {
        if let Ok(h) = vfs::open(cwd, path, O_RDONLY) {
            let sz = (vfs::fstat(&h).size as usize).min(512 * 1024);
            let mut buf = alloc::vec![0u8; sz];
            if let ReadPoll::Ready(n) = vfs::poll_read(&h, &mut buf) {
                buf.truncate(n);
                if n >= 0x80 && &buf[0..2] == b"MZ" {
                    return Some(buf);
                }
            }
        }
    }
    None
}

/// Resolve uma funcao exportada por nome (ou ordinal) lendo a Export Directory de uma DLL ja mapeada!
unsafe fn find_dll_export(dll: &LoadedDll, fn_name: &str) -> Option<u64> {
    if dll.export_rva == 0 || (dll.export_rva as usize) + 40 > dll.size_of_image {
        return None;
    }
    let exp = (dll.base + dll.export_rva) as *const u32;
    let num_funcs = unsafe { exp.add(5).read() } as usize;
    let num_names = unsafe { exp.add(6).read() } as usize;
    let funcs_rva = unsafe { exp.add(7).read() } as u64;
    let names_rva = unsafe { exp.add(8).read() } as u64;
    let ords_rva = unsafe { exp.add(9).read() } as u64;

    let names_ptr = (dll.base + names_rva) as *const u32;
    let ords_ptr = (dll.base + ords_rva) as *const u16;
    let funcs_ptr = (dll.base + funcs_rva) as *const u32;

    for i in 0..num_names.min(512) {
        let nrva = unsafe { names_ptr.add(i).read() } as u64;
        if nrva == 0 || (nrva as usize) >= dll.size_of_image { continue; }
        let exp_name = unsafe { read_cstr_raw((dll.base + nrva) as *const u8, 64) };
        if exp_name == fn_name {
            let ord = unsafe { ords_ptr.add(i).read() } as usize;
            if ord < num_funcs {
                let func_rva = unsafe { funcs_ptr.add(ord).read() } as u64;
                if func_rva != 0 {
                    return Some(dll.base + func_rva);
                }
            }
        }
    }
    None
}

unsafe fn apply_pe_relocations(base: u64, preferred_base: u64, reloc_rva: u64, reloc_size: usize, size_of_image: usize) {
    let delta = base.wrapping_sub(preferred_base) as i64;
    if delta == 0 || reloc_rva == 0 || reloc_size == 0 {
        return;
    }
    let mut off = 0usize;
    while off + 8 <= reloc_size && (reloc_rva as usize) + off + 8 <= size_of_image {
        let blk = (base + reloc_rva + off as u64) as *const u32;
        let page_rva = unsafe { blk.add(0).read() } as u64;
        let blk_size = unsafe { blk.add(1).read() } as usize;
        if blk_size < 8 || off + blk_size > reloc_size {
            break;
        }
        let entries = (blk_size - 8) / 2;
        let ent_ptr = (base + reloc_rva + off as u64 + 8) as *const u16;
        for i in 0..entries {
            let entry = unsafe { ent_ptr.add(i).read() };
            let rtype = entry >> 12;
            let roff = (entry & 0x0FFF) as u64;
            if rtype == 10 {
                // IMAGE_REL_BASED_DIR64
                let target = base + page_rva + roff;
                if (page_rva + roff + 8) as usize <= size_of_image {
                    let old_val = unsafe { (target as *const u64).read() };
                    unsafe { (target as *mut u64).write((old_val as i64).wrapping_add(delta) as u64); }
                }
            }
        }
        off += blk_size;
    }
}

/// Cria um processo Windows PE32+ (.EXE) em Ring 3 com CR3 isolado, carregador dinamico de .DLLs e VFS!
pub fn spawn_pe_with_env(
    name: &str,
    pe: &[u8],
    args: &[&str],
    cwd: &str,
    stdio_override: Option<[Option<FileHandle>; 3]>,
    launched_from_shell: bool,
) -> Result<u64, &'static str> {
    if pe.len() < 0x80 || &pe[0..2] != b"MZ" { return Err("NAO E UM .EXE VALIDO"); }
    let e_lfanew = rd_u32(pe, 0x3C) as usize;
    if e_lfanew.checked_add(0x108).is_none_or(|e| e > pe.len()) || &pe[e_lfanew..e_lfanew + 4] != b"PE\0\0" { return Err("CABECALHO PE INVALIDO"); }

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

    if image_base < 0x1000 || image_base.checked_add(size_of_image as u64).is_none_or(|e| e >= USER_ADDR_LIMIT) {
        return Err("IMAGEBASE FORA DO ESPACO DE USUARIO");
    }

    let cr3_phys = vmm::create_user_cr3().ok_or("SEM RAM PARA TABELA CR3 WIN32")?;
    let mut pages_mapped = 0usize;

    let Some(img_pages) = vmm::map_user_range_in_cr3(cr3_phys, image_base, size_of_image) else {
        vmm::destroy_user_cr3(cr3_phys);
        return Err("MEMORIA INSUFICIENTE PARA IMAGEM PE32+");
    };
    pages_mapped += img_pages;

    let Some(stub_pages) = vmm::map_user_range_in_cr3(cr3_phys, WIN_STUB_BASE, WIN_STUB_SIZE) else {
        vmm::destroy_user_cr3(cr3_phys);
        return Err("FALHA STUBS WIN32");
    };
    pages_mapped += stub_pages;

    let Some(stk_pages) = vmm::map_user_range_in_cr3(cr3_phys, WIN_STACK_BASE, WIN_STACK_SIZE) else {
        vmm::destroy_user_cr3(cr3_phys);
        return Err("FALHA PILHA WIN32");
    };
    pages_mapped += stk_pages;

    // Pre-carrega eventuais DLLs externas de C:\WINDOWS\SYSTEM32 antes de entrar no CR3 isolado
    let mut dll_cache: Vec<(String, Vec<u8>)> = Vec::new();
    let user_rsp = WIN_STACK_BASE + (WIN_STACK_SIZE as u64) - 40;
    let mut resolved_imports = 0usize;
    let mut iat_logs: Vec<(String, String, u64)> = Vec::new();
    let mut loaded_dlls: Vec<LoadedDll> = Vec::new();
    let mut next_dll_base: u64 = 0x0000_0001_8000_0000;
    let cmdline = if args.is_empty() { name.to_string() } else { args.join(" ") };

    // Descobre nomes de DLLs externas importadas no .EXE (leitura segura ainda nos bytes do PE)
    // A leitura real do VFS ocorre fora do lock de interrupcoes!
    let pre_scan_dlls = |pe_bytes: &[u8], pe_sz: usize, cache: &mut Vec<(String, Vec<u8>)>| {
        if pe_bytes.len() < 0x80 { return; }
        let lfa = rd_u32(pe_bytes, 0x3C) as usize;
        if lfa + 0x108 > pe_bytes.len() { return; }
        let c = lfa + 4;
        let o = c + 20;
        let imp_rva = rd_u32(pe_bytes, o + 120) as usize;
        let nsec = rd_u16(pe_bytes, c + 2) as usize;
        let osz = rd_u16(pe_bytes, c + 16) as usize;
        let rva_to_off = |rva: usize| -> Option<usize> {
            let st = o + osz;
            for i in 0..nsec {
                let s = st + i * 40;
                if s + 40 > pe_bytes.len() { break; }
                let va = rd_u32(pe_bytes, s + 12) as usize;
                let rs = rd_u32(pe_bytes, s + 16) as usize;
                let rp = rd_u32(pe_bytes, s + 20) as usize;
                if rva >= va && rva < va + rs { return Some(rp + (rva - va)); }
            }
            None
        };
        if imp_rva != 0 && imp_rva < pe_sz {
            if let Some(mut off) = rva_to_off(imp_rva) {
                for _ in 0..16 {
                    if off + 20 > pe_bytes.len() { break; }
                    let nrva = rd_u32(pe_bytes, off + 12) as usize;
                    let ft = rd_u32(pe_bytes, off + 16) as usize;
                    if nrva == 0 && ft == 0 { break; }
                    if let Some(noff) = rva_to_off(nrva) {
                        let mut end = noff;
                        while end < pe_bytes.len() && pe_bytes[end] != 0 && end - noff < 64 { end += 1; }
                        let dname = String::from_utf8_lossy(&pe_bytes[noff..end]).to_string();
                        if !is_builtin_win32_dll(&dname) && !cache.iter().any(|(n, _)| n.eq_ignore_ascii_case(&dname)) {
                            if let Some(dbytes) = load_dll_bytes(cwd, &dname) {
                                cache.push((dname, dbytes));
                            }
                        }
                    }
                    off += 20;
                }
            }
        }
    };
    pre_scan_dlls(pe, size_of_image, &mut dll_cache);

    // Mapeia as DLLs externas no CR3 isolado do processo
    for (dname, dbytes) in &dll_cache {
        let dlfa = rd_u32(dbytes, 0x3C) as usize;
        if dlfa + 0x108 > dbytes.len() || &dbytes[dlfa..dlfa + 4] != b"PE\0\0" { continue; }
        let dc = dlfa + 4;
        let dopt = dc + 20;
        if rd_u16(dbytes, dc) != 0x8664 || rd_u16(dbytes, dopt) != 0x020B { continue; }
        let d_size = rd_u32(dbytes, dopt + 56) as usize;
        let d_entry = rd_u32(dbytes, dopt + 16) as u64;
        let d_exp = rd_u32(dbytes, dopt + 112) as u64;
        if let Some(added) = vmm::map_user_range_in_cr3(cr3_phys, next_dll_base, d_size) {
            pages_mapped += added;
            loaded_dlls.push(LoadedDll {
                name_upper: dname.to_ascii_uppercase(),
                base: next_dll_base,
                size_of_image: d_size,
                export_rva: d_exp,
                entry_rva: d_entry,
            });
            next_dll_base = (next_dll_base + (d_size as u64) + 0xFFFF) & !0xFFFF;
        }
    }

    let was_en = interrupts::are_enabled();
    interrupts::disable();
    let prev_cr3 = vmm::current_cr3();
    let mut final_entry_rip = image_base + entry_rva;
    unsafe {
        vmm::switch_cr3(cr3_phys);

        let hdr_copy = size_of_headers.min(pe.len()).min(size_of_image);
        core::ptr::copy_nonoverlapping(pe.as_ptr(), image_base as *mut u8, hdr_copy);

        let sec_table = opt + opt_size;
        for i in 0..num_sections {
            let s = sec_table + i * 40;
            if s + 40 > pe.len() { break; }
            let virt_addr = rd_u32(pe, s + 12) as u64;
            let raw_size = rd_u32(pe, s + 16) as usize;
            let raw_ptr = rd_u32(pe, s + 20) as usize;
            if raw_size > 0 && raw_ptr + raw_size <= pe.len() && (virt_addr as usize) + raw_size <= size_of_image {
                core::ptr::copy_nonoverlapping(pe.as_ptr().add(raw_ptr), (image_base + virt_addr) as *mut u8, raw_size);
            }
        }

        // Copia secoes e aplica relocacoes para cada DLL carregada em C:\WINDOWS\SYSTEM32
        let exit_fallback_stub = write_win32_stub(WIN_STUB_BASE, 0, OP_EXIT_PROCESS);
        let mut next_stub_slot = 1usize;

        for (dll_idx, dinfo) in loaded_dlls.iter().enumerate() {
            let dbytes = &dll_cache[dll_idx].1;
            let dlfa = rd_u32(dbytes, 0x3C) as usize;
            let dc = dlfa + 4;
            let dnsec = rd_u16(dbytes, dc + 2) as usize;
            let dosz = rd_u16(dbytes, dc + 16) as usize;
            let dopt = dc + 20;
            let d_pref = rd_u64(dbytes, dopt + 24);
            let d_hdr = rd_u32(dbytes, dopt + 60) as usize;
            let d_imp = rd_u32(dbytes, dopt + 120) as u64;
            let d_rel_rva = rd_u32(dbytes, dopt + 152) as u64;
            let d_rel_sz = rd_u32(dbytes, dopt + 156) as usize;

            core::ptr::copy_nonoverlapping(dbytes.as_ptr(), dinfo.base as *mut u8, d_hdr.min(dbytes.len()).min(dinfo.size_of_image));
            let dsec_tbl = dopt + dosz;
            for i in 0..dnsec {
                let s = dsec_tbl + i * 40;
                if s + 40 > dbytes.len() { break; }
                let va = rd_u32(dbytes, s + 12) as u64;
                let rsz = rd_u32(dbytes, s + 16) as usize;
                let rptr = rd_u32(dbytes, s + 20) as usize;
                if rsz > 0 && rptr + rsz <= dbytes.len() && (va as usize) + rsz <= dinfo.size_of_image {
                    core::ptr::copy_nonoverlapping(dbytes.as_ptr().add(rptr), (dinfo.base + va) as *mut u8, rsz);
                }
            }
            apply_pe_relocations(dinfo.base, d_pref, d_rel_rva, d_rel_sz, dinfo.size_of_image);

            // Resolve IAT da propria DLL (ex: se a DLL chamar KERNEL32/GDI32/USER32)
            if d_imp != 0 && (d_imp as usize) < dinfo.size_of_image {
                let mut doff = d_imp;
                for _ in 0..16 {
                    let dp = (dinfo.base + doff) as *const u32;
                    let oft = dp.add(0).read() as u64;
                    let nrva = dp.add(3).read() as u64;
                    let ft = dp.add(4).read() as u64;
                    if oft == 0 && nrva == 0 && ft == 0 { break; }
                    let ilt = if oft != 0 { oft } else { ft };
                    let mut idx = 0u64;
                    loop {
                        let lookup = ((dinfo.base + ilt + idx * 8) as *const u64).read();
                        if lookup == 0 { break; }
                        if (lookup & (1u64 << 63)) == 0 {
                            let fname = read_cstr_raw((dinfo.base + (lookup & 0x7FFF_FFFF) + 2) as *const u8, 64);
                            let op = resolve_win32_op(&fname);
                            if op == OP_UNKNOWN_API {
                                serial_println!("[Win32] API ausente em DLL: {}", fname);
                            }
                            let sa = write_win32_stub(WIN_STUB_BASE, next_stub_slot, op);
                            advance_stub_slot(&mut next_stub_slot);
                            ((dinfo.base + ft + idx * 8) as *mut u64).write(sa);
                            resolved_imports += 1;
                        }
                        idx += 1;
                        if next_stub_slot >= 896 { break; }
                    }
                    doff += 20;
                }
            }
        }

        // Grava linha de comando ANSI para GetCommandLineA() em WIN_CMDLINE_ADDR
        let cmd_b = cmdline.as_bytes();
        let clen = cmd_b.len().min(480);
        core::ptr::copy_nonoverlapping(cmd_b.as_ptr(), WIN_CMDLINE_ADDR as *mut u8, clen);
        ((WIN_CMDLINE_ADDR + clen as u64) as *mut u8).write(0);

        if import_rva != 0 && (import_rva as usize) < size_of_image {
            let mut desc_off = import_rva;
            for _ in 0..32 {
                let desc_ptr = (image_base + desc_off) as *const u32;
                let orig_first_thunk = desc_ptr.add(0).read() as u64;
                let name_rva = desc_ptr.add(3).read() as u64;
                let first_thunk = desc_ptr.add(4).read() as u64;
                if orig_first_thunk == 0 && name_rva == 0 && first_thunk == 0 { break; }

                let dll_name = read_cstr_raw((image_base + name_rva) as *const u8, 64);
                let dll_upper = dll_name.to_ascii_uppercase();
                let ext_dll = loaded_dlls.iter().find(|d| d.name_upper == dll_upper);
                let ilt_rva = if orig_first_thunk != 0 { orig_first_thunk } else { first_thunk };
                let iat_rva = first_thunk;

                let mut idx = 0u64;
                loop {
                    let lookup = ((image_base + ilt_rva + idx * 8) as *const u64).read();
                    if lookup == 0 { break; }
                    if (lookup & (1u64 << 63)) == 0 {
                        let hn_rva = lookup & 0x7FFF_FFFF;
                        if hn_rva + 2 >= size_of_image as u64 {
                            serial_println!("[Win32] Import Hint/Name RVA fora da imagem: {:#x}", hn_rva);
                            break;
                        }
                        let fn_name = read_cstr_raw((image_base + hn_rva + 2) as *const u8, 64);
                        let target_addr = if let Some(dll) = ext_dll {
                            find_dll_export(dll, &fn_name).unwrap_or_else(|| {
                                serial_println!("[Win32] Export ausente: {}!{}", dll_name, fn_name);
                                let sa = write_win32_stub(WIN_STUB_BASE, next_stub_slot, OP_UNKNOWN_API);
                                advance_stub_slot(&mut next_stub_slot);
                                sa
                            })
                        } else {
                            let op = resolve_win32_op(&fn_name);
                            if op == OP_UNKNOWN_API {
                                let detail = alloc::format!("Win32 IAT ausente: {}!{}", dll_name, fn_name);
                                serial_println!("[Win32 IAT MISSING] {}!{} (nao implementada)", dll_name, fn_name);
                                sched::record_crash(name, 0, &detail, 0, -1);
                            }
                            let sa = write_win32_stub(WIN_STUB_BASE, next_stub_slot, op);
                            advance_stub_slot(&mut next_stub_slot);
                            sa
                        };
                        ((image_base + iat_rva + idx * 8) as *mut u64).write(target_addr);
                        iat_logs.push((dll_name.clone(), fn_name, target_addr));
                        resolved_imports += 1;
                    }
                    idx += 1;
                    if next_stub_slot >= 896 { break; }
                }
                desc_off += 20;
            }
        }

        // Se alguma DLL carregada tiver DllMain, gera mini-trampolim em WIN_STUB_BASE+0xF00 para rodar DllMain antes do .EXE!
        if let Some(first_dll) = loaded_dlls.iter().find(|d| d.entry_rva != 0) {
            let boot_stub = WIN_STUB_BASE + 0xF00;
            let p = boot_stub as *mut u8;
            let mut k = 0usize;
            let emit = |buf: *mut u8, pos: &mut usize, bytes: &[u8]| {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.add(*pos), bytes.len());
                *pos += bytes.len();
            };
            // sub rsp, 40
            emit(p, &mut k, &[0x48, 0x83, 0xEC, 0x28]);
            // mov rcx, dll_base
            emit(p, &mut k, &[0x48, 0xB9]);
            emit(p, &mut k, &first_dll.base.to_le_bytes());
            // mov edx, 1 (DLL_PROCESS_ATTACH)
            emit(p, &mut k, &[0xBA, 0x01, 0x00, 0x00, 0x00]);
            // xor r8, r8
            emit(p, &mut k, &[0x4D, 0x31, 0xC0]);
            // mov rax, dll_main; call rax
            emit(p, &mut k, &[0x48, 0xB8]);
            emit(p, &mut k, &(first_dll.base + first_dll.entry_rva).to_le_bytes());
            emit(p, &mut k, &[0xFF, 0xD0]);
            // add rsp, 40
            emit(p, &mut k, &[0x48, 0x83, 0xC4, 0x28]);
            // mov rax, exe_entry; jmp rax
            emit(p, &mut k, &[0x48, 0xB8]);
            emit(p, &mut k, &final_entry_rip.to_le_bytes());
            emit(p, &mut k, &[0xFF, 0xE0]);
            final_entry_rip = boot_stub;
        }

        // Trampolim reentrante de entrada para threads criadas via CreateThread (ABI Microsoft x64):
        // Pilha inicial da thread: [rsp]=lpParameter, [rsp+8]=lpStartAddress.
        let mut tcode = [0x90u8; 24];
        tcode[0] = 0x59;                                     // pop rcx (lpParameter)
        tcode[1] = 0x58;                                     // pop rax (lpStartAddress)
        tcode[2..6].copy_from_slice(&[0x48, 0x83, 0xEC, 0x20]); // sub rsp, 32 (shadow space, RSP%16==0)
        tcode[6..8].copy_from_slice(&[0xFF, 0xD0]);          // call rax
        tcode[8..11].copy_from_slice(&[0x49, 0x89, 0xC2]);   // mov r10, rax (exit code)
        tcode[11] = 0xB8;                                    // mov eax, OP_EXIT_THREAD
        tcode[12..16].copy_from_slice(&OP_EXIT_THREAD.to_le_bytes());
        tcode[16..18].copy_from_slice(&[0x0F, 0x05]);        // syscall
        tcode[18] = 0xF4;                                    // hlt
        core::ptr::copy_nonoverlapping(tcode.as_ptr(), WIN_THREAD_TRAMPOLINE_ADDR as *mut u8, tcode.len());

        (user_rsp as *mut u64).write(exit_fallback_stub);
        vmm::switch_cr3(prev_cr3);
    }
    if was_en {
        interrupts::enable();
    }

    for dll in &loaded_dlls {
        serial_println!("[Win32 DLL] '{}' mapeada em {:#x} (relocada + IAT resolvida)", dll.name_upper, dll.base);
    }
    for (dll, fn_name, addr) in iat_logs {
        serial_println!("[Win32 IAT] {}!{} -> {:#x}", dll, fn_name, addr);
    }

    let entry_rip = final_entry_rip;
    let pid = NEXT_WIN_PID.fetch_add(1, Ordering::Relaxed) + 1;

    match sched::register_spawned_task(
        pid,
        name,
        ProcKind::WindowsPe,
        cr3_phys,
        entry_rip,
        user_rsp,
        WIN_HEAP_START,
        pages_mapped,
        resolved_imports,
        launched_from_shell,
        cwd,
        &cmdline,
        stdio_override,
    ) {
        Ok(id) => {
            serial_println!(
                "[Win32 PE64] Spawn '{}' (PID={}, CR3={:#x}, IAT={}, cmd='{}') em Ring 3!",
                name, id, cr3_phys, resolved_imports, cmdline
            );
            Ok(id)
        }
        Err(e) => {
            vmm::destroy_user_cr3(cr3_phys);
            Err(e)
        }
    }
}

fn write_win_msg(msg_ptr: u64, ev: AppEvent) -> i64 {
    let (msg_id, wparam, lparam, ret) = match ev {
        AppEvent::Resize { w, h } => (0x0005u32, 0u64, ((h as u64) << 16) | w as u64, 1i64),
        AppEvent::Quit => (0x0012u32, 0u64, 0u64, 0i64),
        AppEvent::MouseDown { x, y } => (0x0201u32, 1u64, ((y as u64) << 16) | (x as u64), 1i64),
        AppEvent::MouseMove { x, y, left_down } => (
            0x0200u32,
            if left_down { 1 } else { 0 },
            ((y as u64) << 16) | (x as u64),
            1i64,
        ),
        AppEvent::KeyChar(c) | AppEvent::WaylandKey {code:c,..} => (0x0102u32, c as u64, 0u64, 1i64),
        AppEvent::MouseWheel(d) => (0x020Au32, (((-(d as i32) * 120) as i16 as u16) as u64) << 16, 0u64, 1i64),
    };
    let mut buf = [0u8; 48];
    buf[0..8].copy_from_slice(&1u64.to_le_bytes());
    buf[8..12].copy_from_slice(&msg_id.to_le_bytes());
    buf[16..24].copy_from_slice(&wparam.to_le_bytes());
    buf[24..32].copy_from_slice(&lparam.to_le_bytes());
    if uaccess::write_bytes(msg_ptr, &buf) { ret } else { 0 }
}

pub fn handle_win32_call(regs: &SyscallRegs) -> i64 {
    match regs.rax as u32 {
        OP_EXIT_PROCESS => sched::exit_current(regs.r10 as i32 as i64),
        OP_RETURN_ONE => 1,
        OP_GET_COMMAND_LINE_A => WIN_CMDLINE_ADDR as i64,
        OP_SLEEP => {
            sched::sleep_current_ms((regs.r10 as u32 as u64).clamp(10, 10_000));
            0
        }

        OP_GET_STD_HANDLE => match regs.r10 as i32 {
            -10 => 0, // STD_INPUT_HANDLE -> FD 0
            -11 => 1, // STD_OUTPUT_HANDLE -> FD 1
            -12 => 2, // STD_ERROR_HANDLE -> FD 2
            _ => -1,
        },

        // KERNEL32!CreateFileA(name, access, share, sec, disposition, flags, tmpl)
        OP_CREATE_FILE_A => {
            let Some(path) = uaccess::read_cstr(regs.r10, 256) else {
                return -1; // INVALID_HANDLE_VALUE
            };
            let access = regs.rdx as u32;
            // 5o argumento na Microsoft x64 ABI fica em [user_rsp + 40] (apos ret_addr + 32B shadow space)
            let disp = uaccess::read_i32(regs.user_rsp + 40).unwrap_or(3) as u32;

            let want_read = (access & 0x8000_0000) != 0 || access == 0;
            let want_write = (access & 0x4000_0000) != 0;
            let mut flags = match (want_read, want_write) {
                (true, true) => O_RDWR,
                (false, true) => O_WRONLY,
                _ => O_RDONLY,
            };
            match disp {
                1 => flags |= O_CREAT | O_EXCL,  // CREATE_NEW
                2 => flags |= O_CREAT | O_TRUNC, // CREATE_ALWAYS
                3 => {}                          // OPEN_EXISTING
                4 => flags |= O_CREAT,           // OPEN_ALWAYS
                5 => flags |= O_TRUNC,           // TRUNCATE_EXISTING
                _ => {}
            }

            let cwd = sched::current_cwd();
            match vfs::open(&cwd, &path, flags) {
                Ok(h) => sched::alloc_fd(h).map_or(-1, |fd| fd as i64),
                Err(_) => -1,
            }
        }

        // KERNEL32!ReadFile(hFile, buf, len, out_read, overlapped)
        OP_READ_FILE => {
            let fd = regs.r10 as usize;
            let buf_ptr = regs.rdx;
            let count = (regs.r8 as u32 as usize).min(32768);
            let read_ptr = regs.r9;
            if count > 0 && !vmm::user_range_ok(buf_ptr, count, true) {
                return 0;
            }
            let Some(handle) = sched::get_fd(fd) else {
                return 0;
            };
            let mut kbuf = alloc::vec![0u8; count];
            loop {
                match vfs::poll_read(&handle, &mut kbuf) {
                    ReadPoll::Ready(n) => {
                        if n > 0 && !uaccess::write_bytes(buf_ptr, &kbuf[..n]) {
                            return 0;
                        }
                        if read_ptr != 0 {
                            let _ = uaccess::write_u32(read_ptr, n as u32);
                        }
                        return 1;
                    }
                    ReadPoll::ConsoleOutErr => return 0,
                    ReadPoll::IoError => return 0,
                    ReadPoll::WouldBlock => sched::yield_current(),
                }
            }
        }

        // KERNEL32!WriteFile(hFile, buf, len, out_written, overlapped)
        OP_WRITE_FILE => {
            let fd = regs.r10 as usize;
            let buf_ptr = regs.rdx;
            let count = (regs.r8 as u32 as usize).min(32768);
            let written_ptr = regs.r9;
            let Some(slice_vec) = uaccess::read_bytes(buf_ptr, count) else {
                return 0;
            };
            let Some(handle) = sched::get_fd(fd) else {
                return 0;
            };

            let mut written = 0usize;
            while written < slice_vec.len() {
                match vfs::poll_write(&handle, &slice_vec[written..]) {
                    WritePoll::ConsoleOut => {
                        sched::with_current_mut(|proc| {
                            if proc.stdout.len() + slice_vec.len() <= 32768 {
                                proc.stdout.extend_from_slice(&slice_vec);
                            }
                        });
                        written = slice_vec.len();
                        break;
                    }
                    WritePoll::Ready(n) => {
                        if n == 0 { break; }
                        written += n;
                    }
                    WritePoll::WouldBlock => sched::yield_current(),
                    WritePoll::BrokenPipe | WritePoll::NotWritable => return 0,
                }
            }
            if written_ptr != 0 {
                let _ = uaccess::write_u32(written_ptr, written as u32);
            }
            1
        }

        // KERNEL32!CloseHandle(hObject)
        OP_CLOSE_HANDLE => {
            let hval = regs.r10;
            if hval >= WIN_THREAD_HANDLE_BASE {
                let cr3 = vmm::current_cr3();
                let mut st = WIN_SYNC.lock();
                if let Some(hpos) = st.thread_handles.iter().position(|h| h.handle == hval && h.cr3 == cr3) {
                    let tid = st.thread_handles.swap_remove(hpos).tid;
                    if let Some(opos) = st.thread_objs.iter().position(|o| o.tid == tid) {
                        st.thread_objs[opos].handle_refs = st.thread_objs[opos].handle_refs.saturating_sub(1);
                        if !st.thread_objs[opos].alive && st.thread_objs[opos].handle_refs == 0 {
                            st.thread_objs.swap_remove(opos);
                        }
                    }
                    return 1;
                }
                drop(st);
                sched::set_last_error(WIN_ERROR_INVALID_HANDLE);
                return 0;
            }
            let fd = hval as usize;
            if fd <= 2 {
                return 1;
            }
            match sched::set_fd(fd, None) {
                Some(h) => {
                    let _ = h.lock().flush();
                    1
                }
                None => {
                    sched::set_last_error(WIN_ERROR_INVALID_HANDLE);
                    0
                }
            }
        }

        // KERNEL32!SetFilePointer(hFile, dist, distHighPtr, method)
        OP_SET_FILE_POINTER => {
            let Some(h) = sched::get_fd(regs.r10 as usize) else {
                return -1;
            };
            let dist = regs.rdx as i32 as i64;
            let method = regs.r9 as i32;
            vfs::lseek(&h, dist, method).map_or(-1, |pos| pos as i64)
        }

        // KERNEL32!GetFileSize(hFile, highPtr)
        OP_GET_FILE_SIZE => {
            let Some(h) = sched::get_fd(regs.r10 as usize) else {
                return -1;
            };
            let sz = vfs::fstat(&h).size;
            if regs.rdx != 0 {
                let _ = uaccess::write_u32(regs.rdx, (sz >> 32) as u32);
            }
            (sz & 0xFFFF_FFFF) as i64
        }

        OP_DELETE_FILE_A => {
            let Some(path) = uaccess::read_cstr(regs.r10, 256) else { return 0; };
            let cwd = sched::current_cwd();
            if vfs::unlink(&cwd, &path).is_ok() { 1 } else { 0 }
        }

        OP_CREATE_DIR_A => {
            let Some(path) = uaccess::read_cstr(regs.r10, 256) else { return 0; };
            let cwd = sched::current_cwd();
            if vfs::mkdir(&cwd, &path).is_ok() { 1 } else { 0 }
        }

        OP_REMOVE_DIR_A => {
            let Some(path) = uaccess::read_cstr(regs.r10, 256) else { return 0; };
            let cwd = sched::current_cwd();
            if vfs::rmdir(&cwd, &path).is_ok() { 1 } else { 0 }
        }

        OP_GET_CURRENT_DIR_A => {
            let max_len = regs.r10 as usize;
            let dst = regs.rdx;
            let cwd = sched::current_cwd();
            let dos = vfs::components_to_dos(&vfs::normalize_components("/", &cwd));
            if max_len == 0 || dst == 0 {
                return (dos.len() + 1) as i64;
            }
            if max_len <= dos.len() {
                return (dos.len() + 1) as i64;
            }
            let mut out = Vec::with_capacity(dos.len() + 1);
            out.extend_from_slice(dos.as_bytes());
            out.push(0);
            if uaccess::write_bytes(dst, &out) { dos.len() as i64 } else { 0 }
        }

        OP_SET_CURRENT_DIR_A => {
            let Some(path) = uaccess::read_cstr(regs.r10, 256) else { return 0; };
            let cwd = sched::current_cwd();
            match vfs::chdir(&cwd, &path) {
                Ok(next) => {
                    sched::set_current_cwd(next);
                    1
                }
                Err(_) => 0,
            }
        }

        OP_GET_CURRENT_PID => sched::with_current_mut(|p| p.tgid).unwrap_or(sched::current_pid()) as i64,
        OP_GET_CURRENT_THREAD_ID => sched::current_pid() as i64,
        OP_GET_LAST_ERROR => sched::get_last_error() as i64,
        OP_SET_LAST_ERROR => {
            sched::set_last_error(regs.r10 as u32);
            0
        }
        OP_EXIT_THREAD => sched::exit_current(regs.r10 as i32 as i64),
        OP_GET_TICK_COUNT => (idt::ticks() * 10) as i64,

        // KERNEL32!WaitForSingleObject(hHandle=r10, dwMilliseconds=rdx)
        OP_WAIT_FOR_SINGLE_OBJECT => {
            let hval = regs.r10;
            let ms = regs.rdx as u32;
            let cr3 = vmm::current_cr3();
            let cur_tid = sched::current_pid();

            if hval < WIN_THREAD_HANDLE_BASE {
                if (hval as usize) <= 2 || sched::get_fd(hval as usize).is_some() {
                    return WAIT_OBJECT_0;
                }
                sched::set_last_error(WIN_ERROR_INVALID_HANDLE);
                return WAIT_FAILED;
            }

            let Some(target_tid) = ({
                let st = WIN_SYNC.lock();
                st.thread_handles.iter().find(|h| h.handle == hval && h.cr3 == cr3).map(|h| h.tid)
            }) else {
                sched::set_last_error(WIN_ERROR_INVALID_HANDLE);
                return WAIT_FAILED;
            };

            let deadline = match ms {
                0xFFFF_FFFF => None, // INFINITE
                0 => Some(0),
                m => Some(idt::ticks().saturating_add((m as u64).div_ceil(10).max(1))),
            };

            loop {
                sched::clear_wake_pending();
                let signaled = {
                    let mut st = WIN_SYNC.lock();
                    let Some(obj) = st.thread_objs.iter_mut().find(|o| o.tid == target_tid) else {
                        return WAIT_OBJECT_0;
                    };
                    if obj.exited {
                        obj.waiters.retain(|&w| w != cur_tid);
                        true
                    } else if ms == 0 {
                        return WAIT_TIMEOUT;
                    } else if let Some(dl) = deadline && idt::ticks() >= dl {
                        obj.waiters.retain(|&w| w != cur_tid);
                        return WAIT_TIMEOUT;
                    } else {
                        if !obj.waiters.contains(&cur_tid) {
                            obj.waiters.push(cur_tid);
                        }
                        false
                    }
                };
                if signaled {
                    return WAIT_OBJECT_0;
                }
                sched::park_for_object(deadline);
            }
        }

        // KERNEL32!TlsAlloc()
        OP_TLS_ALLOC => {
            let cr3 = vmm::current_cr3();
            let mut st = WIN_SYNC.lock();
            let proc = if let Some(p) = st.tls_procs.iter_mut().find(|p| p.cr3 == cr3) {
                p
            } else {
                st.tls_procs.push(TlsProcessState {
                    cr3,
                    allocated: [false; TLS_MAX_SLOTS],
                    generation: [0; TLS_MAX_SLOTS],
                });
                st.tls_procs.last_mut().unwrap()
            };
            if let Some(idx) = proc.allocated.iter().position(|&a| !a) {
                proc.allocated[idx] = true;
                let g = proc.generation[idx].wrapping_add(1);
                proc.generation[idx] = if g == 0 { 1 } else { g };
                idx as i64
            } else {
                drop(st);
                sched::set_last_error(WIN_ERROR_NO_MORE_ITEMS);
                TLS_OUT_OF_INDEXES
            }
        }

        // KERNEL32!TlsSetValue(dwTlsIndex=r10, lpTlsValue=rdx)
        OP_TLS_SET_VALUE => {
            let idx = regs.r10 as u32 as usize;
            let val = regs.rdx;
            if idx >= TLS_MAX_SLOTS {
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            }
            let cr3 = vmm::current_cr3();
            let tid = sched::current_pid();
            let mut st = WIN_SYNC.lock();
            let Some(slot_gen) = st.tls_procs.iter().find(|p| p.cr3 == cr3).and_then(|p| {
                if p.allocated[idx] { Some(p.generation[idx]) } else { None }
            }) else {
                drop(st);
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            };
            if let Some(ts) = st.tls_threads.iter_mut().find(|t| t.tid == tid) {
                ts.slots[idx] = (slot_gen, val);
            } else {
                let mut slots = [(0u32, 0u64); TLS_MAX_SLOTS];
                slots[idx] = (slot_gen, val);
                st.tls_threads.push(TlsThreadState { tid, cr3, slots });
            }
            1
        }

        // KERNEL32!TlsGetValue(dwTlsIndex=r10)
        OP_TLS_GET_VALUE => {
            let idx = regs.r10 as u32 as usize;
            if idx >= TLS_MAX_SLOTS {
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            }
            let cr3 = vmm::current_cr3();
            let tid = sched::current_pid();
            let st = WIN_SYNC.lock();
            let Some(slot_gen) = st.tls_procs.iter().find(|p| p.cr3 == cr3).and_then(|p| {
                if p.allocated[idx] { Some(p.generation[idx]) } else { None }
            }) else {
                drop(st);
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            };
            let val = st.tls_threads.iter()
                .find(|t| t.tid == tid)
                .map(|t| t.slots[idx])
                .filter(|&(g, _)| g == slot_gen)
                .map(|(_, v)| v)
                .unwrap_or(0);
            drop(st);
            // Contrato oficial Win32: TlsGetValue zera LastError em caso de sucesso!
            sched::set_last_error(WIN_ERROR_SUCCESS);
            val as i64
        }

        // KERNEL32!TlsFree(dwTlsIndex=r10)
        OP_TLS_FREE => {
            let idx = regs.r10 as u32 as usize;
            if idx >= TLS_MAX_SLOTS {
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            }
            let cr3 = vmm::current_cr3();
            let mut st = WIN_SYNC.lock();
            let Some(proc) = st.tls_procs.iter_mut().find(|p| p.cr3 == cr3) else {
                drop(st);
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            };
            if !proc.allocated[idx] {
                drop(st);
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            }
            proc.allocated[idx] = false;
            let g = proc.generation[idx].wrapping_add(1);
            proc.generation[idx] = if g == 0 { 1 } else { g };
            1
        }

        // KERNEL32!InitializeCriticalSection(lpCriticalSection=r10)
        OP_INIT_CRITICAL_SECTION => {
            let cs_ptr = regs.r10;
            if cs_ptr == 0 || !vmm::user_range_ok(cs_ptr, 40, true) {
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            }
            let _ = uaccess::write_bytes(cs_ptr, &[0u8; 40]);
            let cr3 = vmm::current_cr3();
            let mut st = WIN_SYNC.lock();
            if let Some(cs) = st.crit_sections.iter_mut().find(|c| c.cr3 == cr3 && c.ptr == cs_ptr) {
                cs.owner_tid = 0;
                cs.recursion = 0;
                cs.waiters.clear();
            } else {
                st.crit_sections.push(CriticalSectionObj {
                    cr3,
                    ptr: cs_ptr,
                    owner_tid: 0,
                    recursion: 0,
                    waiters: Vec::new(),
                });
            }
            0
        }

        // KERNEL32!EnterCriticalSection(lpCriticalSection=r10)
        OP_ENTER_CRITICAL_SECTION => {
            let cs_ptr = regs.r10;
            if cs_ptr == 0 {
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            }
            let cr3 = vmm::current_cr3();
            let cur_tid = sched::current_pid();
            loop {
                sched::clear_wake_pending();
                let acquired = {
                    let mut st = WIN_SYNC.lock();
                    let Some(cs) = st.crit_sections.iter_mut().find(|c| c.cr3 == cr3 && c.ptr == cs_ptr) else {
                        drop(st);
                        serial_println!("[Win32] EnterCriticalSection em ponteiro nao inicializado {:#x}", cs_ptr);
                        sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                        return 0;
                    };
                    if cs.owner_tid == 0 {
                        cs.owner_tid = cur_tid;
                        cs.recursion = 1;
                        cs.waiters.retain(|&w| w != cur_tid);
                        true
                    } else if cs.owner_tid == cur_tid {
                        cs.recursion = cs.recursion.saturating_add(1);
                        true
                    } else {
                        if !cs.waiters.contains(&cur_tid) {
                            cs.waiters.push(cur_tid);
                        }
                        false
                    }
                };
                if acquired {
                    return 0;
                }
                sched::park_for_object(None);
            }
        }

        // KERNEL32!LeaveCriticalSection(lpCriticalSection=r10)
        OP_LEAVE_CRITICAL_SECTION => {
            let cs_ptr = regs.r10;
            let cr3 = vmm::current_cr3();
            let cur_tid = sched::current_pid();
            let next_waiter = {
                let mut st = WIN_SYNC.lock();
                let Some(cs) = st.crit_sections.iter_mut().find(|c| c.cr3 == cr3 && c.ptr == cs_ptr) else {
                    drop(st);
                    sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                    return 0;
                };
                if cs.owner_tid != cur_tid {
                    drop(st);
                    serial_println!("[Win32] LeaveCriticalSection fora da thread proprietaria ({:#x})", cs_ptr);
                    return 0;
                }
                cs.recursion = cs.recursion.saturating_sub(1);
                if cs.recursion == 0 {
                    cs.owner_tid = 0;
                    if !cs.waiters.is_empty() {
                        Some(cs.waiters.remove(0))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(w) = next_waiter {
                sched::wake_object_waiter(w);
            }
            0
        }

        // KERNEL32!DeleteCriticalSection(lpCriticalSection=r10)
        OP_DELETE_CRITICAL_SECTION => {
            let cs_ptr = regs.r10;
            let cr3 = vmm::current_cr3();
            let waiters = {
                let mut st = WIN_SYNC.lock();
                if let Some(pos) = st.crit_sections.iter().position(|c| c.cr3 == cr3 && c.ptr == cs_ptr) {
                    st.crit_sections.swap_remove(pos).waiters
                } else {
                    Vec::new()
                }
            };
            for w in waiters {
                sched::wake_object_waiter(w);
            }
            0
        }

        // KERNEL32!VirtualProtect(lpAddress=r10, dwSize=rdx, flNewProtect=r8, lpflOldProtect=r9)
        OP_VIRTUAL_PROTECT => {
            let addr = regs.r10;
            let size = regs.rdx as usize;
            let new_prot = regs.r8 as u32;
            let old_ptr = regs.r9;
            if old_ptr == 0 || !vmm::user_range_ok(old_ptr, 4, true) {
                sched::set_last_error(WIN_ERROR_NOACCESS);
                return 0;
            }
            let (writable, no_exec) = match new_prot {
                0x02 => (false, true),  // PAGE_READONLY
                0x04 => (true, true),   // PAGE_READWRITE
                0x10 | 0x20 => (false, false), // PAGE_EXECUTE | PAGE_EXECUTE_READ
                0x40 => (true, false),  // PAGE_EXECUTE_READWRITE
                _ => {
                    sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                    return 0;
                }
            };
            let cr3 = vmm::current_cr3();
            match vmm::protect_user_range(cr3, addr, size, writable, no_exec) {
                Ok(old_prot) => {
                    let _ = uaccess::write_u32(old_ptr, old_prot);
                    1
                }
                Err(code) => {
                    sched::set_last_error(code);
                    0
                }
            }
        }

        OP_VIRTUAL_ALLOC => {
            let size = (regs.rdx as usize).max(4096).min(1024 * 1024);
            let Some((cr3, addr)) = sched::with_current_mut(|p| (p.cr3_phys, p.brk_or_heap)) else {
                return 0;
            };
            if let Some(added) = vmm::map_user_range_in_cr3(cr3, addr, size) {
                let next_cursor = (addr + size as u64 + 0xFFF) & !0xFFF;
                sched::with_current_mut(|p| {
                    p.brk_or_heap = next_cursor;
                    p.pages_mapped += added;
                });
                addr as i64
            } else {
                0
            }
        }

        OP_VIRTUAL_FREE => 1,

        OP_GET_COMPUTER_NAME => {
            let dst = regs.r10;
            let len_ptr = regs.rdx;
            let name = b"YASMIN-PC\0";
            if uaccess::write_bytes(dst, name) {
                if len_ptr != 0 {
                    let _ = uaccess::write_u32(len_ptr, 9);
                }
                1
            } else {
                0
            }
        }

        OP_GET_VERSION => 0x1772_0006,

        OP_MESSAGE_BOX_A => {
            let text = uaccess::read_cstr(regs.rdx, 512).unwrap_or_else(|| String::from("(sem mensagem)"));
            let title = uaccess::read_cstr(regs.r8, 128).unwrap_or_else(|| String::from("Mensagem Windows"));
            let flags = regs.r9 as u32;
            sched::with_current_mut(|proc| {
                proc.message_box = Some(WinMessageBox { title, text, flags });
            });
            1
        }

        OP_CREATE_WINDOW_EX_A => {
            let title = uaccess::read_cstr(regs.r8, 128).unwrap_or_else(|| String::from("App Windows Ring 3"));
            let (mut w, mut h) = (300usize, 370usize);
            if let (Some(req_w), Some(req_h)) = (
                uaccess::read_i32(regs.user_rsp + 56),
                uaccess::read_i32(regs.user_rsp + 64),
            ) {
                if req_w > 120 && req_w < 800 { w = req_w as usize; }
                if req_h > 100 && req_h < 600 { h = req_h as usize; }
            }

            let pid = sched::current_pid();
            if let Some(slot) = app_host::create_window_for_pid(pid, true, &title, w, h) {
                sched::with_current_mut(|p| p.win_slot = Some(slot));
                (slot as i64) + 1
            } else {
                0
            }
        }

        OP_GET_MESSAGE_A => {
            let msg_ptr = regs.r10;
            if !vmm::user_range_ok(msg_ptr, 48, true) { return 0; }
            let ev = sched::wait_window_event_for_current();
            write_win_msg(msg_ptr, ev)
        }

        OP_PEEK_MESSAGE_A => {
            let msg_ptr = regs.r10;
            if !vmm::user_range_ok(msg_ptr, 48, true) { return 0; }
            let Some(ws) = sched::current_win_slot() else { return 0; };
            let Some(ev) = app_host::pop_event(ws) else { return 0; };
            let _ = write_win_msg(msg_ptr, ev);
            1
        }

        OP_UPDATE_WINDOW => {
            if let Some(ws) = sched::current_win_slot() {
                app_host::present(ws);
            }
            1
        }

        OP_CREATE_SOLID_BRUSH => (0x5500_0000u64 | (regs.r10 & 0x00FF_FFFF)) as i64,

        OP_FILL_RECT => {
            let Some(rc_b) = uaccess::read_bytes(regs.rdx, 16) else { return 0; };
            let l = i32::from_le_bytes(rc_b[0..4].try_into().unwrap());
            let t = i32::from_le_bytes(rc_b[4..8].try_into().unwrap());
            let r = i32::from_le_bytes(rc_b[8..12].try_into().unwrap());
            let b = i32::from_le_bytes(rc_b[12..16].try_into().unwrap());
            let rgb = bgr_to_rgb((regs.r8 as u32) & 0x00FF_FFFF);
            if let Some(ws) = sched::current_win_slot() {
                app_host::fill_rect(ws, l, t, r - l, b - t, rgb);
            }
            1
        }

        OP_SET_TEXT_COLOR => {
            let rgb = bgr_to_rgb(regs.rdx as u32);
            sched::with_current_mut(|proc| proc.text_color_rgb = rgb);
            0
        }

        OP_TEXT_OUT_A => {
            let x = regs.rdx as i32;
            let y = regs.r8 as i32;
            let s_ptr = regs.r9;
            let len = uaccess::read_i32(regs.user_rsp + 40).unwrap_or(0).clamp(0, 128) as usize;
            if len == 0 { return 0; }
            let Some(slice_vec) = uaccess::read_bytes(s_ptr, len) else { return 0; };
            let txt = String::from_utf8_lossy(&slice_vec);
            let rgb = sched::with_current_mut(|p| p.text_color_rgb).unwrap_or(0x00102030);
            if let Some(ws) = sched::current_win_slot() {
                app_host::draw_text(ws, x, y, &txt, 18, rgb);
            }
            1
        }

        OP_SET_PIXEL => {
            if let Some(ws) = sched::current_win_slot() {
                app_host::put_pixel(ws, regs.rdx as i32, regs.r8 as i32, bgr_to_rgb(regs.r9 as u32));
            }
            1
        }

        // WS2_32.DLL (Winsock TCP/IP!)
        OP_WSA_STARTUP | OP_WSA_CLEANUP => 0,
        OP_HTONS => ((regs.r10 as u16).swap_bytes()) as i64,
        OP_INET_ADDR => {
            let Some(s) = uaccess::read_cstr(regs.r10, 64) else { return -1; };
            match net::parse_ip(&s) {
                Some(ip) => u32::from_le_bytes(ip) as i64,
                None => -1,
            }
        }
        OP_WINSOCK_SOCKET => net::socket::reserve_slot().map_or(-1, |id| id as i64),
        OP_WINSOCK_CONNECT => {
            let sid = regs.r10 as i32;
            let Some(sa) = uaccess::read_bytes(regs.rdx, 8) else { return -1; };
            let port = u16::from_be_bytes([sa[2], sa[3]]);
            let ip = [sa[4], sa[5], sa[6], sa[7]];
            if net::socket::connect_reserved(sid, ip, port).is_ok() { 0 } else { -1 }
        }
        OP_WINSOCK_SEND => {
            let sid = regs.r10 as i32;
            let len = (regs.r8 as usize).min(16384);
            let Some(bytes) = uaccess::read_bytes(regs.rdx, len) else { return -1; };
            net::socket::send(sid, &bytes).map_or(-1, |n| n as i64)
        }
        OP_WINSOCK_RECV => {
            let sid = regs.r10 as i32;
            let len = (regs.r8 as usize).min(16384);
            if !vmm::user_range_ok(regs.rdx, len, true) { return -1; }
            let mut buf = alloc::vec![0u8; len];
            match net::socket::recv(sid, &mut buf) {
                Ok(n) => {
                    if n > 0 && !uaccess::write_bytes(regs.rdx, &buf[..n]) { return -1; }
                    n as i64
                }
                Err(_) => -1,
            }
        }
        OP_WINSOCK_CLOSE => {
            net::socket::close(regs.r10 as i32);
            0
        }

        // ADVAPI32.DLL (Registro do Windows persistente em C:\WINDOWS\REGISTRY.INI!)
        OP_REG_OPEN_KEY => {
            // RegOpenKeyExA(hKey, lpSubKey, ulOptions, samDesired, phkResult)
            let phk = uaccess::read_u64(regs.user_rsp + 40).unwrap_or(0);
            if phk != 0 {
                let _ = uaccess::write_u64(phk, 0x5245_4701);
            }
            0 // ERROR_SUCCESS
        }
        OP_REG_CLOSE_KEY => 0,
        OP_REG_SET_VALUE_A => {
            // RegSetValueExA(hKey, lpValueName, Reserved, dwType, lpData, cbData)
            let Some(kname) = uaccess::read_cstr(regs.rdx, 64) else { return 87; };
            let data_ptr = uaccess::read_u64(regs.user_rsp + 40).unwrap_or(0);
            let cb = (uaccess::read_i32(regs.user_rsp + 48).unwrap_or(0).max(0) as usize).min(256);
            let val = if data_ptr != 0 && cb > 0 {
                uaccess::read_cstr(data_ptr, cb).unwrap_or_default()
            } else {
                String::new()
            };
            let mut reg = WIN_REGISTRY.lock();
            ensure_registry_loaded(&mut reg);
            if let Some(e) = reg.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(&kname)) {
                e.1 = val;
            } else {
                reg.push((kname, val));
            }
            save_registry_disk(&reg);
            0 // ERROR_SUCCESS
        }
        OP_REG_QUERY_VALUE_A => {
            // RegQueryValueExA(hKey, lpValueName, lpReserved, lpType, lpData, lpcbData)
            let Some(kname) = uaccess::read_cstr(regs.rdx, 64) else { return 2; };
            let data_ptr = uaccess::read_u64(regs.user_rsp + 40).unwrap_or(0);
            let cb_ptr = uaccess::read_u64(regs.user_rsp + 48).unwrap_or(0);
            let mut reg = WIN_REGISTRY.lock();
            ensure_registry_loaded(&mut reg);
            if let Some((_, val)) = reg.iter().find(|(ek, _)| ek.eq_ignore_ascii_case(&kname)) {
                let mut bytes = val.as_bytes().to_vec();
                bytes.push(0);
                if data_ptr != 0 {
                    let _ = uaccess::write_bytes(data_ptr, &bytes);
                }
                if cb_ptr != 0 {
                    let _ = uaccess::write_u32(cb_ptr, bytes.len() as u32);
                }
                0 // ERROR_SUCCESS
            } else {
                2 // ERROR_FILE_NOT_FOUND
            }
        }

        // USER32.DLL MessageBoxW (UTF-16 Unicode real!)
        OP_MESSAGE_BOX_W => {
            let text = read_utf16_user(regs.rdx, 256).unwrap_or_else(|| String::from("(vazio)"));
            let title = read_utf16_user(regs.r8, 128).unwrap_or_else(|| String::from("Yasmin OS Win32"));
            let flags = regs.r9 as u32;
            sched::with_current_mut(|proc| {
                proc.message_box = Some(WinMessageBox { title, text, flags });
            });
            1 // IDOK
        }

        // KERNEL32.DLL CreateFileW (UTF-16 -> VFS!)
        OP_CREATE_FILE_W => {
            let Some(path) = read_utf16_user(regs.r10, 256) else { return -1; };
            let access = regs.rdx as u32;
            let disp = uaccess::read_i32(regs.user_rsp + 40).unwrap_or(3) as u32;
            let mut flags = if (access & 0x4000_0000) != 0 { O_RDWR } else { O_RDONLY };
            if disp == 2 || disp == 4 { flags |= O_CREAT; }
            if disp == 2 || disp == 5 { flags |= O_TRUNC; }
            let cwd = sched::current_cwd();
            match vfs::open(&cwd, &path, flags) {
                Ok(h) => sched::alloc_fd(h).map_or(-1, |fd| (fd as i64) + 100),
                Err(_) => -1,
            }
        }

        // KERNEL32.DLL LoadLibraryA/W + GetProcAddress
        OP_LOAD_LIBRARY => 0x6FFF_0000i64,
        OP_ELLIPSE => {
            // GDI32 Ellipse(hdc=r10, left=rdx, top=r8, right=r9, bottom=[rsp+40])
            let left = regs.rdx as i32;
            let top = regs.r8 as i32;
            let right = regs.r9 as i32;
            let bottom = uaccess::read_i32(regs.user_rsp + 40).unwrap_or(top + 20);
            if let Some(ws) = sched::current_win_slot() {
                let cx = (left + right) / 2;
                let cy = (top + bottom) / 2;
                let rx = ((right - left) / 2).max(1);
                let ry = ((bottom - top) / 2).max(1);
                let rgb = sched::with_current_mut(|p| p.text_color_rgb).unwrap_or(0x004A90E2);
                for dy in -ry..=ry {
                    for dx in -rx..=rx {
                        if (dx * dx) * (ry * ry) + (dy * dy) * (rx * rx) <= (rx * rx) * (ry * ry) {
                            app_host::fill_rect(ws, cx + dx, cy + dy, 1, 1, rgb);
                        }
                    }
                }
            }
            1
        }
        OP_RECTANGLE => {
            // GDI32 Rectangle(hdc=r10, left=rdx, top=r8, right=r9, bottom=[rsp+40])
            let left = regs.rdx as i32;
            let top = regs.r8 as i32;
            let right = regs.r9 as i32;
            let bottom = uaccess::read_i32(regs.user_rsp + 40).unwrap_or(top + 20);
            if let Some(ws) = sched::current_win_slot() {
                let rgb = sched::with_current_mut(|p| p.text_color_rgb).unwrap_or(0x004A90E2);
                app_host::fill_rect(ws, left, top, (right - left).max(1), (bottom - top).max(1), rgb);
            }
            1
        }
        OP_REG_DELETE_VALUE => {
            let Some(kname) = uaccess::read_cstr(regs.rdx, 64) else { return 2; };
            let mut reg = WIN_REGISTRY.lock();
            ensure_registry_loaded(&mut reg);
            let before = reg.len();
            reg.retain(|(ek, _)| !ek.eq_ignore_ascii_case(&kname));
            if reg.len() < before {
                save_registry_disk(&reg);
                0 // ERROR_SUCCESS
            } else {
                2 // ERROR_FILE_NOT_FOUND
            }
        }
        OP_REG_ENUM_VALUE => {
            let idx = regs.rdx as usize;
            let name_ptr = regs.r8;
            let len_ptr = regs.r9;
            let mut reg = WIN_REGISTRY.lock();
            ensure_registry_loaded(&mut reg);
            if let Some((k, _)) = reg.get(idx) {
                let mut bytes = k.as_bytes().to_vec();
                bytes.push(0);
                if name_ptr != 0 {
                    let _ = uaccess::write_bytes(name_ptr, &bytes);
                }
                if len_ptr != 0 {
                    let _ = uaccess::write_u32(len_ptr, (bytes.len() - 1) as u32);
                }
                0 // ERROR_SUCCESS
            } else {
                259 // ERROR_NO_MORE_ITEMS
            }
        }
        OP_CREATE_THREAD => {
            // CreateThread(lpAttrs=r10, dwStackSize=rdx, lpStartAddress=r8, lpParameter=r9, dwFlags=[rsp+40], lpThreadId=[rsp+48])
            let start_addr = regs.r8;
            let param = regs.r9;
            let tid_ptr = uaccess::read_u64(regs.user_rsp + 48).unwrap_or(0);
            if start_addr < 0x1000 || !vmm::user_range_ok(start_addr, 1, false) {
                sched::set_last_error(WIN_ERROR_INVALID_PARAMETER);
                return 0;
            }
            let cr3 = vmm::current_cr3();
            let tid = NEXT_WIN_PID.fetch_add(1, Ordering::Relaxed) + 1;
            let stack_base = 0x0000_0000_6800_0000u64 + ((tid & 0x3F) * 0x2_0000);
            let stack_size = 64 * 1024usize;
            if vmm::map_user_range_in_cr3(cr3, stack_base, stack_size).is_none() {
                sched::set_last_error(WIN_ERROR_NOT_ENOUGH_MEMORY);
                return 0;
            }
            let stack_top = stack_base + stack_size as u64 - 16;
            if !uaccess::write_u64(stack_top, param) || !uaccess::write_u64(stack_top + 8, start_addr) {
                sched::set_last_error(WIN_ERROR_INVALID_ADDRESS);
                return 0;
            }
            match sched::spawn_thread_for_current(tid, WIN_THREAD_TRAMPOLINE_ADDR, stack_top, 0, 0, false) {
                Ok(real_tid) => {
                    let handle = {
                        let mut st = WIN_SYNC.lock();
                        let h = WIN_THREAD_HANDLE_BASE + st.next_handle;
                        st.next_handle = st.next_handle.wrapping_add(1);
                        st.thread_objs.push(WinThreadObj {
                            tid: real_tid,
                            cr3,
                            alive: true,
                            exited: false,
                            exit_code: 0,
                            handle_refs: 1,
                            waiters: Vec::new(),
                        });
                        st.thread_handles.push(WinThreadHandle { handle: h, cr3, tid: real_tid });
                        h
                    };
                    if tid_ptr != 0 {
                        let _ = uaccess::write_u32(tid_ptr, real_tid as u32);
                    }
                    handle as i64
                }
                Err(_) => {
                    sched::set_last_error(WIN_ERROR_NOT_ENOUGH_MEMORY);
                    0
                }
            }
        }
        OP_GET_ENV_VAR => {
            // GetEnvironmentVariableA(lpName=r10, lpBuffer=rdx, nSize=r8)
            let Some(name) = uaccess::read_cstr(regs.r10, 64) else { return 0; };
            let buf_ptr = regs.rdx;
            let cap = regs.r8 as usize;
            let mut env = WIN_ENV.lock();
            ensure_win_env(&mut env);
            if let Some((_, val)) = env.iter().find(|(k, _)| k.eq_ignore_ascii_case(&name)) {
                let b = val.as_bytes();
                if buf_ptr != 0 && cap > b.len() {
                    let _ = uaccess::write_bytes(buf_ptr, b);
                    let _ = uaccess::write_bytes(buf_ptr + b.len() as u64, &[0]);
                    return b.len() as i64;
                }
                return (b.len() + 1) as i64;
            }
            0
        }
        OP_SET_ENV_VAR => {
            let Some(name) = uaccess::read_cstr(regs.r10, 64) else { return 0; };
            let val = uaccess::read_cstr(regs.rdx, 256).unwrap_or_default();
            let mut env = WIN_ENV.lock();
            ensure_win_env(&mut env);
            if let Some(e) = env.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&name)) {
                e.1 = val;
            } else if env.len() < 64 {
                env.push((name, val));
            }
            1
        }
        OP_GET_SYSTEM_METRICS => {
            match regs.r10 as i32 {
                0 | 78 => 1280, // SM_CXSCREEN / SM_CXVIRTUALSCREEN
                1 | 79 => 800,  // SM_CYSCREEN / SM_CYVIRTUALSCREEN
                4 => 28,        // SM_CYCAPTION
                5 | 6 => 2,     // SM_CXBORDER / SM_CYBORDER
                16 => 1280,     // SM_CXFULLSCREEN
                17 => 740,      // SM_CYFULLSCREEN
                32 | 33 => 4,   // SM_CXFRAME / SM_CYFRAME
                80 => 1,        // SM_CMONITORS
                _ => 0,
            }
        }
        OP_GET_MODULE_FILENAME => {
            let name = sched::with_current_mut(|p| p.name.clone()).unwrap_or_else(|| String::from("APP.EXE"));
            let full = alloc::format!("C:\\{}", name);
            let b = full.as_bytes();
            let cap = regs.r8 as usize;
            if regs.rdx != 0 && cap > b.len() {
                let _ = uaccess::write_bytes(regs.rdx, b);
                let _ = uaccess::write_bytes(regs.rdx + b.len() as u64, &[0]);
                b.len() as i64
            } else {
                0
            }
        }
        OP_GET_TEMP_PATH => {
            let tmp = b"C:\\TEMP\\";
            let cap = regs.r10 as usize;
            if regs.rdx != 0 && cap > tmp.len() {
                let _ = uaccess::write_bytes(regs.rdx, tmp);
                let _ = uaccess::write_bytes(regs.rdx + tmp.len() as u64, &[0]);
                tmp.len() as i64
            } else {
                0
            }
        }
        OP_GET_FULL_PATH => {
            let Some(rel) = uaccess::read_cstr(regs.r10, 256) else { return 0; };
            let full = if rel.contains(':') { rel } else { alloc::format!("C:\\{}", rel.trim_start_matches('\\')) };
            let b = full.as_bytes();
            let cap = regs.rdx as usize;
            if regs.r8 != 0 && cap > b.len() {
                let _ = uaccess::write_bytes(regs.r8, b);
                let _ = uaccess::write_bytes(regs.r8 + b.len() as u64, &[0]);
                b.len() as i64
            } else {
                (b.len() + 1) as i64
            }
        }
        OP_GET_DEVICE_CAPS => {
            match regs.rdx as i32 {
                8 => 1280, // HORZRES
                10 => 800, // VERTRES
                12 => 32,  // BITSPIXEL
                14 => 1,   // PLANES
                88 | 90 => 96, // LOGPIXELSX / LOGPIXELSY
                _ => 0,
            }
        }
        OP_EXPAND_ENV => {
            // ExpandEnvironmentStringsA(lpSrc=r10, lpDst=rdx, nSize=r8)
            let Some(src) = uaccess::read_cstr(regs.r10, 256) else { return 0; };
            let mut out = src;
            let mut env = WIN_ENV.lock();
            ensure_win_env(&mut env);
            for (k, v) in env.iter() {
                let tok = alloc::format!("%{}%", k);
                if out.contains(&tok) {
                    out = out.replace(&tok, v);
                }
            }
            let b = out.as_bytes();
            if regs.rdx != 0 && (regs.r8 as usize) > b.len() {
                let _ = uaccess::write_bytes(regs.rdx, b);
                let _ = uaccess::write_bytes(regs.rdx + b.len() as u64, &[0]);
            }
            (b.len() + 1) as i64
        }
        OP_SET_DIBITS => {
            // SetDIBitsToDevice(hdc=r10, x=rdx, y=r8, w=r9, h=[rsp+40], ..., bits=[rsp+80])
            if let Some(ws) = sched::current_win_slot() {
                let w = (regs.r9 as usize).clamp(1, 1024);
                let h = (uaccess::read_i32(regs.user_rsp + 40).unwrap_or(16).max(1) as usize).min(768);
                let bits_ptr = uaccess::read_u64(regs.user_rsp + 80).unwrap_or(0);
                let need = w.saturating_mul(h).saturating_mul(4);
                if bits_ptr >= 0x1000 && need <= 4 * 1024 * 1024 {
                    if let Some(bytes) = uaccess::read_bytes(bits_ptr, need) {
                        app_host::blit_xrgb(ws, w, h, w * 4, &bytes);
                        return h as i64;
                    }
                }
            }
            0
        }
        OP_BITBLT => {
            if let Some(ws) = sched::current_win_slot() {
                let dx = regs.rdx as i32;
                let dy = regs.r8 as i32;
                let w = (regs.r9 as i32).clamp(1, 1024);
                let h = uaccess::read_i32(regs.user_rsp + 40).unwrap_or(16).clamp(1, 768);
                let rgb = sched::with_current_mut(|p| p.text_color_rgb).unwrap_or(0x004A90E2);
                app_host::fill_rect(ws, dx, dy, w, h, rgb);
            }
            1
        }
        OP_GET_WINDOW_RECT => {
            if regs.rdx != 0 {
                let (w, h) = sched::current_win_slot().map_or((640, 480), app_host::slot_size);
                let mut rect = [0u8; 16];
                rect[8..12].copy_from_slice(&(w as i32).to_le_bytes());
                rect[12..16].copy_from_slice(&(h as i32).to_le_bytes());
                let _ = uaccess::write_bytes(regs.rdx, &rect);
            }
            1
        }
        OP_GET_TEXT_EXTENT => {
            let len = regs.r8 as i32;
            if regs.r9 != 0 {
                let mut sz = [0u8; 8];
                sz[0..4].copy_from_slice(&(len.max(0) * 8).to_le_bytes());
                sz[4..8].copy_from_slice(&16i32.to_le_bytes());
                let _ = uaccess::write_bytes(regs.r9, &sz);
            }
            1
        }
        OP_GET_PROC_ADDRESS => {
            if let Some(fname) = uaccess::read_cstr(regs.rdx, 64) {
                let op = resolve_win32_op(&fname);
                if op != OP_UNKNOWN_API {
                    if let Some(addr) = alloc_dyn_stub_for_current(op) {
                        return addr as i64;
                    }
                    serial_println!("[Win32] Limite de stubs dinamicos atingido para {}", fname);
                    return 0;
                }
                serial_println!("[Win32] GetProcAddress nao encontrado: {}", fname);
            }
            0
        }

        _ => {
            let label = format!("op={:#x}", regs.rax);
            log_unknown_api_once(&label);
            0
        }
    }
}

/// Locates the PE32+ `.rsrc` resource directory `(rva, size)` for EXE icon/version extraction.
#[allow(dead_code)]
pub fn find_pe_rsrc_directory(pe_bytes: &[u8]) -> Option<(u32, u32)> {
    if pe_bytes.len() < 0x100 || &pe_bytes[0..2] != b"MZ" {
        return None;
    }
    let pe_off = u32::from_le_bytes([pe_bytes[0x3C], pe_bytes[0x3D], pe_bytes[0x3E], pe_bytes[0x3F]]) as usize;
    if pe_off + 24 > pe_bytes.len() || &pe_bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return None;
    }
    let opt_off = pe_off + 24;
    if opt_off + 112 + 24 > pe_bytes.len() {
        return None;
    }
    let magic = u16::from_le_bytes([pe_bytes[opt_off], pe_bytes[opt_off + 1]]);
    if magic != 0x020B {
        return None; // PE32+ only
    }
    // OptionalHeader64 DataDirectory[2] (IMAGE_DIRECTORY_ENTRY_RESOURCE) sits at opt_off + 112 + 2*8.
    let dd = opt_off + 112 + 16;
    let rva = u32::from_le_bytes([pe_bytes[dd], pe_bytes[dd + 1], pe_bytes[dd + 2], pe_bytes[dd + 3]]);
    let size = u32::from_le_bytes([pe_bytes[dd + 4], pe_bytes[dd + 5], pe_bytes[dd + 6], pe_bytes[dd + 7]]);
    if rva == 0 || size == 0 { None } else { Some((rva, size)) }
}

/// Default standard Windows environment variables exposed to PE32+ processes.
#[allow(dead_code)]
pub fn default_win32_env(name: &str) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("PATH") {
        Some("C:\\WINDOWS\\SYSTEM32;C:\\WINDOWS;C:\\LINUX")
    } else if name.eq_ignore_ascii_case("USERPROFILE") {
        Some("C:\\USERS\\PEDRO")
    } else if name.eq_ignore_ascii_case("TEMP") || name.eq_ignore_ascii_case("TMP") {
        Some("C:\\WINDOWS\\TEMP")
    } else if name.eq_ignore_ascii_case("WINDIR") || name.eq_ignore_ascii_case("SYSTEMROOT") {
        Some("C:\\WINDOWS")
    } else if name.eq_ignore_ascii_case("COMSPEC") {
        Some("C:\\WINDOWS\\SYSTEM32\\CMD.EXE")
    } else if name.eq_ignore_ascii_case("OS") {
        Some("Yasmin_NT")
    } else {
        None
    }
}

/// Per-executable compatibility profile for `wincompat` (DPI override, OS version, WS2 flags).
#[derive(Clone)]
#[allow(dead_code)]
pub struct WinCompatProfile {
    pub exe_name: String,
    pub dpi_scale_pct: u16,
    pub win_version: &'static str,
    pub force_nonblock_ws2: bool,
}

static WINCOMPAT_PROFILES: spin::Mutex<Vec<WinCompatProfile>> = spin::Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn set_wincompat_profile(profile: WinCompatProfile) {
    let mut list = WINCOMPAT_PROFILES.lock();
    if let Some(existing) = list.iter_mut().find(|p| p.exe_name.eq_ignore_ascii_case(&profile.exe_name)) {
        *existing = profile;
        return;
    }
    if list.len() < 64 {
        list.push(profile);
    }
}

#[allow(dead_code)]
pub fn get_wincompat_profile(exe_name: &str) -> Option<WinCompatProfile> {
    WINCOMPAT_PROFILES
        .lock()
        .iter()
        .find(|p| p.exe_name.eq_ignore_ascii_case(exe_name))
        .cloned()
}

/// Supported native Win32 control class identifiers (`CreateWindowExW`/`A`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum WinControlClass {
    Custom,
    Button,
    Edit,
    Static,
    ListBox,
    ComboBox,
    ProgressBar,
}

#[allow(dead_code)]
pub fn parse_win_control_class(name: &str) -> WinControlClass {
    if name.eq_ignore_ascii_case("BUTTON") {
        WinControlClass::Button
    } else if name.eq_ignore_ascii_case("EDIT") {
        WinControlClass::Edit
    } else if name.eq_ignore_ascii_case("STATIC") {
        WinControlClass::Static
    } else if name.eq_ignore_ascii_case("LISTBOX") {
        WinControlClass::ListBox
    } else if name.eq_ignore_ascii_case("COMBOBOX") {
        WinControlClass::ComboBox
    } else if name.eq_ignore_ascii_case("msctls_progress32") {
        WinControlClass::ProgressBar
    } else {
        WinControlClass::Custom
    }
}

/// Win32 `SetTimer` / `KillTimer` slot table integrated with the 100 Hz scheduler tick.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct WinTimer {
    pub pid: u64,
    pub timer_id: usize,
    pub interval_ticks: u64,
    pub next_fire_tick: u64,
}

static WIN_TIMERS: spin::Mutex<Vec<WinTimer>> = spin::Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn win_set_timer(pid: u64, timer_id: usize, elapse_ms: u32) {
    let interval = (elapse_ms.div_ceil(10).max(1)) as u64;
    let next = crate::arch::idt::ticks().saturating_add(interval);
    let mut list = WIN_TIMERS.lock();
    if let Some(t) = list.iter_mut().find(|t| t.pid == pid && t.timer_id == timer_id) {
        t.interval_ticks = interval;
        t.next_fire_tick = next;
        return;
    }
    if list.len() < 128 {
        list.push(WinTimer { pid, timer_id, interval_ticks: interval, next_fire_tick: next });
    }
}

#[allow(dead_code)]
pub fn win_kill_timer(pid: u64, timer_id: usize) -> bool {
    let mut list = WIN_TIMERS.lock();
    let before = list.len();
    list.retain(|t| !(t.pid == pid && t.timer_id == timer_id));
    list.len() < before
}

#[allow(dead_code)]
pub fn win_poll_due_timers(pid: u64, now_ticks: u64) -> Vec<usize> {
    let mut due = Vec::new();
    let mut list = WIN_TIMERS.lock();
    for t in list.iter_mut() {
        if t.pid == pid && now_ticks >= t.next_fire_tick {
            due.push(t.timer_id);
            t.next_fire_tick = now_ticks.saturating_add(t.interval_ticks);
        }
    }
    due
}

/// Parses PE32+ `.pdata` (Exception Directory, DataDirectory[3]) and `.tls` (DataDirectory[9]).
#[allow(dead_code)]
pub fn find_pe_pdata_and_tls(pe_bytes: &[u8]) -> (Option<(u32, u32)>, Option<(u32, u32)>) {
    let dir = |index: usize| -> Option<(u32, u32)> {
        if pe_bytes.len() < 0x100 || &pe_bytes[0..2] != b"MZ" {
            return None;
        }
        let pe_off = u32::from_le_bytes([pe_bytes[0x3C], pe_bytes[0x3D], pe_bytes[0x3E], pe_bytes[0x3F]]) as usize;
        if pe_off + 24 > pe_bytes.len() || &pe_bytes[pe_off..pe_off + 4] != b"PE\0\0" {
            return None;
        }
        let opt_off = pe_off + 24;
        let dd = opt_off + 112 + index * 8;
        if dd + 8 > pe_bytes.len() {
            return None;
        }
        let rva = u32::from_le_bytes([pe_bytes[dd], pe_bytes[dd + 1], pe_bytes[dd + 2], pe_bytes[dd + 3]]);
        let size = u32::from_le_bytes([pe_bytes[dd + 4], pe_bytes[dd + 5], pe_bytes[dd + 6], pe_bytes[dd + 7]]);
        if rva == 0 || size == 0 { None } else { Some((rva, size)) }
    };
    (dir(3), dir(9))
}

/// Per-process Win32 environment block backed by `default_win32_env()`.
static WIN_ENV_VARS: spin::Mutex<Vec<(u64, String, String)>> = spin::Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn win_set_env(pid: u64, name: &str, value: &str) {
    let mut list = WIN_ENV_VARS.lock();
    if let Some((_, _, v)) = list.iter_mut().find(|(p, k, _)| *p == pid && k.eq_ignore_ascii_case(name)) {
        *v = String::from(value);
        return;
    }
    if list.len() < 256 {
        list.push((pid, String::from(name), String::from(value)));
    }
}

#[allow(dead_code)]
pub fn win_get_env(pid: u64, name: &str) -> Option<String> {
    if let Some((_, _, v)) = WIN_ENV_VARS.lock().iter().find(|(p, k, _)| *p == pid && k.eq_ignore_ascii_case(name)) {
        return Some(v.clone());
    }
    default_win32_env(name).map(String::from)
}

/// Expands `%VAR%` tokens using per-process Win32 environment variables (`ExpandEnvironmentStringsW`).
#[allow(dead_code)]
pub fn expand_win32_env_strings(pid: u64, input: &str) -> String {
    let mut out = String::new();
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            let mut key = String::new();
            let mut closed = false;
            while let Some(c) = chars.next() {
                if c == '%' {
                    closed = true;
                    break;
                }
                key.push(c);
            }
            if closed && !key.is_empty() {
                if let Some(val) = win_get_env(pid, &key) {
                    out.push_str(&val);
                } else {
                    out.push('%');
                    out.push_str(&key);
                    out.push('%');
                }
            } else {
                out.push('%');
                out.push_str(&key);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Strips ANSI escape sequences (`ESC [ ... m`) for Win32 console text rendering.
#[allow(dead_code)]
pub fn strip_ansi_escapes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_esc = false;
    for ch in input.chars() {
        if in_esc {
            if ch.is_ascii_alphabetic() {
                in_esc = false;
            }
        } else if ch == '\x1b' {
            in_esc = true;
        } else {
            out.push(ch);
        }
    }
    out
}

/// Resolves standard `SHELL32!SHGetFolderPathW` CSIDL identifiers.
#[allow(dead_code)]
pub fn sh_known_folder_path(csidl: u32) -> Option<&'static str> {
    match csidl & 0xFF {
        0x00 | 0x10 => Some("C:\\USERS\\PEDRO\\DESKTOP"),
        0x05 => Some("C:\\USERS\\PEDRO\\DOCUMENTS"),
        0x0D => Some("C:\\USERS\\PEDRO\\MUSIC"),
        0x1A | 0x1C => Some("C:\\USERS\\PEDRO\\APPDATA"),
        0x24 => Some("C:\\WINDOWS"),
        0x25 => Some("C:\\WINDOWS\\SYSTEM32"),
        _ => None,
    }
}

/// Translates Windows `C:\...` CLI paths into Unix `/...` form for hybrid `.EXE`/`.ELF` calls.
#[allow(dead_code)]
pub fn translate_win_to_unix_arg(arg: &str) -> String {
    let trimmed = arg.trim();
    if let Some(rest) = trimmed.strip_prefix("C:\\").or_else(|| trimmed.strip_prefix("c:\\")) {
        format!("/{}", rest.replace('\\', "/"))
    } else if let Some(rest) = trimmed.strip_prefix("C:/").or_else(|| trimmed.strip_prefix("c:/")) {
        format!("/{}", rest)
    } else {
        String::from(trimmed)
    }
}

/// Fills buffer with cryptographically secure random bytes (`ADVAPI32!CryptGenRandom`).
#[allow(dead_code)]
pub fn advapi_crypt_gen_random(dst: &mut [u8]) -> bool {
    crate::rng::fill(dst);
    true
}

/// `WINMM!PlaySound` tone duration helper forwarding to kernel PC speaker/audio backend.
#[allow(dead_code)]
pub fn winmm_play_beep(freq_hz: u32, duration_ms: u32) {
    crate::drivers::audio::play_tone(freq_hz.clamp(80, 8000), duration_ms.clamp(10, 2000));
}

pub fn format_reaped_report(res: &ReapedProc) -> String {
    format!(
        "=== SUBSISTEMA WINDOWS PE64 (RING 3 + VFS + CR3 ISOLADO) ===\nExecutavel: {}  |  PID: {}  |  Exit: {}\nIAT Win32: {} funcoes  |  {} paginas liberadas\n------------------------------------------------------------\n{}",
        res.name, res.pid, res.exit_code, res.resolved_imports, res.pages_freed, res.output
    )
}
