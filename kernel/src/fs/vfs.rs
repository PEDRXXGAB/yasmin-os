//! Virtual File System (VFS) do Yasmin OS v1.1:
//! - Unifica caminhos estilo Unix (`/linux/ola.elf`, `/dev/null`) e Windows (`C:\WINDOWS\CALCWIN.EXE`)
//! - Descritores de arquivo com contagem de referencia (`Arc<Mutex<OpenFile>>`) para `dup`/`dup2` e pipes
//! - Leitura/escrita real persistente em SATA FAT32 com `lseek`, `mkdir`, `unlink`, `rmdir`, `stat` e `getdents64`
//! - Pipes em memoria (`SYS_pipe` / `SYS_pipe2`) conectando processos Ring 3 concorrentes!

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use spin::Mutex;

use crate::fs::fat32::{self, DirEntry};

// Constantes POSIX x86_64 para open() e lseek()
pub const O_ACCMODE: u32 = 0o3;
pub const O_RDONLY: u32 = 0o0;
pub const O_WRONLY: u32 = 0o1;
pub const O_RDWR: u32 = 0o2;
pub const O_CREAT: u32 = 0o100;
pub const O_EXCL: u32 = 0o200;
pub const O_TRUNC: u32 = 0o1000;
pub const O_APPEND: u32 = 0o2000;
pub const O_DIRECTORY: u32 = 0o200000;

pub const SEEK_SET: i32 = 0;
pub const SEEK_CUR: i32 = 1;
pub const SEEK_END: i32 = 2;

// Codigos negativos errno Linux x86_64
pub const ENOENT: i64 = -2;
pub const EBADF: i64 = -9;
pub const EIO: i64 = -5;
#[allow(dead_code)]
pub const EAGAIN: i64 = -11;
pub const EACCES: i64 = -13;
pub const EFAULT: i64 = -14;
pub const EEXIST: i64 = -17;
pub const ENOTDIR: i64 = -20;
pub const EISDIR: i64 = -21;
pub const EINVAL: i64 = -22;
pub const EMFILE: i64 = -24;
pub const ENOSPC: i64 = -28;
pub const ESPIPE: i64 = -29;
pub const EPIPE: i64 = -32;
pub const ENOTEMPTY: i64 = -39;

/// System read-only protection flag blocking unintended writes to `C:\YASMIN\` or `EFI`.
static SYSTEM_READ_ONLY: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[allow(dead_code)]
pub fn set_system_read_only(enabled: bool) {
    SYSTEM_READ_ONLY.store(enabled, core::sync::atomic::Ordering::Release);
}

#[allow(dead_code)]
pub fn is_system_read_only() -> bool {
    SYSTEM_READ_ONLY.load(core::sync::atomic::Ordering::Acquire)
}

/// Checks whether `target` stays strictly inside `root_prefix` (mitigates symlink traversal).
#[allow(dead_code)]
pub fn path_within_jail(root_prefix: &str, target: &str) -> bool {
    let root = components_to_unix(&normalize_components("/", root_prefix));
    let tgt = components_to_unix(&normalize_components("/", target));
    let r_up = root.trim_end_matches('/').to_ascii_uppercase();
    let t_up = tgt.to_ascii_uppercase();
    r_up.is_empty() || t_up == r_up || (t_up.starts_with(&r_up) && t_up.as_bytes().get(r_up.len()) == Some(&b'/'))
}

fn is_kernel_restricted_path(path: &str, uid: u32) -> bool {
    if uid == 0 {
        return false;
    }
    let up = path.to_ascii_uppercase();
    matches!(
        up.as_str(),
        "/PROC/KCORE" | "/PROC/KALLSYMS" | "/PROC/DMESG" | "/DEV/MEM" | "/DEV/KMEM" | "/DEV/PORT"
    )
}

fn process_path_allowed(cwd: &str, raw_path: &str, flags: u32, creating: bool) -> bool {
    let pid = crate::sched::current_pid();
    let comps = normalize_components(cwd, raw_path);
    let path = components_to_unix(&comps);
    let (uid, _gid) = crate::sched::current_uid_gid();
    if is_kernel_restricted_path(&path, uid) {
        crate::subsystems::audit::record("SEC", pid, "Acesso negado a interface sensivel do kernel");
        return false;
    }
    let writing = flags & O_ACCMODE != O_RDONLY || flags & (O_TRUNC | O_APPEND) != 0;
    if writing && is_system_read_only() {
        let up = path.to_ascii_uppercase();
        if up.starts_with("/YASMIN") || up.starts_with("/EFI") {
            crate::subsystems::audit::record("SEC", pid, "Escrita bloqueada pelo modo Read-Only");
            return false;
        }
    }
    let mut required = if writing { crate::subsystems::pledge::flags::WPATH }
        else { crate::subsystems::pledge::flags::RPATH };
    if creating { required |= crate::subsystems::pledge::flags::CPATH; }
    if !crate::subsystems::pledge::check_pledge(pid, required)
        || !crate::subsystems::pledge::check_unveil(pid, &path, writing || creating)
    {
        return false;
    }
    if comps.first().is_some_and(|part| part == "DEV")
        && !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::DEVICE)
    {
        return false;
    }
    if comps.first().is_some_and(|part| part == "PROC")
        && !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::PROC)
    {
        return false;
    }
    let (uid, gid) = crate::sched::current_uid_gid();
    let is_dir = flags & O_DIRECTORY != 0 || raw_path.ends_with('/') || raw_path.ends_with('\\');
    let requested = (if writing { 2 } else { 4 }) | if is_dir { 1 } else { 0 };
    if !crate::fs::acl::check(&path, uid, gid, requested, is_dir) { return false; }
    let mut parent = String::new();
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        parent.push('/');
        parent.push_str(part);
        if !crate::fs::acl::check(&parent, uid, gid, 1, true) { return false; }
    }
    if creating {
        let parent = path.rsplit_once('/').map(|(p, _)| if p.is_empty() { "/" } else { p }).unwrap_or("/");
        if !crate::fs::acl::check(parent, uid, gid, 3, true) { return false; }
    }
    true
}

pub const MAX_FDS: usize = 512;

/// Unified bounded VFS page cache (64 × 4 KiB blocks) with dirty tracking and hit/miss metrics.
const PAGE_CACHE_CAP: usize = 64;

struct CacheEntry {
    path_hash: u64,
    block_idx: u64,
    dirty: bool,
    last_tick: u64,
    data: Vec<u8>,
}

static PAGE_CACHE: Mutex<Vec<CacheEntry>> = Mutex::new(Vec::new());
static CACHE_HITS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static CACHE_MISSES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

#[inline]
fn fnv1a_path(path: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path.bytes() {
        h ^= b.to_ascii_uppercase() as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[allow(dead_code)]
pub fn page_cache_read(path: &str, block_idx: u64) -> Option<Vec<u8>> {
    let key = fnv1a_path(path);
    let mut cache = PAGE_CACHE.lock();
    if let Some(entry) = cache.iter_mut().find(|e| e.path_hash == key && e.block_idx == block_idx) {
        entry.last_tick = crate::arch::idt::ticks();
        CACHE_HITS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        return Some(entry.data.clone());
    }
    CACHE_MISSES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    None
}

#[allow(dead_code)]
pub fn page_cache_write(path: &str, block_idx: u64, data: &[u8], dirty: bool) {
    if data.len() > 4096 {
        return;
    }
    let key = fnv1a_path(path);
    let now = crate::arch::idt::ticks();
    let mut cache = PAGE_CACHE.lock();
    if let Some(entry) = cache.iter_mut().find(|e| e.path_hash == key && e.block_idx == block_idx) {
        entry.data.clear();
        entry.data.extend_from_slice(data);
        entry.dirty = entry.dirty || dirty;
        entry.last_tick = now;
        return;
    }
    if cache.len() >= PAGE_CACHE_CAP {
        if let Some((evict_idx, _)) = cache
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.dirty)
            .min_by_key(|(_, e)| e.last_tick)
        {
            cache.swap_remove(evict_idx);
        } else {
            cache.remove(0);
        }
    }
    cache.push(CacheEntry {
        path_hash: key,
        block_idx,
        dirty,
        last_tick: now,
        data: data.to_vec(),
    });
}

#[allow(dead_code)]
pub fn page_cache_invalidate(path: &str) {
    let key = fnv1a_path(path);
    PAGE_CACHE.lock().retain(|e| e.path_hash != key);
}

/// Drops all clean (non-dirty) page cache blocks to reclaim standby memory immediately.
#[allow(dead_code)]
pub fn page_cache_purge_clean() -> usize {
    let mut cache = PAGE_CACHE.lock();
    let before = cache.len();
    cache.retain(|e| e.dirty);
    before.saturating_sub(cache.len())
}

#[allow(dead_code)]
pub fn page_cache_stats() -> (usize, u64, u64, usize) {
    let cache = PAGE_CACHE.lock();
    let dirty = cache.iter().filter(|e| e.dirty).count();
    (
        cache.len(),
        CACHE_HITS.load(core::sync::atomic::Ordering::Relaxed),
        CACHE_MISSES.load(core::sync::atomic::Ordering::Relaxed),
        dirty,
    )
}

/// Metadata symbolic link table enabling POSIX/Linux dynamic symlinks over FAT32.
static SYMLINKS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn create_symlink(link_path: &str, target: &str) -> Result<(), &'static str> {
    if link_path.is_empty() || target.is_empty() {
        return Err("SYMLINK_INVALIDO");
    }
    let norm = components_to_unix(&normalize_components("/", link_path));
    let mut list = SYMLINKS.lock();
    if let Some((_, dst)) = list.iter_mut().find(|(src, _)| src.eq_ignore_ascii_case(&norm)) {
        *dst = String::from(target);
        return Ok(());
    }
    if list.len() >= 4096 {
        return Err("LIMITE_SYMLINKS");
    }
    list.push((norm, String::from(target)));
    Ok(())
}

#[allow(dead_code)]
pub fn read_symlink(link_path: &str) -> Option<String> {
    let norm = components_to_unix(&normalize_components("/", link_path));
    SYMLINKS.lock().iter().find(|(src, _)| src.eq_ignore_ascii_case(&norm)).map(|(_, dst)| dst.clone())
}

#[allow(dead_code)]
pub fn remove_symlink(link_path: &str) -> bool {
    let norm = components_to_unix(&normalize_components("/", link_path));
    let mut list = SYMLINKS.lock();
    let before = list.len();
    list.retain(|(src, _)| !src.eq_ignore_ascii_case(&norm));
    list.len() < before
}

/// Recursive directory watcher registry notifying Explorers/apps when files change.
struct FsWatch {
    id: u64,
    prefix: String,
    dirty: bool,
}

static NEXT_WATCH_ID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
static FS_WATCHES: Mutex<Vec<FsWatch>> = Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn watch_dir(prefix: &str) -> u64 {
    let id = NEXT_WATCH_ID.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let norm = components_to_unix(&normalize_components("/", prefix));
    let mut list = FS_WATCHES.lock();
    if list.len() < 64 {
        list.push(FsWatch { id, prefix: norm, dirty: false });
    }
    id
}

#[allow(dead_code)]
pub fn notify_fs_change(path: &str) {
    let norm = components_to_unix(&normalize_components("/", path));
    let mut list = FS_WATCHES.lock();
    for w in list.iter_mut() {
        if w.prefix == "/" || norm.to_ascii_uppercase().starts_with(&w.prefix.to_ascii_uppercase()) {
            w.dirty = true;
        }
    }
}

#[allow(dead_code)]
pub fn poll_fs_change(watch_id: u64) -> bool {
    let mut list = FS_WATCHES.lock();
    if let Some(w) = list.iter_mut().find(|w| w.id == watch_id) {
        let was_dirty = w.dirty;
        w.dirty = false;
        was_dirty
    } else {
        false
    }
}

/// Streaming chunked copy helper backing `sendfile` / `copy_file_range`.
#[allow(dead_code)]
pub fn stream_copy_chunks(src: &[u8], dst: &FileHandle, dst_offset: usize, max_bytes: usize) -> Result<usize, i64> {
    let limit = src.len().min(max_bytes);
    let mut written = 0usize;
    while written < limit {
        let end = (written + 4096).min(limit);
        let n = pwrite(dst, dst_offset.saturating_add(written), &src[written..end])?;
        if n == 0 {
            break;
        }
        written += n;
    }
    Ok(written)
}

/// Generates minimal `/sys/devices/system/cpu/online` text matching SMP online CPUs.
#[allow(dead_code)]
pub fn sysfs_cpu_online() -> String {
    let n = crate::arch::smp::online_cpus().max(1);
    if n == 1 {
        String::from("0\n")
    } else {
        format!("0-{}\n", n - 1)
    }
}
const MAX_VFS_FILE_SIZE: usize = 16 * 1024 * 1024; // 16 MB por arquivo em buffer VFS (suporta libcairo/libgtk-3!)
pub const PIPE_CAPACITY: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct VfsStat {
    pub is_dir: bool,
    pub is_dev: bool,
    pub size: u64,
    pub ino: u64,
    pub uid: u32,
    pub gid: u32,
    pub mode: u16,
}

pub struct PipeState {
    pub buf: VecDeque<u8>,
    pub readers: usize,
    pub writers: usize,
    pub nonblocking: [bool; 2],
    pub rights: VecDeque<(usize, Vec<FileHandle>)>,
}

const RAMDISK_CLUSTER: u32 = 0xFFFF_FFFE;
static SHM_NAMES: Mutex<Vec<(String, FileHandle)>> = Mutex::new(Vec::new());

/// Retorna a quantidade de buffers SHM atualmente registrados em `/dev/shm`.
#[allow(dead_code)]
pub fn shm_count() -> usize {
    SHM_NAMES.lock().len()
}

/// Libera buffers `/dev/shm` orfaos/acumulados (ex.: apos fechar apps GTK/Firefox).
#[allow(dead_code)]
pub fn clear_shm_names() -> usize {
    let mut names = SHM_NAMES.lock();
    let n = names.len();
    names.clear();
    n
}
static UNIX_DIRS: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn unix_dir(path:&str)->bool{
    matches!(path,"/tmp"|"/home"|"/run"|"/run/user"|"/run/user/0"|"/var/tmp"|"/home/yasmin"|"/home/yasmin/firefox") ||
        UNIX_DIRS.lock().iter().any(|n| n==path)
}
static RAMFS: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

const MAX_RAM_FILES: usize = 1024;

fn regular_inode(cluster: u32, filename: &str) -> u64 {
    let mut ino = 0xcbf29ce484222325u64 ^ u64::from(cluster);
    for &byte in filename.as_bytes() {
        ino = (ino ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    ino.max(100)
}

fn ramfs_save(name: &str, data: &[u8]) {
    let mut fs = RAMFS.lock();
    let unix = is_writable_unix_overlay(name);
    if let Some(e) = fs.iter_mut().find(|(n, _)| {
        if unix { n == name } else { n.eq_ignore_ascii_case(name) }
    }) {
        e.1 = data.to_vec();
    } else if !unix && fs.len() < MAX_RAM_FILES {
        fs.push((String::from(name), data.to_vec()));
    }
}

pub fn ramfs_mkdir_p(path: &str) {
    let mut dirs = UNIX_DIRS.lock();
    let mut cur = String::new();
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        cur.push('/');
        cur.push_str(seg);
        if !dirs.iter().any(|d| d == &cur) && dirs.len() < 128 {
            dirs.push(cur.clone());
        }
    }
}

pub fn ramfs_install_file(name: &str, data: &[u8]) {
    if let Some((parent, _)) = name.rsplit_once('/') {
        if !parent.is_empty() {
            ramfs_mkdir_p(parent);
        }
    }
    let mut fs = RAMFS.lock();
    if let Some(e) = fs.iter_mut().find(|(n, _)| n == name) {
        e.1 = data.to_vec();
    } else if fs.len() < 256 {
        fs.push((String::from(name), data.to_vec()));
    }
}

pub fn ramfs_exists(name: &str) -> bool {
    RAMFS.lock().iter().any(|(n, _)| n == name)
}

pub fn ramfs_read_file(name: &str) -> Option<Vec<u8>> {
    RAMFS.lock().iter().find(|(n, _)| n == name).map(|(_, d)| d.clone())
}

pub fn ramfs_remove_matching(prefix: &str, needle: &str) {
    RAMFS.lock().retain(|(n, _)| !(n.starts_with(prefix) && n.contains(needle)));
}

// Keep startup animations short on the software compositor.
pub fn init_firefox_profile() {
    let prefs_path = "/home/yasmin/firefox/prefs.js";
    if let Ok((dir, name)) = fat32::file_location("C:/YASMIN/FFPREFS.JS") {
        if let Some(ent) = fat32::find_entry(dir, name) {
            if let Ok(bytes) = fat32::read_complete(&ent, 256 * 1024) {
                let mut files = RAMFS.lock();
                if !files.iter().any(|(n, _)| n == prefs_path) {
                    files.push((String::from(prefs_path), bytes));
                }
            }
        }
    }
    let path = "/home/yasmin/firefox/user.js";
    let mut files = RAMFS.lock();
    if files.iter().any(|(name, _)| name == path) { return; }
    let prefs = br#"user_pref("ui.prefersReducedMotion", 1);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.startup.page", 0);
user_pref("browser.newtabpage.enabled", false);
user_pref("browser.newtab.preload", false);
user_pref("dom.ipc.processPrelaunch.enabled", false);
user_pref("layout.frame_rate", 30);
user_pref("network.http.max-connections", 24);
user_pref("network.http.max-persistent-connections-per-server", 4);
user_pref("network.http.speculative-parallel-limit", 0);
user_pref("network.prefetch-next", false);
user_pref("browser.search.suggest.enabled", false);
user_pref("browser.urlbar.suggest.searches", false);
user_pref("network.captive-portal-service.enabled", false);
user_pref("network.connectivity-service.enabled", false);
user_pref("browser.urlbar.speculativeConnect.enabled", false);
user_pref("network.http.http3.enable", false);
user_pref("browser.cache.disk.enable", false);
user_pref("browser.cache.memory.capacity", 16384);
user_pref("browser.sessionstore.interval", 60000);
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("trailhead.firstrun.didSeeAboutWelcome", true);
user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);
user_pref("toolkit.telemetry.enabled", false);
user_pref("toolkit.telemetry.unified", false);
user_pref("layers.acceleration.disabled", true);
user_pref("gfx.webrender.software", true);
user_pref("dom.ipc.processCount", 1);
user_pref("browser.tabs.remote.autostart", false);
user_pref("security.sandbox.content.level", 0);
user_pref("media.hardware-video-decoding.enabled", false);
user_pref("accessibility.force_disabled", 1);
user_pref("network.dns.disableIPv6", true);
user_pref("browser.tabs.remote.autostart.2", false);
user_pref("media.rdd-process.enabled", false);
user_pref("network.process.enabled", false);
user_pref("browser.tabs.inTitlebar", 0);
user_pref("browser.tabs.drawInTitlebar", false);
user_pref("widget.gtk.rounded-bottom-corners.enabled", false);
user_pref("nglayout.initialpaint.delay", 0);
user_pref("browser.cache.disk.enable", false);
user_pref("browser.sessionstore.enabled", false);
user_pref("widget.wayland.vsync.enabled", false);
user_pref("gfx.webrender.compositor", false);
"#;
    files.push((String::from(path), prefs.to_vec()));
}

pub fn rename_overlay(from: &str, to: &str) -> Result<(), i64> {
    if !process_path_allowed("/", from, O_WRONLY, true)
        || !process_path_allowed("/", to, O_WRONLY | O_CREAT, true)
    {
        return Err(EACCES);
    }
    if !is_writable_unix_overlay(from) || !is_writable_unix_overlay(to) { return Err(-18); }
    if unix_dir(to) { return Err(EISDIR); }
    let mut files = RAMFS.lock();
    let index = files.iter().position(|(path, _)| path == from).ok_or(ENOENT)?;
    if from != to {
        super::documents::store(to, &files[index].1)?;
        super::documents::remove(from)?;
        let (_, data) = files.swap_remove(index);
        files.retain(|(path, _)| path != to);
        files.push((String::from(to), data));
        let old_key = components_to_unix(&normalize_components("/", from));
        let new_key = components_to_unix(&normalize_components("/", to));
        crate::fs::acl::rename(&old_key, &new_key).map_err(|_| EIO)?;
    }
    Ok(())
}

pub fn pwrite(file: &FileHandle, offset: usize, bytes: &[u8]) -> Result<usize, i64> {
    let mut handle = file.lock();
    let OpenFileKind::Regular { data, writable, dirty, .. } = &mut handle.kind else { return Err(-29); };
    if !*writable { return Err(EBADF); }
    if bytes.is_empty() { return Ok(0); }
    let end = offset.checked_add(bytes.len()).ok_or(-27i64)?;
    if end > MAX_VFS_FILE_SIZE { return Err(-27); }
    if end > data.len() {
        let extra = end - data.len();
        data.try_reserve(extra).map_err(|_| -12i64)?;
        data.resize(end, 0);
    }
    data[offset..end].copy_from_slice(bytes);
    *dirty = true;
    Ok(bytes.len())
}

#[allow(dead_code)]
pub fn ramfs_list() -> Vec<(String, usize)> {
    RAMFS.lock().iter().map(|(n, d)| (n.clone(), d.len())).collect()
}

pub enum OpenFileKind {
    ConsoleIn,
    ConsoleOut,
    DevNull,
    DevZero,
    FramebufferDev { pos: usize },
    InputEvent0,
    Regular {
        dir_cluster: u32,
        filename: String,
        data: Vec<u8>,
        pos: usize,
        readable: bool,
        writable: bool,
        append: bool,
        dirty: bool,
    },
    Directory {
        entries: Vec<DirEntry>,
        pos: usize,
    },
    SocketPair { rx: Arc<Mutex<PipeState>>, tx: Arc<Mutex<PipeState>> },
    PipeRead(Arc<Mutex<PipeState>>),
    PipeWrite(Arc<Mutex<PipeState>>),
    MemFd {
        data: Vec<u8>,
        size: usize,
        pos: usize,
        mapped_vaddr: u64,
        mapped_cr3: u64,
        frames: Arc<Mutex<crate::memory::vmm::SharedFrames>>,
    },
    PosixTcpSocket {
        sock_id: Option<i32>,
    },
    PosixUdpSocket {
        peer_ip: [u8; 4],
        peer_port: u16,
        rx_buf: VecDeque<u8>,
    },
    UnixSocket {
        wl_client: Option<usize>,
        pending_fds: VecDeque<FileHandle>,
        peer_path: String,
        bound_path: Option<String>,
    },
    EventFd {
        counter: Arc<Mutex<u64>>,
    },
    Epoll {
        watches: Vec<(i32, u32, u64)>, // (fd, events, user_data)
    },
    Ext2File {
        ino: u32,
        #[allow(dead_code)]
        path: String,
        size: usize,
        pos: usize,
    },
    AudioDsp,
}

pub struct OpenFile {
    pub kind: OpenFileKind,
}

impl OpenFile {
    pub fn flush(&mut self) -> Result<(), i64> {
        if let OpenFileKind::Regular {
            dir_cluster,
            ref filename,
            ref data,
            dirty,
            writable,
            ..
        } = self.kind
        {
            if dirty && writable {
                if dir_cluster == RAMDISK_CLUSTER {
                    super::documents::store(filename, data)?;
                    ramfs_save(filename, data);
                } else {
                    fat32::save_file_exact(dir_cluster, filename, data).map_err(|_| ENOSPC)?;
                }
            }
        }
        if let OpenFileKind::Regular { ref mut dirty, .. } = self.kind {
            *dirty = false;
        }
        Ok(())
    }
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        match &mut self.kind {
            OpenFileKind::Regular {
                dir_cluster,
                filename,
                data,
                dirty,
                writable,
                ..
            } => {
                if *dirty && *writable {
                    if *dir_cluster == RAMDISK_CLUSTER {
                        let _ = super::documents::store(filename, data);
                        ramfs_save(filename, data);
                        if filename == "/home/yasmin/firefox/prefs.js" && data.len() <= 256 * 1024 {
                            if let Ok(dir) = fat32::directory("C:/YASMIN") {
                                let _ = fat32::save_file_exact(dir, "FFPREFS.JS", data);
                            }
                        }
                    } else {
                        let _ = fat32::save_file_exact(*dir_cluster, filename, data);
                    }
                    *dirty = false;
                }
            }
            OpenFileKind::SocketPair { rx, tx } => {
                rx.lock().readers = 0;
                tx.lock().writers = 0;
            }
            OpenFileKind::PipeRead(pipe) => {
                let mut g = pipe.lock();
                g.readers = g.readers.saturating_sub(1);
            }
            OpenFileKind::PipeWrite(pipe) => {
                let mut g = pipe.lock();
                g.writers = g.writers.saturating_sub(1);
            }
            OpenFileKind::PosixTcpSocket { sock_id } => {
                if let Some(sid) = sock_id.take() {
                    crate::net::socket::close(sid);
                }
            }
            OpenFileKind::UnixSocket { wl_client, bound_path, .. } => {
                if let Some(cid) = wl_client.take() {
                    crate::gui::wayland::disconnect_client(cid);
                }
                if let Some(bp) = bound_path.take() {
                    UNIX_LISTENERS.lock().retain(|(p, _)| p != &bp);
                }
            }
            _ => {}
        }
    }
}

pub type FileHandle = Arc<Mutex<OpenFile>>;

pub enum ReadPoll {
    Ready(usize),
    WouldBlock,
    ConsoleOutErr,
    IoError,
}

pub enum WritePoll {
    Ready(usize),
    ConsoleOut,
    WouldBlock,
    BrokenPipe,
    NotWritable,
}

pub fn new_console_in() -> FileHandle {
    Arc::new(Mutex::new(OpenFile { kind: OpenFileKind::ConsoleIn }))
}

pub fn new_console_out() -> FileHandle {
    Arc::new(Mutex::new(OpenFile { kind: OpenFileKind::ConsoleOut }))
}

pub fn default_stdio_fds() -> [Option<FileHandle>; MAX_FDS] {
    let mut table: [Option<FileHandle>; MAX_FDS] = [const { None }; MAX_FDS];
    table[0] = Some(new_console_in());
    table[1] = Some(new_console_out());
    table[2] = Some(new_console_out());
    table
}

pub fn socket_pair() -> (FileHandle, FileHandle) {
    let stream = || Arc::new(Mutex::new(PipeState {
        buf: VecDeque::new(), readers: 1, writers: 1, nonblocking: [false; 2], rights: VecDeque::new(),
    }));
    let (a, b) = (stream(), stream());
    let endpoint = |rx,tx| Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::SocketPair { rx, tx }
    }));
    (endpoint(a.clone(), b.clone()), endpoint(b, a))
}

pub fn pair_events(rx: &Mutex<PipeState>, tx: &Mutex<PipeState>, mask: i16) -> i16 {
    let rx = rx.lock();
    let tx = tx.lock();
    let mut ready = 0;
    if rx.writers == 0 { ready |= 16; }
    if !rx.buf.is_empty() || rx.writers == 0 { ready |= mask & 1; }
    if tx.readers != 0 && tx.buf.len() < PIPE_CAPACITY { ready |= mask & 4; }
    ready
}

pub fn pipe_flags(handle: &FileHandle, set: Option<bool>) -> i64 {
    let file = handle.lock();
    let (pipe, end) = match &file.kind {
        OpenFileKind::SocketPair { rx, .. } => (rx, 0),
        OpenFileKind::PipeRead(p) => (p, 0),
        OpenFileKind::PipeWrite(p) => (p, 1),
        _ => return 0,
    };
    let mut state = pipe.lock();
    if let Some(value) = set {
        state.nonblocking[end] = value;
        return 0;
    }
    end as i64 | if state.nonblocking[end] { 0x800 } else { 0 }
}

/// Cria um pipe unidirecional `(leitor, escritor)` compartilhado entre processos!
pub fn create_pipe() -> (FileHandle, FileHandle) {
    let state = Arc::new(Mutex::new(PipeState {
        buf: VecDeque::with_capacity(1024),
        nonblocking: [false; 2], rights: VecDeque::new(),
        readers: 1,
        writers: 1,
    }));
    let r = Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::PipeRead(Arc::clone(&state)),
    }));
    let w = Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::PipeWrite(state),
    }));
    (r, w)
}

/// Cria um pipe ja preenchido com bytes (util para injetar `stdin` a partir de `< arquivo`)!
#[allow(dead_code)]
pub fn create_memory_input(bytes: &[u8]) -> FileHandle {
    let mut q = VecDeque::with_capacity(bytes.len());
    q.extend(bytes.iter().copied());
    let state = Arc::new(Mutex::new(PipeState {
        buf: q,
        nonblocking: [false; 2], rights: VecDeque::new(),
        readers: 1,
        writers: 0, // EOF imediato apos consumir todos os bytes!
    }));
    Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::PipeRead(state),
    }))
}

pub fn create_memfd() -> FileHandle {
    Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::MemFd {
            data: Vec::new(),
            size: 0,
            pos: 0,
            mapped_vaddr: 0,
            mapped_cr3: 0,
            frames: Arc::new(Mutex::new(Default::default())),
        },
    }))
}

pub fn create_tcp_socket() -> FileHandle {
    Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::PosixTcpSocket { sock_id: None },
    }))
}

pub fn create_udp_socket() -> FileHandle {
    Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::PosixUdpSocket {
            peer_ip: [10, 0, 2, 3],
            peer_port: 53,
            rx_buf: VecDeque::new(),
        },
    }))
}

fn build_dns_reply(query: &[u8]) -> Option<Vec<u8>> {
    if query.len() < 17 { return None; }
    let mut i = 12usize;
    let mut host = String::new();
    while i < query.len() {
        let len = query[i] as usize;
        i += 1;
        if len == 0 { break; }
        if i + len > query.len() { return None; }
        if !host.is_empty() { host.push('.'); }
        host.push_str(&String::from_utf8_lossy(&query[i..i + len]));
        i += len;
    }
    if i + 4 > query.len() || host.is_empty() { return None; }
    let qtype = u16::from_be_bytes([query[i], query[i + 1]]);
    let qend = i + 4;
    let ip = crate::net::resolve_dns(&host).ok()?;
    let mut resp = Vec::with_capacity(qend + 16);
    resp.extend_from_slice(&query[..qend]);
    // Flags: standard query response, no error (0x8180), ANCOUNT = 1 (ou 0 se AAAA)
    resp[2] = 0x81;
    resp[3] = 0x80;
    if qtype == 1 {
        resp[6] = 0x00;
        resp[7] = 0x01;
        // Name pointer 0xC00C, Type A (1), Class IN (1), TTL 60s, RDLENGTH 4, IP
        resp.extend_from_slice(&[
            0xC0, 0x0C, 0x00, 0x01, 0x00, 0x01,
            0x00, 0x00, 0x00, 60, 0x00, 0x04,
            ip[0], ip[1], ip[2], ip[3],
        ]);
    } else {
        resp[6] = 0x00;
        resp[7] = 0x00;
    }
    Some(resp)
}

pub fn create_unix_socket() -> FileHandle {
    Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::UnixSocket {
            wl_client: None,
            pending_fds: VecDeque::new(),
            peer_path: String::new(),
            bound_path: None,
        },
    }))
}

static UNIX_LISTENERS: Mutex<Vec<(String, VecDeque<FileHandle>)>> = Mutex::new(Vec::new());

pub fn unix_bind(path: &str) {
    let mut g = UNIX_LISTENERS.lock();
    if let Some((_, q)) = g.iter_mut().find(|(p, _)| p == path) {
        q.clear();
    } else if g.len() < 32 {
        g.push((String::from(path), VecDeque::new()));
    }
}

pub fn unix_has_pending(path: &str) -> bool {
    UNIX_LISTENERS
        .lock()
        .iter()
        .find(|(p, _)| p == path)
        .is_some_and(|(_, q)| !q.is_empty())
}

pub fn unix_accept(path: &str) -> Option<FileHandle> {
    let mut g = UNIX_LISTENERS.lock();
    g.iter_mut()
        .find(|(p, _)| p == path)
        .and_then(|(_, q)| q.pop_front())
}

pub fn unix_connect(path: &str) -> Option<FileHandle> {
    let mut g = UNIX_LISTENERS.lock();
    let (_, q) = g.iter_mut().find(|(p, _)| p == path)?;
    let (client_h, server_h) = socket_pair();
    q.push_back(server_h);
    Some(client_h)
}

pub fn create_eventfd(init_val: u64) -> FileHandle {
    Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::EventFd {
            counter: Arc::new(Mutex::new(init_val)),
        },
    }))
}

pub fn create_epoll() -> FileHandle {
    Arc::new(Mutex::new(OpenFile {
        kind: OpenFileKind::Epoll { watches: Vec::new() },
    }))
}

/// Normaliza qualquer caminho Unix ou Windows (`C:\WINDOWS\..`, `./arq.txt`, `/linux/ola.elf`)
/// para componentes canonicos a partir da raiz `/` (equivalente a `C:\`).
pub fn normalize_components(cwd: &str, raw_path: &str) -> Vec<String> {
    let p = raw_path.trim();
    let (is_abs, rest) = if p.len() >= 2 && p.as_bytes()[1] == b':' {
        let after = &p[2..];
        (true, after)
    } else if p.starts_with('/') || p.starts_with('\\') {
        (true, p)
    } else if p.eq_ignore_ascii_case("NUL") {
        return alloc::vec![String::from("DEV"), String::from("NULL")];
    } else {
        (false, p)
    };

    let mut stack: Vec<String> = Vec::new();
    if !is_abs {
        let cwd_clean = if cwd.len() >= 2 && cwd.as_bytes()[1] == b':' {
            &cwd[2..]
        } else {
            cwd
        };
        for seg in cwd_clean.split(|c| c == '/' || c == '\\') {
            if !seg.is_empty() && seg != "." {
                stack.push(seg.to_ascii_uppercase());
            }
        }
    }

    for seg in rest.split(|c| c == '/' || c == '\\') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            stack.pop();
        } else {
            stack.push(seg.to_ascii_uppercase());
        }
    }
    stack
}

pub fn components_to_unix(comps: &[String]) -> String {
    if comps.is_empty() {
        String::from("/")
    } else {
        format!("/{}", comps.join("/"))
    }
}

pub fn components_to_dos(comps: &[String]) -> String {
    if comps.is_empty() {
        String::from("C:\\")
    } else {
        format!("C:\\{}", comps.join("\\"))
    }
}

enum VirtualDev {
    Null,
    Zero,
    Console,
    Fb0,
    InputEvent0,
    AudioDsp,
}

fn check_virtual_dev(comps: &[String]) -> Option<VirtualDev> {
    if comps.len() == 2 && comps[0] == "DEV" {
        match comps[1].as_str() {
            "NULL" => return Some(VirtualDev::Null),
            "ZERO" => return Some(VirtualDev::Zero),
            "TTY" | "CONSOLE" | "STDOUT" => return Some(VirtualDev::Console),
            "FB0" => return Some(VirtualDev::Fb0),
            "DSP" | "AUDIO" => return Some(VirtualDev::AudioDsp),
            _ => {}
        }
    }
    if comps.len() == 3 && comps[0] == "DEV" && comps[1] == "INPUT" && comps[2] == "EVENT0" {
        return Some(VirtualDev::InputEvent0);
    }
    None
}

/// Resolve o cluster do diretorio pai e o nome final do componente.
fn resolve_parent_cluster(comps: &[String]) -> Result<(u32, Option<&str>), i64> {
    if !fat32::is_mounted() {
        return Err(ENOENT);
    }
    let mut cur = fat32::root_cluster();
    if comps.is_empty() {
        return Ok((cur, None));
    }
    for seg in &comps[..comps.len() - 1] {
        let ent = fat32::find_entry(cur, seg).ok_or(ENOENT)?;
        if !ent.is_dir {
            return Err(ENOTDIR);
        }
        cur = ent.first_cluster;
    }
    Ok((cur, Some(comps[comps.len() - 1].as_str())))
}

fn path_exists(cwd: &str, raw_path: &str) -> bool {
    let trimmed = raw_path.trim();
    if is_writable_unix_overlay(trimmed) {
        return unix_dir(trimmed.trim_end_matches('/')) || RAMFS.lock().iter().any(|(p, _)| p == trimmed.trim_end_matches('/'));
    }
    if crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path(trimmed).is_some() { return true; }
    let comps = normalize_components(cwd, raw_path);
    if comps.is_empty() || check_virtual_dev(&comps).is_some() { return true; }
    if comps.first().is_some_and(|c| c == "PROC") || (comps.len() >= 2 && comps[0] == "DEV" && comps[1] == "SHM") { return true; }
    let Ok((parent, leaf)) = resolve_parent_cluster(&comps) else { return false; };
    match leaf { None => true, Some(name) => fat32::find_entry(parent, name).is_some() }
}

pub fn stat(cwd: &str, raw_path: &str) -> Result<VfsStat, i64> {
    if !process_path_allowed(cwd, raw_path, O_RDONLY, false) { return Err(EACCES); }
    let trimmed = raw_path.trim();
    if is_writable_unix_overlay(trimmed) && !trimmed.starts_with("/run/user/0/wayland-") {
        let trimmed=trimmed.trim_end_matches('/');
        if unix_dir(trimmed) {
            let path = components_to_unix(&normalize_components(cwd, trimmed));
            let (uid, gid, mode) = crate::fs::acl::metadata(&path, true, 1000, 1000);
            return Ok(VfsStat { is_dir: true, is_dev: false, size: 4096, ino: regular_inode(RAMDISK_CLUSTER, trimmed), uid, gid, mode });
        }
        let fs = RAMFS.lock();
        if let Some((_, d)) = fs.iter().find(|(n, _)| n == trimmed) {
            let path = components_to_unix(&normalize_components(cwd, trimmed));
            let (uid, gid, mode) = crate::fs::acl::metadata(&path, false, 1000, 1000);
            return Ok(VfsStat { is_dir: false, is_dev: false, size: d.len() as u64, ino: regular_inode(RAMDISK_CLUSTER, trimmed), uid, gid, mode });
        }
        return Err(ENOENT);
    }
    if crate::fs::ext2::is_mounted()
        && (trimmed.starts_with("/rootfs")
            || trimmed.starts_with("/lib64")
            || trimmed.starts_with("/lib/")
            || trimmed.starts_with("/usr/")
            || trimmed.starts_with("/etc/")
            || trimmed.starts_with("/opt/"))
    {
        if let Some((is_dir, size, ino)) = crate::fs::ext2::stat_path(trimmed) {
            return Ok(VfsStat { is_dir, is_dev: false, size, ino, uid: 0, gid: 0, mode: if is_dir { 0o755 } else { 0o644 } });
        }
    }
    let comps = normalize_components(cwd, raw_path);
    if check_virtual_dev(&comps).is_some() {
        return Ok(VfsStat {
            is_dir: false,
            is_dev: true,
            size: 0,
            ino: 9999,
            uid: 0, gid: 0, mode: 0o666,
        });
    }
    if (comps.len() == 2 && comps[0] == "PROC")
        || (comps.len() == 3 && comps[0] == "PROC" && comps[1] == "SELF" && comps[2] == "MAPS")
        || (comps.len() == 2 && comps[0] == "DEV" && comps[1] == "URANDOM")
    {
        return Ok(VfsStat {
            is_dir: false,
            is_dev: true,
            size: 128,
            ino: 9997,
            uid: 0, gid: 0, mode: 0o444,
        });
    }
    if comps.len() == 1 && comps[0] == "RAM" {
        return Ok(VfsStat { is_dir: true, is_dev: false, size: 4096, ino: 9995, uid: 0, gid: 0, mode: 0o755 });
    }
    if comps.len() == 2 && comps[0] == "DEV" && comps[1] == "SHM" {
        return Ok(VfsStat { is_dir: true, is_dev: false, size: 4096, ino: 9994, uid: 0, gid: 0, mode: 0o1777 });
    }
    if comps.len() == 3 && comps[0] == "DEV" && comps[1] == "SHM" {
        let fs = RAMFS.lock();
        let key = format!("SHM_{}", comps[2]);
        if let Some((_, d)) = fs.iter().find(|(n, _)| n.eq_ignore_ascii_case(&key)) {
            return Ok(VfsStat { is_dir: false, is_dev: false, size: d.len() as u64, ino: 9993, uid: 0, gid: 0, mode: 0o666 });
        }
        return Err(ENOENT);
    }
    if comps.len() == 2 && comps[0] == "RAM" {
        let fs = RAMFS.lock();
        if let Some((_, d)) = fs.iter().find(|(n, _)| n.eq_ignore_ascii_case(&comps[1])) {
            return Ok(VfsStat { is_dir: false, is_dev: false, size: d.len() as u64, ino: 9996, uid: 0, gid: 0, mode: 0o644 });
        }
        return Err(ENOENT);
    }
    if comps.len() == 1 && comps[0] == "DEV" {
        return Ok(VfsStat {
            is_dir: true,
            is_dev: true,
            size: 0,
            ino: 9998,
            uid: 0, gid: 0, mode: 0o755,
        });
    }

    let (parent, leaf) = resolve_parent_cluster(&comps)?;
    match leaf {
        None => Ok(VfsStat {
            is_dir: true,
            is_dev: false,
            size: 4096,
            ino: parent as u64,
            uid: 0, gid: 0, mode: 0o755,
        }),
        Some(name) => {
            let ent = fat32::find_entry(parent, name).ok_or(ENOENT)?;
            Ok(VfsStat {
                is_dir: ent.is_dir,
                is_dev: false,
                size: if ent.is_dir { 4096 } else { ent.size as u64 },
                ino: ent.first_cluster as u64,
                uid: crate::fs::acl::metadata(&components_to_unix(&comps), ent.is_dir, 1000, 1000).0,
                gid: crate::fs::acl::metadata(&components_to_unix(&comps), ent.is_dir, 1000, 1000).1,
                mode: crate::fs::acl::metadata(&components_to_unix(&comps), ent.is_dir, 1000, 1000).2,
            })
        }
    }
}

pub fn chdir(cwd: &str, raw_path: &str) -> Result<String, i64> {
    let comps = normalize_components(cwd, raw_path);
    let st = stat("/", &components_to_unix(&comps))?;
    if !st.is_dir {
        return Err(ENOTDIR);
    }
    let (uid, gid) = crate::sched::current_uid_gid();
    if !crate::fs::acl::check(&components_to_unix(&comps), uid, gid, 1, true) { return Err(EACCES); }
    Ok(components_to_unix(&comps))
}

pub fn chmod_path(cwd: &str, raw_path: &str, mode: u16) -> Result<(), i64> {
    let pid = crate::sched::current_pid();
    let path = components_to_unix(&normalize_components(cwd, raw_path));
    if !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::WPATH)
        || !crate::subsystems::pledge::check_unveil(pid, &path, true) { return Err(EACCES); }
    if !path_exists(cwd, raw_path) { return Err(ENOENT); }
    let is_dir = raw_path.ends_with('/') || raw_path.ends_with('\\');
    let (uid, _) = crate::sched::current_uid_gid();
    crate::fs::acl::update_mode(&path, uid, mode, is_dir).map_err(|_| EACCES)
}

pub fn chown_path(cwd: &str, raw_path: &str, uid: u32, gid: u32) -> Result<(), i64> {
    let path = components_to_unix(&normalize_components(cwd, raw_path));
    let pid = crate::sched::current_pid();
    if !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::WPATH)
        || !crate::subsystems::pledge::check_unveil(pid, &path, true) { return Err(EACCES); }
    if !path_exists(cwd, raw_path) { return Err(ENOENT); }
    let is_dir = raw_path.ends_with('/') || raw_path.ends_with('\\');
    let (actor, actor_gid) = crate::sched::current_uid_gid();
    let (old_uid, old_gid, _) = crate::fs::acl::metadata(&path, is_dir, actor, actor_gid);
    crate::fs::acl::update_owner(&path, actor,
        if uid == u32::MAX { old_uid } else { uid },
        if gid == u32::MAX { old_gid } else { gid }, is_dir).map_err(|_| EACCES)
}

pub fn set_named_acl(path: &str, user: bool, id: u32, bits: u8) -> Result<(), i64> {
    let pid = crate::sched::current_pid();
    let canonical = components_to_unix(&normalize_components("/", path));
    if !crate::subsystems::pledge::check_pledge(pid, crate::subsystems::pledge::flags::WPATH)
        || !crate::subsystems::pledge::check_unveil(pid, &canonical, true) { return Err(EACCES); }
    let (uid, _) = crate::sched::current_uid_gid();
    crate::fs::acl::set_named_acl(&canonical, uid, user, id, bits).map_err(|_| EACCES)
}

pub fn is_writable_unix_overlay(path: &str) -> bool {
    let p = path.trim();
    p == "/tmp" || p.starts_with("/tmp/")
        || p == "/home" || p.starts_with("/home/")
        || p == "/run" || p.starts_with("/run/")
        || p == "/var/tmp" || p.starts_with("/var/tmp/")
        || p.starts_with("/rootfs/.")
}

pub fn mkdir(cwd: &str, raw_path: &str) -> Result<(), i64> {
    mkdir_with_mode(cwd, raw_path, 0o777)
}

pub fn mkdir_with_mode(cwd: &str, raw_path: &str, create_mode: u16) -> Result<(), i64> {
    if !process_path_allowed(cwd, raw_path, O_WRONLY | O_CREAT, true) { return Err(EACCES); }
    if is_writable_unix_overlay(raw_path) {
        let name=raw_path.trim_end_matches('/');
        if unix_dir(name) || RAMFS.lock().iter().any(|(n,_)|n==name){return Err(EEXIST);}
        let mut dirs=UNIX_DIRS.lock();
        if dirs.len()>=1024{return Err(ENOSPC);}
        dirs.push(String::from(name));
        let path = components_to_unix(&normalize_components(cwd, raw_path));
        let (uid, gid) = crate::sched::current_uid_gid();
        crate::fs::acl::set_metadata(&path, uid, gid, create_mode & !crate::sched::current_umask() & 0o777).map_err(|_| EIO)?;
        return Ok(());
    }
    let comps = normalize_components(cwd, raw_path);
    let (parent, Some(name)) = resolve_parent_cluster(&comps)? else {
        return Err(EEXIST);
    };
    fat32::create_dir(parent, name).map_err(|e| match e {
        "JA EXISTE" => EEXIST,
        "DISCO FAT32 CHEIO" => ENOSPC,
        _ => EINVAL,
    })?;
    let path = components_to_unix(&comps);
    let (uid, gid) = crate::sched::current_uid_gid();
    crate::fs::acl::set_metadata(&path, uid, gid, create_mode & !crate::sched::current_umask() & 0o777).map_err(|_| EIO)
}

pub fn unlink(cwd: &str, raw_path: &str) -> Result<(), i64> {
    if !process_path_allowed(cwd, raw_path, O_WRONLY, true) { return Err(EACCES); }
    let target_path = components_to_unix(&normalize_components(cwd, raw_path));
    let parent_path = target_path.rsplit_once('/').map(|(p, _)| if p.is_empty() { "/" } else { p }).unwrap_or("/");
    let (uid, _) = crate::sched::current_uid_gid();
    if !crate::fs::acl::sticky_allows(parent_path, &target_path, uid) { return Err(EACCES); }
    if let Some(name) = raw_path.strip_prefix("/dev/shm/") {
        let mut names = SHM_NAMES.lock();
        let index = names.iter().position(|(n, _)| n == name).ok_or(ENOENT)?;
        names.swap_remove(index);
        return Ok(());
    }
    let trimmed = raw_path.trim();
    if is_writable_unix_overlay(trimmed) && !trimmed.starts_with("/run/user/0/wayland-") {
        let trimmed=trimmed.trim_end_matches('/');
        let mut fs = RAMFS.lock();
        if fs.iter().any(|(n,_)| n == trimmed) { super::documents::remove(trimmed)?; }
        let before = fs.len();
        fs.retain(|(n, _)| n != trimmed);
        let removed = fs.len() < before;
        drop(fs);
        if removed { crate::fs::acl::remove(&components_to_unix(&normalize_components(cwd, raw_path))); return Ok(()); }
        else { return Err(ENOENT); }
    }
    let comps = normalize_components(cwd, raw_path);
    let (parent, Some(name)) = resolve_parent_cluster(&comps)? else {
        return Err(EISDIR);
    };
    fat32::remove(parent, name, false).map_err(|e| match e {
        "NAO ENCONTRADO" => ENOENT,
        "E UMA PASTA" => EISDIR,
        _ => EINVAL,
    })?;
    crate::fs::acl::remove(&components_to_unix(&comps));
    Ok(())
}

pub fn rmdir(cwd: &str, raw_path: &str) -> Result<(), i64> {
    if !process_path_allowed(cwd, raw_path, O_WRONLY, true) { return Err(EACCES); }
    let target_path = components_to_unix(&normalize_components(cwd, raw_path));
    let parent_path = target_path.rsplit_once('/').map(|(p, _)| if p.is_empty() { "/" } else { p }).unwrap_or("/");
    let (uid, _) = crate::sched::current_uid_gid();
    if !crate::fs::acl::sticky_allows(parent_path, &target_path, uid) { return Err(EACCES); }
    if is_writable_unix_overlay(raw_path) {
        let dir = raw_path.trim_end_matches('/');
        let child = |name: &str| name.strip_prefix(dir).is_some_and(|s| s.starts_with('/'));
        let mut dirs = UNIX_DIRS.lock();
        let idx = dirs.iter().position(|n| n == dir).ok_or(ENOENT)?;
        if dirs.iter().any(|n| child(n)) || RAMFS.lock().iter().any(|(n,_)| child(n)) {
            return Err(ENOTEMPTY);
        }
        dirs.swap_remove(idx);
        drop(dirs);
        crate::fs::acl::remove(&components_to_unix(&normalize_components(cwd, raw_path)));
        return Ok(());
    }
    let comps = normalize_components(cwd, raw_path);
    let (parent, Some(name)) = resolve_parent_cluster(&comps)? else {
        return Err(EBADF);
    };
    fat32::remove(parent, name, true).map_err(|e| match e {
        "NAO ENCONTRADO" => ENOENT,
        "NAO E UMA PASTA" => ENOTDIR,
        "PASTA NAO ESTA VAZIA" => ENOTEMPTY,
        _ => EINVAL,
    })?;
    crate::fs::acl::remove(&components_to_unix(&comps));
    Ok(())
}

pub fn open(cwd: &str, raw_path: &str, flags: u32) -> Result<FileHandle, i64> {
    open_with_mode(cwd, raw_path, flags, 0o666)
}

pub fn open_with_mode(cwd: &str, raw_path: &str, flags: u32, create_mode: u16) -> Result<FileHandle, i64> {
    if !process_path_allowed(cwd, raw_path, flags, flags & O_CREAT != 0) { return Err(EACCES); }
    if let Some(fd) = raw_path.strip_prefix("/proc/self/fd/") {
        let fd = fd.parse::<usize>().map_err(|_| ENOENT)?;
        let file = crate::sched::get_fd(fd).ok_or(ENOENT)?;
        if matches!(file.lock().kind, OpenFileKind::MemFd { .. }) { return Ok(file); }
        return Err(ENOENT);
    }
    if raw_path=="/proc/self/maps"{
        use core::fmt::Write;
        let mut maps=String::new();
        for (start,end) in crate::memory::vmm::user_mappings(){
            let _=writeln!(maps,"{:012x}-{:012x} rwxp 00000000 00:00 0",start,end);
        }
        return Ok(Arc::new(Mutex::new(OpenFile{kind:OpenFileKind::Regular{
            dir_cluster:0,filename:String::from(raw_path),data:maps.into_bytes(),pos:0,
            readable:true,writable:false,append:false,dirty:false,
        }})));
    }
    let trimmed = raw_path.trim();
    if is_writable_unix_overlay(trimmed) && !trimmed.starts_with("/run/user/0/wayland-") {
        let trimmed=trimmed.trim_end_matches('/');
        if unix_dir(trimmed) {
            let mut entries = Vec::new();
            let mut add_child = |path: &str, is_dir: bool, size: u32| {
                if let Some((parent, name)) = path.rsplit_once('/') {
                    if parent == trimmed && !name.is_empty() {
                        entries.push(DirEntry {
                            name: String::from(name), is_dir, size, modified: 0,
                            first_cluster: regular_inode(RAMDISK_CLUSTER, path) as u32,
                        });
                    }
                }
            };
            for dir in UNIX_DIRS.lock().iter() { add_child(dir, true, 0); }
            for (path, data) in RAMFS.lock().iter() { add_child(path, false, data.len() as u32); }
            return Ok(Arc::new(Mutex::new(OpenFile {
                kind: OpenFileKind::Directory { entries, pos: 0 },
            })));
        }
        if flags & O_DIRECTORY != 0 { return Err(ENOENT); }
        let acc = flags & O_ACCMODE;
        let readable = acc == O_RDONLY || acc == O_RDWR;
        let writable = acc == O_WRONLY || acc == O_RDWR;
        let create = (flags & O_CREAT) != 0;
        let trunc = (flags & O_TRUNC) != 0;
        let append = (flags & O_APPEND) != 0;
        let (data, created) = {
            let mut fs = RAMFS.lock();
            if let Some((_, bytes)) = fs.iter_mut().find(|(n, _)| n == trimmed) {
                if create && flags & O_EXCL != 0 { return Err(EEXIST); }
                if trunc && writable { bytes.clear(); }
                (bytes.clone(), false)
            } else {
                if !create { return Err(ENOENT); }
                if fs.len() >= MAX_RAM_FILES { return Err(ENOSPC); }
                fs.push((String::from(trimmed), Vec::new()));
                (Vec::new(), true)
            }
        };
        if created {
            let path = components_to_unix(&normalize_components(cwd, trimmed));
            let (uid, gid) = crate::sched::current_uid_gid();
            crate::fs::acl::set_metadata(&path, uid, gid, create_mode & !crate::sched::current_umask() & 0o777).map_err(|_| EIO)?;
        }
        let pos = if append { data.len() } else { 0 };
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Regular {
                dir_cluster: RAMDISK_CLUSTER,
                filename: String::from(trimmed),
                data,
                pos,
                readable,
                writable,
                append,
                dirty: false,
            },
        })));
    }
    if crate::fs::ext2::is_mounted()
        && (trimmed.starts_with("/rootfs")
            || trimmed.starts_with("/lib64")
            || trimmed.starts_with("/lib/")
            || trimmed.starts_with("/usr/")
            || trimmed.starts_with("/etc/")
            || trimmed.starts_with("/opt/"))
    {
        if let Some((is_dir, size, ino)) = crate::fs::ext2::stat_path(trimmed) {
            if is_dir {
                let list = crate::fs::ext2::list_dir(trimmed).unwrap_or_default();
                let entries: Vec<DirEntry> = list
                    .into_iter()
                    .map(|(name, d, ino)| DirEntry { name, is_dir: d, size: 0, modified: 0, first_cluster: ino })
                    .collect();
                return Ok(Arc::new(Mutex::new(OpenFile {
                    kind: OpenFileKind::Directory { entries, pos: 0 },
                })));
            } else {
                // Streaming direto do EXT2 sem copiar 180MB (ex: libxul.so) para o heap do kernel!
                return Ok(Arc::new(Mutex::new(OpenFile {
                    kind: OpenFileKind::Ext2File {
                        ino: ino as u32,
                        path: String::from(trimmed),
                        size: size as usize,
                        pos: 0,
                    },
                })));
            }
        }
    }
    if trimmed == "/etc/nsswitch.conf" {
        let nss = b"hosts: files dns\n";
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Regular {
                dir_cluster: 0,
                filename: String::from("nsswitch.conf"),
                data: nss.to_vec(),
                pos: 0,
                readable: true,
                writable: false,
                append: false,
                dirty: false,
            },
        })));
    }
    if trimmed == "/etc/resolv.conf" {
        let dns = b"nameserver 10.0.2.3\nnameserver 8.8.8.8\n";
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Regular {
                dir_cluster: 0,
                filename: String::from("resolv.conf"),
                data: dns.to_vec(),
                pos: 0,
                readable: true,
                writable: false,
                append: false,
                dirty: false,
            },
        })));
    }
    if trimmed == "/etc/hosts" {
        let hosts = b"127.0.0.1 localhost yasmin-os\n";
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Regular {
                dir_cluster: 0,
                filename: String::from("hosts"),
                data: hosts.to_vec(),
                pos: 0,
                readable: true,
                writable: false,
                append: false,
                dirty: false,
            },
        })));
    }
    let comps = normalize_components(cwd, raw_path);

    if let Some(vdev) = check_virtual_dev(&comps) {
        let kind = match vdev {
            VirtualDev::Null => OpenFileKind::DevNull,
            VirtualDev::Zero => OpenFileKind::DevZero,
            VirtualDev::Console => OpenFileKind::ConsoleOut,
            VirtualDev::Fb0 => OpenFileKind::FramebufferDev { pos: 0 },
            VirtualDev::InputEvent0 => OpenFileKind::InputEvent0,
            VirtualDev::AudioDsp => OpenFileKind::AudioDsp,
        };
        return Ok(Arc::new(Mutex::new(OpenFile { kind })));
    }

    if comps.len() == 3 && comps[0] == "DEV" && comps[1] == "SHM" {
        // /dev/shm/<nome> (shm_open usado por GTK3 / Firefox / Wayland) -> MemFd!
        let name = raw_path.rsplit('/').next().ok_or(EINVAL)?;
        let mut names = SHM_NAMES.lock();
        if let Some((_, handle)) = names.iter().find(|(n, _)| n == name) {
            if flags & (O_CREAT | O_EXCL) == O_CREAT | O_EXCL { return Err(EEXIST); }
            return Ok(handle.clone());
        }
        if flags & O_CREAT == 0 { return Err(ENOENT); }
        let handle = create_memfd();
        names.push((String::from(name), handle.clone()));
        return Ok(handle);
    }

    if comps.len() == 3 && comps[0] == "PROC" && comps[1] == "SELF" && comps[2] == "MAPS" {
        let cr3 = crate::memory::vmm::current_cr3();
        let mut text = String::from("00400000-00800000 r-xp 00000000 00:00 0 [image]\n70000000-70800000 rw-p 00000000 00:00 0 [stack]\n");
        for (start, end) in crate::subsystems::linux::demand_maps_for_cr3(cr3) {
            text.push_str(&format!("{:08x}-{:08x} r--p 00000000 08:03 0 [ext2-map]\n", start, end));
        }
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Regular {
                dir_cluster: 0,
                filename: String::from("maps"),
                data: text.into_bytes(),
                pos: 0,
                readable: true,
                writable: false,
                append: false,
                dirty: false,
            },
        })));
    }

    if comps.len() == 2 && comps[0] == "PROC" {
        let content = match comps[1].as_str() {
            "CPUINFO" => {
                let cpus = crate::arch::smp::online_cpus();
                format!(
                    "processor\t: 0\nvendor_id\t: YasminOS\nmodel name\t: x86_64 SMP ({} cores online)\ncpu MHz\t\t: 2400.000\nflags\t\t: fpu sse sse2 syscall lm\n",
                    cpus
                )
            }
            "MEMINFO" => {
                let (tot, free) = crate::memory::pmm::current_stats()
                    .map(|m| (m.total_usable_bytes / 1024, m.free_bytes / 1024))
                    .unwrap_or((524288, 262144));
                format!("MemTotal:       {} kB\nMemFree:        {} kB\nMemAvailable:   {} kB\n", tot, free, free)
            }
            "UPTIME" => {
                let s = crate::arch::idt::uptime_seconds();
                format!("{}.00 {}.00\n", s, s)
            }
            "VERSION" => format!("Linux version 6.8.0-yasmin (Yasmin OS {} Rust AMD64 Hybrid Kernel)\n", crate::OS_VERSION),
            _ => return Err(ENOENT),
        };
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Regular {
                dir_cluster: 0,
                filename: comps[1].clone(),
                data: content.into_bytes(),
                pos: 0,
                readable: true,
                writable: false,
                append: false,
                dirty: false,
            },
        })));
    }

    if comps.len() == 2 && comps[0] == "DEV" && comps[1] == "URANDOM" {
        let mut rbytes = alloc::vec![0u8; 64];
        if !crate::arch::random_bytes(&mut rbytes) { return Err(-11); }
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Regular {
                dir_cluster: 0,
                filename: String::from("URANDOM"),
                data: rbytes,
                pos: 0,
                readable: true,
                writable: false,
                append: false,
                dirty: false,
            },
        })));
    }

    if comps.len() == 1 && comps[0] == "RAM" {
        let fs = RAMFS.lock();
        let entries: Vec<DirEntry> = fs
            .iter()
            .enumerate()
            .map(|(i, (n, d))| DirEntry {
                name: n.clone(),
                is_dir: false,
                size: d.len() as u32,
                modified: 0, first_cluster: 9500 + i as u32,
            })
            .collect();
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Directory { entries, pos: 0 },
        })));
    }
    if comps.len() == 2 && comps[0] == "RAM" {
        let acc = flags & O_ACCMODE;
        let readable = acc == O_RDONLY || acc == O_RDWR;
        let writable = acc == O_WRONLY || acc == O_RDWR;
        let append = (flags & O_APPEND) != 0;
        let existing = RAMFS
            .lock()
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&comps[1]))
            .map(|(_, d)| d.clone());
        let data = match existing {
            Some(d) => {
                if (flags & O_TRUNC) != 0 && writable { Vec::new() } else { d }
            }
            None => {
                if (flags & O_CREAT) != 0 && writable {
                    ramfs_save(&comps[1], &[]);
                    Vec::new()
                } else {
                    return Err(ENOENT);
                }
            }
        };
        let pos = if append { data.len() } else { 0 };
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Regular {
                dir_cluster: RAMDISK_CLUSTER,
                filename: comps[1].clone(),
                data,
                pos,
                readable,
                writable,
                append,
                dirty: writable && (flags & (O_CREAT | O_TRUNC)) != 0,
            },
        })));
    }

    if comps.len() == 1 && comps[0] == "DEV" {
        let fake = alloc::vec![
            DirEntry { name: String::from("NULL"), is_dir: false, size: 0, modified: 0, first_cluster: 9001 },
            DirEntry { name: String::from("ZERO"), is_dir: false, size: 0, modified: 0, first_cluster: 9002 },
            DirEntry { name: String::from("CONSOLE"), is_dir: false, size: 0, modified: 0, first_cluster: 9003 },
        ];
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Directory { entries: fake, pos: 0 },
        })));
    }

    let acc = flags & O_ACCMODE;
    let readable = acc == O_RDONLY || acc == O_RDWR;
    let writable = acc == O_WRONLY || acc == O_RDWR;
    let want_dir = (flags & O_DIRECTORY) != 0;

    let (parent, leaf) = resolve_parent_cluster(&comps)?;
    let Some(name) = leaf else {
        // Raiz `/` (`C:\`)
        if writable {
            return Err(EISDIR);
        }
        let entries = fat32::list_dir(parent).ok_or(ENOENT)?;
        return Ok(Arc::new(Mutex::new(OpenFile {
            kind: OpenFileKind::Directory { entries, pos: 0 },
        })));
    };

    match fat32::find_entry(parent, name) {
        Some(ent) if ent.is_dir => {
            if writable {
                return Err(EISDIR);
            }
            let entries = fat32::list_dir(ent.first_cluster).ok_or(ENOENT)?;
            Ok(Arc::new(Mutex::new(OpenFile {
                kind: OpenFileKind::Directory { entries, pos: 0 },
            })))
        }
        Some(ent) => {
            if want_dir {
                return Err(ENOTDIR);
            }
            if (flags & O_CREAT) != 0 && (flags & O_EXCL) != 0 {
                return Err(EEXIST);
            }
            let truncate = writable && (flags & O_TRUNC) != 0;
            let data = if truncate {
                Vec::new()
            } else {
                fat32::read_file(&ent, MAX_VFS_FILE_SIZE).map_err(|_| EIO)?
            };
            let append = (flags & O_APPEND) != 0;
            let pos = if append { data.len() } else { 0 };
            Ok(Arc::new(Mutex::new(OpenFile {
                kind: OpenFileKind::Regular {
                    dir_cluster: parent,
                    filename: ent.name,
                    data,
                    pos,
                    readable,
                    writable,
                    append,
                    dirty: truncate,
                },
            })))
        }
        None => {
            if want_dir || (flags & O_CREAT) == 0 || !writable {
                return Err(ENOENT);
            }
            // Cria o arquivo imediatamente no FAT32 para garantir validade do nome 8.3 e espaco
            let saved_name = fat32::save_file_exact(parent, name, &[]).map_err(|_| ENOSPC)?;
            let (uid, gid) = crate::sched::current_uid_gid();
            crate::fs::acl::set_metadata(&components_to_unix(&comps), uid, gid, create_mode & !crate::sched::current_umask() & 0o777).map_err(|_| EIO)?;
            Ok(Arc::new(Mutex::new(OpenFile {
                kind: OpenFileKind::Regular {
                    dir_cluster: parent,
                    filename: saved_name,
                    data: Vec::new(),
                    pos: 0,
                    readable,
                    writable: true,
                    append: (flags & O_APPEND) != 0,
                    dirty: false,
                },
            })))
        }
    }
}

pub fn poll_read(handle: &FileHandle, dst: &mut [u8]) -> ReadPoll {
    let mut file = handle.lock();
    match &mut file.kind {
        OpenFileKind::ConsoleIn => ReadPoll::Ready(0), // Sem TTY interativo em Ring 3 ainda => EOF
        OpenFileKind::ConsoleOut => ReadPoll::ConsoleOutErr,
        OpenFileKind::DevNull => ReadPoll::Ready(0),
        OpenFileKind::DevZero => {
            dst.fill(0);
            ReadPoll::Ready(dst.len())
        }
        OpenFileKind::FramebufferDev { .. } => {
            dst.fill(0);
            ReadPoll::Ready(dst.len())
        }
        OpenFileKind::InputEvent0 => {
            if dst.len() < 24 {
                return ReadPoll::Ready(0);
            }
            if let Some(slot) = crate::sched::current_win_slot() {
                if let Some(crate::gui::app_host::AppEvent::KeyChar(ch)) = crate::gui::app_host::pop_event(slot) {
                    // Converte ASCII para Linux KEY_* code padrao (linux/input-event-codes.h)
                    let code: u16 = match ch {
                        b'w' | b'W' => 17, // KEY_W
                        b'a' | b'A' => 30, // KEY_A
                        b's' | b'S' => 31, // KEY_S
                        b'd' | b'D' => 32, // KEY_D
                        b' ' => 57,        // KEY_SPACE
                        27 => 1,           // KEY_ESC
                        _ => ch as u16,
                    };
                    let mut ev = [0u8; 24];
                    let secs = crate::arch::idt::uptime_seconds();
                    ev[0..8].copy_from_slice(&secs.to_le_bytes());
                    ev[16..18].copy_from_slice(&1u16.to_le_bytes()); // EV_KEY
                    ev[18..20].copy_from_slice(&code.to_le_bytes());
                    ev[20..24].copy_from_slice(&1i32.to_le_bytes()); // value = press
                    dst[..24].copy_from_slice(&ev);
                    return ReadPoll::Ready(24);
                }
            }
            ReadPoll::Ready(0)
        }
        OpenFileKind::Regular { data, pos, readable, .. } => {
            if !*readable {
                return ReadPoll::ConsoleOutErr;
            }
            if *pos >= data.len() || dst.is_empty() {
                return ReadPoll::Ready(0);
            }
            let avail = (data.len() - *pos).min(dst.len());
            dst[..avail].copy_from_slice(&data[*pos..*pos + avail]);
            *pos += avail;
            ReadPoll::Ready(avail)
        }
        OpenFileKind::Directory { .. } => ReadPoll::ConsoleOutErr,
        OpenFileKind::PipeRead(pipe) | OpenFileKind::SocketPair { rx: pipe, .. } => {
            if dst.is_empty() {
                return ReadPoll::Ready(0);
            }
            let mut p = pipe.lock();
            if !p.buf.is_empty() {
                let n = p.buf.len().min(dst.len());
                let (first, second) = p.buf.as_slices();
                let split = n.min(first.len());
                dst[..split].copy_from_slice(&first[..split]);
                dst[split..n].copy_from_slice(&second[..n - split]);
                p.buf.drain(..n);
                ReadPoll::Ready(n)
            } else if p.writers == 0 {
                ReadPoll::Ready(0) // EOF!
            } else {
                ReadPoll::WouldBlock
            }
        }
        OpenFileKind::PipeWrite(_) => ReadPoll::ConsoleOutErr,
        OpenFileKind::MemFd { data, pos, .. } => {
            if *pos >= data.len() || dst.is_empty() {
                return ReadPoll::Ready(0);
            }
            let avail = (data.len() - *pos).min(dst.len());
            dst[..avail].copy_from_slice(&data[*pos..*pos + avail]);
            *pos += avail;
            ReadPoll::Ready(avail)
        }
        OpenFileKind::PosixTcpSocket { sock_id } => {
            let Some(sid) = *sock_id else { return ReadPoll::Ready(0); };
            match crate::net::socket::recv_nonblock(sid, dst) {
                Ok(Some(n)) => ReadPoll::Ready(n),
                Ok(None) => ReadPoll::WouldBlock,
                Err(_) => ReadPoll::Ready(0),
            }
        }
        OpenFileKind::PosixUdpSocket { rx_buf, .. } => {
            if rx_buf.is_empty() {
                return ReadPoll::WouldBlock;
            }
            let n = rx_buf.len().min(dst.len());
            for slot in &mut dst[..n] {
                *slot = rx_buf.pop_front().unwrap_or(0);
            }
            ReadPoll::Ready(n)
        }
        OpenFileKind::UnixSocket { wl_client, .. } => {
            if let Some(cid) = *wl_client {
                let n = crate::gui::wayland::client_read(cid, dst);
                if n == 0 && !dst.is_empty() { ReadPoll::WouldBlock } else { ReadPoll::Ready(n) }
            } else {
                ReadPoll::Ready(0)
            }
        }
        OpenFileKind::EventFd { counter } => {
            if dst.len() < 8 { return ReadPoll::Ready(0); }
            let mut g = counter.lock();
            let v = *g;
            *g = 0;
            dst[..8].copy_from_slice(&v.to_le_bytes());
            ReadPoll::Ready(8)
        }
        OpenFileKind::Epoll { .. } | OpenFileKind::AudioDsp => ReadPoll::Ready(0),
        OpenFileKind::Ext2File { ino, size, pos, .. } => {
            if *pos >= *size || dst.is_empty() {
                return ReadPoll::Ready(0);
            }
            match crate::fs::ext2::read_range(*ino, *pos, dst) {
                Ok(n) => {
                    *pos += n;
                    ReadPoll::Ready(n)
                }
                Err(()) => ReadPoll::IoError,
            }
        }
    }
}

pub fn poll_write(handle: &FileHandle, src: &[u8]) -> WritePoll {
    let mut file = handle.lock();
    match &mut file.kind {
        OpenFileKind::ConsoleOut => WritePoll::ConsoleOut,
        OpenFileKind::ConsoleIn => WritePoll::NotWritable,
        OpenFileKind::DevNull | OpenFileKind::DevZero | OpenFileKind::InputEvent0 => WritePoll::Ready(src.len()),
        OpenFileKind::FramebufferDev { pos } => {
            let slot = match crate::sched::current_win_slot() {
                Some(s) => s,
                None => {
                    let pid = crate::sched::current_pid();
                    if let Some(s) = crate::gui::app_host::create_window_for_pid(pid, false, "Linux /dev/fb0 (Ring 3)", 320, 200) {
                        crate::sched::with_current_mut(|p| p.win_slot = Some(s));
                        s
                    } else {
                        return WritePoll::Ready(src.len());
                    }
                }
            };
            crate::gui::app_host::write_fb0_bytes(slot, *pos, src);
            *pos = (*pos + src.len()).min(320 * 200 * 4);
            WritePoll::Ready(src.len())
        }
        OpenFileKind::Regular {
            data,
            pos,
            writable,
            append,
            dirty,
            ..
        } => {
            if !*writable {
                return WritePoll::NotWritable;
            }
            if src.is_empty() {
                return WritePoll::Ready(0);
            }
            if *append {
                *pos = data.len();
            }
            let end = (*pos).saturating_add(src.len()).min(MAX_VFS_FILE_SIZE);
            if end <= *pos {
                return WritePoll::Ready(0);
            }
            let write_len = end - *pos;
            if end > data.len() {
                data.resize(end, 0);
            }
            data[*pos..end].copy_from_slice(&src[..write_len]);
            *pos = end;
            *dirty = true;
            WritePoll::Ready(write_len)
        }
        OpenFileKind::Directory { .. } => WritePoll::NotWritable,
        OpenFileKind::PipeWrite(pipe) | OpenFileKind::SocketPair { tx: pipe, .. } => {
            if src.is_empty() {
                return WritePoll::Ready(0);
            }
            let mut p = pipe.lock();
            if p.readers == 0 {
                return WritePoll::BrokenPipe;
            }
            let space = PIPE_CAPACITY.saturating_sub(p.buf.len());
            if space == 0 {
                return WritePoll::WouldBlock;
            }
            let n = space.min(src.len());
            p.buf.extend(src[..n].iter().copied());
            WritePoll::Ready(n)
        }
        OpenFileKind::PipeRead(_) => WritePoll::NotWritable,
        OpenFileKind::MemFd { data, size, pos, .. } => {
            let end = (*pos).saturating_add(src.len()).min(4 * 1024 * 1024);
            if end > data.len() { data.resize(end, 0); }
            let n = end.saturating_sub(*pos);
            if n > 0 { data[*pos..*pos + n].copy_from_slice(&src[..n]); }
            *pos += n;
            if *pos > *size { *size = *pos; }
            WritePoll::Ready(n)
        }
        OpenFileKind::PosixTcpSocket { sock_id } => {
            let Some(sid) = *sock_id else { return WritePoll::BrokenPipe; };
            match crate::net::socket::send(sid, src) {
                Ok(n) => WritePoll::Ready(n),
                Err(_) => WritePoll::BrokenPipe,
            }
        }
        OpenFileKind::PosixUdpSocket { peer_port, rx_buf, .. } => {
            if *peer_port == 53 {
                if let Some(reply) = build_dns_reply(src) {
                    rx_buf.extend(reply);
                }
            }
            WritePoll::Ready(src.len())
        }
        OpenFileKind::UnixSocket { wl_client, pending_fds, .. } => {
            if let Some(cid) = *wl_client {
                let n = crate::gui::wayland::client_write(cid, src, pending_fds);
                WritePoll::Ready(n)
            } else {
                WritePoll::BrokenPipe
            }
        }
        OpenFileKind::EventFd { counter } => {
            if src.len() < 8 { return WritePoll::Ready(0); }
            let add = u64::from_le_bytes([src[0], src[1], src[2], src[3], src[4], src[5], src[6], src[7]]);
            let mut g = counter.lock();
            *g = g.saturating_add(add);
            WritePoll::Ready(8)
        }
        OpenFileKind::AudioDsp => {
            crate::drivers::audio::play_pcm_bytes(src);
            WritePoll::Ready(src.len())
        }
        OpenFileKind::Epoll { .. } | OpenFileKind::Ext2File { .. } => WritePoll::NotWritable,
    }
}

pub fn lseek(handle: &FileHandle, offset: i64, whence: i32) -> Result<u64, i64> {
    let mut file = handle.lock();
    match &mut file.kind {
        OpenFileKind::Regular { data, pos, .. } => {
            let base: i64 = match whence {
                SEEK_SET => 0,
                SEEK_CUR => *pos as i64,
                SEEK_END => data.len() as i64,
                _ => return Err(EINVAL),
            };
            let next = base.checked_add(offset).ok_or(EINVAL)?;
            if next < 0 || (next as usize) > MAX_VFS_FILE_SIZE {
                return Err(EINVAL);
            }
            *pos = next as usize;
            Ok(*pos as u64)
        }
        OpenFileKind::Ext2File { size, pos, .. } => {
            let base: i64 = match whence {
                SEEK_SET => 0,
                SEEK_CUR => *pos as i64,
                SEEK_END => *size as i64,
                _ => return Err(EINVAL),
            };
            let next = base.checked_add(offset).ok_or(EINVAL)?;
            if next < 0 { return Err(EINVAL); }
            *pos = (next as usize).min(*size);
            Ok(*pos as u64)
        }
        OpenFileKind::FramebufferDev { pos } => {
            let fb_size: i64 = (320 * 200 * 4) as i64;
            let base: i64 = match whence {
                SEEK_SET => 0,
                SEEK_CUR => *pos as i64,
                SEEK_END => fb_size,
                _ => return Err(EINVAL),
            };
            let next = base.checked_add(offset).ok_or(EINVAL)?.clamp(0, fb_size);
            *pos = next as usize;
            Ok(*pos as u64)
        }
        OpenFileKind::SocketPair { .. } | OpenFileKind::PipeRead(_) | OpenFileKind::PipeWrite(_) | OpenFileKind::ConsoleIn | OpenFileKind::ConsoleOut => {
            Err(ESPIPE)
        }
        _ => Ok(0),
    }
}

pub fn fstat(handle: &FileHandle) -> VfsStat {
    let file = handle.lock();
    match &file.kind {
        OpenFileKind::Regular { dir_cluster, filename, data, .. } => {
            VfsStat {
                is_dir: false,
                is_dev: false,
                size: data.len() as u64,
                ino: regular_inode(*dir_cluster, filename),
                uid: 0, gid: 0, mode: 0o644,
            }
        }
        OpenFileKind::Directory { entries, .. } => VfsStat {
            is_dir: true,
            is_dev: false,
            size: (entries.len() * 32) as u64,
            ino: 2,
            uid: 0, gid: 0, mode: 0o755,
        },
        OpenFileKind::MemFd { size, .. } => VfsStat {
            is_dir: false,
            is_dev: false,
            size: *size as u64,
            ino: 8001,
            uid: 0, gid: 0, mode: 0o600,
        },
        OpenFileKind::Ext2File { ino, size, .. } => VfsStat {
            is_dir: false,
            is_dev: false,
            size: *size as u64,
            ino: *ino as u64,
            uid: 0, gid: 0, mode: 0o444,
        },
        _ => VfsStat {
            is_dir: false,
            is_dev: true,
            size: 0,
            ino: 1,
            uid: 0, gid: 0, mode: 0o666,
        },
    }
}

/// Serializa entradas de diretorio no formato `struct linux_dirent64` para `SYS_getdents64` (217):
/// `[d_ino: u64, d_off: i64, d_reclen: u16, d_type: u8, d_name: cstr\0, padding 8-byte]`
pub fn getdents64(handle: &FileHandle, max_len: usize) -> Result<Vec<u8>, i64> {
    let mut file = handle.lock();
    let OpenFileKind::Directory { entries, pos } = &mut file.kind else {
        return Err(ENOTDIR);
    };
    let mut out = Vec::new();
    while *pos < entries.len() {
        let e = &entries[*pos];
        let name_bytes = e.name.as_bytes();
        let raw_len = 19 + name_bytes.len() + 1;
        let reclen = (raw_len + 7) & !7;
        if out.len() + reclen > max_len {
            break;
        }
        let ino = (e.first_cluster as u64).max(2);
        let next_off = (*pos + 1) as i64;
        let dtype: u8 = if e.is_dir { 4 } else { 8 }; // DT_DIR=4, DT_REG=8

        out.extend_from_slice(&ino.to_le_bytes());
        out.extend_from_slice(&next_off.to_le_bytes());
        out.extend_from_slice(&(reclen as u16).to_le_bytes());
        out.push(dtype);
        out.extend_from_slice(name_bytes);
        out.push(0);
        while out.len() % 8 != 0 {
            out.push(0);
        }
        *pos += 1;
    }
    Ok(out)
}
