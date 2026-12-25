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
    pub const ALL: u32 = STDIO | RPATH | WPATH | CPATH | INET | PROC | GUI | EXEC;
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
    let rule = UnveilRule {
        prefix: String::from(prefix),
        read: perms.contains('r'),
        write: perms.contains('w'),
        exec: perms.contains('x'),
    };
    p.rules.push(rule);
    Ok(())
}

#[allow(dead_code)]
pub fn check_pledge(pid: u64, required: u32) -> bool {
    let list = POLICIES.lock();
    match list.iter().find(|p| p.pid == pid) {
        Some(p) => (p.promises & required) == required,
        None => true,
    }
}

#[allow(dead_code)]
pub fn check_unveil(pid: u64, path: &str, want_write: bool) -> bool {
    let list = POLICIES.lock();
    let Some(p) = list.iter().find(|p| p.pid == pid) else {
        return true;
    };
    if p.rules.is_empty() {
        return !p.locked;
    }
    p.rules.iter().any(|r| {
        path.starts_with(r.prefix.as_str()) && if want_write { r.write } else { r.read }
    })
}

pub fn clear_pid(pid: u64) {
    POLICIES.lock().retain(|p| p.pid != pid);
}

pub fn snapshot() -> Vec<ProcessPolicy> {
    POLICIES.lock().clone()
}
