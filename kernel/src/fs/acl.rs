//! Persistent VFS ownership, mode bits, and named user/group ACL records.

use alloc::{format, string::String, vec::Vec};
use spin::Mutex;

#[derive(Clone)]
struct NamedAcl { user: bool, id: u32, bits: u8 }

#[derive(Clone)]
struct Metadata { path: String, uid: u32, gid: u32, mode: u16, named: Vec<NamedAcl> }

static META: Mutex<Vec<Metadata>> = Mutex::new(Vec::new());
static USER_QUOTAS: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());

/// Assigns a disk quota (bytes) to `uid` (`0` removes the quota limit).
#[allow(dead_code)]
pub fn set_user_quota(uid: u32, max_bytes: u64) {
    let mut quotas = USER_QUOTAS.lock();
    if max_bytes == 0 {
        quotas.retain(|&(u, _)| u != uid);
        return;
    }
    if let Some((_, limit)) = quotas.iter_mut().find(|(u, _)| *u == uid) {
        *limit = max_bytes;
    } else if quotas.len() < 64 {
        quotas.push((uid, max_bytes));
    }
}

/// Returns the configured disk quota in bytes for `uid`, if any.
#[allow(dead_code)]
pub fn user_quota_bytes(uid: u32) -> Option<u64> {
    USER_QUOTAS.lock().iter().find(|(u, _)| *u == uid).map(|(_, q)| *q)
}

/// Returns `true` if adding `add_bytes` to `current_used` stays within `uid`'s quota.
#[allow(dead_code)]
pub fn check_user_quota(uid: u32, current_used: u64, add_bytes: u64) -> bool {
    if uid == 0 {
        return true;
    }
    let Some(limit) = user_quota_bytes(uid) else { return true; };
    current_used.saturating_add(add_bytes) <= limit
}

fn same_path(a: &str, b: &str) -> bool { a.eq_ignore_ascii_case(b) }

pub fn load() {
    let Ok(dir) = super::fat32::directory("C:/YASMIN") else { return; };
    let Some(entry) = super::fat32::find_entry(dir, "ACL.DB") else { return; };
    let Ok(bytes) = super::fat32::read_complete(&entry, 1024 * 1024) else { return; };
    let Ok(text) = core::str::from_utf8(&bytes) else { return; };
    let mut loaded: Vec<Metadata> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('|').collect();
        if f.len() == 5 && f[0] == "M" {
            let (Ok(uid), Ok(gid), Ok(mode)) = (f[2].parse(), f[3].parse(), u16::from_str_radix(f[4], 8)) else { continue; };
            if f[1].is_empty() || f[1].contains('\r') || f[1].contains('\n') { continue; }
            loaded.push(Metadata { path: String::from(f[1]), uid, gid, mode: mode & 0o777, named: Vec::new() });
        } else if f.len() == 5 && f[0] == "A" {
            let (Ok(id), Ok(bits)) = (f[3].parse(), u8::from_str_radix(f[4], 8)) else { continue; };
            if let Some(m) = loaded.iter_mut().find(|m| same_path(&m.path, f[1])) {
                m.named.push(NamedAcl { user: f[2] == "u", id, bits: bits & 7 });
            }
        }
    }
    *META.lock() = loaded;
}

fn persist() -> Result<(), &'static str> {
    let snapshot = META.lock().clone();
    let mut out = String::new();
    for m in snapshot {
        out.push_str(&format!("M|{}|{}|{}|{:o}\n", m.path, m.uid, m.gid, m.mode));
        for a in m.named {
            out.push_str(&format!("A|{}|{}|{}|{:o}\n", m.path, if a.user { "u" } else { "g" }, a.id, a.bits));
        }
    }
    let dir = super::fat32::directory("C:/YASMIN").map_err(|_| "ACL_DB_DIRECTORY")?;
    super::fat32::save_file_exact(dir, "ACL.DB", out.as_bytes()).map(|_| ()).map_err(|_| "ACL_DB_WRITE")
}

pub fn check(path: &str, uid: u32, gid: u32, requested: u8, is_dir: bool) -> bool {
    if uid == 0 { return true; }
    let meta = META.lock().iter().find(|m| same_path(&m.path, path)).cloned();
    let Some(m) = meta else {
        let (owner, group, mode) = metadata(path, is_dir, uid, gid);
        let bits = if uid == owner { (mode >> 6) as u8 }
            else if gid == group { (mode >> 3) as u8 }
            else { mode as u8 };
        return bits & requested == requested;
    };
    if uid == m.uid { return ((m.mode >> 6) as u8 & requested) == requested; }
    if let Some(a) = m.named.iter().find(|a| a.user && a.id == uid) {
        return a.bits & requested == requested;
    }
    let group_match = gid == m.gid || m.named.iter().any(|a| !a.user && a.id == gid);
    if group_match {
        let mut group_bits = if gid == m.gid { ((m.mode >> 3) & 7) as u8 } else { 0 };
        for a in m.named.iter().filter(|a| !a.user && a.id == gid) { group_bits |= a.bits; }
        return group_bits & requested == requested;
    }
    (m.mode as u8 & requested) == requested
}

pub fn set_metadata(path: &str, uid: u32, gid: u32, mode: u16) -> Result<(), &'static str> {
    if path.is_empty() || path.contains('|') || path.contains('\r') || path.contains('\n') { return Err("ACL_PATH_INVALID"); }
    let mut list = META.lock();
    if let Some(m) = list.iter_mut().find(|m| same_path(&m.path, path)) {
        m.uid = uid; m.gid = gid; m.mode = mode & 0o777; m.named.clear();
    } else {
        if list.len() >= 4096 { return Err("ACL_TABLE_FULL"); }
        list.push(Metadata { path: String::from(path), uid, gid, mode: mode & 0o777, named: Vec::new() });
    }
    drop(list);
    persist()
}

pub fn metadata(path: &str, is_dir: bool, uid: u32, gid: u32) -> (u32, u32, u16) {
    if let Some(m) = META.lock().iter().find(|m| same_path(&m.path, path)) {
        return (m.uid, m.gid, m.mode);
    }
    let user_space = path.eq_ignore_ascii_case("/HOME") || path.starts_with("/HOME/")
        || path.eq_ignore_ascii_case("/USERS") || path.starts_with("/USERS/")
        || path.eq_ignore_ascii_case("/TMP") || path.starts_with("/TMP/")
        || path.eq_ignore_ascii_case("/VAR/TMP") || path.starts_with("/VAR/TMP/")
        || path.eq_ignore_ascii_case("/DEV/SHM") || path.starts_with("/DEV/SHM/");
    if path.eq_ignore_ascii_case("/TMP") || path.eq_ignore_ascii_case("/VAR/TMP") || path.eq_ignore_ascii_case("/DEV/SHM") {
        (0, 0, 0o1777)
    } else if user_space {
        // Strict 0700 / 0600 isolation for per-user HOME/USERS directories.
        let is_root_dir = path.eq_ignore_ascii_case("/HOME") || path.eq_ignore_ascii_case("/USERS");
        if is_root_dir {
            (0, 0, 0o755)
        } else {
            (uid, gid, if is_dir { 0o700 } else { 0o600 })
        }
    } else {
        (0, 0, if is_dir { 0o755 } else { 0o644 })
    }
}

pub fn sticky_allows(parent: &str, target: &str, uid: u32) -> bool {
    let (owner, _, mode) = metadata(parent, true, uid, 1000);
    if mode & 0o1000 == 0 || uid == 0 || uid == owner { return true; }
    metadata(target, false, uid, 1000).0 == uid
}

pub fn update_mode(path: &str, actor_uid: u32, mode: u16, is_dir: bool) -> Result<(), &'static str> {
    let (uid, gid, _) = metadata(path, is_dir, actor_uid, 1000);
    if actor_uid != 0 && actor_uid != uid { return Err("ACL_PERMISSION_DENIED"); }
    let mut list = META.lock();
    if let Some(m) = list.iter_mut().find(|m| same_path(&m.path, path)) { m.mode = mode & 0o777; }
    else { list.push(Metadata { path: String::from(path), uid, gid, mode: mode & 0o777, named: Vec::new() }); }
    drop(list);
    persist()
}

pub fn update_owner(path: &str, actor_uid: u32, uid: u32, gid: u32, is_dir: bool) -> Result<(), &'static str> {
    if actor_uid != 0 { return Err("ACL_PERMISSION_DENIED"); }
    let (_, _, mode) = metadata(path, is_dir, 0, 0);
    set_metadata(path, uid, gid, mode)
}

pub fn remove(path: &str) {
    META.lock().retain(|m| !same_path(&m.path, path));
    let _ = persist();
}

pub fn rename(from: &str, to: &str) -> Result<(), &'static str> {
    let mut list = META.lock();
    if let Some(index) = list.iter().position(|m| same_path(&m.path, from)) {
        list.retain(|m| !same_path(&m.path, to));
        if let Some(m) = list.iter_mut().find(|m| same_path(&m.path, from)) {
            m.path = String::from(to);
        }
        let _ = index;
    }
    drop(list);
    persist()
}

pub fn set_named_acl(path: &str, actor_uid: u32, user: bool, id: u32, bits: u8) -> Result<(), &'static str> {
    if path.is_empty() || path.contains('|') || path.contains('\r') || path.contains('\n') { return Err("ACL_PATH_INVALID"); }
    let mut list = META.lock();
    let Some(m) = list.iter_mut().find(|m| same_path(&m.path, path)) else { return Err("ACL_NOT_FOUND"); };
    if actor_uid != 0 && actor_uid != m.uid { return Err("ACL_PERMISSION_DENIED"); }
    if let Some(a) = m.named.iter_mut().find(|a| a.user == user && a.id == id) {
        a.bits = bits & 7;
    } else {
        if m.named.len() >= 64 { return Err("ACL_LIMIT"); }
        m.named.push(NamedAcl { user, id, bits: bits & 7 });
    }
    drop(list);
    persist()
}
