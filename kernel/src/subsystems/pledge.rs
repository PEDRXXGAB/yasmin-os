//! SerenityOS-inspired `pledge()` and `unveil()` process sandboxing primitives.
//! Allows Ring 3 processes (or shell tools) to irreversibly drop capabilities
//! and restrict visible filesystem paths.

use alloc::{string::String, vec::Vec};
use spin::Mutex;

pub mod flags {
    pub const STDIO: u32 = 1 << 0;
    pub const RPATH: u32 = 1 << 1;
    pub const WPATH: u32 = 1 << 2;
    pub const CPATH: u32 = 1 << 3;
    pub const INET: u32 = 1 << 4;
    pub const PROC: u32 = 1 << 5;
    pub const GUI: u32 = 1 << 6;
    pub const EXEC: u32 = 1 << 7;
    pub const DEVICE: u32 = 1 << 8;
    pub const SERVICE: u32 = 1 << 9;
    pub const ALL: u32 = STDIO | RPATH | WPATH | CPATH | INET | PROC | GUI | EXEC | DEVICE | SERVICE;
}

#[derive(Clone)]
pub struct UnveilRule {
    pub prefix: String,
    pub read: bool,
    pub write: bool,
    pub exec: bool,
}

#[derive(Clone)]
pub struct ProcessPolicy {
    pub pid: u64,
    pub promises: u32,
    pub locked: bool,
    pub rules: Vec<UnveilRule>,
}

static POLICIES: Mutex<Vec<ProcessPolicy>> = Mutex::new(Vec::new());

/// Parse a space-separated SerenityOS-style promises string into a bitmask.
pub fn parse_promises(raw: &str) -> u32 {
    let mut mask = 0u32;
    for tok in raw.split_whitespace() {
        mask |= match tok {
            "stdio" => flags::STDIO,
            "rpath" => flags::RPATH,
            "wpath" => flags::WPATH,
            "cpath" => flags::CPATH,
            "inet" => flags::INET,
            "proc" => flags::PROC,
            "gui" => flags::GUI,
            "exec" => flags::EXEC,
            "device" | "dev" => flags::DEVICE,
            "service" => flags::SERVICE,
            _ => 0,
        };
    }
    mask
}

/// Format a promises bitmask as a human-readable string.
pub fn format_promises(mask: u32) -> String {
    let mut out = String::new();
    for (bit, name) in [
        (flags::STDIO, "stdio"),
        (flags::RPATH, "rpath"),
        (flags::WPATH, "wpath"),
        (flags::CPATH, "cpath"),
        (flags::INET, "inet"),
        (flags::PROC, "proc"),
        (flags::GUI, "gui"),
        (flags::EXEC, "exec"),
        (flags::DEVICE, "device"),
        (flags::SERVICE, "service"),
    ] {
        if mask & bit != 0 {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(name);
        }
    }
    if out.is_empty() {
        out.push_str("(nenhuma)");
    }
    out
}

/// Irreversibly restrict `pid` to a subset of its current promises.
pub fn pledge(pid: u64, new_promises: u32) -> Result<u32, &'static str> {
    let mut list = POLICIES.lock();
    if let Some(p) = list.iter_mut().find(|p| p.pid == pid) {
        if (new_promises & !p.promises) != 0 {
            return Err("EPERM: tentativa de elevar promessas pledge()");
        }
        p.promises &= new_promises;
        return Ok(p.promises);
    }
    let clamped = new_promises & flags::ALL;
    list.push(ProcessPolicy {
        pid,
        promises: clamped,
        locked: false,
        rules: Vec::new(),
    });
    Ok(clamped)
}

/// Add a path visibility rule for `pid` (if `path` is empty, locks further unveil calls).
pub fn unveil(pid: u64, prefix: &str, perms: &str) -> Result<(), &'static str> {
    let mut list = POLICIES.lock();
    let p = if let Some(existing) = list.iter_mut().find(|p| p.pid == pid) {
        existing
    } else {
        list.push(ProcessPolicy {
            pid,
            promises: flags::ALL,
            locked: false,
            rules: Vec::new(),
        });
        list.last_mut().ok_or("ENOMEM")?
    };
    if p.locked {
        return Err("EPERM: unveil() ja esta bloqueado para este PID");
    }
    if prefix.is_empty() {
        p.locked = true;
        return Ok(());
    }
    if !prefix.starts_with('/') || prefix.len() > 4096 { return Err("EINVAL: unveil() exige caminho absoluto valido"); }
    if perms.chars().any(|c| !matches!(c, 'r' | 'w' | 'x')) { return Err("EINVAL: permissão unveil inválida"); }
    if p.rules.len() >= 128 { return Err("ENOSPC: limite de regras unveil atingido"); }
    let normalized = prefix.replace('\\', "/").to_ascii_uppercase();
    let rule = UnveilRule {
        prefix: normalized,
        read: perms.contains('r'),
        write: perms.contains('w'),
        exec: perms.contains('x'),
    };
    p.rules.push(rule);
    Ok(())
}

static PENDING_SANDBOX_ALERT: Mutex<Option<(u64, String)>> = Mutex::new(None);

/// Take any pending sandbox denial alert for display as a GUI toast or prompt.
#[allow(dead_code)]
pub fn take_sandbox_alert() -> Option<(u64, String)> {
    PENDING_SANDBOX_ALERT.try_lock().and_then(|mut s| s.take())
}

/// Check `pledge()` capability and emit an audit event + alert if denied.
#[allow(dead_code)]
pub fn check_pledge_with_audit(pid: u64, required: u32, action: &str) -> bool {
    if check_pledge(pid, required) {
        return true;
    }
    let detail = alloc::format!("pledge negou '{}' (req={})", action, format_promises(required));
    crate::subsystems::audit::record("PLEDGE", pid, &detail);
    if (required & (flags::INET | flags::DEVICE | flags::WPATH | flags::CPATH | flags::EXEC)) != 0 {
        if let Some(mut slot) = PENDING_SANDBOX_ALERT.try_lock() {
            *slot = Some((pid, detail));
        }
    }
    false
}

/// Applies sensible default `pledge()`/`unveil()` sandboxes for built-in network/server apps.
#[allow(dead_code)]
pub fn apply_default_app_sandbox(pid: u64, app_name: &str) {
    let up = app_name.to_ascii_uppercase();
    if up.contains("HTTPD") || up.contains("FTPD") || up.contains("TELNETD") {
        let _ = pledge(pid, flags::STDIO | flags::RPATH | flags::INET);
        let _ = unveil(pid, "/WWW", "r");
        let _ = unveil(pid, "/PUBLIC", "r");
        let _ = unveil(pid, "", "");
    } else if up.contains("BROWSER") {
        let _ = pledge(pid, flags::STDIO | flags::RPATH | flags::WPATH | flags::CPATH | flags::INET | flags::GUI);
    }
}

pub fn check_pledge(pid: u64, required: u32) -> bool {
    let list = POLICIES.lock();
    match list.iter().find(|p| p.pid == pid) {
        Some(p) => (p.promises & required) == required,
        None => true,
    }
}

pub fn check_unveil(pid: u64, path: &str, want_write: bool) -> bool {
    let list = POLICIES.lock();
    let Some(p) = list.iter().find(|p| p.pid == pid) else {
        return true;
    };
    if p.rules.is_empty() {
        return !p.locked;
    }
    p.rules.iter().any(|r| {
        let prefix = r.prefix.trim_end_matches('/');
        let within = prefix.is_empty() || path.eq_ignore_ascii_case(prefix)
            || (path.len() > prefix.len()
                && path.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix))
                && path.as_bytes().get(prefix.len()) == Some(&b'/'));
        within && if want_write { r.write } else { r.read }
    })
}

pub fn check_unveil_exec(pid: u64, path: &str) -> bool {
    let list = POLICIES.lock();
    let Some(p) = list.iter().find(|p| p.pid == pid) else { return true; };
    if p.rules.is_empty() { return !p.locked; }
    p.rules.iter().any(|r| {
        let prefix = r.prefix.trim_end_matches('/');
        let within = path.eq_ignore_ascii_case(prefix)
            || (path.len() > prefix.len()
                && path.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix))
                && path.as_bytes().get(prefix.len()) == Some(&b'/'));
        within && r.exec
    })
}

/// Inherit restrictions when a process creates a child. Capabilities only decrease.
pub fn inherit(parent: u64, child: u64) {
    if parent == child { return; }
    let mut list = POLICIES.lock();
    if list.iter().any(|p| p.pid == child) { return; }
    if let Some(mut policy) = list.iter().find(|p| p.pid == parent).cloned() {
        policy.pid = child;
        list.push(policy);
    }
}

pub fn clear_pid(pid: u64) {
    POLICIES.lock().retain(|p| p.pid != pid);
}

pub fn snapshot() -> Vec<ProcessPolicy> {
    POLICIES.lock().clone()
}
