//! Yasmin Guard 1.0 — Unified Zero-Trust Security Coordinator.
//! Aggregates CPU mitigations, W^X policy, read-only system state, firewall profile,
//! process sandboxes (`pledge`/`unveil`), and immutable audit logging.

use alloc::format;
use alloc::string::String;

use crate::arch;
use crate::fs::vfs;
use crate::memory::vmm;
use crate::net::{self, FirewallProfile};
use crate::subsystems::{audit, pledge};

#[derive(Clone, Copy, Debug)]
pub struct GuardStatus {
    pub wp: bool,
    pub smep: bool,
    pub smap_cap: bool,
    pub nx: bool,
    pub system_read_only: bool,
    pub firewall_profile: FirewallProfile,
    pub firewall_blocked: u64,
    pub wx_violations: u64,
    pub audit_count: usize,
    pub sandboxed_pids: usize,
}

/// Returns a live consolidated snapshot of Yasmin Guard 1.0 security controls.
pub fn status() -> GuardStatus {
    let m = arch::cpu_mitigations();
    GuardStatus {
        wp: m.wp,
        smep: m.smep,
        smap_cap: m.smap_supported,
        nx: m.nx,
        system_read_only: vfs::is_system_read_only(),
        firewall_profile: net::firewall_profile(),
        firewall_blocked: net::firewall_blocked_count(),
        wx_violations: vmm::wx_violation_count(),
        audit_count: audit::count(),
        sandboxed_pids: pledge::snapshot().len(),
    }
}

/// Activates Emergency Lockdown: Strict firewall (inbound dropped), read-only `/YASMIN` & `/EFI`,
/// clears clipboard secrets, and persists both firewall rules and audit log to disk.
pub fn emergency_lockdown() {
    net::set_firewall_profile(FirewallProfile::Strict);
    let _ = net::save_firewall_rules_to_disk();
    vfs::set_system_read_only(true);
    crate::gui::clipboard::clear();
    audit::record("GUARD", crate::sched::current_pid(), "LOCKDOWN DE EMERGENCIA ativado");
    let _ = audit::flush_to_disk();
}

/// Cycles firewall security profile (`Home -> Public -> Strict -> Home`) and persists it.
pub fn cycle_firewall_profile() -> FirewallProfile {
    let next = match net::firewall_profile() {
        FirewallProfile::Home => FirewallProfile::Public,
        FirewallProfile::Public => FirewallProfile::Strict,
        FirewallProfile::Strict => FirewallProfile::Home,
    };
    net::set_firewall_profile(next);
    let _ = net::save_firewall_rules_to_disk();
    audit::record("GUARD", crate::sched::current_pid(), &format!("Perfil Firewall -> {:?}", next));
    next
}

pub fn format_summary_line() -> String {
    let s = status();
    let prof = match s.firewall_profile {
        FirewallProfile::Home => "Casa",
        FirewallProfile::Public => "Pública",
        FirewallProfile::Strict => "Estrita",
    };
    format!(
        "Guard 1.0 • Perfil: {} • RO:{} • WP:{} NX:{} • Sandboxes:{} • WX:{}",
        prof,
        if s.system_read_only { "ON" } else { "OFF" },
        if s.wp { "OK" } else { "NO" },
        if s.nx { "OK" } else { "NO" },
        s.sandboxed_pids,
        s.wx_violations
    )
}
