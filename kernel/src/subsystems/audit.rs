//! Immutable circular security audit log and package integrity helpers.

use alloc::{collections::VecDeque, string::String, vec::Vec};
use sha2::{Digest, Sha256};
use spin::Mutex;

const MAX_AUDIT_EVENTS: usize = 64;

#[derive(Clone)]
pub struct AuditEvent {
    pub tick: u64,
    pub pid: u64,
    pub category: &'static str,
    pub detail: String,
}

static AUDIT_LOG: Mutex<VecDeque<AuditEvent>> = Mutex::new(VecDeque::new());

/// Record a security-relevant event in the bounded circular audit ring.
pub fn record(category: &'static str, pid: u64, detail: &str) {
    let mut log = AUDIT_LOG.lock();
    if log.len() >= MAX_AUDIT_EVENTS {
        log.pop_front();
    }
    let truncated = if detail.len() > 96 { &detail[..96] } else { detail };
    log.push_back(AuditEvent {
        tick: crate::arch::idt::ticks(),
        pid,
        category,
        detail: String::from(truncated),
    });
}

/// Return up to `max` most recent audit events (newest first).
#[allow(dead_code)]
pub fn recent(max: usize) -> Vec<AuditEvent> {
    AUDIT_LOG.lock().iter().rev().take(max).cloned().collect()
}

/// Total events currently buffered in the audit ring.
#[allow(dead_code)]
pub fn count() -> usize {
    AUDIT_LOG.lock().len()
}

/// Constant-time SHA-256 hex digest verification for OTA images and packages.
#[allow(dead_code)]
pub fn verify_sha256_hex(bytes: &[u8], expected_hex: &str) -> bool {
    let exp = expected_hex.trim();
    if exp.len() != 64 {
        record("INTEGRITY", 0, "Digest SHA-256 com tamanho invalido");
        return false;
    }
    let digest = Sha256::digest(bytes);
    let mut expected = [0u8; 32];
    for i in 0..32 {
        let Ok(v) = u8::from_str_radix(&exp[i * 2..i * 2 + 2], 16) else {
            record("INTEGRITY", 0, "Digest SHA-256 malformado");
            return false;
        };
        expected[i] = v;
    }
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= digest[i] ^ expected[i];
    }
    let ok = diff == 0;
    if !ok {
        record("INTEGRITY", 0, "Falha de verificacao SHA-256");
    }
    ok
}
