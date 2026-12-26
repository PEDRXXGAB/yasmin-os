//! Authenticated encryption for Yasmin Vault (`YVLT` v2).
//!
//! Uses only existing kernel dependencies (`pbkdf2`, `sha2`, `crate::rng`):
//! - Key derivation: PBKDF2-HMAC-SHA256 (120,000 rounds) -> 64 bytes (`enc_key` || `mac_key`)
//! - Stream encryption: domain-separated SHA-256 CTR keystream
//! - Authentication: Encrypt-then-MAC with HMAC-SHA256 and constant-time tag compare
//! - Memory hygiene: volatile wiping of derived keys on drop/return

use alloc::vec::Vec;
use pbkdf2::pbkdf2_hmac;
use sha2::{Digest, Sha256};

const MAGIC: [u8; 4] = *b"YVLT";
const VERSION: u8 = 2;
const PBKDF2_ROUNDS: u32 = 120_000;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 16;
const TAG_LEN: usize = 32;
const HEADER_LEN: usize = 4 + 1 + SALT_LEN + NONCE_LEN; // 37 bytes

/// Volatile wipe so the optimizer cannot elide clearing key material.
#[inline(never)]
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        unsafe { core::ptr::write_volatile(b, 0); }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// Constant-time equality comparison for MAC tags.
#[inline(never)]
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Minimal RFC 2104 HMAC-SHA256 using `sha2::Sha256`.
fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha256::digest(key);
        k_block[..32].copy_from_slice(&digest);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5Cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let out = outer.finalize();
    zeroize_bytes(&mut k_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);
    let mut tag = [0u8; 32];
    tag.copy_from_slice(&out);
    tag
}

/// XOR `data` in place with a domain-separated SHA-256 CTR keystream.
fn apply_keystream(enc_key: &[u8; 32], nonce: &[u8; NONCE_LEN], data: &mut [u8]) {
    let mut counter: u64 = 0;
    let mut off = 0usize;
    while off < data.len() {
        let mut h = Sha256::new();
        h.update(b"YVLT-CTR-v2");
        h.update(enc_key);
        h.update(nonce);
        h.update(counter.to_le_bytes());
        let mut block = h.finalize();
        let take = (data.len() - off).min(32);
        for i in 0..take {
            data[off + i] ^= block[i];
        }
        zeroize_bytes(&mut block);
        off += take;
        counter = counter.wrapping_add(1);
    }
}

/// Encrypt `plaintext` with `passphrase` into `MAGIC || VERSION || salt || nonce || ciphertext || tag`.
#[allow(dead_code)]
pub fn seal(passphrase: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, &'static str> {
    if passphrase.is_empty() {
        return Err("PASSPHRASE_EMPTY");
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    crate::rng::fill(&mut salt);
    crate::rng::fill(&mut nonce);

    let mut derived = [0u8; 64];
    pbkdf2_hmac::<Sha256>(passphrase, &salt, PBKDF2_ROUNDS, &mut derived);
    let mut enc_key = [0u8; 32];
    let mut mac_key = [0u8; 32];
    enc_key.copy_from_slice(&derived[..32]);
    mac_key.copy_from_slice(&derived[32..64]);
    zeroize_bytes(&mut derived);

    let mut out = Vec::with_capacity(HEADER_LEN + plaintext.len() + TAG_LEN);
    out.extend_from_slice(&MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(plaintext);

    apply_keystream(&enc_key, &nonce, &mut out[HEADER_LEN..]);
    let tag = hmac_sha256(&mac_key, &out);
    out.extend_from_slice(&tag);

    zeroize_bytes(&mut enc_key);
    zeroize_bytes(&mut mac_key);
    Ok(out)
}

/// Verify and decrypt a `YVLT` v2 blob produced by [`seal`].
#[allow(dead_code)]
pub fn open(passphrase: &[u8], blob: &[u8]) -> Result<Vec<u8>, &'static str> {
    if blob.len() < HEADER_LEN + TAG_LEN {
        return Err("VAULT_TRUNCATED");
    }
    if blob[..4] != MAGIC || blob[4] != VERSION {
        return Err("VAULT_BAD_HEADER");
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    salt.copy_from_slice(&blob[5..5 + SALT_LEN]);
    nonce.copy_from_slice(&blob[5 + SALT_LEN..HEADER_LEN]);

    let body = &blob[..blob.len() - TAG_LEN];
    let tag_in = &blob[blob.len() - TAG_LEN..];

    let mut derived = [0u8; 64];
    pbkdf2_hmac::<Sha256>(passphrase, &salt, PBKDF2_ROUNDS, &mut derived);
    let mut enc_key = [0u8; 32];
    let mut mac_key = [0u8; 32];
    enc_key.copy_from_slice(&derived[..32]);
    mac_key.copy_from_slice(&derived[32..64]);
    zeroize_bytes(&mut derived);

    let expected = hmac_sha256(&mac_key, body);
    zeroize_bytes(&mut mac_key);
    if !ct_eq(&expected, tag_in) {
        zeroize_bytes(&mut enc_key);
        return Err("VAULT_AUTH_FAILED");
    }

    let mut plaintext = body[HEADER_LEN..].to_vec();
    apply_keystream(&enc_key, &nonce, &mut plaintext);
    zeroize_bytes(&mut enc_key);
    Ok(plaintext)
}
