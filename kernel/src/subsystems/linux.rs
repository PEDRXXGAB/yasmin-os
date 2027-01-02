use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts;

use crate::arch::{cpu_meter, idt};
use crate::arch::syscall::SyscallRegs;
use crate::fs::{installer, vfs::{
    self, EBADF, EFAULT, EINVAL, EMFILE, EPIPE, FileHandle, ReadPoll, VfsStat, WritePoll,
}};
use crate::gui::app_host::{self, AppEvent};
use crate::memory::{pmm, uaccess, vmm};
use crate::net;
use crate::sched::{self, ProcKind, ReapedProc};
use crate::serial_println;

const USER_ADDR_LIMIT: u64 = 0x0000_7FFF_FFFF_F000;
const USER_STACK_BASE: u64 = 0x0000_0000_7000_0000;
const USER_STACK_SIZE: usize = 64 * 1024;

static NEXT_PID: AtomicU64 = AtomicU64::new(1000);
#[derive(Clone, Copy)]
struct FutexWaiter {
    cr3: u64,
    uaddr: u64,
    pid: u64,
    bitset: u32,
}

// Fila de espera bloqueante real para SYS_futex(202), sem polling nem clamp de 500 ms.
static FUTEX_WAITERS: Mutex<Vec<FutexWaiter>> = Mutex::new(Vec::new());

/// Acorda ate `max_wake` threads bloqueadas em `(cr3, uaddr)` que correspondam a `bitset`.
fn futex_wake_bitset(cr3: u64, uaddr: u64, max_wake: usize, bitset: u32) -> i64 {
    if max_wake == 0 {
        return 0;
    }
    let mut to_wake: Vec<u64> = Vec::new();
    {
        let mut q = FUTEX_WAITERS.lock();
        let mut idx = 0usize;
        while idx < q.len() && to_wake.len() < max_wake {
            if q[idx].cr3 == cr3 && q[idx].uaddr == uaddr && (q[idx].bitset & bitset) != 0 {
                let w = q.remove(idx);
                to_wake.push(w.pid);
            } else {
                idx += 1;
            }
        }
    }
    let woken = to_wake.len() as i64;
    for pid in to_wake {
        sched::wake_object_waiter(pid);
    }
    woken
}

/// Usado por `sched::exit_current` ao zerar `clear_tid` (CLONE_CHILD_CLEARTID / pthread_join).
pub fn futex_wake_addr(cr3: u64, uaddr: u64, max_wake: usize) -> i64 {
    futex_wake_bitset(cr3, uaddr, max_wake, u32::MAX)
}

/// Converte `timespec` do userspace em deadline em ticks (sem clamp arbitrario).
/// Retorna `Ok(None)` para `ts_ptr == 0` (espera infinita) ou `Ok(Some(deadline_ticks))`.
fn futex_parse_deadline(ts_ptr: u64, absolute: bool, clock_realtime: bool) -> Result<Option<u64>, i64> {
    if ts_ptr == 0 {
        return Ok(None);
    }
    let Some(ts) = uaccess::read_bytes(ts_ptr, 16) else {
        return Err(EFAULT);
    };
    let secs = i64::from_le_bytes([ts[0], ts[1], ts[2], ts[3], ts[4], ts[5], ts[6], ts[7]]);
    let nsecs = i64::from_le_bytes([ts[8], ts[9], ts[10], ts[11], ts[12], ts[13], ts[14], ts[15]]);
    if secs < 0 || !(0..1_000_000_000).contains(&nsecs) {
        return Err(EINVAL);
    }
    let ts_ms = (secs as u64)
        .saturating_mul(1000)
        .saturating_add((nsecs as u64).div_ceil(1_000_000));
    if absolute {
        let now_ms = clock_ms(clock_realtime);
        if ts_ms <= now_ms {
            return Ok(Some(idt::ticks()));
        }
        let delta_ticks = ts_ms.saturating_sub(now_ms).div_ceil(10);
        Ok(Some(idt::ticks().saturating_add(delta_ticks)))
    } else {
        let wait_ticks = ts_ms.div_ceil(10);
        Ok(Some(idt::ticks().saturating_add(wait_ticks)))
    }
}

/// Bloqueia a thread atual no escalonador (sem polling) ate `FUTEX_WAKE` ou `deadline`.
fn futex_wait_bitset(cr3: u64, uaddr: u64, expected: u32, ts_ptr: u64, absolute: bool, clock_realtime: bool, bitset: u32) -> i64 {
    if bitset == 0 {
        return EINVAL;
    }
    let deadline = match futex_parse_deadline(ts_ptr, absolute, clock_realtime) {
        Ok(d) => d,
        Err(e) => return e,
    };

    let Some(bytes) = uaccess::read_bytes(uaddr, 4) else { return EFAULT; };
    let cur = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if cur != expected {
        return -11; // -EAGAIN
    }
    if let Some(d) = deadline {
        if idt::ticks() >= d {
            return -110; // -ETIMEDOUT
        }
    }

    let pid = sched::current_pid();
    sched::clear_wake_pending();
    {
        let mut q = FUTEX_WAITERS.lock();
        if q.len() >= sched::MAX_TASKS.saturating_mul(2) {
            return -12; // -ENOMEM
        }
        q.push(FutexWaiter { cr3, uaddr, pid, bitset });
    }

    // Re-verifica apos enfileirar para evitar lost-wakeup entre leitura e park.
    let recheck = uaccess::read_bytes(uaddr, 4);
    match recheck {
        None => {
            FUTEX_WAITERS.lock().retain(|w| !(w.cr3 == cr3 && w.uaddr == uaddr && w.pid == pid));
            return EFAULT;
        }
        Some(b) => {
            let cur2 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            if cur2 != expected {
                FUTEX_WAITERS.lock().retain(|w| !(w.cr3 == cr3 && w.uaddr == uaddr && w.pid == pid));
                return -11; // -EAGAIN
            }
        }
    }

    loop {
        let still_queued = FUTEX_WAITERS
            .lock()
            .iter()
            .any(|w| w.cr3 == cr3 && w.uaddr == uaddr && w.pid == pid);
        if !still_queued {
            return 0;
        }
        if let Some(d) = deadline {
            if idt::ticks() >= d {
                FUTEX_WAITERS
                    .lock()
                    .retain(|w| !(w.cr3 == cr3 && w.uaddr == uaddr && w.pid == pid));
                return -110; // -ETIMEDOUT
            }
        }
        sched::park_for_object(deadline);
    }
}

/// Remove ate `max_wake` waiters de `uaddr` (acordando-os) e move ate `max_requeue` para `uaddr2`.
fn futex_requeue(cr3: u64, uaddr: u64, uaddr2: u64, max_wake: usize, max_requeue: usize, expected: Option<u32>) -> i64 {
    if let Some(exp) = expected {
        let Some(bytes) = uaccess::read_bytes(uaddr, 4) else { return EFAULT; };
        let cur = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if cur != exp {
            return -11; // -EAGAIN
        }
    }
    let mut to_wake: Vec<u64> = Vec::new();
    let mut requeued = 0i64;
    {
        let mut q = FUTEX_WAITERS.lock();
        let mut idx = 0usize;
        while idx < q.len() {
            if q[idx].cr3 == cr3 && q[idx].uaddr == uaddr {
                if to_wake.len() < max_wake {
                    let w = q.remove(idx);
                    to_wake.push(w.pid);
                    continue;
                } else if requeued < max_requeue as i64 {
                    q[idx].uaddr = uaddr2;
                    requeued += 1;
                } else {
                    break;
                }
            }
            idx += 1;
        }
    }
    let woken = to_wake.len() as i64;
    for pid in to_wake {
        sched::wake_object_waiter(pid);
    }
    if expected.is_some() {
        woken + requeued
    } else {
        woken
    }
}

/// Implementa `FUTEX_WAKE_OP(5)` segundo `futex(2)`.
fn futex_wake_op(cr3: u64, uaddr: u64, uaddr2: u64, max_wake: usize, max_wake2: usize, val3: u32) -> i64 {
    let op_type = (val3 >> 28) & 0xF;
    let cmp_type = (val3 >> 24) & 0xF;
    let mut oparg = (val3 >> 12) & 0xFFF;
    let cmparg = (val3 & 0xFFF) as i32;
    if (op_type & 0x8) != 0 {
        oparg = 1u32.wrapping_shl(oparg & 31);
    }

    let Some(old_bytes) = uaccess::read_bytes(uaddr2, 4) else { return EFAULT; };
    let old_val = u32::from_le_bytes([old_bytes[0], old_bytes[1], old_bytes[2], old_bytes[3]]);
    let new_val = match op_type & 0x7 {
        0 => oparg,                      // FUTEX_OP_SET
        1 => old_val.wrapping_add(oparg),// FUTEX_OP_ADD
        2 => old_val | oparg,            // FUTEX_OP_OR
        3 => old_val & !oparg,           // FUTEX_OP_ANDN
        4 => old_val ^ oparg,            // FUTEX_OP_XOR
        _ => return EINVAL,
    };
    if !uaccess::write_u32(uaddr2, new_val) {
        return EFAULT;
    }

    let mut woken = futex_wake_bitset(cr3, uaddr, max_wake, u32::MAX);
    let old_i = old_val as i32;
    let matched = match cmp_type {
        0 => old_i == cmparg, // FUTEX_OP_CMP_EQ
        1 => old_i != cmparg, // FUTEX_OP_CMP_NE
        2 => old_i < cmparg,  // FUTEX_OP_CMP_LT
        3 => old_i <= cmparg, // FUTEX_OP_CMP_LE
        4 => old_i > cmparg,  // FUTEX_OP_CMP_GT
        5 => old_i >= cmparg, // FUTEX_OP_CMP_GE
        _ => return EINVAL,
    };
    if matched {
        woken += futex_wake_bitset(cr3, uaddr2, max_wake2, u32::MAX);
    }
    woken
}
static RAM_SYMLINKS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

const MAX_SYMLINKS: usize = 4096;

struct InotifyWatch {
    wd: i32,
    vfs_watch_id: u64,
    #[allow(dead_code)]
    mask: u32,
    path: String,
}

struct InotifyInstance {
    handle_key: usize,
    next_wd: i32,
    watches: Vec<InotifyWatch>,
}

static INOTIFY_INSTANCES: Mutex<Vec<InotifyInstance>> = Mutex::new(Vec::new());
static FD_PATHS: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());

fn track_fd_path(handle: &FileHandle, cwd: &str, path: &str) {
    let key = alloc::sync::Arc::as_ptr(handle) as usize;
    let full = symlink_key(cwd, path);
    let mut map = FD_PATHS.lock();
    if let Some((_, existing)) = map.iter_mut().find(|(k, _)| *k == key) {
        *existing = full;
    } else if map.len() < 1024 {
        map.push((key, full));
    }
}

fn untrack_fd_resources(handle: &FileHandle) {
    let key = alloc::sync::Arc::as_ptr(handle) as usize;
    FD_PATHS.lock().retain(|(k, _)| *k != key);
    INOTIFY_INSTANCES.lock().retain(|i| i.handle_key != key);
}

fn lookup_fd_path(handle: &FileHandle) -> Option<String> {
    let key = alloc::sync::Arc::as_ptr(handle) as usize;
    if let Some((_, p)) = FD_PATHS.lock().iter().find(|(k, _)| *k == key) {
        return Some(p.clone());
    }
    let g = handle.lock();
    if let vfs::OpenFileKind::Ext2File { path, .. } = &g.kind {
        return Some(path.clone());
    }
    None
}

fn inotify_fd_has_event(handle_key: usize) -> bool {
    let watch_ids: Vec<u64> = {
        let instances = INOTIFY_INSTANCES.lock();
        let Some(inst) = instances.iter().find(|i| i.handle_key == handle_key) else {
            return false;
        };
        inst.watches.iter().map(|w| w.vfs_watch_id).collect()
    };
    watch_ids.into_iter().any(vfs::poll_fs_change)
}

pub fn register_ram_symlink(linkpath: &str, target: &str) {
    let mut syms = RAM_SYMLINKS.lock();
    if let Some((_, v)) = syms.iter_mut().find(|(k, _)| k == linkpath) {
        *v = String::from(target);
    } else if syms.len() < MAX_SYMLINKS {
        syms.push((String::from(linkpath), String::from(target)));
    }
    drop(syms);
    let _ = vfs::create_symlink(linkpath, target);
}

fn symlink_key(cwd: &str, path: &str) -> String {
    if path.starts_with('/') {
        String::from(path)
    } else if cwd.ends_with('/') {
        format!("{}{}", cwd, path)
    } else {
        format!("{}/{}", cwd, path)
    }
}

fn write_linux_symlink_stat(user_ptr: u64, target_len: usize) -> i64 {
    let mut buf = [0u8; 144];
    let mode: u32 = 0o120777; // S_IFLNK | 0777
    buf[0..8].copy_from_slice(&1u64.to_le_bytes());
    buf[8..16].copy_from_slice(&0xDEAD_0001u64.to_le_bytes());
    buf[16..24].copy_from_slice(&1u64.to_le_bytes());
    buf[24..28].copy_from_slice(&mode.to_le_bytes());
    buf[48..56].copy_from_slice(&(target_len as i64).to_le_bytes());
    buf[56..64].copy_from_slice(&4096i64.to_le_bytes());
    if uaccess::write_bytes(user_ptr, &buf) { 0 } else { EFAULT }
}

#[derive(Clone)]
struct DemandExt2Map {
    cr3: u64,
    start: u64,
    end: u64,
    ino: u32,
    file_off: usize,
    file_bytes: usize,
}
static DEMAND_EXT2_MAPS: Mutex<Vec<DemandExt2Map>> = Mutex::new(Vec::new());
// (cr3, [(sa_handler, sa_flags, sa_restorer, sa_mask); 65]) — suporta sinais 1..=64 (incluindo SIGRTMIN..SIGRTMAX usados pelo Go/Ollama!)
static SIG_HANDLERS: Mutex<Vec<(u64, [(u64, u64, u64, u64); 65])>> = Mutex::new(Vec::new());
// (tgid, pending_sigmask) para entrega real de sinais a sigwait / SYS_rt_sigtimedwait (ex.: VLC main loop)
static PENDING_SIGNALS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

fn queue_signal(tgid: u64, sig: i32) {
    if tgid == 0 || sig < 1 || sig > 64 { return; }
    let bit = 1u64 << ((sig - 1) as u32);
    let mut q = PENDING_SIGNALS.lock();
    if let Some(entry) = q.iter_mut().find(|(t, _)| *t == tgid) {
        entry.1 |= bit;
    } else if q.len() < 128 {
        q.push((tgid, bit));
    }
}

fn take_pending_signal(tgid: u64, wait_mask: u64) -> Option<i32> {
    let mut q = PENDING_SIGNALS.lock();
    let pos = q.iter().position(|(t, _)| *t == tgid)?;
    let hit = q[pos].1 & wait_mask;
    if hit == 0 { return None; }
    let bit_idx = hit.trailing_zeros();
    q[pos].1 &= !(1u64 << bit_idx);
    if q[pos].1 == 0 {
        q.swap_remove(pos);
    }
    Some((bit_idx + 1) as i32)
}

/// Monta um frame minimalista `ucontext_t` + `siginfo_t` em Ring 3 para entrega de `SIGSEGV`/`SIGFPE` (base HotSpot JVM).
#[allow(dead_code)]
pub fn build_sig_ucontext_frame(sig: usize, fault_addr: u64, rip: u64, rsp: u64) -> Option<(u64, u64)> {
    if sig == 0 || sig >= 65 { return None; }
    let cr3 = vmm::current_cr3();
    let (handler, _flags, restorer, _mask) = SIG_HANDLERS
        .lock()
        .iter()
        .find(|(c, _)| *c == cr3)
        .map(|(_, arr)| arr[sig])?;
    if handler == 0 || handler == 1 || restorer == 0 {
        return None;
    }
    let frame_size = 512u64;
    // System V AMD64 ABI: ao entrar em sa_handler com o endereco de retorno em [RSP],
    // RSP precisa ser 16n + 8 (equivalente a apos uma instrucao `call`), para que `push rbp` alinhe RBP em 16 bytes!
    let new_rsp = ((rsp.saturating_sub(frame_size + 128)) & !0xF).saturating_sub(8);
    if new_rsp < 0x1000 || !vmm::user_range_ok(new_rsp, frame_size as usize, true) {
        return None;
    }
    let mut frame = [0u8; 512];
    let saved_mask = sched::current_sigmask();
    frame[0..8].copy_from_slice(&restorer.to_le_bytes());      // endereco de retorno -> rt_sigreturn
    frame[8..12].copy_from_slice(&(sig as i32).to_le_bytes()); // siginfo.si_signo
    frame[24..32].copy_from_slice(&fault_addr.to_le_bytes());  // siginfo.si_addr
    frame[48..56].copy_from_slice(&saved_mask.to_le_bytes());  // sigmask salva para rt_sigreturn
    frame[208..216].copy_from_slice(&rsp.to_le_bytes());       // ucontext.uc_mcontext.gregs[RSP]
    frame[216..224].copy_from_slice(&rip.to_le_bytes());       // ucontext.uc_mcontext.gregs[RIP]
    if !uaccess::write_bytes(new_rsp, &frame) {
        return None;
    }
    Some((handler, new_rsp))
}

pub fn demand_maps_for_cr3(cr3: u64) -> Vec<(u64, u64)> {
    DEMAND_EXT2_MAPS
        .lock()
        .iter()
        .filter(|m| m.cr3 == cr3)
        .map(|m| (m.start, m.end))
        .collect()
}

#[derive(Clone, Copy)]
struct DemandAnonRange {
    cr3: u64,
    start: u64,
    end: u64,
    writable: bool,
}

static DEMAND_ANON_RANGES: Mutex<Vec<DemandAnonRange>> = Mutex::new(Vec::new());
static DEMAND_ANON_FAULTS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Registers a large anonymous lazy `mmap` range whose pages are zero-filled on first `#PF`.
#[allow(dead_code)]
pub fn register_demand_anon_range(cr3: u64, start: u64, end: u64, writable: bool) {
    if cr3 == 0 || start >= end || start < 0x1000 {
        return;
    }
    DEMAND_ANON_RANGES.lock().push(DemandAnonRange {
        cr3,
        start: start & !0xFFF,
        end: (end + 0xFFF) & !0xFFF,
        writable,
    });
}

#[allow(dead_code)]
pub fn demand_anon_fault_count() -> u64 {
    DEMAND_ANON_FAULTS.load(core::sync::atomic::Ordering::Relaxed)
}

pub fn cleanup_demand_maps(cr3: u64) {
    DEMAND_EXT2_MAPS.lock().retain(|m| m.cr3 != cr3);
    DEMAND_ANON_RANGES.lock().retain(|m| m.cr3 != cr3);
    SIG_HANDLERS.lock().retain(|(c, _)| *c != cr3);
}

pub fn clone_demand_maps(parent_cr3: u64, child_cr3: u64) {
    let mut maps = DEMAND_EXT2_MAPS.lock();
    let cloned: Vec<DemandExt2Map> = maps
        .iter()
        .filter(|m| m.cr3 == parent_cr3)
        .cloned()
        .map(|mut m| {
            m.cr3 = child_cr3;
            m
        })
        .collect();
    maps.extend(cloned);
    drop(maps);

    let mut anon = DEMAND_ANON_RANGES.lock();
    let cloned_anon: Vec<DemandAnonRange> = anon
        .iter()
        .filter(|m| m.cr3 == parent_cr3)
        .copied()
        .map(|mut m| {
            m.cr3 = child_cr3;
            m
        })
        .collect();
    anon.extend(cloned_anon);
}

pub fn try_handle_demand_page_fault(fault_addr: u64) -> bool {
    let page = fault_addr & !0xFFF;
    let cr3 = vmm::current_cr3();
    let found = {
        let maps = DEMAND_EXT2_MAPS.lock();
        maps.iter().rev().find(|m| m.cr3 == cr3 && page >= m.start && page < m.end).cloned()
    };
    let Some(m) = found else {
        // Fallback: check anonymous lazy mmap demand-paging ranges.
        let anon_hit = DEMAND_ANON_RANGES
            .lock()
            .iter()
            .rev()
            .find(|m| m.cr3 == cr3 && page >= m.start && page < m.end)
            .copied();
        let Some(range) = anon_hit else { return false; };
        if vmm::user_page_present(page) { return false; }
        let Some(added) = vmm::map_user_range_in_cr3(cr3, page, 4096) else {
            return false;
        };
        if !range.writable {
            let _ = vmm::protect_user_range(cr3, page, 4096, false, vmm::nx_supported());
        }
        DEMAND_ANON_FAULTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        sched::with_current_mut(|p| p.pages_mapped += added);
        return true;
    };
    // Mapeia janela de 64 KB (16 paginas) por #PF para reduzir roundtrips de fault em 4x!
    let win_start = page;
    // A backwards fault must not overwrite relocated pages already in memory.
    if vmm::user_page_present(page) { return false; }
    let limit = ((m.end - page) as usize).min(131_072);
    let win_len = (4096..limit).step_by(4096)
        .find(|&offset| vmm::user_page_present(page + offset as u64))
        .unwrap_or(limit);
    let rel = (win_start - m.start) as usize;
    let mut buf = alloc::vec![0u8; win_len];
    if rel < m.file_bytes {
        let want = (m.file_bytes - rel).min(win_len);
        let Some(file_off) = m.file_off.checked_add(rel) else { return false; };
        let Ok(got) = crate::fs::ext2::read_range(m.ino, file_off, &mut buf[..want]) else {
            return false;
        };
        if got < win_len {
            buf[got..].fill(0);
        }
    }
    let Some(added) = vmm::map_user_range_in_cr3(cr3, win_start, win_len) else {
        return false;
    };
    sched::with_current_mut(|p| p.pages_mapped += added);
    unsafe {
        core::ptr::copy_nonoverlapping(buf.as_ptr(), win_start as *mut u8, win_len);
    }
    true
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

fn write_cstr_buf(dst: &mut [u8], s: &str) {
    dst.fill(0);
    let bytes = s.as_bytes();
    let n = bytes.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&bytes[..n]);
}

/// Escreve `struct stat` de 144 bytes no layout exato da ABI Linux x86_64!
fn write_linux_stat(user_ptr: u64, st: &VfsStat) -> i64 {
    let mut buf = [0u8; 144];
    let file_type: u32 = if st.is_dir {
        0o040000 // S_IFDIR
    } else if st.is_dev {
        0o020000 // S_IFCHR
    } else {
        0o100000 // S_IFREG
    };
    let mode = file_type | u32::from(st.mode & 0o7777);
    buf[0..8].copy_from_slice(&1u64.to_le_bytes());              // st_dev
    buf[8..16].copy_from_slice(&st.ino.to_le_bytes());           // st_ino
    buf[16..24].copy_from_slice(&1u64.to_le_bytes());            // st_nlink
    buf[24..28].copy_from_slice(&mode.to_le_bytes());            // st_mode
    buf[28..32].copy_from_slice(&st.uid.to_le_bytes());          // st_uid
    buf[32..36].copy_from_slice(&st.gid.to_le_bytes());          // st_gid
    buf[48..56].copy_from_slice(&(st.size as i64).to_le_bytes());// st_size
    buf[56..64].copy_from_slice(&4096i64.to_le_bytes());         // st_blksize
    buf[64..72].copy_from_slice(&((st.size.div_ceil(512)) as i64).to_le_bytes()); // st_blocks
    if uaccess::write_bytes(user_ptr, &buf) { 0 } else { EFAULT }
}

fn clock_ms(realtime: bool) -> u64 {
    let ticks = idt::ticks();
    if realtime {
        crate::drivers::rtc::unix_seconds(ticks) * 1000 + (ticks % 100) * 10
    } else {
        ticks * 10
    }
}

pub fn spawn_firefox(from_shell:bool)->Result<u64,&'static str>{
    if sched::has_running_name("firefox") {
        return Err("Mozilla Firefox ja esta abrindo/em execucao!");
    }
    let exe="/opt/firefox/firefox-bin";
    let elf=crate::fs::ext2::read_file(exe,16*1024*1024).ok_or("Firefox ESR ausente no disco EXT2")?;
    vfs::init_firefox_profile();
    spawn_elf_with_env("firefox",&elf,&[exe,"--no-remote","--width","1000","--height","620","--profile","/home/yasmin/firefox","https://www.google.com/"],"/opt/firefox",None,from_shell)
}

pub fn spawn_elf(name: &str, elf: &[u8], launched_from_shell: bool) -> Result<u64, &'static str> {
    let args = [name];
    spawn_elf_with_env(name, elf, &args, "/", None, launched_from_shell)
}

pub fn spawn_linux_path(path: &str, from_shell: bool) -> Result<u64, &'static str> {
    let pid = sched::current_pid();
    let canonical = vfs::components_to_unix(&vfs::normalize_components("/", path));
    if !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::EXEC)
        || !crate::subsystems::pledge::check_unveil_exec(pid, &canonical)
    {
        return Err("EPERM: exec bloqueado pela política do processo");
    }
    let bytes = vfs::ramfs_read_file(path)
        .or_else(|| crate::fs::ext2::read_file(path, 16 * 1024 * 1024))
        .ok_or("Binario Linux nao encontrado em /usr ou /rootfs")?;
    if bytes.starts_with(b"#!") {
        if let Some(line) = bytes[2..].split(|&b| b == b'\n' || b == b'\r').next() {
            if let Ok(shebang) = core::str::from_utf8(line) {
                let interp = shebang.trim().split_whitespace().next().unwrap_or("/bin/sh");
                if let Some(ibytes) = vfs::ramfs_read_file(interp)
                    .or_else(|| crate::fs::ext2::read_file(interp, 16 * 1024 * 1024))
                {
                    let iname = interp.rsplit('/').next().unwrap_or(interp);
                    return spawn_elf_with_env(iname, &ibytes, &[interp, path], "/", None, from_shell);
                }
            }
        }
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    spawn_elf_with_env(name, &bytes, &[path], "/", None, from_shell)
}

const NETSURF_BINS: [&str; 4] = [
    "/usr/bin/netsurf-gtk",
    "/usr/bin/netsurf-fb",
    "/usr/bin/netsurf",
    "/opt/netsurf/netsurf",
];

pub fn is_netsurf_available() -> bool {
    NETSURF_BINS.iter().any(|exe| {
        vfs::ramfs_exists(exe)
            || (crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path(exe).is_some())
    })
}

pub fn spawn_netsurf(from_shell: bool) -> Result<u64, &'static str> {
    if sched::has_running_name("netsurf-gtk")
        || sched::has_running_name("netsurf-fb")
        || sched::has_running_name("netsurf")
    {
        return Err("NetSurf ja esta em execucao!");
    }
    for exe in NETSURF_BINS {
        if let Some(elf) = vfs::ramfs_read_file(exe)
            .or_else(|| crate::fs::ext2::read_file(exe, 16 * 1024 * 1024))
        {
            for dir in ["/home/yasmin/.netsurf", "/home/yasmin/.cache", "/tmp", "/dev/shm"] {
                vfs::ramfs_mkdir_p(dir);
            }
            let name = exe.rsplit('/').next().unwrap_or("netsurf");
            return spawn_elf_with_env(name, &elf, &[exe], "/", None, from_shell);
        }
    }
    Err("NetSurf ausente (instale com YASMIN_NETSURF=1 ou ypkg deb)")
}

const OLLAMA_BINS: [&str; 3] = [
    "/usr/local/bin/ollama",
    "/usr/bin/ollama",
    "/opt/ollama/ollama",
];

pub fn is_ollama_available() -> bool {
    OLLAMA_BINS.iter().any(|exe| {
        vfs::ramfs_exists(exe)
            || (crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path(exe).is_some())
    })
}

pub fn spawn_ollama(user_args: &[&str], from_shell: bool) -> Result<u64, &'static str> {
    for exe in OLLAMA_BINS {
        if let Some(elf) = vfs::ramfs_read_file(exe)
            .or_else(|| crate::fs::ext2::read_file(exe, 96 * 1024 * 1024))
        {
            for dir in ["/home/yasmin/.ollama/models", "/tmp", "/dev/shm"] {
                vfs::ramfs_mkdir_p(dir);
            }
            let mut argv: Vec<&str> = Vec::with_capacity(user_args.len() + 2);
            argv.push(exe);
            if user_args.is_empty() {
                argv.push("--version");
            } else {
                argv.extend_from_slice(user_args);
            }
            return spawn_elf_with_env("ollama", &elf, &argv, "/home/yasmin", None, from_shell);
        }
    }
    Err("Ollama ausente no RootFS EXT2 (monte a ISO Batch 1 com /boot/rootfs.ext2)")
}

const GIMP_BINS: [&str; 4] = [
    "/usr/bin/gimp-3.2",
    "/usr/bin/gimp-3.0",
    "/usr/bin/gimp",
    "/opt/gimp/bin/gimp",
];

pub fn is_gimp_available() -> bool {
    GIMP_BINS.iter().any(|exe| {
        vfs::ramfs_exists(exe)
            || (crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path(exe).is_some())
    })
}

pub fn spawn_gimp(from_shell: bool) -> Result<u64, &'static str> {
    if sched::has_running_name("gimp") {
        return Err("GIMP ja esta em execucao!");
    }
    for exe in GIMP_BINS {
        if let Some(elf) = vfs::ramfs_read_file(exe)
            .or_else(|| crate::fs::ext2::read_file(exe, 32 * 1024 * 1024))
        {
            for dir in [
                "/home/yasmin/.config/GIMP/3.0",
                "/home/yasmin/.cache/gimp",
                "/tmp/gegl",
                "/dev/shm",
                "/run/user/0",
            ] {
                vfs::ramfs_mkdir_p(dir);
            }
            return spawn_elf_with_env(
                "gimp",
                &elf,
                &[exe, "--no-splash", "--new-instance"],
                "/home/yasmin",
                None,
                from_shell,
            );
        }
    }
    Err("GIMP ausente no RootFS EXT2 (monte a ISO Batch 1 com /boot/rootfs.ext2)")
}

const QBITTORRENT_BINS: [&str; 2] = ["/usr/bin/qbittorrent", "/usr/local/bin/qbittorrent"];

pub fn is_qbittorrent_available() -> bool {
    QBITTORRENT_BINS.iter().any(|exe| {
        vfs::ramfs_exists(exe)
            || (crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path(exe).is_some())
    })
}

pub fn spawn_qbittorrent(from_shell: bool) -> Result<u64, &'static str> {
    if sched::has_running_name("qbittorrent") {
        return Err("qBittorrent ja esta em execucao!");
    }
    for exe in QBITTORRENT_BINS {
        if let Some(elf) = vfs::ramfs_read_file(exe)
            .or_else(|| crate::fs::ext2::read_file(exe, 32 * 1024 * 1024))
        {
            for dir in [
                "/home/yasmin/.config/qBittorrent",
                "/home/yasmin/.local/share/qBittorrent",
                "/home/yasmin/.cache/qBittorrent",
                "/home/yasmin/Downloads",
                "/tmp",
                "/dev/shm",
                "/run/user/0",
            ] {
                vfs::ramfs_mkdir_p(dir);
            }
            if !vfs::ramfs_exists("/home/yasmin/.config/qBittorrent/qBittorrent.conf") {
                vfs::ramfs_install_file(
                    "/home/yasmin/.config/qBittorrent/qBittorrent.conf",
                    b"[LegalNotice]\nAccepted=true\n\n[Preferences]\nGeneral\\Locale=pt_BR\n",
                );
            }
            return spawn_elf_with_env("qbittorrent", &elf, &[exe], "/home/yasmin", None, from_shell);
        }
    }
    Err("qBittorrent ausente no RootFS EXT2 (monte a ISO Batch 2 com /boot/rootfs.ext2)")
}

const VLC_BINS: [&str; 2] = ["/usr/bin/vlc", "/usr/local/bin/vlc"];

pub fn is_vlc_available() -> bool {
    VLC_BINS.iter().any(|exe| {
        vfs::ramfs_exists(exe)
            || (crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path(exe).is_some())
    })
}

pub fn spawn_vlc(from_shell: bool) -> Result<u64, &'static str> {
    if sched::has_running_name("vlc") {
        return Err("VLC ja esta em execucao!");
    }
    for exe in VLC_BINS {
        if let Some(elf) = vfs::ramfs_read_file(exe)
            .or_else(|| crate::fs::ext2::read_file(exe, 16 * 1024 * 1024))
        {
            for dir in [
                "/home/yasmin/.config/vlc",
                "/home/yasmin/.cache/vlc",
                "/home/yasmin/.local/share/vlc",
                "/tmp",
                "/dev/shm",
                "/run/user/0",
            ] {
                vfs::ramfs_mkdir_p(dir);
            }
            return spawn_elf_with_env(
                "vlc",
                &elf,
                &[exe, "--no-dbus", "--no-plugins-cache", "--vout=wl_shm", "--aout=dummy", "--no-video-title-show"],
                "/home/yasmin",
                None,
                from_shell,
            );
        }
    }
    Err("VLC ausente no RootFS EXT2 (monte a ISO Batch 2 com /boot/rootfs.ext2)")
}

const THUNDERBIRD_BINS: [&str; 3] = [
    "/opt/thunderbird/thunderbird-bin",
    "/opt/thunderbird/thunderbird",
    "/usr/lib/thunderbird/thunderbird",
];

pub fn is_thunderbird_available() -> bool {
    THUNDERBIRD_BINS.iter().any(|exe| {
        vfs::ramfs_exists(exe)
            || (crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path(exe).is_some())
    })
}

pub fn spawn_thunderbird(from_shell: bool) -> Result<u64, &'static str> {
    if sched::has_running_name("thunderbird") {
        return Err("Thunderbird ja esta em execucao!");
    }
    for exe in THUNDERBIRD_BINS {
        if let Some(elf) = vfs::ramfs_read_file(exe)
            .or_else(|| crate::fs::ext2::read_file(exe, 16 * 1024 * 1024))
        {
            for dir in [
                "/home/yasmin/thunderbird",
                "/home/yasmin/.thunderbird",
                "/home/yasmin/.cache/thunderbird",
                "/tmp",
                "/dev/shm",
                "/run/user/0",
            ] {
                vfs::ramfs_mkdir_p(dir);
            }
            if !vfs::ramfs_exists("/home/yasmin/thunderbird/user.js") {
                vfs::ramfs_install_file(
                    "/home/yasmin/thunderbird/user.js",
                    concat!(
                        "user_pref(\"gfx.webrender.software\", true);\n",
                        "user_pref(\"gfx.webrender.all\", false);\n",
                        "user_pref(\"layers.acceleration.disabled\", true);\n",
                        "user_pref(\"browser.tabs.remote.autostart\", false);\n",
                        "user_pref(\"browser.tabs.remote.autostart.2\", false);\n",
                        "user_pref(\"mailnews.start_page.enabled\", false);\n",
                        "user_pref(\"mail.shell.checkDefaultClient\", false);\n",
                        "user_pref(\"security.sandbox.content.level\", 0);\n",
                        "user_pref(\"toolkit.telemetry.enabled\", false);\n",
                        "user_pref(\"app.update.enabled\", false);\n",
                    ).as_bytes(),
                );
            }
            return spawn_elf_with_env(
                "thunderbird",
                &elf,
                &[exe, "--no-remote", "--profile", "/home/yasmin/thunderbird"],
                "/home/yasmin",
                None,
                from_shell,
            );
        }
    }
    Err("Thunderbird ausente no RootFS EXT2 (monte a ISO Batch 2 com /boot/rootfs.ext2)")
}

const LIBREOFFICE_BINS: [&str; 2] = [
    "/usr/lib/libreoffice/program/soffice.bin",
    "/opt/libreoffice/program/soffice.bin",
];

pub fn is_libreoffice_available() -> bool {
    LIBREOFFICE_BINS.iter().any(|exe| {
        vfs::ramfs_exists(exe)
            || (crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path(exe).is_some())
    })
}

pub fn spawn_libreoffice(from_shell: bool) -> Result<u64, &'static str> {
    if sched::has_running_name("soffice.bin") {
        return Err("LibreOffice ja esta em execucao!");
    }
    for exe in LIBREOFFICE_BINS {
        if let Some(elf) = vfs::ramfs_read_file(exe)
            .or_else(|| crate::fs::ext2::read_file(exe, 32 * 1024 * 1024))
        {
            vfs::ramfs_remove_matching("/home/yasmin/", ".~lock.");
            for path in ["sharedcache/uno_packages", "user/uno_packages/cache/uno_packages", "user/extensions/shared", "user/extensions/bundled", "user/extensions/tmp"] {
                vfs::ramfs_mkdir_p(&alloc::format!("/home/yasmin/office/{}", path));
            }
            crate::fs::documents::load();
            vfs::ramfs_install_file("/home/yasmin/.config/user-dirs.dirs", b"XDG_DOCUMENTS_DIR=\"$HOME/Documentos\"\n");
            if let Some(version) = crate::fs::ext2::read_file("/usr/lib/libreoffice/program/versionrc", 65536) {
                if let Some(id) = core::str::from_utf8(&version).ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("buildid="))) {
                    vfs::ramfs_install_file("/home/yasmin/office/user/extensions/buildid",id.as_bytes());
                    for repo in ["bundled","shared"] {
                        vfs::ramfs_install_file(&alloc::format!("/home/yasmin/office/user/extensions/{}/lastsynchronized",repo), b"1");
                    }
                }
            }
            let profile = "/home/yasmin/office/user/registrymodifications.xcu";
            if vfs::ramfs_read_file(profile).is_none() {
                vfs::ramfs_install_file(profile, br#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Setup/L10N"><prop oor:name="ooLocale" oor:op="fuse"><value>pt-BR</value></prop></item>
<item oor:path="/org.openoffice.Setup/Office"><prop oor:name="ooSetupInstCompleted" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Misc"><prop oor:name="UseSystemFileDialog" oor:op="fuse"><value>false</value></prop></item>
<item oor:path="/org.openoffice.Office.Paths/Paths"><node oor:name="Work" oor:op="fuse"><prop oor:name="WritePath" oor:op="fuse"><value>file:///home/yasmin/Documentos</value></prop></node></item>
<item oor:path="/org.openoffice.Office.Paths/Variables"><prop oor:name="Work" oor:op="fuse"><value>file:///home/yasmin/Documentos</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Path/Current"><prop oor:name="Work" oor:op="fuse"><value>file:///home/yasmin/Documentos</value></prop></item>
</oor:items>
"#);
            }
            return spawn_elf_with_env(
                "soffice.bin",
                &elf,
                &[exe, "--writer", "--norestore", "--nologo", "--nofirststartwizard",
                  "-env:UserInstallation=file:///home/yasmin/office",
                  "-env:UNO_SHARED_PACKAGES_CACHE=file:///home/yasmin/office/sharedcache"],
                "/home/yasmin/Documentos",
                None,
                from_shell,
            );
        }
    }
    Err("LibreOffice ausente (execute YASMIN_LIBREOFFICE=1 ou instale .deb)")
}

/// Cria um processo Linux ELF64 em Ring 3 com CR3 isolado, `argc`/`argv` reais na pilha,
/// diretorio de trabalho `cwd` e redirecionamentos/pipes opcionais (`stdio_override`)!
struct LoadedElfImage {
    cr3_phys: u64,
    entry_rip: u64,
    user_rsp: u64,
    initial_brk: u64,
    pages_mapped: usize,
    cmdline: String,
    argc: usize,
}

fn validate_elf_header(elf: &[u8]) -> Result<(u16, u64, usize, usize, usize), &'static str> {
    if elf.len() < 64 || &elf[0..4] != b"\x7FELF" {
        return Err("arquivo nao e um ELF64 valido (cabecalho ausente ou magic incorreto)");
    }
    if elf[4] != 2 || elf[5] != 1 || elf[6] != 1 || rd_u32(elf, 20) != 1 {
        return Err("ELF deve ser 64-bit, little-endian e versao 1");
    }
    if rd_u16(elf, 18) != 62 {
        return Err("ELF usa arquitetura diferente de AMD64 (x86_64)");
    }
    let e_type = rd_u16(elf, 16);
    if e_type != 2 && e_type != 3 {
        return Err("ELF deve ser ET_EXEC ou ET_DYN");
    }
    if rd_u16(elf, 52) < 64 {
        return Err("cabecalho ELF64 menor que o formato minimo");
    }
    let phoff = usize::try_from(rd_u64(elf, 32)).map_err(|_| "offset da tabela ELF invalido")?;
    let phentsize = rd_u16(elf, 54) as usize;
    let phnum = rd_u16(elf, 56) as usize;
    if phnum == 0 || phnum > 64 || phentsize < 56 {
        return Err("tabela de segmentos ELF invalida");
    }
    let table_len = phentsize.checked_mul(phnum).ok_or("tabela de segmentos ELF excede os limites")?;
    let table_end = phoff.checked_add(table_len).ok_or("tabela de segmentos ELF excede os limites")?;
    if table_end > elf.len() {
        return Err("tabela de segmentos ELF truncada");
    }
    Ok((e_type, rd_u64(elf, 24), phoff, phentsize, phnum))
}

fn load_elf_image(name: &str, elf: &[u8], args: &[&str], env: Option<&[&str]>) -> Result<LoadedElfImage, &'static str> {
    let (e_type, file_entry, phoff, phentsize, phnum) = validate_elf_header(elf)?;
    let base_bias: u64 = if e_type == 3 { 0x0040_0000 } else { 0 };
    let main_entry_rip = file_entry.checked_add(base_bias).ok_or("entry point ELF excede os limites")?;
    if main_entry_rip < 0x1000 || main_entry_rip >= USER_ADDR_LIMIT {
        return Err("entry point ELF fora do espaco de usuario");
    }

    let cr3_phys = vmm::create_user_cr3().ok_or("SEM RAM PARA TABELA CR3 DO PROCESSO")?;
    let mut pages_mapped = 0usize;
    let mut highest_end = 0x0040_0000u64;
    let mut lowest_vaddr = u64::MAX;
    let mut loaded_segments = 0usize;
    let mut entry_is_executable = false;
    let mut copy_jobs: Vec<(usize, u64, usize)> = Vec::new();
    let mut segment_permissions: Vec<(u64, usize, bool, bool)> = Vec::new();
    let mut interp_path: Option<String> = None;

    for i in 0..phnum {
        let Some(off) = i.checked_mul(phentsize).and_then(|d| phoff.checked_add(d)) else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("OFFSET DE PROGRAMA ELF INVALIDO");
        };
        if off.checked_add(56).is_none_or(|e| e > elf.len()) {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("CABECALHO DE PROGRAMA ELF TRUNCADO");
        }
        let p_type = rd_u32(elf, off);
        if p_type == 3 {
            if interp_path.is_some() {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("ELF declara mais de um PT_INTERP");
            }
            // PT_INTERP: caminho do carregador dinamico ELF (ex: /lib64/ld-linux-x86-64.so.2 ou /linux/yld.so)
            let Some(p_offset) = usize::try_from(rd_u64(elf, off + 8)).ok() else {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("PT_INTERP offset invalido");
            };
            let Some(p_filesz) = usize::try_from(rd_u64(elf, off + 32)).ok() else {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("PT_INTERP tamanho invalido");
            };
            let Some(p_end) = p_offset.checked_add(p_filesz) else {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("PT_INTERP excede os limites");
            };
            if p_filesz == 0 || p_filesz > 4096 || p_end > elf.len() {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("PT_INTERP truncado ou grande demais");
            }
            let raw = &elf[p_offset..p_end];
            let Some(end) = raw.iter().position(|&b| b == 0) else {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("PT_INTERP sem terminador NUL");
            };
            interp_path = Some(String::from_utf8_lossy(&raw[..end]).into_owned());
            continue;
        }
        if p_type != 1 {
            continue;
        }

        let Some(p_offset) = usize::try_from(rd_u64(elf, off + 8)).ok() else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("offset de segmento ELF invalido");
        };
        let file_vaddr = rd_u64(elf, off + 16);
        let Some(p_vaddr) = file_vaddr.checked_add(base_bias) else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("endereco virtual de segmento ELF invalido");
        };
        let Some(p_filesz) = usize::try_from(rd_u64(elf, off + 32)).ok() else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("tamanho em arquivo do segmento ELF invalido");
        };
        let Some(p_memsz) = usize::try_from(rd_u64(elf, off + 40)).ok() else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("tamanho em memoria do segmento ELF invalido");
        };
        let p_flags = rd_u32(elf, off + 4);
        let p_align = rd_u64(elf, off + 48);
        let writable = p_flags & 2 != 0;
        let executable = p_flags & 1 != 0;

        let Some(seg_end) = p_vaddr.checked_add(p_memsz as u64) else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("intervalo virtual de segmento ELF excede os limites");
        };
        let Some(file_end) = p_offset.checked_add(p_filesz) else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("intervalo em arquivo do segmento ELF excede os limites");
        };
        if p_memsz == 0 || p_memsz < p_filesz || p_vaddr < 0x1000 || seg_end >= USER_ADDR_LIMIT {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("segmento ELF vazio, inconsistente ou fora do espaco de usuario");
        }
        if p_align > 1 && (!p_align.is_power_of_two() || file_vaddr % p_align != rd_u64(elf, off + 8) % p_align) {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("alinhamento do segmento ELF invalido");
        }
        if writable && executable {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("segmento ELF solicita escrita e execucao simultaneas");
        }
        if file_end > elf.len() {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("segmento ELF fora do arquivo");
        }
        let page_start = p_vaddr & !0xFFF;
        let Some(page_end) = seg_end.checked_add(0xFFF).map(|end| end & !0xFFF) else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("intervalo de segmento ELF excede os limites");
        };
        if segment_permissions.iter().any(|(old_addr, old_size, _, _)| {
            let old_start = *old_addr & !0xFFF;
            let old_end = old_addr.saturating_add(*old_size as u64).saturating_add(0xFFF) & !0xFFF;
            page_start < old_end && old_start < page_end
        }) {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("segmentos ELF compartilham paginas com permissoes ambiguas");
        }

        let Some(added) = vmm::map_user_range_in_cr3(cr3_phys, p_vaddr, p_memsz) else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("MEMORIA INSUFICIENTE PARA MAPEAR ELF");
        };
        pages_mapped += added;
        if p_filesz > 0 {
            copy_jobs.push((p_offset, p_vaddr, p_filesz));
        }
        segment_permissions.push((p_vaddr, p_memsz, writable, !executable));
        if executable && main_entry_rip >= p_vaddr && main_entry_rip < seg_end {
            entry_is_executable = true;
        }

        if page_end > highest_end {
            highest_end = page_end;
        }
        if p_offset == 0 && p_vaddr < lowest_vaddr {
            lowest_vaddr = p_vaddr;
        }
        loaded_segments += 1;
    }

    if loaded_segments == 0 || !entry_is_executable {
        vmm::destroy_user_cr3(cr3_phys);
        return Err(if loaded_segments == 0 {
            "ELF sem segmentos carregaveis (PT_LOAD)"
        } else {
            "entry point ELF nao esta em segmento executavel"
        });
    }
    if !vmm::nx_supported() {
        vmm::destroy_user_cr3(cr3_phys);
        return Err("ELF recusado: suporte NX indisponivel para proteger dados contra execucao");
    }

    // Carregamento do interpretador dinamico (PT_INTERP) quando presente!
    let mut entry_rip = main_entry_rip;
    let mut interp_base: u64 = 0;
    let mut interp_bytes: Vec<u8> = Vec::new();
    let mut interp_copy_jobs: Vec<(usize, u64, usize)> = Vec::new();
    let mut interp_permissions: Vec<(u64, usize, bool, bool)> = Vec::new();

    if let Some(ref ipath) = interp_path {
        let candidates = [ipath.as_str(), "/LINUX/YLD.SO", "/LIB64/LD-LINUX.SO"];
        let mut loaded_interp = None;
        for cand in candidates {
            if let Ok(h) = vfs::open("/", cand, vfs::O_RDONLY) {
                let mut buf = alloc::vec![0u8; 512 * 1024];
                if let ReadPoll::Ready(n) = vfs::poll_read(&h, &mut buf) {
                    if n >= 64 && &buf[0..4] == b"\x7FELF" {
                        buf.truncate(n);
                        loaded_interp = Some((cand, buf));
                        break;
                    }
                }
            }
        }
        if let Some((used_path, ibuf)) = loaded_interp {
            const INTERP_LOAD_BASE: u64 = 0x0000_7fff_0000_0000;
            let Ok((i_type, i_entry_file, i_phoff, i_phent, i_phnum)) = validate_elf_header(&ibuf) else {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("interpretador PT_INTERP possui cabecalho ELF invalido");
            };
            let i_bias = if i_type == 3 { INTERP_LOAD_BASE } else { 0 };
            let Some(i_entry) = i_entry_file.checked_add(i_bias) else {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("entry point do interpretador excede os limites");
            };
            let mut interp_entry_ok = false;
            for j in 0..i_phnum {
                let Some(ioff) = j.checked_mul(i_phent).and_then(|d| i_phoff.checked_add(d)) else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("tabela do interpretador ELF excede os limites");
                };
                if rd_u32(&ibuf, ioff) != 1 { continue; }
                let Some(po) = usize::try_from(rd_u64(&ibuf, ioff + 8)).ok() else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("offset de segmento do interpretador invalido");
                };
                let file_pv = rd_u64(&ibuf, ioff + 16);
                let Some(pv) = file_pv.checked_add(i_bias) else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("endereco virtual do interpretador excede os limites");
                };
                let Some(pf) = usize::try_from(rd_u64(&ibuf, ioff + 32)).ok() else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("tamanho em arquivo do interpretador invalido");
                };
                let Some(pm) = usize::try_from(rd_u64(&ibuf, ioff + 40)).ok() else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("tamanho em memoria do interpretador invalido");
                };
                let flags = rd_u32(&ibuf, ioff + 4);
                let writable = flags & 2 != 0;
                let executable = flags & 1 != 0;
                let align = rd_u64(&ibuf, ioff + 48);
                let Some(pv_end) = pv.checked_add(pm as u64) else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("intervalo virtual do interpretador excede os limites");
                };
                let Some(po_end) = po.checked_add(pf) else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("intervalo em arquivo do interpretador excede os limites");
                };
                if pm == 0 || pm < pf || pv < 0x1000 || pv_end >= USER_ADDR_LIMIT || po_end > ibuf.len()
                    || (writable && executable)
                    || (align > 1 && (!align.is_power_of_two() || file_pv % align != rd_u64(&ibuf, ioff + 8) % align))
                {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("segmento do interpretador invalido ou W+X");
                }
                let page_start = pv & !0xFFF;
                let Some(page_end) = pv_end.checked_add(0xFFF).map(|end| end & !0xFFF) else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("intervalo de segmento do interpretador excede os limites");
                };
                let overlaps = segment_permissions.iter().chain(interp_permissions.iter()).any(|(old_addr, old_size, _, _)| {
                    let old_start = *old_addr & !0xFFF;
                    let old_end = old_addr.saturating_add(*old_size as u64).saturating_add(0xFFF) & !0xFFF;
                    page_start < old_end && old_start < page_end
                });
                if overlaps {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("segmentos do interpretador compartilham paginas com permissoes ambiguas");
                }
                let Some(added) = vmm::map_user_range_in_cr3(cr3_phys, pv, pm) else {
                    vmm::destroy_user_cr3(cr3_phys);
                    return Err("memoria insuficiente para mapear interpretador ELF");
                };
                pages_mapped += added;
                if pf > 0 { interp_copy_jobs.push((po, pv, pf)); }
                interp_permissions.push((pv, pm, writable, !executable));
                if executable && i_entry >= pv && i_entry < pv_end {
                    interp_entry_ok = true;
                }
            }
            if !interp_entry_ok {
                vmm::destroy_user_cr3(cr3_phys);
                return Err("entry point do interpretador nao esta em segmento executavel");
            }
            interp_bytes = ibuf;
            interp_base = i_bias;
            entry_rip = i_entry;
            serial_println!(
                "[ELF Dynamic Loader] PT_INTERP '{}' carregado via '{}' em {:#x} (entry={:#x}, main_entry={:#x})",
                ipath, used_path, interp_base, entry_rip, main_entry_rip
            );
        } else {
            vmm::destroy_user_cr3(cr3_phys);
            return Err("interpretador PT_INTERP nao encontrado");
        }
    }

    let stack_size = if name == "firefox"
        || name.ends_with("/firefox-bin")
        || name == "thunderbird"
        || name.ends_with("/thunderbird-bin")
    {
        8 * 1024 * 1024
    } else if interp_base != 0 {
        // GTK and GIO use more than the freestanding programs' 64 KiB stack.
        2 * 1024 * 1024
    } else {
        USER_STACK_SIZE
    };
    let Some(stack_pages) = vmm::map_user_range_in_cr3(cr3_phys, USER_STACK_BASE, stack_size) else {
        vmm::destroy_user_cr3(cr3_phys);
        return Err("FALHA AO ALOCAR PILHA DE USUARIO");
    };
    pages_mapped += stack_pages;

    let stack_top = USER_STACK_BASE + (stack_size as u64);
    let mut str_cursor = stack_top - 16;
    let mut arg_ptrs: Vec<u64> = Vec::new();
    let effective_args: Vec<&str> = if args.is_empty() { alloc::vec![name] } else { args.to_vec() };
    let string_bytes: usize = effective_args.iter().chain(env.unwrap_or_default()).map(|s| s.len() + 1).sum();
    if string_bytes + 4096 + 8 * (effective_args.len() + env.unwrap_or_default().len()) >= stack_size {
        vmm::destroy_user_cr3(cr3_phys);
        return Err("ARGUMENTOS EXCEDEM A PILHA");
    }

    let was_en = interrupts::are_enabled();
    interrupts::disable();
    let prev_cr3 = vmm::current_cr3();
    let user_rsp = unsafe {
        vmm::switch_cr3(cr3_phys);
        for &(src_off, dst_vaddr, len) in &copy_jobs {
            core::ptr::copy_nonoverlapping(elf.as_ptr().add(src_off), dst_vaddr as *mut u8, len);
        }
        for &(src_off, dst_vaddr, len) in &interp_copy_jobs {
            core::ptr::copy_nonoverlapping(interp_bytes.as_ptr().add(src_off), dst_vaddr as *mut u8, len);
        }

        // Grava strings argv[i] no topo da pilha de usuario
        for &arg_s in &effective_args {
            let b = arg_s.as_bytes();
            let len = b.len();
            str_cursor -= (len as u64) + 1;
            core::ptr::copy_nonoverlapping(b.as_ptr(), str_cursor as *mut u8, len);
            ((str_cursor + len as u64) as *mut u8).write(0);
            arg_ptrs.push(str_cursor);
        }

        // Grava variaveis de ambiente padrao (Wayland + GTK3 + XDG + LD_LIBRARY_PATH!)
        let default_env = [
            crate::locale(),
            "WAYLAND_DISPLAY=wayland-0",
            "XDG_RUNTIME_DIR=/run/user/0",
            "GDK_BACKEND=wayland",
            "GTK_A11Y=none",
            "DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent",
            "MOZ_ENABLE_WAYLAND=1",
            "MOZ_DISABLE_WAYLAND_PROXY=1",
            "MOZ_DISABLE_CONTENT_SANDBOX=1",
            "MOZ_DISABLE_GMP_SANDBOX=1",
            "MOZ_DISABLE_RDD_SANDBOX=1",
            "MOZ_DISABLE_SOCKET_PROCESS_SANDBOX=1",
            "MOZ_DISABLE_GPU_SANDBOX=1",
            "MOZ_DISABLE_SANDBOX=1",
            "LIBGL_ALWAYS_SOFTWARE=1",
            "MOZ_FORCE_DISABLE_E10S=1",
            "NO_AT_BRIDGE=1",
            if name=="firefox" {"HOME=/home/yasmin"}else{"HOME=/rootfs"},
            "LD_LIBRARY_PATH=/opt/firefox:/lib/x86_64-linux-gnu:/usr/lib/x86_64-linux-gnu:/usr/lib:/usr/local/lib",
        ];
        let mut env_ptrs: Vec<u64> = Vec::new();
        let office_env = [
            "LANG=pt_BR.UTF-8", "LANGUAGE=pt_BR:pt", "XKB_DEFAULT_LAYOUT=yasmin", "HOME=/home/yasmin", "USER=yasmin", "TMPDIR=/tmp",
            "SAL_USE_VCLPLUGIN=gtk3", "GDK_BACKEND=wayland", "WAYLAND_DISPLAY=wayland-0",
            "XDG_RUNTIME_DIR=/run/user/0", "XDG_SESSION_TYPE=wayland", "GSETTINGS_BACKEND=memory",
            "NO_AT_BRIDGE=1", "DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent",
            "LD_LIBRARY_PATH=/usr/lib/libreoffice/program:/lib/x86_64-linux-gnu:/usr/lib/x86_64-linux-gnu:/usr/lib",
        ];
        let gimp_env = [
            "LANG=pt_BR.UTF-8", "LANGUAGE=pt_BR:pt", "HOME=/home/yasmin", "USER=yasmin", "TMPDIR=/tmp",
            "GDK_BACKEND=wayland", "WAYLAND_DISPLAY=wayland-0", "XDG_RUNTIME_DIR=/run/user/0",
            "XDG_SESSION_TYPE=wayland", "XDG_CONFIG_HOME=/home/yasmin/.config", "XDG_CACHE_HOME=/home/yasmin/.cache",
            "GEGL_SWAP=RAM", "GEGL_THREADS=2", "GSETTINGS_BACKEND=memory",
            "NO_AT_BRIDGE=1", "DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent",
            "LD_LIBRARY_PATH=/usr/lib/x86_64-linux-gnu/gimp/3.0:/usr/lib/x86_64-linux-gnu:/lib/x86_64-linux-gnu:/usr/lib",
        ];
        let ollama_env = [
            "LANG=pt_BR.UTF-8", "HOME=/home/yasmin", "USER=yasmin", "TMPDIR=/tmp",
            "OLLAMA_MODELS=/home/yasmin/.ollama/models", "OLLAMA_HOST=127.0.0.1:11434",
            "OLLAMA_NOPRUNE=1", "GOMAXPROCS=2", "GOGC=50",
            "LD_LIBRARY_PATH=/lib/x86_64-linux-gnu:/usr/lib/x86_64-linux-gnu:/usr/lib:/usr/local/lib",
        ];
        let qbit_env = [
            "LANG=pt_BR.UTF-8", "LANGUAGE=pt_BR:pt", "HOME=/home/yasmin", "USER=yasmin", "TMPDIR=/tmp",
            "WAYLAND_DISPLAY=wayland-0", "XDG_RUNTIME_DIR=/run/user/0", "XDG_SESSION_TYPE=wayland",
            "XDG_CONFIG_HOME=/home/yasmin/.config", "XDG_DATA_HOME=/home/yasmin/.local/share", "XDG_CACHE_HOME=/home/yasmin/.cache",
            "QT_QPA_PLATFORM=wayland",
            "QT_QPA_PLATFORM_PLUGIN_PATH=/usr/lib/x86_64-linux-gnu/qt6/plugins/platforms",
            "QT_PLUGIN_PATH=/usr/lib/x86_64-linux-gnu/qt6/plugins",
            "QT_WAYLAND_DISABLE_WINDOWDECORATION=1",
            "DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent", "NO_AT_BRIDGE=1",
            "LD_LIBRARY_PATH=/usr/lib/x86_64-linux-gnu:/lib/x86_64-linux-gnu:/usr/lib",
        ];
        let vlc_env = [
            "LANG=pt_BR.UTF-8", "LANGUAGE=pt_BR:pt", "HOME=/home/yasmin", "USER=yasmin", "TMPDIR=/tmp",
            "WAYLAND_DISPLAY=wayland-0", "XDG_RUNTIME_DIR=/run/user/0", "XDG_SESSION_TYPE=wayland",
            "XDG_CONFIG_HOME=/home/yasmin/.config", "XDG_CACHE_HOME=/home/yasmin/.cache",
            "QT_QPA_PLATFORM=wayland",
            "QT_QPA_PLATFORM_PLUGIN_PATH=/usr/lib/x86_64-linux-gnu/qt5/plugins/platforms",
            "QT_PLUGIN_PATH=/usr/lib/x86_64-linux-gnu/qt5/plugins",
            "QT_WAYLAND_DISABLE_WINDOWDECORATION=1",
            "VLC_PLUGIN_PATH=/usr/lib/x86_64-linux-gnu/vlc/plugins",
            "DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent", "NO_AT_BRIDGE=1",
            "LD_LIBRARY_PATH=/usr/lib/x86_64-linux-gnu/vlc:/usr/lib/x86_64-linux-gnu:/lib/x86_64-linux-gnu:/usr/lib",
        ];
        let thunderbird_env = [
            "LANG=pt_BR.UTF-8", "LANGUAGE=pt_BR:pt", "HOME=/home/yasmin", "USER=yasmin", "TMPDIR=/tmp",
            "WAYLAND_DISPLAY=wayland-0", "XDG_RUNTIME_DIR=/run/user/0", "XDG_SESSION_TYPE=wayland",
            "GDK_BACKEND=wayland", "GTK_A11Y=none", "NO_AT_BRIDGE=1",
            "DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent",
            "MOZ_ENABLE_WAYLAND=1", "MOZ_DISABLE_WAYLAND_PROXY=1",
            "MOZ_DISABLE_CONTENT_SANDBOX=1", "MOZ_DISABLE_GMP_SANDBOX=1",
            "MOZ_DISABLE_RDD_SANDBOX=1", "MOZ_DISABLE_SOCKET_PROCESS_SANDBOX=1",
            "MOZ_FORCE_DISABLE_E10S=1",
            "LD_LIBRARY_PATH=/opt/thunderbird:/lib/x86_64-linux-gnu:/usr/lib/x86_64-linux-gnu:/usr/lib",
        ];
        let defaults: &[&str] = match name {
            "soffice.bin" => &office_env,
            "gimp" => &gimp_env,
            "ollama" => &ollama_env,
            "qbittorrent" => &qbit_env,
            "vlc" => &vlc_env,
            "thunderbird" => &thunderbird_env,
            _ => &default_env,
        };
        for &env_s in env.unwrap_or(defaults) {
            let b = env_s.as_bytes();
            str_cursor -= (b.len() as u64) + 1;
            core::ptr::copy_nonoverlapping(b.as_ptr(), str_cursor as *mut u8, b.len());
            ((str_cursor + b.len() as u64) as *mut u8).write(0);
            env_ptrs.push(str_cursor);
        }

        // 16 bytes de entropia para AT_RANDOM (obrigatorio para glibc/musl stack canary!)
        str_cursor -= 16;
        let rand_ptr = str_cursor;
        let seed = idt::ticks() ^ 0x5941_534D_494E_3331u64;
        for b in 0..16u64 {
            ((rand_ptr + b) as *mut u8).write(((seed.wrapping_mul(b + 13) >> ((b % 8) * 5)) & 0xFF) as u8 ^ 0xA5);
        }

        // Layout System V AMD64 ABI em RSP (alinhado em 16 bytes!):
        // [argc, argv..., 0, envp..., 0, auxv..., AT_NULL, 0]
        let phdr_addr = if lowest_vaddr != u64::MAX { lowest_vaddr + (phoff as u64) } else { 0 };
        let auxv: [(u64, u64); 15] = [
            (3, phdr_addr),          // AT_PHDR
            (4, phentsize as u64),   // AT_PHENT
            (5, phnum as u64),       // AT_PHNUM
            (6, 4096),               // AT_PAGESZ
            (7, interp_base),        // AT_BASE (base do ld-linux / interpretador dinamico)
            (9, main_entry_rip),     // AT_ENTRY (entry point real do executavel principal)
            (11, 0),                 // AT_UID
            (12, 0),                 // AT_EUID
            (13, 0),                 // AT_GID
            (14, 0),                 // AT_EGID
            (17, 100),               // AT_CLKTCK (100 Hz)
            (23, 0),                 // AT_SECURE (obrigatorio para getauxval(AT_SECURE) no GLib/GTK3!)
            (25, rand_ptr),          // AT_RANDOM
            (31, arg_ptrs[0]),       // AT_EXECFN (obrigatorio para getauxval(AT_EXECFN) no GLib!)
            (0, 0),                  // AT_NULL
        ];
        let words = 1 + arg_ptrs.len() + 1 + env_ptrs.len() + 1 + auxv.len() * 2;
        let mut rsp = (str_cursor & !0xF) - ((words as u64) * 8);
        rsp &= !0xF;
        let sp = rsp as *mut u64;
        let mut wi = 0usize;
        sp.add(wi).write(arg_ptrs.len() as u64); wi += 1;
        for &aptr in &arg_ptrs {
            sp.add(wi).write(aptr); wi += 1;
        }
        sp.add(wi).write(0); wi += 1; // argv[argc] = NULL
        for &eptr in &env_ptrs {
            sp.add(wi).write(eptr); wi += 1;
        }
        sp.add(wi).write(0); wi += 1; // envp[end] = NULL
        for (k, v) in auxv {
            sp.add(wi).write(k); wi += 1;
            sp.add(wi).write(v); wi += 1;
        }

        vmm::switch_cr3(prev_cr3);
        rsp
    };
    for &(addr, size, writable, no_exec) in segment_permissions.iter().chain(interp_permissions.iter()) {
        if vmm::protect_user_range(cr3_phys, addr, size, writable, no_exec).is_err() {
            vmm::destroy_user_cr3(cr3_phys);
            if was_en { interrupts::enable(); }
            return Err("falha ao aplicar permissoes seguras aos segmentos ELF");
        }
    }
    if was_en {
        interrupts::enable();
    }

    let initial_brk = highest_end + 0x1000;
    let cmdline = effective_args.join(" ");
    Ok(LoadedElfImage {
        cr3_phys,
        entry_rip,
        user_rsp,
        initial_brk,
        pages_mapped,
        cmdline,
        argc: effective_args.len(),
    })
}

/// Cria um processo Linux ELF64 em Ring 3 com CR3 isolado, `argc`/`argv` reais na pilha,
/// diretorio de trabalho `cwd` e redirecionamentos/pipes opcionais (`stdio_override`)!
pub fn spawn_elf_with_env(
    name: &str,
    elf: &[u8],
    args: &[&str],
    cwd: &str,
    stdio_override: Option<[Option<FileHandle>; 3]>,
    launched_from_shell: bool,
) -> Result<u64, &'static str> {
    let img = load_elf_image(name, elf, args, None)?;
    let pid = NEXT_PID.fetch_add(1, Ordering::Relaxed) + 1;

    match sched::register_spawned_task(
        pid,
        name,
        ProcKind::LinuxElf,
        img.cr3_phys,
        img.entry_rip,
        img.user_rsp,
        img.initial_brk,
        img.pages_mapped,
        0,
        launched_from_shell,
        cwd,
        &img.cmdline,
        stdio_override,
    ) {
        Ok(id) => {
            serial_println!(
                "[Linux ABI] Spawn '{}' (PID={}, CR3={:#x}, argc={}, cwd='{}') em Ring 3!",
                name, id, img.cr3_phys, img.argc, cwd
            );
            Ok(id)
        }
        Err(e) => {
            vmm::destroy_user_cr3(img.cr3_phys);
            Err(e)
        }
    }
}

/// Dispatcher oficial de chamadas de sistema Linux x86_64 com VFS + Pipes + GUI!
pub fn handle_syscall(regs: &mut SyscallRegs) -> i64 {
    match regs.rax {
        // SYS_read(fd, buf, count)
        0 => {
            let fd = regs.rdi as usize;
            if fd <= 2 && !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::STDIO) { return -1; }
            let buf_ptr = regs.rsi;
            let count = (regs.rdx as usize).min(32768);
            if count == 0 {
                return 0;
            }
            if !vmm::user_range_ok(buf_ptr, count, true) {
                return EFAULT;
            }
            let Some(handle) = sched::get_fd(fd) else {
                return EBADF;
            };
            let mut kbuf = alloc::vec![0u8; count];
            loop {
                match vfs::poll_read(&handle, &mut kbuf) {
                    ReadPoll::Ready(n) => {
                        if n > 0 && !uaccess::write_bytes(buf_ptr, &kbuf[..n]) {
                            return EFAULT;
                        }
                        return n as i64;
                    }
                    ReadPoll::ConsoleOutErr => return EBADF,
                    ReadPoll::IoError => return -5,
                    ReadPoll::WouldBlock => {
                        if vfs::pipe_flags(&handle, None) & 0x800 != 0 { return -11; }
                        sched::yield_current();
                    }
                }
            }
        }

        // SYS_write(fd, buf, count)
        1 => {
            let fd = regs.rdi as usize;
            if fd <= 2 && !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::STDIO) { return -1; }
            let buf_ptr = regs.rsi;
            let count = (regs.rdx as usize).min(32768);
            if count == 0 {
                return 0;
            }
            let Some(slice_vec) = uaccess::read_bytes(buf_ptr, count) else {
                return EFAULT;
            };
            let Some(handle) = sched::get_fd(fd) else {
                return EBADF;
            };

            let mut written = 0usize;
            while written < slice_vec.len() {
                match vfs::poll_write(&handle, &slice_vec[written..]) {
                    WritePoll::ConsoleOut => {
                        let pid = sched::append_group_stdout(&slice_vec);
                        if let Ok(s) = core::str::from_utf8(&slice_vec) {
                            serial_println!("[PID {} stdout] {}", pid, s.trim_end());
                        }
                        return slice_vec.len() as i64;
                    }
                    WritePoll::Ready(n) => {
                        if n == 0 {
                            break;
                        }
                        written += n;
                        // Para arquivos regulares retorna de imediato; para pipe continua se faltou
                        if written >= slice_vec.len() {
                            break;
                        }
                    }
                    WritePoll::WouldBlock => {
                        if vfs::pipe_flags(&handle, None) & 0x800 != 0 { return if written > 0 { written as i64 } else { -11 }; }
                        sched::yield_current();
                    }
                    WritePoll::BrokenPipe => {
                        return if written > 0 { written as i64 } else { EPIPE };
                    }
                    WritePoll::NotWritable => return EBADF,
                }
            }
            written as i64
        }

        // SYS_open(pathname, flags, mode)
        2 => {
            let Some(path) = uaccess::read_cstr(regs.rdi, 256) else {
                return EFAULT;
            };
            let flags = regs.rsi as u32;
            let cwd = sched::current_cwd();
            match vfs::open_with_mode(&cwd, &path, flags, regs.rdx as u16) {
                Ok(handle) => {
                    track_fd_path(&handle, &cwd, &path);
                    sched::alloc_fd(handle).map_or(EMFILE, |fd| fd as i64)
                }
                Err(errno) => errno,
            }
        }

        // SYS_close(fd)
        3 => {
            let fd = regs.rdi as usize;
            match sched::set_fd(fd, None) {
                Some(h) => {
                    untrack_fd_resources(&h);
                    let result = h.lock().flush();
                    drop(h);
                    result.map_or_else(|e| e, |_| 0)
                }
                None => EBADF,
            }
        }

        // SYS_stat(path, statbuf) | SYS_lstat(path, statbuf)
        4 | 6 => {
            let Some(path) = uaccess::read_cstr(regs.rdi, 256) else {
                return EFAULT;
            };
            let cwd = sched::current_cwd();
            if regs.rax == 6 {
                let key = symlink_key(&cwd, &path);
                if let Some(tlen) = RAM_SYMLINKS.lock().iter().find(|(k, _)| k == &key).map(|(_, v)| v.len()) {
                    return write_linux_symlink_stat(regs.rsi, tlen);
                }
            }
            match vfs::stat(&cwd, &path) {
                Ok(st) => write_linux_stat(regs.rsi, &st),
                Err(e) => e,
            }
        }

        // SYS_fstat(fd, statbuf)
        5 => {
            let Some(handle) = sched::get_fd(regs.rdi as usize) else {
                return EBADF;
            };
            let st = vfs::fstat(&handle);
            write_linux_stat(regs.rsi, &st)
        }

        // SYS_poll(7) | SYS_ppoll(271) — usado por libwayland-client.so.0, GLib e Gecko!
        7 | 271 => {
            let fds_ptr = regs.rdi;
            let nfds = regs.rsi as usize;
            if nfds > vfs::MAX_FDS { return EINVAL; }
            // Snapshot pollfd once. Repeated heap allocations for each descriptor
            // on every timer tick made Gecko's event loop expensive.
            let Some(mut entries) = uaccess::read_bytes(fds_ptr, nfds * 8) else { return EFAULT; };
            let wait_ms: u64 = if regs.rax == 7 {
                let t = regs.rdx as i32;
                if t == 0 { 0 } else if t < 0 { 50 } else { (t as u64).min(50) }
            } else if regs.rdx == 0 {
                50
            } else if let Some(ts) = uaccess::read_bytes(regs.rdx, 16) {
                let s = rd_u64(&ts, 0);
                let ns = rd_u64(&ts, 8);
                s.saturating_mul(1000).saturating_add(ns / 1_000_000).min(50)
            } else {
                0
            };
            let start_ticks = idt::ticks();
            let wait_ticks = (wait_ms / 10).max(usize::from(wait_ms > 0) as u64);
            loop {
                let mut ready = 0i64;
                for b in entries.chunks_exact_mut(8) {
                    let fd = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                    let events = i16::from_le_bytes([b[4], b[5]]);
                    let mut revents: i16 = 0;
                    if fd >= 0 {
                        if let Some(h) = sched::get_fd(fd as usize) {
                            let g = h.lock();
                            match &g.kind {
                                vfs::OpenFileKind::UnixSocket { wl_client: Some(cid), .. } => {
                                    if (events & 1) != 0 && crate::gui::wayland::client_has_events(*cid) {
                                        revents |= 1; // POLLIN
                                    }
                                    if (events & 4) != 0 { revents |= 4; } // POLLOUT
                                }
                                vfs::OpenFileKind::UnixSocket { bound_path: Some(bp), .. } => {
                                    if (events & 1) != 0 && vfs::unix_has_pending(bp) {
                                        revents |= 1; // POLLIN (accept pronto)
                                    }
                                }
                                vfs::OpenFileKind::SocketPair { rx, tx } => revents = vfs::pair_events(rx, tx, events),
                                vfs::OpenFileKind::PipeRead(pipe) => {
                                    let state = pipe.lock();
                                    if !state.buf.is_empty() { revents |= events & 1; }
                                    if state.writers == 0 { revents |= 16; }
                                }
                                vfs::OpenFileKind::PipeWrite(pipe) => {
                                    let state = pipe.lock();
                                    if state.readers == 0 { revents |= 8; }
                                    else if state.buf.len() < vfs::PIPE_CAPACITY { revents |= events & 4; }
                                }
                                vfs::OpenFileKind::EventFd{counter}=>{
                                    if *counter.lock()>0{revents|=events&1;}
                                    revents|=events&4;
                                }
                                vfs::OpenFileKind::PosixTcpSocket { sock_id } => {
                                    if let Some(sid) = *sock_id {
                                        if (events & 1) != 0 && crate::net::socket::poll_readable(sid) {
                                            revents |= 1;
                                        }
                                        revents |= events & 4;
                                    } else {
                                        revents |= 16; // POLLHUP
                                    }
                                }
                                vfs::OpenFileKind::PosixUdpSocket { rx_buf, .. } => {
                                    if !rx_buf.is_empty() { revents |= events & 1; }
                                    revents |= events & 4;
                                }
                                _ => { revents |= events & 5; }
                            }
                        } else {
                            revents = 0x20; // POLLNVAL
                        }
                    }
                    if revents != 0 { ready += 1; }
                    b[6..8].copy_from_slice(&revents.to_le_bytes());
                }
                if ready > 0 || wait_ms == 0 || idt::ticks().saturating_sub(start_ticks) >= wait_ticks {
                    for (i, b) in entries.chunks_exact(8).enumerate() {
                        if !uaccess::write_bytes(fds_ptr + i as u64 * 8 + 6, &b[6..8]) {
                            return EFAULT;
                        }
                    }
                    return ready;
                }
                sched::sleep_current_ms(5);
            }
        }

        // SYS_bind(fd, addr, addrlen)
        49 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let addr_len = (regs.rdx as usize).clamp(2, 128);
            let Some(addr) = uaccess::read_bytes(regs.rsi, addr_len) else { return EFAULT; };
            let family = u16::from_le_bytes([addr[0], addr[1]]);
            let capability = if family == 1 { crate::subsystems::pledge::flags::SERVICE } else { crate::subsystems::pledge::flags::INET };
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), capability) { return -1; }
            if family == 1 && addr.len() > 2 {
                let raw = &addr[2..];
                let path = if raw[0] == 0 {
                    let end = raw[1..].iter().position(|&c| c == 0).unwrap_or(raw.len() - 1);
                    alloc::format!("@{}", String::from_utf8_lossy(&raw[1..1 + end]))
                } else {
                    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
                    String::from_utf8_lossy(&raw[..end]).into_owned()
                };
                if path.contains("wayland-") {
                    return -38; // -ENOSYS: clientes conectam direto ao /run/user/0/wayland-0 sem proxy
                }
                vfs::unix_bind(&path);
                let mut g = h.lock();
                if let vfs::OpenFileKind::UnixSocket { ref mut bound_path, .. } = g.kind {
                    *bound_path = Some(path);
                }
                0
            } else {
                0
            }
        }

        // SYS_listen(fd, backlog)
        50 => {
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::SERVICE) { return -1; }
            if sched::get_fd(regs.rdi as usize).is_some() { 0 } else { EBADF }
        }

        // SYS_getsockname(51) | SYS_getpeername(52)
        51 | 52 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let mut sin = [0u8; 16];
            sin[0..2].copy_from_slice(&2u16.to_le_bytes()); // AF_INET
            let (ip, port) = {
                let g = h.lock();
                match &g.kind {
                    vfs::OpenFileKind::PosixUdpSocket { peer_ip, peer_port, .. } if regs.rax == 52 => (*peer_ip, *peer_port),
                    _ => ([10, 0, 2, 15], 1024u16),
                }
            };
            sin[2..4].copy_from_slice(&port.to_be_bytes());
            sin[4..8].copy_from_slice(&ip);
            let _ = uaccess::write_bytes(regs.rsi, &sin);
            if regs.rdx != 0 { let _ = uaccess::write_u32(regs.rdx, 16); }
            0
        }

        // SYS_sigaltstack(131) | SYS_getpriority(140) | SYS_setpriority(141) | SYS_readahead(187)
        131 | 140 | 141 | 187 => 0,

        // SYS_accept(fd, addr, addrlen) | SYS_accept4(fd, addr, addrlen, flags)
        43 | 288 => {
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::SERVICE) { return -1; }
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let bound = {
                let g = h.lock();
                if let vfs::OpenFileKind::UnixSocket { ref bound_path, .. } = g.kind {
                    bound_path.clone()
                } else {
                    None
                }
            };
            if let Some(bp) = bound {
                if let Some(conn_h) = vfs::unix_accept(&bp) {
                    return sched::alloc_fd(conn_h).map_or(EMFILE, |nfd| nfd as i64);
                }
            }
            -11 // -EAGAIN
        }

        // SYS_socket(domain, type, protocol) -> AF_UNIX(1) ou AF_INET(2)
        41 => {
            let domain = regs.rdi as i32;
            let sock_type = (regs.rsi as i32) & 0xF;
            if domain == 2 && !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::INET) {
                return -1; // EPERM: blocked by pledge()
            }
            if domain == 1 && !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::SERVICE) {
                return -1; // EPERM: local IPC service capability is absent
            }
            let handle = match (domain, sock_type) {
                (1, _) => vfs::create_unix_socket(), // AF_UNIX (Wayland/X11 IPC)
                (2, 2) => vfs::create_udp_socket(),  // AF_INET SOCK_DGRAM (DNS glibc!)
                (2, _) => vfs::create_tcp_socket(),  // AF_INET SOCK_STREAM (TCP/IP POSIX)
                _ => return -97,                     // -EAFNOSUPPORT
            };
            match sched::alloc_fd(handle) {
                Some(fd) => fd as i64,
                None => EMFILE,
            }
        }

        // SYS_connect(fd, addr, addrlen)
        42 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let addr_len = (regs.rdx as usize).clamp(2, 128);
            let Some(addr) = uaccess::read_bytes(regs.rsi, addr_len) else { return EFAULT; };
            let family = u16::from_le_bytes([addr[0], addr[1]]);
            let required = if family == 1 {
                crate::subsystems::pledge::flags::SERVICE
            } else {
                crate::subsystems::pledge::flags::INET
            };
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), required) { return -1; }
            if family == 1 && addr.len() > 2 {
                // AF_UNIX: sockaddr_un { sun_family(2), sun_path(108) }
                let raw = &addr[2..];
                let path = if raw[0] == 0 {
                    let end = raw[1..].iter().position(|&c| c == 0).unwrap_or(raw.len() - 1);
                    alloc::format!("@{}", String::from_utf8_lossy(&raw[1..1 + end]))
                } else {
                    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
                    String::from_utf8_lossy(&raw[..end]).into_owned()
                };
                if crate::gui::wayland::is_wayland_socket_path(&path) {
                    let pid = sched::current_pid();
                    let cid = crate::gui::wayland::connect_client(pid);
                    let mut g = h.lock();
                    if let vfs::OpenFileKind::UnixSocket { ref mut wl_client, ref mut peer_path, .. } = g.kind {
                        *wl_client = Some(cid);
                        *peer_path = path;
                        return 0;
                    }
                }
                if let Some(peer_h) = vfs::unix_connect(&path) {
                    let kind = core::mem::replace(
                        &mut peer_h.lock().kind,
                        vfs::OpenFileKind::DevNull,
                    );
                    h.lock().kind = kind;
                    return 0;
                }
                return -111; // -ECONNREFUSED
            } else if family == 2 && addr.len() >= 8 {
                // AF_INET: sockaddr_in { sin_family(2), sin_port_be(2), sin_addr(4) }
                let port = u16::from_be_bytes([addr[2], addr[3]]);
                let ip = [addr[4], addr[5], addr[6], addr[7]];
                {
                    let mut g = h.lock();
                    if let vfs::OpenFileKind::PosixUdpSocket { ref mut peer_ip, ref mut peer_port, .. } = g.kind {
                        *peer_ip = ip;
                        *peer_port = port;
                        return 0;
                    }
                }
                match net::socket::connect(ip, port, false, None) {
                    Ok(sid) => {
                        let mut g = h.lock();
                        if let vfs::OpenFileKind::PosixTcpSocket { ref mut sock_id } = g.kind {
                            *sock_id = Some(sid);
                            return 0;
                        }
                        net::socket::close(sid);
                        EBADF
                    }
                    Err(_) => -111,
                }
            } else {
                EINVAL
            }
        }

        // SYS_sendto(fd, buf, len, flags, dest_addr, addrlen)
        44 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let len = (regs.rdx as usize).min(32768);
            let Some(bytes) = uaccess::read_bytes(regs.rsi, len) else { return EFAULT; };
            if regs.r8 != 0 && regs.r9 >= 8 {
                if let Some(addr) = uaccess::read_bytes(regs.r8, 8) {
                    if u16::from_le_bytes([addr[0], addr[1]]) == 2 {
                        let mut g = h.lock();
                        if let vfs::OpenFileKind::PosixUdpSocket { ref mut peer_ip, ref mut peer_port, .. } = g.kind {
                            *peer_port = u16::from_be_bytes([addr[2], addr[3]]);
                            *peer_ip = [addr[4], addr[5], addr[6], addr[7]];
                        }
                    }
                }
            }
            match vfs::poll_write(&h, &bytes) {
                WritePoll::Ready(n) => n as i64,
                _ => -32,
            }
        }

        // SYS_recvfrom(fd, buf, len, flags, src_addr, addrlen)
        45 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let len = (regs.rdx as usize).min(32768);
            if !vmm::user_range_ok(regs.rsi, len, true) { return EFAULT; }
            // Validate the optional sockaddr outputs before consuming a packet.
            // sockaddr_in is 16 bytes, but Linux requires us to honor the
            // caller-provided socklen capacity instead of blindly writing 16.
            let addr_capacity = if regs.r8 != 0 {
                if regs.r9 == 0 || !vmm::user_range_ok(regs.r9, 4, true) { return EFAULT; }
                let Some(capacity) = uaccess::read_bytes(regs.r9, 4) else { return EFAULT; };
                let capacity = u32::from_le_bytes([capacity[0], capacity[1], capacity[2], capacity[3]]) as usize;
                let copy_len = capacity.min(16);
                if copy_len > 0 && !vmm::user_range_ok(regs.r8, copy_len, true) { return EFAULT; }
                Some(copy_len)
            } else {
                None
            };
            let mut buf = alloc::vec![0u8; len];
            match vfs::poll_read(&h, &mut buf) {
                ReadPoll::Ready(n) => {
                    if n > 0 && !uaccess::write_bytes(regs.rsi, &buf[..n]) { return EFAULT; }
                    if let Some(copy_len) = addr_capacity {
                        let mut sin = [0u8; 16];
                        sin[0..2].copy_from_slice(&2u16.to_le_bytes());
                        let (ip, port) = {
                            let g = h.lock();
                            if let vfs::OpenFileKind::PosixUdpSocket { peer_ip, peer_port, .. } = g.kind {
                                (peer_ip, peer_port)
                            } else {
                                ([10, 0, 2, 3], 53)
                            }
                        };
                        sin[2..4].copy_from_slice(&port.to_be_bytes());
                        sin[4..8].copy_from_slice(&ip);
                        if copy_len > 0 && !uaccess::write_bytes(regs.r8, &sin[..copy_len]) { return EFAULT; }
                        if !uaccess::write_bytes(regs.r9, &16u32.to_le_bytes()) { return EFAULT; }
                    }
                    n as i64
                }
                ReadPoll::IoError => -5,
                _ => -11,
            }
        }

        // SYS_sendmsg(fd, msghdr_ptr, flags) — Suporte real a SCM_RIGHTS (passagem de memfd para Wayland!)
        46 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let Some(mh) = uaccess::read_bytes(regs.rsi, 56) else { return EFAULT; };
            let iov_ptr = rd_u64(&mh, 16);
            let iov_len = (rd_u64(&mh, 24) as usize).min(8);
            let ctrl_ptr = rd_u64(&mh, 32);
            let ctrl_len = (rd_u64(&mh, 40) as usize).min(256);

            let mut rights = Vec::new();
            // Extrai FDs enviados via SCM_RIGHTS (SOL_SOCKET=1, SCM_RIGHTS=1)
            if ctrl_ptr != 0 && ctrl_len >= 20 {
                if let Some(cbuf) = uaccess::read_bytes(ctrl_ptr, ctrl_len) {
                    let c_len = rd_u64(&cbuf, 0) as usize;
                    let c_lvl = rd_u32(&cbuf, 8);
                    let c_typ = rd_u32(&cbuf, 12);
                    if c_lvl == 1 && c_typ == 1 && c_len >= 20 && c_len <= cbuf.len() {
                        let n_fds = (c_len - 16) / 4;
                        for k in 0..n_fds {
                            let fd = rd_u32(&cbuf, 16 + k * 4) as usize;
                            let Some(file) = sched::get_fd(fd) else { return EBADF; };
                            if alloc::sync::Arc::ptr_eq(&file, &h) { return EINVAL; }
                            rights.push(file);
                        }
                        if let vfs::OpenFileKind::UnixSocket { pending_fds, .. } = &mut h.lock().kind {
                            pending_fds.extend(rights.drain(..));
                        }
                    }
                }
            }

            let mut total = 0usize;
            for i in 0..iov_len {
                let Some(iv) = uaccess::read_bytes(iov_ptr + (i as u64) * 16, 16) else { return EFAULT; };
                let base = rd_u64(&iv, 0);
                let requested = rd_u64(&iv, 8) as usize;
                let len = requested.min(vfs::PIPE_CAPACITY);
                if len == 0 { continue; }
                let Some(bytes) = uaccess::read_bytes(base, len) else { return EFAULT; };
                match vfs::poll_write(&h, &bytes) {
                    WritePoll::Ready(n) => {
                        if n != 0 && !rights.is_empty() {
                            if let vfs::OpenFileKind::SocketPair { tx, .. } = &h.lock().kind {
                                let mut stream = tx.lock();
                                let offset = stream.buf.len() - n;
                                stream.rights.push_back((offset, core::mem::take(&mut rights)));
                            }
                        }
                        total += n;
                        if n < requested { break; }
                    }
                    WritePoll::WouldBlock if total == 0 => return -11,
                    WritePoll::BrokenPipe if total == 0 => return EPIPE,
                    _ => break,
                }
            }
            total as i64
        }

        // SYS_recvmsg(fd, msghdr_ptr, flags) — Compativel com libwayland-client.so.0 (zera msg_controllen + MSG_DONTWAIT)
        47 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let flags = regs.rdx as u32;
            let Some(mh) = uaccess::read_bytes(regs.rsi, 56) else { return EFAULT; };
            let iov_ptr = rd_u64(&mh, 16);
            let iov_len = (rd_u64(&mh, 24) as usize).min(8);
            let control = rd_u64(&mh, 32);
            let capacity = (rd_u64(&mh, 40) as usize).min(4096);
            if capacity > 0 && !vmm::user_range_ok(control, capacity, true) { return EFAULT; }
            let mut rights = Vec::new();
            let nonblock = flags & 0x40 != 0 || vfs::pipe_flags(&h, None) & 0x800 != 0;
            let local_pair = matches!(h.lock().kind, vfs::OpenFileKind::SocketPair { .. });
            let mut blocked = false;
            // Zera msg_controllen (offset 40) e msg_flags (offset 48) para CMSG_FIRSTHDR retornar NULL
            let _ = uaccess::write_bytes(regs.rsi + 40, &0u64.to_le_bytes());
            let _ = uaccess::write_bytes(regs.rsi + 48, &0u32.to_le_bytes());
            let mut total = 0usize;
            for i in 0..iov_len {
                let Some(iv) = uaccess::read_bytes(iov_ptr + (i as u64) * 16, 16) else { return EFAULT; };
                let base = rd_u64(&iv, 0);
                let requested = rd_u64(&iv, 8) as usize;
                let len = requested.min(vfs::PIPE_CAPACITY);
                if len == 0 { continue; }
                let mut buf = alloc::vec![0u8; len];
                let read = loop {
                    let result = vfs::poll_read(&h, &mut buf);
                    if matches!(result, ReadPoll::WouldBlock) && total == 0 && local_pair && !nonblock {
                        sched::yield_current();
                    } else {
                        break result;
                    }
                };
                match read {
                    ReadPoll::Ready(n) => {
                        if n > 0 && !uaccess::write_bytes(base, &buf[..n]) { return EFAULT; }
                        total += n;
                        if let vfs::OpenFileKind::SocketPair { rx, .. } = &h.lock().kind {
                            let mut stream = rx.lock();
                            while stream.rights.front().is_some_and(|r| r.0 < n) {
                                rights.extend(stream.rights.pop_front().unwrap().1);
                            }
                            for r in &mut stream.rights { r.0 -= n; }
                        }
                        if n < requested { break; }
                    }
                    ReadPoll::WouldBlock => { blocked = true; break; }
                    _ => break,
                }
            }
            if !rights.is_empty() {
                let count = rights.len();
                let mut control_data = alloc::vec![0u8; capacity.max(16)];
                let mut used = 16;
                for file in rights {
                    if used + 4 > capacity { break; }
                    let Some(fd) = sched::alloc_fd(file) else { break; };
                    control_data[used..used+4].copy_from_slice(&(fd as i32).to_ne_bytes());
                    used += 4;
                }
                if used < 16 + count * 4 { uaccess::write_u32(regs.rsi + 48, 8); }
                if used > 16 {
                    control_data[..8].copy_from_slice(&(used as u64).to_ne_bytes());
                    control_data[8..12].copy_from_slice(&1u32.to_ne_bytes());
                    control_data[12..16].copy_from_slice(&1u32.to_ne_bytes());
                    let size = ((used + 7) & !7).min(capacity);
                    uaccess::write_bytes(control, &control_data[..size]);
                    uaccess::write_u64(regs.rsi + 40, size as u64);
                }
            }
            if total == 0 && blocked && (nonblock || !local_pair) {
                -11 // -EAGAIN quando MSG_DONTWAIT e sem eventos pendentes
            } else {
                total as i64
            }
        }

        // SYS_setsockopt(54) / SYS_getsockopt(55)
        55 if regs.rsi == 1 && matches!(regs.rdx, 7 | 8) => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            if !matches!(h.lock().kind, vfs::OpenFileKind::SocketPair { .. }) { return -92; }
            let Some(len) = uaccess::read_i32(regs.r8) else { return EFAULT; };
            if len < 4 { return EINVAL; }
            if !uaccess::write_i32(regs.r10, vfs::PIPE_CAPACITY as i32) ||
                !uaccess::write_i32(regs.r8, 4) { return EFAULT; }
            0
        }
        54 => 0,
        55 => {
            if regs.r10 != 0 {
                let _ = uaccess::write_i32(regs.r10, 0);
            }
            if regs.r8 != 0 {
                let _ = uaccess::write_i32(regs.r8, 4);
            }
            0
        }

        // SYS_socketpair(domain, type, protocol, sv[2]) -> par de pipes/sockets IPC!
        53 => {
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::SERVICE) { return -1; }
            let sv_ptr = regs.r10;
            if !vmm::user_range_ok(sv_ptr, 8, true) { return EFAULT; }
            let (r_h, w_h) = vfs::socket_pair();
            if regs.rsi & 0x800 != 0 {
                vfs::pipe_flags(&r_h, Some(true));
                vfs::pipe_flags(&w_h, Some(true));
            }
            let Some(fd0) = sched::alloc_fd(r_h) else { return EMFILE; };
            let Some(fd1) = sched::alloc_fd(w_h) else {
                let _ = sched::set_fd(fd0, None);
                return EMFILE;
            };
            let _ = uaccess::write_i32(sv_ptr, fd0 as i32);
            let _ = uaccess::write_i32(sv_ptr + 4, fd1 as i32);
            0
        }

        // glibc/musl/posix_spawn fork/vfork/clone: trata flags bit-a-bit em vez de igualdade exata.
        56 | 57 | 58 if matches!(regs.rax, 57 | 58) || (regs.rsi == 0 && (regs.rdi & 0x10000) == 0) => {
            const CLONE_PARENT_SETTID: u64 = 0x0010_0000;
            const CLONE_CHILD_CLEARTID: u64 = 0x0020_0000;
            const CLONE_CHILD_SETTID: u64 = 0x0100_0000;
            let flags = if regs.rax == 56 { regs.rdi } else { 0 };
            let ptid_ptr = if regs.rax == 56 && (flags & CLONE_PARENT_SETTID) != 0 { regs.rdx } else { 0 };
            let set_ctid = if regs.rax == 56 && (flags & CLONE_CHILD_SETTID) != 0 { regs.r10 } else { 0 };
            let clear_ctid = if regs.rax == 56 && (flags & CLONE_CHILD_CLEARTID) != 0 { regs.r10 } else { 0 };
            if (set_ctid != 0 && !vmm::user_range_ok(set_ctid, 4, true))
                || (clear_ctid != 0 && !vmm::user_range_ok(clear_ctid, 4, true))
                || (ptid_ptr != 0 && !vmm::user_range_ok(ptid_ptr, 4, true))
            {
                return EFAULT;
            }
            let pid = NEXT_PID.fetch_add(1, Ordering::Relaxed) + 1;
            match sched::fork_current(pid, regs, set_ctid, clear_ctid) {
                Ok(child) => {
                    if ptid_ptr != 0 {
                        let _ = uaccess::write_i32(ptid_ptr, child as i32);
                    }
                    child as i64
                }
                Err(err) => err,
            }
        }
        // SYS_clone(flags, child_stack, ptid, ctid, tls) -> Threads POSIX / vfork com flags bit-a-bit!
        56 => {
            const CLONE_VFORK: u64 = 0x0000_4000;
            const CLONE_THREAD: u64 = 0x0001_0000;
            const CLONE_SETTLS: u64 = 0x0008_0000;
            const CLONE_PARENT_SETTID: u64 = 0x0010_0000;
            const CLONE_CHILD_CLEARTID: u64 = 0x0020_0000;
            const CLONE_CHILD_SETTID: u64 = 0x0100_0000;
            let flags = regs.rdi;
            let child_stack = regs.rsi;
            let ptid_ptr = regs.rdx;
            let ctid_ptr = regs.r10;
            let vfork = (flags & CLONE_VFORK) != 0;
            if (vfork || (flags & CLONE_THREAD) != 0) && child_stack != 0 {
                let tid = NEXT_PID.fetch_add(1, Ordering::Relaxed) + 1;
                let entry_rip = regs.rcx; // retoma logo apos syscall `clone` com RAX=0!
                let tls = if (flags & CLONE_SETTLS) != 0 {
                    regs.r8
                } else {
                    x86_64::registers::model_specific::FsBase::read().as_u64()
                };
                if tls >= USER_ADDR_LIMIT { return EINVAL; }
                let clear_tid = if (flags & CLONE_CHILD_CLEARTID) != 0 { ctid_ptr } else { 0 };
                match sched::spawn_thread_for_current(tid, entry_rip, child_stack, tls, clear_tid, vfork) {
                    Ok(t) => {
                        if (flags & CLONE_PARENT_SETTID) != 0 && ptid_ptr != 0 {
                            let _ = uaccess::write_i32(ptid_ptr, t as i32);
                        }
                        if (flags & CLONE_CHILD_SETTID) != 0 && ctid_ptr != 0 {
                            let _ = uaccess::write_i32(ctid_ptr, t as i32);
                        }
                        if vfork { sched::wait_for_exec_or_exit(t); }
                        t as i64
                    }
                    Err(_) => -11,
                }
            } else {
                -38 // -ENOSYS para flags de namespace/clone ainda nao suportadas
            }
        }

        // SYS_mremap(old_address, old_size, new_size, flags, new_address)
        25 => {
            let old_addr = regs.rdi;
            let old_size = regs.rsi as usize;
            let new_size = regs.rdx as usize;
            if old_addr == 0 || (old_addr & 0xFFF) != 0 || new_size == 0 {
                return EINVAL;
            }
            if new_size <= old_size {
                return old_addr as i64;
            }
            // Permite crescimento in-place quando o intervalo extra ja esta mapeado.
            let extra_start = old_addr.saturating_add(old_size as u64);
            let extra_len = new_size.saturating_sub(old_size);
            if vmm::user_range_ok(extra_start, extra_len, false) {
                old_addr as i64
            } else {
                -12 // -ENOMEM
            }
        }
        // SYS_madvise(addr, len, advice) — suporta MADV_DONTNEED(4) em paginas gravaveis
        28 => {
            let addr = regs.rdi;
            let len = (regs.rsi as usize).min(256 * 1024);
            let advice = regs.rdx as i32;
            if advice == 4 && len > 0 && (addr & 0xFFF) == 0 && vmm::user_range_ok(addr, len, true) {
                let zeros = [0u8; 4096];
                let mut off = 0usize;
                while off < len {
                    let n = (len - off).min(zeros.len());
                    let _ = uaccess::write_bytes(addr + off as u64, &zeros[..n]);
                    off += n;
                }
            }
            0
        }
        // SYS_mlock(149) | SYS_munlock(150) — validacao basica de intervalo
        149 | 150 => {
            let addr = regs.rdi;
            let len = regs.rsi as usize;
            if len == 0 {
                return 0;
            }
            if addr >= USER_ADDR_LIMIT || len > 64 * 1024 * 1024 {
                return -12; // -ENOMEM
            }
            if vmm::user_range_ok(addr, len, false) { 0 } else { -12 }
        }
        // SYS_setsid(112)
        112 => 0,
        // SYS_prctl(157): handle PR_SET_NAME / PR_GET_NAME / PR_SET_NO_NEW_PRIVS / PR_GET_NO_NEW_PRIVS
        157 => {
            let opt = regs.rdi as i32;
            match opt {
                16 => {
                    // PR_GET_NAME: write up to 15 bytes + NUL from task name
                    let name = sched::current_name();
                    let mut buf = [0u8; 16];
                    let n = name.len().min(15);
                    buf[..n].copy_from_slice(&name.as_bytes()[..n]);
                    if uaccess::write_bytes(regs.rsi, &buf) { 0 } else { EFAULT }
                }
                15 => {
                    // PR_SET_NAME: grava ate 15 bytes em TaskSlot.name
                    if let Some(name) = uaccess::read_cstr(regs.rsi, 16) {
                        if !name.is_empty() {
                            sched::set_current_name(&name);
                        }
                        0
                    } else {
                        EFAULT
                    }
                }
                39 => 1, // PR_GET_NO_NEW_PRIVS
                _ => 0,  // PR_SET_NO_NEW_PRIVS(38), others
            }
        }
        95 => sched::set_current_umask(regs.rdi as u16) as i64,
        110 | 111 => 1,

        // SYS_gettimeofday(96) — Usado por GLib/GTK3/Firefox!
        96 => {
            if regs.rdi != 0 {
                let ticks = idt::ticks();
                let secs = crate::drivers::rtc::unix_seconds(ticks);
                let usecs = ((ticks % 100) * 10_000) as u64;
                let mut tv = [0u8; 16];
                tv[0..8].copy_from_slice(&secs.to_le_bytes());
                tv[8..16].copy_from_slice(&usecs.to_le_bytes());
                let _ = uaccess::write_bytes(regs.rdi, &tv);
            }
            0
        }

        // SYS_getresuid(118) | SYS_getresgid(120)
        118 | 120 => {
            let (uid, gid) = sched::current_uid_gid();
            let value = if regs.rax == 118 { uid } else { gid };
            for ptr in [regs.rdi, regs.rsi, regs.rdx] {
                if ptr != 0 && !uaccess::write_u32(ptr, value) { return EFAULT; }
            }
            0
        }

        // SYS_clone3(435) -> -ENOSYS para glibc usar nosso SYS_clone(56) real!
        435 => -38,

        // SYS_readlink(89) | SYS_readlinkat(267) — GLib/GTK3/Firefox consultam /proc/self/exe!
        89 | 267 => {
            let (path_ptr, buf_ptr, bufsiz) = if regs.rax == 89 {
                (regs.rdi, regs.rsi, (regs.rdx as usize).min(256))
            } else {
                (regs.rsi, regs.rdx, (regs.r10 as usize).min(256))
            };
            let Some(path) = uaccess::read_cstr(path_ptr, 256) else { return EFAULT; };
            if path == "/proc/self/exe" {
                let exe_path = sched::with_current_mut(|p| {
                    let arg0 = p.cmdline.split_whitespace().next().unwrap_or("/linux/app.elf");
                    if arg0.starts_with('/') {
                        String::from(arg0)
                    } else if p.cwd.ends_with('/') {
                        alloc::format!("{}{}", p.cwd, arg0)
                    } else if p.cwd.starts_with('/') {
                        alloc::format!("{}/{}", p.cwd, arg0)
                    } else {
                        alloc::format!("/{}", arg0)
                    }
                }).unwrap_or_else(|| String::from("/linux/app.elf"));
                let target = exe_path.as_bytes();
                let n = target.len().min(bufsiz);
                if uaccess::write_bytes(buf_ptr, &target[..n]) { n as i64 } else { EFAULT }
            } else {
                let cwd = sched::current_cwd();
                let key = symlink_key(&cwd, &path);
                let found = RAM_SYMLINKS
                    .lock()
                    .iter()
                    .find(|(k, _)| k == &key)
                    .map(|(_, v)| v.clone())
                    .or_else(|| vfs::read_symlink(&key));
                if let Some(target_s) = found {
                    let target = target_s.as_bytes();
                    let n = target.len().min(bufsiz);
                    if uaccess::write_bytes(buf_ptr, &target[..n]) { n as i64 } else { EFAULT }
                } else {
                    -22 // -EINVAL (nao e symlink)
                }
            }
        }

        // SYS_getrlimit(97)
        97 => {
            if regs.rsi != 0 {
                let mut lim = [0u8; 16];
                let val: u64 = if regs.rdi == 7 { vfs::MAX_FDS as u64 } else { 64 * 1024 * 1024 };
                lim[0..8].copy_from_slice(&val.to_le_bytes());
                lim[8..16].copy_from_slice(&val.to_le_bytes());
                let _ = uaccess::write_bytes(regs.rsi, &lim);
            }
            0
        }

        // SYS_statfs(137) | SYS_fstatfs(138)
        137 | 138 => {
            let mut sf = [0u8; 120];
            sf[0..8].copy_from_slice(&0xEF53u64.to_le_bytes());   // f_type = EXT2_SUPER_MAGIC
            sf[8..16].copy_from_slice(&4096u64.to_le_bytes());    // f_bsize
            sf[16..24].copy_from_slice(&8192u64.to_le_bytes());   // f_blocks
            sf[24..32].copy_from_slice(&4096u64.to_le_bytes());   // f_bfree
            sf[32..40].copy_from_slice(&4096u64.to_le_bytes());   // f_bavail
            sf[64..72].copy_from_slice(&255u64.to_le_bytes());    // f_namelen
            if uaccess::write_bytes(regs.rsi, &sf) { 0 } else { EFAULT }
        }

        // SYS_time(tloc)
        201 => {
            let secs = crate::drivers::rtc::unix_seconds(idt::ticks()) as i64;
            if regs.rdi != 0 {
                let _ = uaccess::write_bytes(regs.rdi, &secs.to_le_bytes());
            }
            secs
        }

        // SYS_sched_setaffinity(203) -> persiste afinidade por PID em TaskSlot
        203 => {
            let pid = regs.rdi;
            let sz = (regs.rsi as usize).min(8);
            if sz == 0 || regs.rdx == 0 {
                return EINVAL;
            }
            let Some(bytes) = uaccess::read_bytes(regs.rdx, sz) else { return EFAULT; };
            let mut raw = [0u8; 8];
            raw[..sz].copy_from_slice(&bytes);
            let mask = u64::from_le_bytes(raw);
            if sched::set_cpu_affinity(pid, mask) { 0 } else { -3 } // -ESRCH
        }

        // SYS_sched_getaffinity(204) -> retorna afinidade real recortada pelas CPUs online
        204 => {
            let pid = regs.rdi;
            let online = crate::arch::smp::online_cpus().clamp(1, 64);
            let online_mask = if online >= 64 { u64::MAX } else { (1u64 << online) - 1 };
            let aff = sched::get_cpu_affinity(pid).unwrap_or(online_mask) & online_mask;
            let mask = if aff == 0 { 1 } else { aff };
            let sz = (regs.rsi as usize).min(8);
            if sz > 0 && uaccess::write_bytes(regs.rdx, &mask.to_le_bytes()[..sz]) { sz as i64 } else { EFAULT }
        }

        // SYS_clock_getres(229) -> 10ms
        229 => {
            if regs.rsi != 0 {
                let mut ts = [0u8; 16];
                ts[8..16].copy_from_slice(&10_000_000u64.to_le_bytes());
                let _ = uaccess::write_bytes(regs.rsi, &ts);
            }
            0
        }

        // SYS_rt_sigaction(13) | SYS_rt_sigprocmask(14) | SYS_tgkill(234)
        // SYS_rt_sigaction(signum, act, oldact, sigsetsize)
        13 => {
            let sig = regs.rdi as usize;
            if sig == 0 || sig >= 65 { return EINVAL; }
            if regs.rsi != 0 && (sig == 9 || sig == 19) { return EINVAL; }
            let cr3 = vmm::current_cr3();
            let mut table = SIG_HANDLERS.lock();
            if !table.iter().any(|(c, _)| *c == cr3) && table.len() < 64 {
                table.push((cr3, [(0u64, 0u64, 0u64, 0u64); 65]));
            }
            if let Some((_, arr)) = table.iter_mut().find(|(c, _)| *c == cr3) {
                if regs.rdx != 0 {
                    let mut old = [0u8; 32];
                    old[0..8].copy_from_slice(&arr[sig].0.to_le_bytes());
                    old[8..16].copy_from_slice(&arr[sig].1.to_le_bytes());
                    old[16..24].copy_from_slice(&arr[sig].2.to_le_bytes());
                    old[24..32].copy_from_slice(&arr[sig].3.to_le_bytes());
                    let _ = uaccess::write_bytes(regs.rdx, &old);
                }
                if regs.rsi != 0 {
                    if let Some(ab) = uaccess::read_bytes(regs.rsi, 32) {
                        arr[sig] = (rd_u64(&ab, 0), rd_u64(&ab, 8), rd_u64(&ab, 16), rd_u64(&ab, 24));
                    } else if let Some(ab) = uaccess::read_bytes(regs.rsi, 24) {
                        arr[sig] = (rd_u64(&ab, 0), rd_u64(&ab, 8), rd_u64(&ab, 16), 0);
                    }
                }
            }
            0
        }
        // SYS_rt_sigprocmask(how, set, oldset, sigsetsize)
        14 => {
            let how = regs.rdi as i32;
            let set_ptr = regs.rsi;
            let oldset_ptr = regs.rdx;
            let sigsetsize = regs.r10;
            if sigsetsize != 8 {
                return EINVAL;
            }
            let old_mask = sched::current_sigmask();
            if oldset_ptr != 0 {
                if !uaccess::write_bytes(oldset_ptr, &old_mask.to_le_bytes()) {
                    return EFAULT;
                }
            }
            if set_ptr != 0 {
                let Some(bytes) = uaccess::read_bytes(set_ptr, 8) else {
                    return EFAULT;
                };
                let set_val = rd_u64(&bytes, 0);
                let new_mask = match how {
                    0 => old_mask | set_val,  // SIG_BLOCK
                    1 => old_mask & !set_val, // SIG_UNBLOCK
                    2 => set_val,             // SIG_SETMASK
                    _ => return EINVAL,
                };
                sched::set_current_sigmask(new_mask);
            }
            0
        }
        // SYS_rt_sigreturn() — restaura contexto e sigmask do frame criado por build_sig_ucontext_frame
        15 => {
            let frame_base = regs.user_rsp.saturating_sub(8);
            if frame_base < 0x1000 || frame_base >= USER_ADDR_LIMIT {
                return EFAULT;
            }
            let Some(frame) = uaccess::read_bytes(frame_base, 232) else {
                return EFAULT;
            };
            let saved_mask = rd_u64(&frame, 48);
            let saved_rax = rd_u64(&frame, 200);
            let saved_rsp = rd_u64(&frame, 208);
            let saved_rip = rd_u64(&frame, 216);
            let saved_rflags = rd_u64(&frame, 224);
            if saved_rip == 0 || saved_rip >= USER_ADDR_LIMIT || saved_rsp >= USER_ADDR_LIMIT {
                return EFAULT;
            }
            sched::set_current_sigmask(saved_mask);
            regs.rcx = saved_rip;
            regs.user_rsp = saved_rsp;
            if saved_rflags != 0 {
                // Garante IF=1 em Ring 3 e limpa bits privilegiados.
                regs.r11 = (saved_rflags & 0x0000_0000_003F_FFFF) | 0x200;
            }
            saved_rax as i64
        }
        // SYS_alarm(37)
        37 => 0,
        // SYS_tgkill(tgid, tid, sig) | SYS_tkill(tid, sig)
        200 | 234 => {
            let (tgid, sig) = if regs.rax == 234 {
                (regs.rdi, regs.rdx as i32)
            } else {
                (sched::with_current_mut(|p| p.tgid).unwrap_or(regs.rdi), regs.rsi as i32)
            };
            if sig > 0 && sig <= 64 {
                queue_signal(tgid, sig);
            }
            0
        }
        // SYS_rt_sigtimedwait(uthese, uinfo, uts, sigsetsize) — usado por VLC (sigwait) para manter a GUI ativa!
        128 => {
            let wait_mask = if regs.rdi != 0 {
                uaccess::read_u64(regs.rdi).unwrap_or(u64::MAX)
            } else {
                u64::MAX
            };
            let uinfo = regs.rsi;
            let uts = regs.rdx;
            let tgid = sched::with_current_mut(|p| p.tgid).unwrap_or(0);
            let deadline = if uts != 0 {
                let Some(ts) = uaccess::read_bytes(uts, 16) else { return EFAULT; };
                let secs = i64::from_le_bytes(ts[0..8].try_into().unwrap()).max(0) as u64;
                let nsecs = i64::from_le_bytes(ts[8..16].try_into().unwrap()).max(0) as u64;
                let ticks = secs.saturating_mul(100).saturating_add(nsecs / 10_000_000);
                Some(idt::ticks().saturating_add(ticks))
            } else {
                None
            };
            loop {
                if let Some(sig) = take_pending_signal(tgid, wait_mask) {
                    if uinfo != 0 {
                        let mut si = [0u8; 128];
                        si[0..4].copy_from_slice(&sig.to_le_bytes());
                        let _ = uaccess::write_bytes(uinfo, &si);
                    }
                    return sig as i64;
                }
                if let Some(dl) = deadline {
                    if idt::ticks() >= dl {
                        return -11; // -EAGAIN
                    }
                }
                sched::sleep_current_ms(50);
            }
        }

        // SYS_gettid(186)
        186 => sched::current_pid() as i64,

        // SYS_eventfd2(initval, flags) -> FD real de sinalizacao assincrona (usado por GTK/Firefox/Wayland!)
        290 | 284 => {
            let h = vfs::create_eventfd(regs.rdi);
            match sched::alloc_fd(h) {
                Some(fd) => fd as i64,
                None => EMFILE,
            }
        }

        // SYS_timerfd_create(283) | SYS_timerfd_settime(286)
        283 => {
            let h = vfs::create_eventfd(1);
            match sched::alloc_fd(h) {
                Some(fd) => fd as i64,
                None => EMFILE,
            }
        }
        // SYS_timerfd_settime(fd, flags, new_value, old_value)
        286 => {
            if regs.r10 != 0 {
                let zeros = [0u8; 32];
                let _ = uaccess::write_bytes(regs.r10, &zeros);
            }
            if let Some(h) = sched::get_fd(regs.rdi as usize) {
                if let Some(ts) = uaccess::read_bytes(regs.rdx, 32) {
                    let val_sec = rd_u64(&ts, 16);
                    let val_nsec = rd_u64(&ts, 24);
                    if val_sec > 0 || val_nsec > 0 {
                        if let vfs::OpenFileKind::EventFd { ref counter } = h.lock().kind {
                            *counter.lock() = 1;
                        }
                    }
                }
            }
            0
        }
        // SYS_timerfd_gettime(fd, curr_value)
        287 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let mut its = [0u8; 32];
            if let vfs::OpenFileKind::EventFd { ref counter } = h.lock().kind {
                if *counter.lock() > 0 {
                    its[24..32].copy_from_slice(&1_000_000u64.to_le_bytes()); // ~1ms restante
                }
            } else {
                return EINVAL;
            }
            if uaccess::write_bytes(regs.rsi, &its) { 0 } else { EFAULT }
        }

        // fallocate on anonymous shared files. Their pages are backed at mmap.
        285 => {
            if regs.rsi != 0 { return -95; }
            if regs.r10 == 0 || (regs.rdx as i64) < 0 || (regs.r10 as i64) < 0 { return EINVAL; }
            let Some(end) = regs.rdx.checked_add(regs.r10) else { return -27; };
            if end > 256 * 1024 * 1024 { return -27; }
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let mut file = h.lock();
            let vfs::OpenFileKind::MemFd { size, .. } = &mut file.kind else { return -95; };
            *size = (*size).max(end as usize);
            0
        }

        // SYS_ftruncate(fd, length) — Usado por memfd_create / wl_shm!
        77 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            if regs.rsi > 256 * 1024 * 1024 { return -27; }
            let new_len = regs.rsi as usize;
            let mut g = h.lock();
            if let vfs::OpenFileKind::MemFd { ref mut size, .. } = g.kind {
                *size = new_len;
                0
            } else if let vfs::OpenFileKind::Regular { data, dirty, writable, .. } = &mut g.kind {
                if !*writable { return EBADF; }
                if new_len > 16 * 1024 * 1024 { return -27; }
                let extra = new_len.saturating_sub(data.len());
                if data.try_reserve(extra).is_err() { return -12; }
                data.resize(new_len, 0);
                *dirty = true;
                0
            } else {
                EINVAL
            }
        }

        // SYS_fcntl(fd, cmd, arg) — Suporta F_DUPFD(0) / F_DUPFD_CLOEXEC(1030) usados por libwayland-client!
        72 => {
            let fd = regs.rdi as usize;
            let cmd = regs.rsi as u32;
            let Some(h) = sched::get_fd(fd) else { return EBADF; };
            if cmd == 3 || cmd == 4 {
                vfs::pipe_flags(&h, (cmd == 4).then_some(regs.rdx & 0x800 != 0))
            } else if cmd == 0 || cmd == 1030 {
                sched::alloc_fd(h).map_or(EMFILE, |nfd| nfd as i64)
            } else {
                0
            }
        }

        // SYS_epoll_create1(291) | SYS_epoll_ctl(233) | SYS_epoll_wait(232) | SYS_clock_nanosleep(230)
        230 => {
            // clock_nanosleep(clockid, flags, req_timespec, rem)
            let flags = regs.rsi as u32;
            let mut ms = 10u64;
            if let Some(ts) = uaccess::read_bytes(regs.rdx, 16) {
                let sec = rd_u64(&ts, 0);
                let nsec = rd_u64(&ts, 8);
                let req_ms = sec.saturating_mul(1000).saturating_add(nsec / 1_000_000);
                if (flags & 1) != 0 {
                    // TIMER_ABSTIME: calcula delta em relacao ao uptime atual
                    let now_ms = clock_ms(regs.rdi == 0);
                    ms = req_ms.saturating_sub(now_ms).clamp(1, 500);
                } else {
                    ms = req_ms.clamp(1, 5000);
                }
            }
            sched::sleep_current_ms(ms);
            0
        }
        291 => {
            let h = vfs::create_epoll();
            sched::alloc_fd(h).map_or(EMFILE, |fd| fd as i64)
        }
        233 => {
            // epoll_ctl(epfd, op, fd, event_ptr)
            let Some(eh) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let op = regs.rsi as u32; // 1=ADD, 2=DEL, 3=MOD
            let target_fd = regs.rdx as i32;
            let mut g = eh.lock();
            if let vfs::OpenFileKind::Epoll { ref mut watches } = g.kind {
                match op {
                    2 => {
                        watches.retain(|w| w.0 != target_fd);
                        0
                    }
                    1 | 3 => {
                        let Some(ev) = uaccess::read_bytes(regs.r10, 12) else { return EFAULT; };
                        let events = rd_u32(&ev, 0);
                        let data = rd_u64(&ev, 4);
                        watches.retain(|w| w.0 != target_fd);
                        if watches.len() >= vfs::MAX_FDS { return -28; }
                        watches.push((target_fd, events, data));
                        0
                    }
                    _ => EINVAL,
                }
            } else {
                EINVAL
            }
        }
        232 | 281 => { // epoll_wait(232) e epoll_pwait(281)
            const EPOLLONESHOT: u32 = 1 << 30;
            let Some(eh) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let out_ptr = regs.rsi;
            let maxev_i = regs.rdx as i32;
            if maxev_i <= 0 { return EINVAL; }
            let maxev = (maxev_i as usize).min(256);
            if !vmm::user_range_ok(out_ptr, maxev * 12, true) { return EFAULT; }

            let watches = {
                let g = eh.lock();
                if let vfs::OpenFileKind::Epoll { ref watches } = g.kind {
                    watches.clone()
                } else {
                    return EINVAL;
                }
            };

            // epoll_pwait(epfd, events, maxevents, timeout, sigmask, sigsetsize)
            let saved_sigmask = if regs.rax == 281 && regs.r8 != 0 {
                if regs.r9 != 8 { return EINVAL; }
                let Some(mb) = uaccess::read_bytes(regs.r8, 8) else { return EFAULT; };
                let old = sched::current_sigmask();
                sched::set_current_sigmask(rd_u64(&mb, 0));
                Some(old)
            } else {
                None
            };

            let timeout_ms = regs.r10 as i32;
            let deadline = if timeout_ms == 0 {
                Some(idt::ticks())
            } else if timeout_ms < 0 {
                None // espera infinita ate evento ou sinal
            } else {
                let wait_ticks = (timeout_ms as u64).div_ceil(10).max(1);
                Some(idt::ticks().saturating_add(wait_ticks))
            };
            let tgid = sched::with_current_mut(|p| p.tgid).unwrap_or(0);

            let result = 'wait: loop {
                let mut count = 0usize;
                let mut oneshot_fired: Vec<i32> = Vec::new();
                for &(fd, ev_mask, udata) in &watches {
                    if count >= maxev { break; }
                    if ev_mask == 0 { continue; } // desarmado por EPOLLONESHOT
                    let mut reported = ev_mask & 5;
                    let ready = if let Some(fh) = sched::get_fd(fd as usize) {
                        let g = fh.lock();
                        match &g.kind {
                            vfs::OpenFileKind::UnixSocket { wl_client: Some(cid), .. } => {
                                ((ev_mask & 1) != 0 && crate::gui::wayland::client_has_events(*cid)) || (ev_mask & 4) != 0
                            }
                            vfs::OpenFileKind::UnixSocket { bound_path: Some(bp), .. } => {
                                reported = 1;
                                (ev_mask & 1) != 0 && vfs::unix_has_pending(bp)
                            }
                            vfs::OpenFileKind::SocketPair { rx, tx } => {
                                reported = vfs::pair_events(rx, tx, ev_mask as i16) as u32;
                                reported != 0
                            }
                            vfs::OpenFileKind::PipeRead(pipe) => {
                                let p = pipe.lock();
                                p.writers == 0 || (ev_mask & 1 != 0 && !p.buf.is_empty())
                            }
                            vfs::OpenFileKind::PipeWrite(pipe) => {
                                let p = pipe.lock();
                                p.readers == 0 || (ev_mask & 4 != 0 && p.buf.len() < vfs::PIPE_CAPACITY)
                            }
                            vfs::OpenFileKind::EventFd { counter } => {
                                let hkey = alloc::sync::Arc::as_ptr(&fh) as usize;
                                if *counter.lock() == 0 && !inotify_fd_has_event(hkey) { reported &= !1; }
                                reported != 0
                            }
                            vfs::OpenFileKind::PosixTcpSocket { sock_id } => {
                                if let Some(sid) = *sock_id {
                                    if reported & 1 != 0 && !net::socket::poll_readable(sid) {
                                        reported &= !1;
                                    }
                                } else {
                                    reported = 16;
                                }
                                reported != 0
                            }
                            vfs::OpenFileKind::PosixUdpSocket { rx_buf, .. } => {
                                if rx_buf.is_empty() { reported &= !1; }
                                reported != 0
                            }
                            _ => true,
                        }
                    } else {
                        false
                    };
                    if ready {
                        let mut rec = [0u8; 12];
                        rec[0..4].copy_from_slice(&reported.to_le_bytes());
                        rec[4..12].copy_from_slice(&udata.to_le_bytes());
                        if !uaccess::write_bytes(out_ptr + (count as u64) * 12, &rec) {
                            break 'wait EFAULT;
                        }
                        if (ev_mask & EPOLLONESHOT) != 0 {
                            oneshot_fired.push(fd);
                        }
                        count += 1;
                    }
                }
                if !oneshot_fired.is_empty() {
                    let mut g = eh.lock();
                    if let vfs::OpenFileKind::Epoll { ref mut watches } = g.kind {
                        for w in watches.iter_mut() {
                            if oneshot_fired.contains(&w.0) {
                                w.1 = 0;
                            }
                        }
                    }
                }
                if count > 0 {
                    break count as i64;
                }
                if let Some(d) = deadline {
                    if idt::ticks() >= d {
                        break 0;
                    }
                }
                // Verifica sinal pendente nao mascarado (-EINTR).
                let unblocked = !sched::current_sigmask();
                if tgid != 0 && PENDING_SIGNALS.lock().iter().any(|(t, m)| *t == tgid && (*m & unblocked) != 0) {
                    break -4; // -EINTR
                }
                sched::sleep_current_ms(10);
            };

            if let Some(old) = saved_sigmask {
                sched::set_current_sigmask(old);
            }
            result
        }

        // SYS_memfd_create(name, flags) -> FD de memoria compartilhada para Wayland wl_shm!
        319 => {
            let h = vfs::create_memfd();
            match sched::alloc_fd(h) {
                Some(fd) => fd as i64,
                None => EMFILE,
            }
        }

        // SYS_lseek(fd, offset, whence)
        8 => {
            let Some(handle) = sched::get_fd(regs.rdi as usize) else {
                return EBADF;
            };
            match vfs::lseek(&handle, regs.rsi as i64, regs.rdx as i32) {
                Ok(pos) => pos as i64,
                Err(e) => e,
            }
        }

        // SYS_mmap(addr, len, prot, flags, fd, off) - Alocacao anonima OU mapeamento real de arquivo/SO (MAP_FIXED)!
        9 => {
            let req_addr = regs.rdi;
            let req_len = regs.rsi as usize;
            let flags = regs.r10;
            let fd = regs.r8 as i64;
            let off = regs.r9 as i64;
            let Some(size) = req_len.checked_add(4095) else { return -12; };
            let len = size & !4095;
            if len == 0 { return EINVAL; }
            if flags & 0x30 == 0x20 && regs.rdx == 0 && len >= 64 * 1024 * 1024 {
                return vmm::reserve_high(req_addr, len as u64).map_or(-12, |addr| addr as i64);
            }
            if len > 512 * 1024 * 1024 {
                return -12; // ENOMEM
            }
            let Some((cr3, cur_brk)) = sched::with_current_mut(|p| (p.cr3_phys, p.brk_or_heap)) else {
                return -12;
            };
            let is_fixed = (flags & 0x10) != 0;
            let base = if is_fixed && vmm::high_reserved(req_addr, len as u64) {
                req_addr
            } else if (is_fixed || req_addr >= cur_brk.max(0x1000_0000)) && req_addr >= 0x1000 && req_addr.saturating_add(len as u64) < USER_STACK_BASE - 0x10_0000 {
                req_addr & !0xFFF
            } else {
                cur_brk.max(0x1000_0000)
            };
            let base = if !is_fixed && base.saturating_add(len as u64) >= USER_STACK_BASE - 0x10_0000 {
                let Some(high) = vmm::reserve_high(0, len as u64) else { return -12; };
                high
            } else {
                base
            };
            if flags & 0x31 == 1 && fd >= 0 && off >= 0 {
                let Some(h) = sched::get_fd(fd as usize) else { return EBADF; };
                let mut file = h.lock();
                if let vfs::OpenFileKind::MemFd { frames, mapped_vaddr, mapped_cr3, size, data, .. } = &mut file.kind {
                    let Some(added) = vmm::map_shared_file(frames, base, off as usize, len, regs.rdx & 2 != 0, data) else { return -12; };
                    if off == 0 {
                        *mapped_vaddr = base;
                        *mapped_cr3 = cr3;
                    }
                    *size = (*size).max(off as usize + req_len);
                    drop(file);
                    sched::with_current_mut(|p| p.pages_mapped += added);
                    if base < USER_STACK_BASE { sched::publish_heap_end(base + len as u64); }
                    return base as i64;
                }
            }
            // Demand Paging (#PF) para arquivos EXT2 gigantes (>= 64 MB, ex: libxul.so ~180 MB): nao copia tudo no mmap!
            if (flags & 0x20) == 0 && fd >= 0 && off >= 0 && req_len >= 64 * 1024 * 1024 {
                if let Some(h) = sched::get_fd(fd as usize) {
                    let ext2_ino = {
                        let g = h.lock();
                        if let vfs::OpenFileKind::Ext2File { ino, .. } = g.kind { Some(ino) } else { None }
                    };
                    if let Some(ino) = ext2_ino {
                        let end = base + len as u64;
                        let mut maps = DEMAND_EXT2_MAPS.lock();
                        maps.push(DemandExt2Map {
                            cr3,
                            start: base,
                            end,
                            ino,
                            file_off: off as usize,
                            file_bytes: req_len,
                        });
                        drop(maps);
                        sched::with_current_mut(|p| {
                            if !is_fixed && end < USER_STACK_BASE && end > p.brk_or_heap {
                                p.brk_or_heap = end;
                            }
                        });
                        if !is_fixed && end < USER_STACK_BASE { sched::publish_heap_end(end); }
                        return base as i64;
                    }
                }
            }
            if let Some(added) = vmm::map_user_range_in_cr3(cr3, base, len) {
                let end = (base + len as u64 + 0xFFF) & !0xFFF;
                sched::with_current_mut(|p| {
                    if !is_fixed && end < USER_STACK_BASE && end > p.brk_or_heap {
                        p.brk_or_heap = end;
                    }
                    p.pages_mapped += added;
                });
                if !is_fixed && end < USER_STACK_BASE { sched::publish_heap_end(end); }
                // Se for MAP_ANONYMOUS + MAP_FIXED (ex: .bss de libc.so.6 sobre regiao ja mapeada), zera!
                if (flags & 0x20) != 0 && is_fixed {
                    let zeros = [0u8; 4096];
                    let mut zoff = 0usize;
                    while zoff < len {
                        let z = (len - zoff).min(4096);
                        let _ = uaccess::write_bytes(base + zoff as u64, &zeros[..z]);
                        zoff += z;
                    }
                }
                // Se for mmap de arquivo real (nao MAP_ANONYMOUS=0x20 e fd >= 0), carrega os bytes do VFS ou registra MemFd!
                if (flags & 0x20) == 0 && fd >= 0 {
                    if let Some(h) = sched::get_fd(fd as usize) {
                        let is_memfd = {
                            let mut g = h.lock();
                            if let vfs::OpenFileKind::MemFd { ref mut mapped_vaddr, ref mut mapped_cr3, ref mut size, .. } = g.kind {
                                if off == 0 && flags & 1 != 0 {
                                    *mapped_vaddr = base;
                                    *mapped_cr3 = cr3;
                                }
                                if req_len > *size { *size = req_len; }
                                true
                            } else {
                                false
                            }
                        };
                        if !is_memfd {
                            let saved_pos = vfs::lseek(&h, 0, vfs::SEEK_CUR).unwrap_or(0);
                            let _ = vfs::lseek(&h, off.max(0), vfs::SEEK_SET);
                            let mut copied = 0usize;
                            let mut chunk = alloc::vec![0u8; 65536];
                            let mut yield_acc = 0usize;
                            while copied < req_len {
                                let want = (req_len - copied).min(chunk.len());
                                match vfs::poll_read(&h, &mut chunk[..want]) {
                                    ReadPoll::Ready(n) if n > 0 => {
                                        if !uaccess::write_bytes(base + copied as u64, &chunk[..n]) { return EFAULT; }
                                        copied += n;
                                        yield_acc += n;
                                        if yield_acc >= 512 * 1024 {
                                            yield_acc = 0;
                                            sched::yield_current();
                                        }
                                    }
                                    _ => break,
                                }
                            }
                            if copied < len {
                                let zeros = [0u8; 4096];
                                let mut zoff = copied;
                                while zoff < len {
                                    let z = (len - zoff).min(4096);
                                    let _ = uaccess::write_bytes(base + zoff as u64, &zeros[..z]);
                                    zoff += z;
                                }
                            }
                            let _ = vfs::lseek(&h, saved_pos as i64, vfs::SEEK_SET);
                        }
                    }
                }
                base as i64
            } else {
                -12
            }
        }

        // SYS_mprotect(addr, len, prot) | SYS_munmap(addr, len)
        10 if regs.rdx != 0 && vmm::high_reserved(regs.rdi, regs.rsi) => {
            if regs.rsi > 256 * 1024 * 1024 { return -12; }
            let Some(added) = vmm::map_user_range_in_cr3(vmm::current_cr3(), regs.rdi, regs.rsi as usize) else { return -12; };
            sched::with_current_mut(|p| p.pages_mapped += added);
            0
        }
        10 | 11 => 0,

        // Never expose mmap regions to malloc as part of the contiguous brk heap.
        12 => {
            let req = regs.rdi;
            let Some((cr3, cur_brk)) = sched::with_current_mut(|p| (p.cr3_phys, p.linux_brk)) else {
                return -12;
            };
            if req == 0 || req <= cur_brk || req > 0x1000_0000 {
                return cur_brk as i64;
            }
            let grow = (req - cur_brk) as usize;
            if let Some(added) = vmm::map_user_range_in_cr3(cr3, cur_brk, grow) {
                let new_brk = (req + 0xFFF) & !0xFFF;
                sched::with_current_mut(|p| {
                    p.linux_brk = new_brk;
                    p.pages_mapped += added;
                });
                sched::publish_linux_brk(new_brk);
                new_brk as i64
            } else {
                cur_brk as i64
            }
        }

        // SYS_ioctl(fd, req, arg) - Suporte a /dev/fb0 (FBIOGET_VSCREENINFO / FBIOGET_FSCREENINFO)!
        16 => {
            let req = regs.rsi as u32;
            let arg = regs.rdx;
            if req == 0x4600 {
                // FBIOGET_VSCREENINFO (struct fb_var_screeninfo: 160 bytes)
                let mut vi = [0u8; 160];
                vi[0..4].copy_from_slice(&320u32.to_le_bytes()); // xres
                vi[4..8].copy_from_slice(&200u32.to_le_bytes()); // yres
                vi[8..12].copy_from_slice(&320u32.to_le_bytes()); // xres_virtual
                vi[12..16].copy_from_slice(&200u32.to_le_bytes()); // yres_virtual
                vi[24..28].copy_from_slice(&32u32.to_le_bytes()); // bits_per_pixel
                if uaccess::write_bytes(arg, &vi) { 0 } else { EFAULT }
            } else if req == 0x4602 {
                // FBIOGET_FSCREENINFO (struct fb_fix_screeninfo: 68 bytes)
                let mut fi = [0u8; 68];
                fi[0..9].copy_from_slice(b"YasminFB0");
                fi[24..28].copy_from_slice(&(320u32 * 200 * 4).to_le_bytes()); // smem_len
                fi[48..52].copy_from_slice(&(320u32 * 4).to_le_bytes()); // line_length
                if uaccess::write_bytes(arg, &fi) { 0 } else { EFAULT }
            } else if req == 0x541B {
                // FIONREAD: bytes disponiveis para leitura em socket/pipe
                let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
                let avail: i32 = {
                    let g = h.lock();
                    match &g.kind {
                        vfs::OpenFileKind::PipeRead(p) | vfs::OpenFileKind::SocketPair { rx: p, .. } => {
                            p.lock().buf.len() as i32
                        }
                        vfs::OpenFileKind::UnixSocket { wl_client: Some(cid), .. } => {
                            if crate::gui::wayland::client_has_events(*cid) { 8 } else { 0 }
                        }
                        vfs::OpenFileKind::UnixSocket { bound_path: Some(bp), .. } => {
                            if vfs::unix_has_pending(bp) { 1 } else { 0 }
                        }
                        _ => 0,
                    }
                };
                if uaccess::write_bytes(arg, &avail.to_le_bytes()) { 0 } else { EFAULT }
            } else if req == 0x5421 {
                // FIONBIO
                let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
                let nb = uaccess::read_i32(arg).unwrap_or(0) != 0;
                vfs::pipe_flags(&h, Some(nb));
                0
            } else if req == 0x5450 || req == 0x5451 {
                // FIOCLEX / FIONCLEX
                0
            } else {
                -25 // -ENOTTY
            }
        }

        // faccessat / faccessat2 for absolute paths and AT_FDCWD.
        269 | 439 => {
            let Some(path) = uaccess::read_cstr(regs.rsi, 4096) else { return EFAULT; };
            if !path.starts_with('/') && regs.rdi as i32 != -100 { return EBADF; }
            if regs.rdx & !7 != 0 { return EINVAL; }
            vfs::stat(&sched::current_cwd(), &path).map_or_else(|e| e, |_| 0)
        }
        // SYS_access(path, mode)
        21 => {
            let Some(path) = uaccess::read_cstr(regs.rdi, 256) else {
                return EFAULT;
            };
            let cwd = sched::current_cwd();
            vfs::stat(&cwd, &path).map_or_else(|e| e, |_| 0)
        }

        // SYS_pipe(pipefd_ptr) | SYS_pipe2(pipefd_ptr, flags)
        22 | 293 => {
            let ptr = regs.rdi;
            if !vmm::user_range_ok(ptr, 8, true) {
                return EFAULT;
            }
            let (r_h, w_h) = vfs::create_pipe();
            if regs.rax == 293 && regs.rsi & 0x800 != 0 {
                vfs::pipe_flags(&r_h, Some(true));
                vfs::pipe_flags(&w_h, Some(true));
            }
            let Some(r_fd) = sched::alloc_fd(r_h) else {
                return EMFILE;
            };
            let Some(w_fd) = sched::alloc_fd(w_h) else {
                let _ = sched::set_fd(r_fd, None);
                return EMFILE;
            };
            let _ = uaccess::write_i32(ptr, r_fd as i32);
            let _ = uaccess::write_i32(ptr + 4, w_fd as i32);
            0
        }

        // SYS_sched_yield()
        24 => {
            sched::yield_current();
            0
        }

        // SYS_dup(oldfd)
        32 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else {
                return EBADF;
            };
            sched::alloc_fd(h).map_or(EMFILE, |fd| fd as i64)
        }

        // SYS_dup2(oldfd, newfd)
        // SYS_dup2(33) | SYS_dup3(292)
        33 | 292 => {
            let oldfd = regs.rdi as usize;
            let newfd = regs.rsi as usize;
            if newfd >= vfs::MAX_FDS {
                return EBADF;
            }
            let Some(h) = sched::get_fd(oldfd) else {
                return EBADF;
            };
            if oldfd == newfd {
                return newfd as i64;
            }
            if let Some(prev) = sched::set_fd(newfd, Some(h)) {
                let _ = prev.lock().flush();
            }
            newfd as i64
        }

        // SYS_nanosleep(req_timespec_ptr, rem_ptr)
        35 => {
            let Some(bytes) = uaccess::read_bytes(regs.rdi, 16) else {
                return EFAULT;
            };
            let secs = i64::from_le_bytes(bytes[0..8].try_into().unwrap()).max(0) as u64;
            let nsecs = i64::from_le_bytes(bytes[8..16].try_into().unwrap()).max(0) as u64;
            let ms = secs.saturating_mul(1000).saturating_add(nsecs / 1_000_000);
            sched::sleep_current_ms(ms.clamp(1, 5000));
            0
        }

        // SYS_getpid()
        39 => sched::with_current_mut(|p|p.tgid as i64).unwrap_or(-1),

        // SYS_exit(code) e SYS_exit_group(code)
        60 => sched::exit_current(regs.rdi as i64),
        231 => sched::exit_group(regs.rdi as i64),

        // SYS_uname(struct utsname *buf) — release >= 3.2.0 obrigatorio para glibc moderna!
        63 => {
            let mut uname = [0u8; 390];
            write_cstr_buf(&mut uname[0..65], "Linux");
            write_cstr_buf(&mut uname[65..130], &crate::host_name());
            write_cstr_buf(&mut uname[130..195], "6.8.0-yasmin");
            write_cstr_buf(&mut uname[195..260], "#1 SMP Yasmin OS Hybrid Kernel");
            write_cstr_buf(&mut uname[260..325], "x86_64");
            write_cstr_buf(&mut uname[325..390], "local");
            if uaccess::write_bytes(regs.rdi, &uname) { 0 } else { EFAULT }
        }

        // SYS_fsync(fd), SYS_fdatasync(fd)
        74 | 75 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else {
                return EBADF;
            };
            let res = h.lock().flush();
            res.map_or_else(|e| e, |_| 0)
        }

        // SYS_getcwd(buf, size)
        79 => {
            let buf_ptr = regs.rdi;
            let size = regs.rsi as usize;
            let cwd = sched::current_cwd();
            if size < cwd.len() + 1 {
                return -34; // -ERANGE
            }
            let mut out = Vec::with_capacity(cwd.len() + 1);
            out.extend_from_slice(cwd.as_bytes());
            out.push(0);
            if uaccess::write_bytes(buf_ptr, &out) {
                out.len() as i64
            } else {
                EFAULT
            }
        }

        // SYS_chdir(path)
        80 => {
            let Some(path) = uaccess::read_cstr(regs.rdi, 256) else {
                return EFAULT;
            };
            let cwd = sched::current_cwd();
            match vfs::chdir(&cwd, &path) {
                Ok(next) => {
                    sched::set_current_cwd(next);
                    0
                }
                Err(e) => e,
            }
        }

        // SYS_mkdir(path, mode) | SYS_mkdirat(dirfd, path, mode)
        83 | 258 => {
            let (path_ptr, mode) = if regs.rax == 83 { (regs.rdi, regs.rsi) } else {
                if regs.rdi as i64 != -100 { return -95; }
                (regs.rsi, regs.rdx)
            };
            let Some(path) = uaccess::read_cstr(path_ptr, 256) else {
                return EFAULT;
            };
            let cwd = sched::current_cwd();
            let pid = sched::current_pid();
            let canonical = vfs::components_to_unix(&vfs::normalize_components(&cwd, &path));
            if !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::CPATH)
                || !crate::subsystems::pledge::check_unveil(pid, &canonical, true)
            {
                crate::subsystems::audit::record("PLEDGE", pid, &canonical);
                return -1; // EPERM: blocked by pledge/unveil
            }
            vfs::mkdir_with_mode(&cwd, &path, mode as u16).map_or_else(|e| e, |_| 0)
        }

        // SYS_rmdir(path)
        84 => {
            let Some(path) = uaccess::read_cstr(regs.rdi, 256) else {
                return EFAULT;
            };
            let cwd = sched::current_cwd();
            let pid = sched::current_pid();
            let canonical = vfs::components_to_unix(&vfs::normalize_components(&cwd, &path));
            if !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::CPATH)
                || !crate::subsystems::pledge::check_unveil(pid, &canonical, true)
            {
                crate::subsystems::audit::record("PLEDGE", pid, &canonical);
                return -1; // EPERM: blocked by pledge/unveil
            }
            vfs::rmdir(&cwd, &path).map_or_else(|e| e, |_| 0)
        }

        // SYS_unlink(path)
        87 => {
            let Some(path) = uaccess::read_cstr(regs.rdi, 256) else {
                return EFAULT;
            };
            let cwd = sched::current_cwd();
            let pid = sched::current_pid();
            let canonical = vfs::components_to_unix(&vfs::normalize_components(&cwd, &path));
            if !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::CPATH)
                || !crate::subsystems::pledge::check_unveil(pid, &canonical, true)
            {
                crate::subsystems::audit::record("PLEDGE", pid, &canonical);
                return -1; // EPERM: blocked by pledge/unveil
            }
            let key = symlink_key(&cwd, &path);
            let mut syms = RAM_SYMLINKS.lock();
            if let Some(pos) = syms.iter().position(|(k, _)| k == &key) {
                syms.remove(pos);
                return 0;
            }
            drop(syms);
            vfs::unlink(&cwd, &path).map_or_else(|e| e, |_| 0)
        }

        // SYS_writev(fd, iov, iovcnt) - usado pelo printf/puts da glibc e musl!
        20 => {
            let fd = regs.rdi as usize;
            if fd <= 2 && !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::STDIO) { return -1; }
            let iov_ptr = regs.rsi;
            let iovcnt = (regs.rdx as usize).min(64);
            let Some(handle) = sched::get_fd(fd) else { return EBADF; };
            let mut total = 0usize;
            for i in 0..iovcnt {
                let Some(pair) = uaccess::read_bytes(iov_ptr + (i * 16) as u64, 16) else {
                    return EFAULT;
                };
                let base = u64::from_le_bytes(pair[0..8].try_into().unwrap());
                let requested = rd_u64(&pair, 8) as usize;
                let ilen = requested.min(vfs::PIPE_CAPACITY);
                if ilen == 0 { continue; }
                let Some(kbuf) = uaccess::read_bytes(base, ilen) else {
                    return EFAULT;
                };
                match vfs::poll_write(&handle, &kbuf) {
                    WritePoll::ConsoleOut => {
                        let pid = sched::append_group_stdout(&kbuf);
                        serial_println!("[PID {} stdout] {}",pid,String::from_utf8_lossy(&kbuf).trim_end());
                        total += kbuf.len();
                        if ilen < requested { break; }
                    }
                    WritePoll::Ready(n) => {total += n; if n < requested { break; }}
                    _ => break,
                }
            }
            total as i64
        }

        // SYS_execve(filename, argv, envp) -> substitui a imagem ELF64 do processo atual (mesmo PID e FDs)!
        59 => {
            let Some(path) = uaccess::read_cstr(regs.rdi, 256) else { return EFAULT; };
            fn read_vector(ptr: u64) -> Result<Vec<String>, i64> {
                let mut values = Vec::new();
                if ptr == 0 { return Ok(values); }
                for i in 0..256 {
                    let addr = uaccess::read_u64(ptr.checked_add(8 * i).ok_or(EFAULT)?).ok_or(EFAULT)?;
                    if addr == 0 { return Ok(values); }
                    let value = uaccess::read_cstr(addr, 4096).ok_or(EFAULT)?;
                    if value.len() >= 4096 { return Err(-7); }
                    values.push(value);
                }
                Err(-7)
            }
            let mut arg_strings = match read_vector(regs.rsi) { Ok(v) => v, Err(e) => return e };
            let env_strings = match read_vector(regs.rdx) { Ok(v) => v, Err(e) => return e };
            let env: Vec<&str> = env_strings.iter().map(String::as_str).collect();
            if arg_strings.is_empty() {
                arg_strings.push(path.clone());
            }
            let cwd = sched::current_cwd();
            let h = match vfs::open(&cwd, &path, vfs::O_RDONLY) {
                Ok(h) => h,
                Err(e) => return e,
            };
            let sz = (vfs::fstat(&h).size as usize).min(16 * 1024 * 1024);
            if sz < 64 { return -8; } // -ENOEXEC
            let mut buf = alloc::vec![0u8; sz];
            let mut got = 0usize;
            while got < sz {
                match vfs::poll_read(&h, &mut buf[got..]) {
                    ReadPoll::Ready(n) if n > 0 => got += n,
                    _ => break,
                }
            }
            buf.truncate(got);
            let arg_refs: Vec<&str> = arg_strings.iter().map(|s| s.as_str()).collect();
            let img = match load_elf_image(&path, &buf, &arg_refs, Some(&env)) {
                Ok(im) => im,
                Err(reason) => {
                    serial_println!("[ELF] exec '{}' rejeitado: {}", path, reason);
                    sched::record_crash(&path, sched::current_pid(), reason, 0, -8);
                    return -8; // -ENOEXEC
                }
            };
            let (old_cr3, old_shared, pid) = sched::with_current_mut(|p| {
                let oc = p.cr3_phys;
                let os = p.shared_cr3;
                p.cr3_phys = img.cr3_phys;
                p.shared_cr3 = false;
                p.clear_tid = 0;
                p.brk_or_heap = img.initial_brk;
                p.linux_brk = img.initial_brk;
                p.pages_mapped = img.pages_mapped;
                p.cmdline = img.cmdline.clone();
                p.name = path.rsplit('/').next().unwrap_or(&path).into();
                (oc, os, p.pid)
            }).unwrap_or((0, true, 0));

            let was_en = interrupts::are_enabled();
            interrupts::disable();
            unsafe { vmm::switch_cr3(img.cr3_phys); }
            x86_64::registers::model_specific::FsBase::write(x86_64::VirtAddr::zero());
            x86_64::registers::model_specific::GsBase::write(x86_64::VirtAddr::zero());
            if old_cr3 != 0 && old_cr3 != img.cr3_phys && !old_shared {
                vmm::destroy_user_cr3(old_cr3);
            }
            if was_en { interrupts::enable(); }

            serial_println!(
                "[Linux ABI] execve('{}') OK no PID={} -> novo CR3={:#x}, RIP={:#x}, RSP={:#x}",
                path, pid, img.cr3_phys, img.entry_rip, img.user_rsp
            );
            regs.rcx = img.entry_rip;
            regs.user_rsp = img.user_rsp;
            regs.r11 = 0x202;
            regs.rdi = 0;
            regs.rsi = 0;
            regs.rdx = 0;
            regs.rbx = 0;
            regs.rbp = 0;
            0
        }

        // SYS_wait4(pid, wstatus, options, rusage)
        61 => {
            let target_pid = regs.rdi as i64;
            let wstatus_ptr = regs.rsi;
            let options = regs.rdx as u32;
            let wnohang = (options & 1) != 0;
            if target_pid > 0 {
                let pid_u = target_pid as u64;
                if wnohang && sched::is_pid_alive(pid_u) {
                    return 0;
                }
                let mut waited = 0u32;
                while sched::is_pid_alive(pid_u) && waited < 300 {
                    sched::sleep_current_ms(10);
                    waited += 1;
                }
                if wstatus_ptr != 0 {
                    let _ = uaccess::write_u32(wstatus_ptr, 0);
                }
                return target_pid;
            }
            sched::yield_current();
            if wstatus_ptr != 0 {
                let _ = uaccess::write_u32(wstatus_ptr, 0);
            }
            0
        }

        // SYS_getuid(102) | SYS_getgid(104) | SYS_geteuid(107) | SYS_getegid(108)
        102 | 104 | 107 | 108 => {
            let (uid, gid) = sched::current_uid_gid();
            if matches!(regs.rax, 102 | 107) { uid as i64 } else { gid as i64 }
        }

        // SYS_arch_prctl(code, addr) - Configura IA32_FS_BASE real para TLS da glibc/musl!
        158 => {
            let code = regs.rdi;
            let addr = regs.rsi;
            if code == 0x1001 {
                if addr >= USER_ADDR_LIMIT { return EINVAL; }
                x86_64::registers::model_specific::GsBase::write(x86_64::VirtAddr::new(addr));
                0
            } else if code == 0x1004 {
                let cur = x86_64::registers::model_specific::GsBase::read().as_u64();
                if uaccess::write_bytes(addr, &cur.to_le_bytes()) { 0 } else { EFAULT }
            } else if code == 0x1002 {
                // ARCH_SET_FS
                if addr >= USER_ADDR_LIMIT { return EINVAL; }
                x86_64::registers::model_specific::FsBase::write(x86_64::VirtAddr::new(addr));
                0
            } else if code == 0x1003 {
                // ARCH_GET_FS
                let cur = x86_64::registers::model_specific::FsBase::read().as_u64();
                if uaccess::write_bytes(addr, &cur.to_le_bytes()) { 0 } else { EFAULT }
            } else {
                0
            }
        }

        // SYS_set_tid_address(tidptr)
        218 => sched::with_current_mut(|p|{p.clear_tid=regs.rdi;p.pid as i64}).unwrap_or(-1),

        // SYS_set_robust_list(head, len)
        273 => 0,

        // SYS_prlimit64(pid, res, new_limit, old_limit)
        302 => {
            if regs.r10 != 0 {
                let mut lim = [0u8; 16];
                let val: u64 = if regs.rsi == 7 { vfs::MAX_FDS as u64 } else { 8 * 1024 * 1024 };
                lim[0..8].copy_from_slice(&val.to_le_bytes());
                lim[8..16].copy_from_slice(&val.to_le_bytes());
                let _ = uaccess::write_bytes(regs.r10, &lim);
            }
            0
        }

        // SYS_getrandom(buf, buflen, flags)
        318 => {
            let len = (regs.rsi as usize).min(256);
            let mut out = alloc::vec![0u8; len];
            if !crate::arch::random_bytes(&mut out) { return -11; }
            if uaccess::write_bytes(regs.rdi, &out) { len as i64 } else { EFAULT }
        }

        // SYS_rseq -> ENOSYS (fallback padrao da glibc)
        334 => -38,

        // SYS_futex(uaddr, op, val, timeout/val2, uaddr2, val3)
        // Bloqueio real no escalonador (sem clamp de 500 ms e sem polling de 5 ms).
        202 => {
            let uaddr = regs.rdi;
            let raw_op = regs.rsi as u32;
            let op = raw_op & 0x7F;
            let clock_realtime = (raw_op & 0x100) != 0;
            let val = regs.rdx as u32;
            let cr3 = sched::with_current_mut(|p| p.cr3_phys).unwrap_or(0);
            match op {
                // FUTEX_WAIT(0): timeout relativo; NULL = espera infinita.
                0 => futex_wait_bitset(cr3, uaddr, val, regs.r10, false, false, u32::MAX),
                // FUTEX_WAKE(1)
                1 => futex_wake_bitset(cr3, uaddr, val as usize, u32::MAX),
                // FUTEX_REQUEUE(3)
                3 => futex_requeue(cr3, uaddr, regs.r8, val as usize, regs.r10 as usize, None),
                // FUTEX_CMP_REQUEUE(4)
                4 => futex_requeue(cr3, uaddr, regs.r8, val as usize, regs.r10 as usize, Some(regs.r9 as u32)),
                // FUTEX_WAKE_OP(5)
                5 => futex_wake_op(cr3, uaddr, regs.r8, val as usize, regs.r10 as usize, regs.r9 as u32),
                // FUTEX_WAIT_BITSET(9): timeout absoluto (CLOCK_REALTIME se flag 0x100).
                9 => futex_wait_bitset(cr3, uaddr, val, regs.r10, true, clock_realtime, regs.r9 as u32),
                // FUTEX_WAKE_BITSET(10)
                10 => {
                    let mask = regs.r9 as u32;
                    if mask == 0 {
                        EINVAL
                    } else {
                        futex_wake_bitset(cr3, uaddr, val as usize, mask)
                    }
                }
                _ => -38, // -ENOSYS para operacoes nao implementadas (ex.: FUTEX_LOCK_PI)
            }
        }

        // SYS_getdents64(fd, dirp, count)
        217 => {
            let fd = regs.rdi as usize;
            let dirp = regs.rsi;
            let count = (regs.rdx as usize).min(16384);
            if !vmm::user_range_ok(dirp, count, true) {
                return EFAULT;
            }
            let Some(handle) = sched::get_fd(fd) else {
                return EBADF;
            };
            match vfs::getdents64(&handle, count) {
                Ok(bytes) => {
                    if !bytes.is_empty() && !uaccess::write_bytes(dirp, &bytes) {
                        return EFAULT;
                    }
                    bytes.len() as i64
                }
                Err(e) => e,
            }
        }

        // SYS_clock_gettime(clk_id, struct timespec *tp)
        228 => {
            let ticks = idt::ticks();
            let secs = match regs.rdi {
                0 | 5 => crate::drivers::rtc::unix_seconds(ticks),
                _ => ticks / 100,
            } as i64;
            let nsecs = ((ticks % 100) * 10_000_000) as i64;
            let mut out = [0u8; 16];
            out[0..8].copy_from_slice(&secs.to_le_bytes());
            out[8..16].copy_from_slice(&nsecs.to_le_bytes());
            if uaccess::write_bytes(regs.rsi, &out) { 0 } else { EFAULT }
        }

        // SYS_openat(dirfd, pathname, flags, mode)
        257 => {
            let Some(path) = uaccess::read_cstr(regs.rsi, 256) else {
                return EFAULT;
            };
            let flags = regs.rdx as u32;
            let cwd = sched::current_cwd();
            let res = match vfs::open_with_mode(&cwd, &path, flags, regs.r10 as u16) {
                Ok(handle) => {
                    track_fd_path(&handle, &cwd, &path);
                    sched::alloc_fd(handle).map_or(EMFILE, |fd| fd as i64)
                }
                Err(errno) => errno,
            };
            res
        }

        // SQLite writes database pages without changing the descriptor offset.
        18 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let Some(bytes) = uaccess::read_bytes(regs.rsi, regs.rdx.min(65536) as usize) else { return EFAULT; };
            vfs::pwrite(&h, regs.r10 as usize, &bytes).map_or_else(|e| e, |n| n as i64)
        }
        82 => {
            let Some(from) = uaccess::read_cstr(regs.rdi, 4096) else { return EFAULT; };
            let Some(to) = uaccess::read_cstr(regs.rsi, 4096) else { return EFAULT; };
            vfs::rename_overlay(&from, &to).map_or_else(|e| e, |_| 0)
        }
        // SYS_pread64(fd, buf, count, offset) - Usado pelo ld-linux-x86-64.so.2 para ler headers ELF de .so!
        17 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let count = (regs.rdx as usize).min(65536);
            let off = regs.r10 as i64;
            if count == 0 { return 0; }
            if !vmm::user_range_ok(regs.rsi, count, true) { return EFAULT; }
            let saved = vfs::lseek(&h, 0, vfs::SEEK_CUR).unwrap_or(0);
            let _ = vfs::lseek(&h, off.max(0), vfs::SEEK_SET);
            let mut kbuf = alloc::vec![0u8; count];
            let res = match vfs::poll_read(&h, &mut kbuf) {
                ReadPoll::Ready(n) => {
                    if n > 0 && !uaccess::write_bytes(regs.rsi, &kbuf[..n]) {
                        EFAULT
                    } else {
                        n as i64
                    }
                }
                ReadPoll::IoError => -5,
                _ => EBADF,
            };
            let _ = vfs::lseek(&h, saved as i64, vfs::SEEK_SET);
            res
        }

        // SYS_newfstatat(dirfd, pathname, statbuf, flags) — Suporta AT_EMPTY_PATH (0x1000) usado pela glibc!
        262 => {
            let dirfd = regs.rdi as i32;
            let flags = regs.r10 as u32;
            let Some(path) = uaccess::read_cstr(regs.rsi, 256) else {
                return EFAULT;
            };
            if path.is_empty() && (flags & 0x1000) != 0 && dirfd >= 0 {
                let Some(h) = sched::get_fd(dirfd as usize) else { return EBADF; };
                let st = vfs::fstat(&h);
                return write_linux_stat(regs.rdx, &st);
            }
            let cwd = sched::current_cwd();
            match vfs::stat(&cwd, &path) {
                Ok(st) => write_linux_stat(regs.rdx, &st),
                Err(e) => e,
            }
        }

        // Syscalls Graficas e de Sistema Yasmin para Apps Linux (.ELF) em Ring 3 (500..507)!
        500 => {
            let title = uaccess::read_cstr(regs.rdi, 128).unwrap_or_else(|| String::from("App Linux Ring 3"));
            let w = regs.rsi as usize;
            let h = regs.rdx as usize;
            let pid = sched::current_pid();
            if let Some(slot) = app_host::create_window_for_pid(pid, false, &title, w, h) {
                sched::with_current_mut(|p| p.win_slot = Some(slot));
                1
            } else {
                0
            }
        }
        501 => {
            if let Some(ws) = sched::current_win_slot() {
                app_host::fill_rect(ws, regs.rdi as i32, regs.rsi as i32, regs.rdx as i32, regs.r10 as i32, regs.r8 as u32);
            }
            0
        }
        502 => {
            if let Some(s) = uaccess::read_cstr(regs.rdx, 128) {
                if let Some(ws) = sched::current_win_slot() {
                    app_host::draw_text(ws, regs.rdi as i32, regs.rsi as i32, &s, (regs.r10 as u16).clamp(10, 32), regs.r8 as u32);
                }
            }
            0
        }
        503 => {
            if let Some(ws) = sched::current_win_slot() {
                app_host::present(ws);
            }
            0
        }
        504 => {
            let out = regs.rdi;
            if !vmm::user_range_ok(out, 12, true) {
                return EFAULT;
            }
            let ev = sched::wait_window_event_for_current();
            let (ty, x, y) = match ev {
                AppEvent::Resize { w, h } => (5u32, w as u32, h as u32),
                AppEvent::Quit => (0u32, 0u32, 0u32),
                AppEvent::MouseDown { x, y } => (1u32, x as u32, y as u32),
                AppEvent::MouseMove { x, y, .. } => (2u32, x as u32, y as u32),
                AppEvent::KeyChar(c) | AppEvent::WaylandKey {code:c,..} => (3u32, c as u32, 0u32),
                AppEvent::MouseWheel(d) => (4u32, d as i32 as u32, 0u32),
            };
            let _ = uaccess::write_u32(out, ty);
            let _ = uaccess::write_u32(out + 4, x);
            let _ = uaccess::write_u32(out + 8, y);
            ty as i64
        }
        505 => {
            sched::sleep_current_ms(regs.rdi.clamp(10, 10_000));
            0
        }
        506 => {
            let out = regs.rdi;
            if !vmm::user_range_ok(out, 16, true) {
                return EFAULT;
            }
            let cpu = cpu_meter::current_percent() as u32;
            let ram_mb = pmm::current_stats()
                .map_or(1, |m| (m.allocated_by_kernel_bytes / (1024 * 1024)).max(1)) as u32;
            let procs = (sched::active_user_count() + 1) as u32;
            let ticks = idt::ticks() as u32;
            let _ = uaccess::write_u32(out, cpu);
            let _ = uaccess::write_u32(out + 4, ram_mb);
            let _ = uaccess::write_u32(out + 8, procs);
            let _ = uaccess::write_u32(out + 12, ticks);
            0
        }
        507 => {
            let out = regs.rdi;
            if !vmm::user_range_ok(out, 12, true) {
                return EFAULT;
            }
            let Some(ws) = sched::current_win_slot() else {
                return -1;
            };
            let Some(ev) = app_host::pop_event(ws) else {
                return 0;
            };
            let (ty, x, y, ret) = match ev {
                AppEvent::Resize { w, h } => (5u32, w as u32, h as u32, 5i64),
                AppEvent::Quit => (0u32, 0u32, 0u32, -1i64),
                AppEvent::MouseDown { x, y } => (1u32, x as u32, y as u32, 1i64),
                AppEvent::MouseMove { x, y, .. } => (2u32, x as u32, y as u32, 2i64),
                AppEvent::KeyChar(c) | AppEvent::WaylandKey {code:c,..} => (3u32, c as u32, 0u32, 3i64),
                AppEvent::MouseWheel(d) => (4u32, d as i32 as u32, 0u32, 4i64),
            };
            let _ = uaccess::write_u32(out, ty);
            let _ = uaccess::write_u32(out + 4, x);
            let _ = uaccess::write_u32(out + 8, y);
            ret
        }

        // Syscalls de Rede, Sockets & TLS para Apps Ring 3 (510..515) e Instalador (520)!
        510 => {
            // yasmin_net_resolve(host_ptr) -> u32 IPv4 (big-endian) ou 0
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::INET) { return -1; }
            let Some(host) = uaccess::read_cstr(regs.rdi, 128) else { return 0; };
            match net::resolve_dns(&host) {
                Ok(ip) => u32::from_be_bytes(ip) as i64,
                Err(_) => 0,
            }
        }
        511 => {
            // yasmin_sock_connect(ip_be_u32, port, use_tls, host_ptr)
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::INET) { return -1; }
            let ip = (regs.rdi as u32).to_be_bytes();
            let port = regs.rsi as u16;
            let use_tls = regs.rdx != 0;
            let host = if regs.r10 != 0 { uaccess::read_cstr(regs.r10, 128) } else { None };
            match net::socket::connect(ip, port, use_tls, host.as_deref()) {
                Ok(sid) => sid as i64,
                Err(_) => -111, // -ECONNREFUSED
            }
        }
        512 => {
            // yasmin_sock_send(sock_id, buf_ptr, len)
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::INET) { return -1; }
            let sid = regs.rdi as i32;
            let len = (regs.rdx as usize).min(16384);
            let Some(bytes) = uaccess::read_bytes(regs.rsi, len) else { return EFAULT; };
            match net::socket::send(sid, &bytes) {
                Ok(n) => n as i64,
                Err(_) => -1,
            }
        }
        513 => {
            // yasmin_sock_recv(sock_id, buf_ptr, len)
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::INET) { return -1; }
            let sid = regs.rdi as i32;
            let len = (regs.rdx as usize).min(16384);
            if !vmm::user_range_ok(regs.rsi, len, true) { return EFAULT; }
            let mut buf = alloc::vec![0u8; len];
            match net::socket::recv(sid, &mut buf) {
                Ok(n) => {
                    if n > 0 && !uaccess::write_bytes(regs.rsi, &buf[..n]) { return EFAULT; }
                    n as i64
                }
                Err(_) => -1,
            }
        }
        514 => {
            // yasmin_sock_close(sock_id)
            net::socket::close(regs.rdi as i32);
            0
        }
        515 => {
            // yasmin_net_ping(host_ptr) -> rtt_ms ou -1
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::INET) { return -1; }
            let Some(host) = uaccess::read_cstr(regs.rdi, 128) else { return -1; };
            match net::ping(&host, 1) {
                Ok((_, rtts)) => rtts.first().copied().flatten().map_or(-1, |ms| ms as i64),
                Err(_) => -1,
            }
        }
        516 => {
            // yasmin_play_tone(freq_hz, duration_ms) -> audio real no Intel AC'97 DMA!
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::DEVICE) { return -1; }
            let freq = (regs.rdi as u32).clamp(60, 8000);
            let ms = (regs.rsi as u32).clamp(20, 600);
            crate::drivers::audio::play_tone(freq, ms);
            0
        }
        517 => {
            // yasmin_tcp_accept(local_port, timeout_ms) -> sock_id ou -1
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::INET) { return -1; }
            let port = regs.rdi as u16;
            let tmo = regs.rsi.clamp(10, 2000);
            net::socket::accept(port, tmo).map_or(-1, |id| id as i64)
        }
        518 => {
            // yasmin_clip_set(ptr, len) -> 0 se OK
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::GUI) { return -1; }
            let len = (regs.rsi as usize).min(4096);
            if let Some(bytes) = uaccess::read_bytes(regs.rdi, len) {
                if let Ok(s) = core::str::from_utf8(&bytes) {
                    crate::gui::clipboard::set_text(s);
                    return 0;
                }
            }
            -1
        }
        519 => {
            // yasmin_clip_get(buf_ptr, max_len) -> bytes escritos
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::GUI) { return -1; }
            let max_len = (regs.rsi as usize).min(4096);
            if max_len == 0 || !vmm::user_range_ok(regs.rdi, max_len, true) {
                return EFAULT;
            }
            let txt = crate::gui::clipboard::get_text();
            let b = txt.as_bytes();
            let n = b.len().min(max_len.saturating_sub(1));
            if n > 0 && !uaccess::write_bytes(regs.rdi, &b[..n]) {
                return EFAULT;
            }
            let _ = uaccess::write_bytes(regs.rdi + n as u64, &[0]);
            n as i64
        }
        520 => {
            // yasmin_install_system(out_buf_ptr, max_len) -> 0 se OK
            if sched::current_uid_gid().0 != 0 { return -13; }
            let max_len = (regs.rsi as usize).min(4096);
            if max_len > 0 && !vmm::user_range_ok(regs.rdi, max_len, true) { return EFAULT; }
            match installer::install_system_layout() {
                Ok(lines) => {
                    let text = lines.join("\n");
                    if max_len > 1 {
                        let b = text.as_bytes();
                        let n = b.len().min(max_len - 1);
                        let _ = uaccess::write_bytes(regs.rdi, &b[..n]);
                        let _ = uaccess::write_bytes(regs.rdi + n as u64, &[0]);
                    }
                    0
                }
                Err(e) => {
                    if max_len > 1 {
                        let b = e.as_bytes();
                        let n = b.len().min(max_len - 1);
                        let _ = uaccess::write_bytes(regs.rdi, &b[..n]);
                        let _ = uaccess::write_bytes(regs.rdi + n as u64, &[0]);
                    }
                    -1
                }
            }
        }
        // Choose a path in the desktop. Modes: 0=open text, 1=save text, 2=save BMP.
        531 => {
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::GUI) { return -1; }
            let Some(slot)=sched::current_win_slot() else{return -1;};
            let cap=(regs.rdx as usize).min(1024);
            if regs.rdi>2 || cap<2 || !vmm::user_range_ok(regs.rsi,cap,true){return -1;}
            app_host::request_picker(slot, regs.rdi as u8);
            loop{
                if let Some(path)=app_host::with_slot_mut(slot,|s|s.picker_result.take()).flatten(){
                    if path.is_empty() || path.len()>=cap{return -1;}
                    if !uaccess::write_bytes(regs.rsi,path.as_bytes()) || !uaccess::write_bytes(regs.rsi+path.len() as u64,&[0]){return -1;}
                    return path.len() as i64;
                }
                sched::sleep_current_ms(40);
            }
        }
        521 => {
            // yasmin_win_size() -> ((width << 16) | height) da janela Ring 3 atual
            if let Some(ws) = sched::current_win_slot() {
                let (w, h) = app_host::slot_size(ws);
                ((w as i64) << 16) | (h as i64)
            } else {
                0
            }
        }
        530 => {
            // yasmin_audio_play_tone(freq_hz, duration_ms)
            if !crate::subsystems::pledge::check_pledge(sched::current_pid(), crate::subsystems::pledge::flags::DEVICE) { return -1; }
            crate::drivers::audio::play_tone(regs.rdi as u32, regs.rsi as u32);
            0
        }
        522 => {
            // yasmin_pledge(mask) - capacidades só podem ser reduzidas.
            crate::subsystems::pledge::pledge(sched::current_pid(), regs.rdi as u32).map_or(-1, |mask| mask as i64)
        }
        523 => {
            // yasmin_unveil(path, perms); path vazio bloqueia novas regras.
            let Some(path) = uaccess::read_cstr(regs.rdi, 4096) else { return EFAULT; };
            let perms = if regs.rsi == 0 { String::new() } else {
                let Some(s) = uaccess::read_cstr(regs.rsi, 8) else { return EFAULT; };
                s
            };
            crate::subsystems::pledge::unveil(sched::current_pid(), &path, &perms).map_or(-1, |_| 0)
        }
        524 => {
            // yasmin_acl_set(path, is_user, id, rwx_bits) - ACL nomeada do VFS.
            let Some(path) = uaccess::read_cstr(regs.rdi, 4096) else { return EFAULT; };
            vfs::set_named_acl(&path, regs.rsi != 0, regs.rdx as u32, regs.r10 as u8).map_or_else(|e| e, |_| 0)
        }

        // SYS_flock(73) — SQLite / Firefox profile lock
        73 => {
            if sched::get_fd(regs.rdi as usize).is_some() { 0 } else { EBADF }
        }
        // SYS_symlink(target, linkpath) | SYS_symlinkat(target, newdirfd, linkpath)
        88 | 266 => {
            let (target_ptr, link_ptr) = if regs.rax == 88 { (regs.rdi, regs.rsi) } else { (regs.rdi, regs.rdx) };
            let Some(target) = uaccess::read_cstr(target_ptr, 256) else { return EFAULT; };
            let Some(linkpath) = uaccess::read_cstr(link_ptr, 256) else { return EFAULT; };
            let cwd = sched::current_cwd();
            let key = symlink_key(&cwd, &linkpath);
            let mut syms = RAM_SYMLINKS.lock();
            if syms.iter().any(|(k, _)| k == &key) || vfs::read_symlink(&key).is_some() {
                return -17; // -EEXIST
            }
            if syms.len() >= MAX_SYMLINKS {
                return -28; // -ENOSPC
            }
            syms.push((key.clone(), target.clone()));
            drop(syms);
            if vfs::create_symlink(&key, &target).is_err() {
                RAM_SYMLINKS.lock().retain(|(k, _)| k != &key);
                return -28; // -ENOSPC
            }
            0
        }
        // Path metadata is stored in the persistent VFS ACL database.
        90 | 92 | 94 => {
            let Some(path) = uaccess::read_cstr(regs.rdi, 4096) else { return EFAULT; };
            let cwd = sched::current_cwd();
            if regs.rax == 90 {
                vfs::chmod_path(&cwd, &path, regs.rsi as u16).map_or_else(|e| e, |_| 0)
            } else {
                vfs::chown_path(&cwd, &path, regs.rsi as u32, regs.rdx as u32).map_or_else(|e| e, |_| 0)
            }
        }
        // SYS_fchmod(fd, mode) | SYS_fchown(fd, owner, group)
        91 | 93 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let Some(path) = lookup_fd_path(&h) else { return -95; };
            if regs.rax == 91 {
                vfs::chmod_path("/", &path, regs.rsi as u16).map_or_else(|e| e, |_| 0)
            } else {
                vfs::chown_path("/", &path, regs.rsi as u32, regs.rdx as u32).map_or_else(|e| e, |_| 0)
            }
        }
        // SYS_fchownat(dirfd, path, owner, group, flags)
        260 => {
            let Some(path) = uaccess::read_cstr(regs.rsi, 4096) else { return EFAULT; };
            let cwd = sched::current_cwd();
            vfs::chown_path(&cwd, &path, regs.rdx as u32, regs.r10 as u32).map_or_else(|e| e, |_| 0)
        }
        // SYS_fchmodat(dirfd, path, mode, flags)
        268 => {
            let Some(path) = uaccess::read_cstr(regs.rsi, 4096) else { return EFAULT; };
            let cwd = sched::current_cwd();
            vfs::chmod_path(&cwd, &path, regs.rdx as u16).map_or_else(|e| e, |_| 0)
        }
        // SYS_getrusage(98)
        98 => {
            if regs.rsi != 0 {
                let mut ru = [0u8; 144];
                let ticks = idt::ticks();
                let secs = (ticks / 100) as i64;
                let usecs = ((ticks % 100) * 10_000) as i64;
                ru[0..8].copy_from_slice(&secs.to_le_bytes());
                ru[8..16].copy_from_slice(&usecs.to_le_bytes());
                let rss_kb = pmm::current_stats()
                    .map_or(65536i64, |m| ((m.total_usable_bytes.saturating_sub(m.free_bytes)) / 1024).min(262_144) as i64);
                ru[32..40].copy_from_slice(&rss_kb.to_le_bytes()); // ru_maxrss (offset 32 em x86_64)
                if !uaccess::write_bytes(regs.rsi, &ru) { return EFAULT; }
            }
            0
        }
        // SYS_sysinfo(99) — RAM real para Gecko/SpiderMonkey
        99 => {
            if regs.rdi == 0 { return EFAULT; }
            let mut si = [0u8; 112];
            let uptime = (idt::ticks() / 100) as i64;
            let (total, free) = pmm::current_stats()
                .map_or((512 * 1024 * 1024u64, 256 * 1024 * 1024u64), |m| (m.total_usable_bytes, m.free_bytes));
            si[0..8].copy_from_slice(&uptime.to_le_bytes());
            si[32..40].copy_from_slice(&total.to_le_bytes());
            si[40..48].copy_from_slice(&free.to_le_bytes());
            si[80..82].copy_from_slice(&16u16.to_le_bytes()); // procs
            si[104..108].copy_from_slice(&1u32.to_le_bytes()); // mem_unit = 1
            if uaccess::write_bytes(regs.rdi, &si) { 0 } else { EFAULT }
        }
        // SYS_sched_setparam(142) | SYS_sched_getparam(143) | SYS_sched_setscheduler(144) | SYS_sched_getscheduler(145)
        142 | 144 | 145 => 0,
        143 => {
            if regs.rsi != 0 {
                let _ = uaccess::write_u32(regs.rsi, 0);
            }
            0
        }
        // SYS_renameat2(olddirfd, oldpath, newdirfd, newpath, flags)
        316 => {
            let Some(oldp) = uaccess::read_cstr(regs.rsi, 256) else { return EFAULT; };
            let Some(newp) = uaccess::read_cstr(regs.r10, 256) else { return EFAULT; };
            vfs::rename_overlay(&oldp, &newp).map_or_else(|e| e, |_| 0)
        }
        // SYS_copy_file_range(fd_in, off_in, fd_out, off_out, len, flags)
        326 => {
            let Some(h_in) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let Some(h_out) = sched::get_fd(regs.rdx as usize) else { return EBADF; };
            let want = (regs.r8 as usize).min(65536);
            if want == 0 { return 0; }
            let mut buf = alloc::vec![0u8; want];
            match vfs::poll_read(&h_in, &mut buf) {
                ReadPoll::Ready(0) => 0,
                ReadPoll::Ready(n) => match vfs::poll_write(&h_out, &buf[..n]) {
                    WritePoll::Ready(w) => w as i64,
                    _ => -5,
                },
                ReadPoll::WouldBlock => -11,
                ReadPoll::ConsoleOutErr => EBADF,
                ReadPoll::IoError => -5,
            }
        }
        // SYS_fadvise64(221) -> 0
        221 => 0,
        // SYS_shutdown(sockfd, how)
        48 => {
            let fd = regs.rdi as i32;
            if fd < 0 || sched::get_fd(fd as usize).is_none() {
                return EBADF;
            }
            0
        }

        // SYS_kill(pid, sig)
        62 => {
            let target_pid = regs.rdi as i64;
            let sig = regs.rsi as i32;
            if sig == 0 {
                if target_pid > 0 && !sched::is_pid_alive(target_pid as u64) {
                    return -3; // -ESRCH
                }
                return 0;
            }
            if target_pid > 0 && !sched::is_pid_alive(target_pid as u64) {
                return -3; // -ESRCH
            }
            if target_pid > 0 && sig > 0 && sig <= 64 {
                queue_signal(target_pid as u64, sig);
            }
            0
        }

        // SYS_waitid(idtype, id, infop, options, rusage) - usado por Firefox ProcessWatcher
        247 => {
            let idtype = regs.rdi as u32;
            let target_id = regs.rsi;
            let infop = regs.rdx;
            let options = regs.r10 as u32;
            let wnohang = (options & 1) != 0;
            const P_PID: u32 = 1;
            const SIGCHLD: u32 = 17;
            const CLD_EXITED: u32 = 1;
            if idtype == P_PID && target_id > 0 {
                if wnohang && sched::is_pid_alive(target_id) {
                    if infop != 0 {
                        let zeros = [0u8; 128];
                        if !uaccess::write_bytes(infop, &zeros) { return EFAULT; }
                    }
                    return 0;
                }
                let mut waited = 0u32;
                while sched::is_pid_alive(target_id) && waited < 300 {
                    sched::sleep_current_ms(10);
                    waited += 1;
                }
                if infop != 0 {
                    let mut si = [0u8; 128];
                    si[0..4].copy_from_slice(&SIGCHLD.to_le_bytes());
                    si[8..12].copy_from_slice(&CLD_EXITED.to_le_bytes());
                    si[16..20].copy_from_slice(&(target_id as u32).to_le_bytes());
                    if !uaccess::write_bytes(infop, &si) { return EFAULT; }
                }
                return 0;
            }
            if infop != 0 {
                let zeros = [0u8; 128];
                if !uaccess::write_bytes(infop, &zeros) { return EFAULT; }
            }
            0
        }

        // SYS_inotify_init(253) | SYS_inotify_init1(294) — apoiado por vfs::watch_dir()
        253 | 294 => {
            if regs.rax == 294 {
                let valid = 0x800u64 | 0x80000u64; // IN_NONBLOCK | IN_CLOEXEC
                if (regs.rdi & !valid) != 0 {
                    return EINVAL;
                }
            }
            let h = vfs::create_eventfd(0);
            let handle_key = alloc::sync::Arc::as_ptr(&h) as usize;
            let Some(fd) = sched::alloc_fd(h) else { return EMFILE; };
            let mut instances = INOTIFY_INSTANCES.lock();
            if instances.len() >= 128 {
                let _ = sched::set_fd(fd, None);
                return -24; // -EMFILE
            }
            instances.push(InotifyInstance {
                handle_key,
                next_wd: 1,
                watches: Vec::new(),
            });
            fd as i64
        }
        // SYS_inotify_add_watch(fd, pathname, mask)
        254 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let handle_key = alloc::sync::Arc::as_ptr(&h) as usize;
            let Some(path) = uaccess::read_cstr(regs.rsi, 4096) else { return EFAULT; };
            let mask = regs.rdx as u32;
            let cwd = sched::current_cwd();
            let full_path = symlink_key(&cwd, &path);
            let mut instances = INOTIFY_INSTANCES.lock();
            let Some(inst) = instances.iter_mut().find(|i| i.handle_key == handle_key) else {
                return EINVAL;
            };
            if let Some(existing) = inst.watches.iter_mut().find(|w| w.path == full_path) {
                existing.mask = mask;
                return existing.wd as i64;
            }
            if inst.watches.len() >= 256 {
                return -28; // -ENOSPC
            }
            let wd = inst.next_wd;
            inst.next_wd = inst.next_wd.saturating_add(1);
            let vfs_watch_id = vfs::watch_dir(&full_path);
            inst.watches.push(InotifyWatch {
                wd,
                vfs_watch_id,
                mask,
                path: full_path,
            });
            wd as i64
        }
        // SYS_inotify_rm_watch(fd, wd)
        255 => {
            let Some(h) = sched::get_fd(regs.rdi as usize) else { return EBADF; };
            let handle_key = alloc::sync::Arc::as_ptr(&h) as usize;
            let wd = regs.rsi as i32;
            let mut instances = INOTIFY_INSTANCES.lock();
            let Some(inst) = instances.iter_mut().find(|i| i.handle_key == handle_key) else {
                return EINVAL;
            };
            let before = inst.watches.len();
            inst.watches.retain(|w| w.wd != wd);
            if inst.watches.len() == before { EINVAL } else { 0 }
        }
        // SYS_migrate_pages / outros nao implementados
        252 => -38,
        // SYS_statx(332)(dirfd, pathname, flags, mask, statxbuf)
        332 => {
            let dirfd = regs.rdi as i32;
            let flags = regs.rdx as u32;
            let statx_ptr = regs.r8;
            let Some(path) = uaccess::read_cstr(regs.rsi, 256) else { return EFAULT; };
            let st = if path.is_empty() && (flags & 0x1000) != 0 && dirfd >= 0 {
                let Some(h) = sched::get_fd(dirfd as usize) else { return EBADF; };
                vfs::fstat(&h)
            } else {
                let cwd = sched::current_cwd();
                match vfs::stat(&cwd, &path) {
                    Ok(s) => s,
                    Err(e) => return e,
                }
            };
            let mut sx = [0u8; 256];
            let mode: u16 = if st.is_dir { 0o040755 } else if st.is_dev { 0o020666 } else { 0o100644 };
            sx[0..4].copy_from_slice(&0x7ffu32.to_le_bytes()); // stx_mask = STATX_BASIC_STATS
            sx[4..8].copy_from_slice(&4096u32.to_le_bytes());  // stx_blksize
            sx[16..20].copy_from_slice(&1u32.to_le_bytes());   // stx_nlink
            sx[28..30].copy_from_slice(&mode.to_le_bytes());   // stx_mode
            sx[32..40].copy_from_slice(&st.ino.to_le_bytes()); // stx_ino
            sx[40..48].copy_from_slice(&(st.size as u64).to_le_bytes()); // stx_size
            sx[48..56].copy_from_slice(&(st.size.div_ceil(512) as u64).to_le_bytes()); // stx_blocks
            if uaccess::write_bytes(statx_ptr, &sx) { 0 } else { EFAULT }
        }

        other => {
            serial_println!("[Linux ABI] Syscall {} ainda nao implementada (retornando -ENOSYS)", other);
            -(38i64)
        }
    }
}

/// Per-PID syscall tracer (`strace`) for rapid Linux ABI debugging over serial.
static STRACE_PID: AtomicU64 = AtomicU64::new(0);

#[allow(dead_code)]
pub fn set_strace_pid(pid: u64) -> Result<(), &'static str> {
    let (uid, _) = sched::current_uid_gid();
    if uid != 0 {
        crate::subsystems::audit::record("PTRACE", sched::current_pid(), "Tentativa nao autorizada de strace");
        return Err("EPERM");
    }
    STRACE_PID.store(pid, Ordering::Release);
    Ok(())
}

/// Checks whether a target process is alive for `pidfd_open` / `pidfd_send_signal`.
#[allow(dead_code)]
pub fn pidfd_target_alive(target_pid: u64) -> bool {
    sched::list_processes().iter().any(|p| p.pid == target_pid)
}

/// Unified symlink resolver consulting both RAM symlinks and VFS metadata symlinks.
#[allow(dead_code)]
pub fn resolve_symlink_any(cwd: &str, path: &str) -> Option<String> {
    let key = symlink_key(cwd, path);
    if let Some((_, tgt)) = RAM_SYMLINKS.lock().iter().find(|(k, _)| k == &key) {
        return Some(tgt.clone());
    }
    vfs::read_symlink(&key)
}

/// Minimal `ptrace` permission gate restricting attach/peek to root (`uid == 0`).
#[allow(dead_code)]
pub fn ptrace_allowed(actor_uid: u32, target_pid: u64) -> bool {
    if actor_uid == 0 {
        return true;
    }
    crate::subsystems::audit::record("PTRACE", target_pid, "ptrace bloqueado para UID != 0");
    false
}

/// Returns default Linux `rlimit64` `(cur, max)` bounds derived from `sched::ProcessLimits`.
#[allow(dead_code)]
pub fn default_rlimit(resource: u32) -> (u64, u64) {
    let lim = sched::ProcessLimits::default();
    match resource {
        7 => (lim.max_fds as u64, lim.max_fds as u64), // RLIMIT_NOFILE
        9 => ((lim.max_pages as u64) * 4096, (lim.max_pages as u64) * 4096), // RLIMIT_AS
        _ => (u64::MAX, u64::MAX),
    }
}

/// Per-process UTS hostname override registry for minimal `SYS_unshare(CLONE_NEWUTS)`.
static UTS_OVERRIDES: Mutex<Vec<(u64, String)>> = Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn set_uts_hostname(pid: u64, hostname: &str) {
    let mut list = UTS_OVERRIDES.lock();
    if let Some((_, h)) = list.iter_mut().find(|(p, _)| *p == pid) {
        *h = String::from(hostname);
    } else if list.len() < 64 {
        list.push((pid, String::from(hostname)));
    }
}

#[allow(dead_code)]
pub fn get_uts_hostname(pid: u64) -> Option<String> {
    UTS_OVERRIDES.lock().iter().find(|(p, _)| *p == pid).map(|(_, h)| h.clone())
}

/// Formats `/proc/<pid>/status` and `/proc/<pid>/statm` text snapshots for Linux tools (`htop`/`ps`).
#[allow(dead_code)]
pub fn proc_pid_status(pid: u64) -> Option<String> {
    let p = sched::list_processes().into_iter().find(|proc_info| proc_info.pid == pid)?;
    let vm_kb = p.pages_mapped.saturating_mul(4);
    Some(format!(
        "Name:\t{}\nState:\t{}\nTgid:\t{}\nPid:\t{}\nVmSize:\t{} kB\nVmRSS:\t{} kB\n",
        p.name,
        p.state.label(),
        p.tgid,
        p.pid,
        vm_kb,
        vm_kb
    ))
}

#[allow(dead_code)]
pub fn proc_pid_statm(pid: u64) -> Option<String> {
    let p = sched::list_processes().into_iter().find(|proc_info| proc_info.pid == pid)?;
    let pages = p.pages_mapped;
    Some(format!("{} {} 0 0 0 0 0\n", pages, pages))
}

/// Minimal `AF_NETLINK` interface summary returning active IPv4/IPv6 addresses for glibc tools.
#[allow(dead_code)]
pub fn netlink_interface_summary() -> String {
    if let Some(st) = net::status() {
        format!(
            "lo: 127.0.0.1/8\neth0: {}/24 ipv6={}\n",
            net::format_ip(st.ip),
            if st.ipv6_ok { net::format_ipv6(st.ipv6) } else { String::from("none") }
        )
    } else {
        String::from("lo: 127.0.0.1/8\n")
    }
}

#[allow(dead_code)]
pub fn trace_syscall_if_enabled(pid: u64, nr: u64, a0: u64, a1: u64) {
    let target = STRACE_PID.load(Ordering::Acquire);
    if target != 0 && target == pid {
        serial_println!("[STRACE pid={}] sys={}({:#x}, {:#x})", pid, nr, a0, a1);
    }
}

/// Cooperative poll backoff helper to prevent busy-spin loops in GTK/Firefox.
#[allow(dead_code)]
pub fn should_yield_poll(has_ready: bool, elapsed_ticks: u64) -> bool {
    !has_ready && elapsed_ticks < 5
}

/// Minimal `inotify` watch descriptor mapping onto `vfs::watch_dir()`.
#[allow(dead_code)]
pub fn inotify_register_path(path: &str) -> u64 {
    vfs::watch_dir(path)
}

#[allow(dead_code)]
pub fn inotify_has_event(watch_id: u64) -> bool {
    vfs::poll_fs_change(watch_id)
}

pub fn format_reaped_report(res: &ReapedProc) -> String {
    format!(
        "=== SUBSISTEMA LINUX ELF64 (RING 3 + VFS + CR3 ISOLADO) ===\nPrograma: {}  |  PID: {}  |  Exit: {}\nMemoria isolada: {} paginas liberadas\n-----------------------------------------------------------\n{}",
        res.name, res.pid, res.exit_code, res.pages_freed, res.output
    )
}
