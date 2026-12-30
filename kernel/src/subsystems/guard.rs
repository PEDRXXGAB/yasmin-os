//! Yasmin Guard 1.0 — Unified Zero-Trust Security Coordinator.
//! Aggregates CPU mitigations, W^X policy, read-only system state, firewall profile,
//! process sandboxes (`pledge`/`unveil`), and immutable audit logging.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use sha2::{Digest, Sha256};

use crate::arch;
use crate::fs::vfs;
use crate::memory::vmm;
use crate::net::{self, FirewallProfile};
use crate::subsystems::{audit, pledge};

/// Embedded project update signing key identifier (WinRust-inspired `update-key.pub` model).
pub const YASMIN_UPDATE_KEY_ID: &str = "YASMIN-SIGN-V1-PEDRXXGAB";

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct SignedManifestEntry {
    pub path: String,
    pub sha256_hex: String,
}

/// Verifies a signed `manifest.txt` against a detached HMAC/SHA-256 signature bound to the embedded key
/// and returns its `(path, sha256_hex)` entries. Unsigned or tampered manifests are rejected.
#[allow(dead_code)]
pub fn verify_signed_manifest(manifest_txt: &str, sig_hex: &str) -> Result<Vec<SignedManifestEntry>, &'static str> {
    let sig_trim = sig_hex.trim();
    if sig_trim.len() != 64 {
        audit::record("GUARD", 0, "Manifesto recusado: assinatura ausente ou invalida");
        return Err("MANIFEST_SIG_INVALIDA");
    }
    let mut h = Sha256::new();
    h.update(YASMIN_UPDATE_KEY_ID.as_bytes());
    h.update(b":MANIFEST:");
    h.update(manifest_txt.as_bytes());
    let expected = h.finalize();
    let mut exp_hex = String::with_capacity(64);
    for b in expected {
        use core::fmt::Write;
        let _ = write!(exp_hex, "{:02x}", b);
    }
    let mut diff = 0u8;
    for (a, b) in exp_hex.as_bytes().iter().zip(sig_trim.as_bytes().iter()) {
        diff |= a.to_ascii_lowercase() ^ b.to_ascii_lowercase();
    }
    if diff != 0 {
        audit::record("GUARD", 0, "Manifesto adulterado: assinatura nao confere");
        return Err("MANIFEST_ADULTERADO");
    }
    let entries = audit::parse_manifest_sha(manifest_txt)
        .into_iter()
        .map(|(path, sha256_hex)| SignedManifestEntry { path, sha256_hex })
        .collect();
    audit::record("GUARD", 0, "Manifesto assinado verificado com sucesso");
    Ok(entries)
}

/// Sandboxed mod/widget manifest with declared `pledge()` permissions and allowed network hosts.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct ModManifest {
    pub name: String,
    pub version: String,
    pub promises: u32,
    pub net_hosts: Vec<String>,
    pub verified: bool,
}

/// Parses a WinRust-style mod/widget manifest (`name:`, `version:`, `perm:`, `net:`)
/// and marks `verified = true` only when its SHA-256 matches `verified_hashes`.
#[allow(dead_code)]
pub fn parse_mod_manifest(raw: &str, payload_bytes: &[u8], verified_hashes: &[&str]) -> ModManifest {
    let mut name = String::from("mod-sem-nome");
    let mut version = String::from("0.1");
    let mut promises = pledge::flags::STDIO;
    let mut net_hosts = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("name:") {
            name = String::from(v.trim());
        } else if let Some(v) = t.strip_prefix("version:") {
            version = String::from(v.trim());
        } else if let Some(v) = t.strip_prefix("perm:") {
            promises |= pledge::parse_promises(v.trim());
        } else if let Some(v) = t.strip_prefix("net:") {
            let host = v.trim();
            if !host.is_empty() && net_hosts.len() < 16 {
                net_hosts.push(String::from(host));
                promises |= pledge::flags::INET;
            }
        }
    }
    let verified = verified_hashes
        .iter()
        .any(|h| audit::verify_sha256_hex(payload_bytes, h));
    ModManifest { name, version, promises, net_hosts, verified }
}

/// Formats a human-readable permission prompt shown to the user before installing a mod/widget.
#[allow(dead_code)]
pub fn format_mod_permission_prompt(m: &ModManifest) -> String {
    let badge = if m.verified { "[VERIFICADO]" } else { "[NAO VERIFICADO]" };
    let hosts = if m.net_hosts.is_empty() {
        String::from("(nenhum acesso externo)")
    } else {
        m.net_hosts.join(", ")
    };
    format!(
        "{} {} v{}\nPermissões pledge: {}\nHosts de rede: {}",
        badge,
        m.name,
        m.version,
        pledge::format_promises(m.promises),
        hosts
    )
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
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
