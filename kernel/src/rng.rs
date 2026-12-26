//! Gerador de números aleatórios criptograficamente seguro (CSPRNG) do kernel.
//!
//! Construção: Hash-DRBG simplificado sobre SHA-256.
//!   - Semente inicial: RDSEED/RDRAND (quando a CPU anuncia via CPUID) + jitter de RDTSC.
//!   - Cada bloco de saída = SHA-256(chave || contador).
//!   - Após cada pedido a chave é substituída (backtracking resistance) e,
//!     periodicamente, re-semeada com entropia nova de hardware.
//!
//! Sem RDRAND/RDSEED (CPUs muito antigas / alguns emuladores) caímos para
//! jitter de RDTSC coletado em vários pontos — mais fraco, e por isso logado.

use core::sync::atomic::{AtomicBool, Ordering};
use rand_core::{CryptoRng, RngCore};
use sha2::{Digest, Sha256};
use spin::Mutex;

use crate::arch::cpu_meter;

const RESEED_INTERVAL: u64 = 1 << 16; // blocos de 32 bytes entre re-sementeiras

struct DrbgState {
    key: [u8; 32],
    counter: u64,
    blocks_since_reseed: u64,
    seeded: bool,
    secure_seeded: bool,
}

static STATE: Mutex<DrbgState> = Mutex::new(DrbgState {
    key: [0; 32],
    counter: 0,
    blocks_since_reseed: 0,
    seeded: false,
    secure_seeded: false,
});

static WEAK_WARNED: AtomicBool = AtomicBool::new(false);

fn has_rdrand() -> bool {
    let r = core::arch::x86_64::__cpuid(1);
    (r.ecx & (1 << 30)) != 0
}

fn has_rdseed() -> bool {
    let max = core::arch::x86_64::__cpuid(0).eax;
    if max < 7 {
        return false;
    }
    let r = core::arch::x86_64::__cpuid_count(7, 0);
    (r.ebx & (1 << 18)) != 0
}

#[target_feature(enable = "rdseed")]
unsafe fn rdseed64() -> Option<u64> {
    let mut v = 0u64;
    for _ in 0..64 {
        if core::arch::x86_64::_rdseed64_step(&mut v) == 1 {
            return Some(v);
        }
        core::hint::spin_loop();
    }
    None
}

#[target_feature(enable = "rdrand")]
unsafe fn rdrand64() -> Option<u64> {
    let mut v = 0u64;
    for _ in 0..10 {
        if core::arch::x86_64::_rdrand64_step(&mut v) == 1 {
            return Some(v);
        }
    }
    None
}

/// Coleta entropia de hardware para (re)semear o DRBG. Retorna `true` se veio de RDSEED/RDRAND.
fn gather_entropy(hasher: &mut Sha256) -> bool {
    let mut strong = false;
    let seed_ok = has_rdseed();
    let rand_ok = has_rdrand();
    for _ in 0..8 {
        let word = if seed_ok {
            unsafe { rdseed64() }
        } else {
            None
        }
        .or_else(|| if rand_ok { unsafe { rdrand64() } } else { None });
        if let Some(w) = word {
            hasher.update(w.to_le_bytes());
            strong = true;
        }
        // Jitter do TSC sempre misturado (nunca prejudica, ajuda sem RDRAND).
        let t0 = cpu_meter::rdtsc();
        for _ in 0..(t0 & 0x3F) {
            core::hint::spin_loop();
        }
        hasher.update(cpu_meter::rdtsc().wrapping_sub(t0).to_le_bytes());
        hasher.update(t0.to_le_bytes());
    }
    strong
}

fn reseed_locked(st: &mut DrbgState) {
    let mut h = Sha256::new();
    h.update(b"yasmin-drbg-reseed");
    h.update(st.key);
    h.update(st.counter.to_le_bytes());
    let strong = gather_entropy(&mut h);
    st.key.copy_from_slice(&h.finalize());
    st.blocks_since_reseed = 0;
    st.secure_seeded |= strong;
    st.seeded = true;
    if !strong && !WEAK_WARNED.swap(true, Ordering::Relaxed) {
        crate::serial_println!(
            "[RNG] AVISO: CPU sem RDRAND/RDSEED — usando apenas jitter de RDTSC (entropia fraca)"
        );
    }
}

/// Inicializa o CSPRNG no boot (opcional: `fill` também inicializa sob demanda).
pub fn init() {
    let mut st = STATE.lock();
    reseed_locked(&mut st);
    crate::serial_println!(
        "[RNG] CSPRNG SHA-256 pronto (RDSEED={} RDRAND={})",
        has_rdseed(),
        has_rdrand()
    );
}

/// Preenche `dst` com bytes criptograficamente seguros.
pub fn fill(dst: &mut [u8]) {
    let mut st = STATE.lock();
    if !st.seeded || st.blocks_since_reseed >= RESEED_INTERVAL {
        reseed_locked(&mut st);
    }
    fill_locked(&mut st, dst);
}

fn fill_locked(st: &mut DrbgState, dst: &mut [u8]) {
    for chunk in dst.chunks_mut(32) {
        let mut h = Sha256::new();
        h.update(st.key);
        h.update(st.counter.to_le_bytes());
        let block = h.finalize();
        chunk.copy_from_slice(&block[..chunk.len()]);
        st.counter = st.counter.wrapping_add(1);
        st.blocks_since_reseed += 1;
    }
    // Backtracking resistance: a chave usada nesta saída deixa de existir.
    let mut h = Sha256::new();
    h.update(b"yasmin-drbg-rekey");
    h.update(st.key);
    h.update(st.counter.to_le_bytes());
    st.key.copy_from_slice(&h.finalize());
    st.counter = st.counter.wrapping_add(1);
}

/// True only after the DRBG has incorporated a successful RDSEED/RDRAND sample.
pub fn secure_seeded() -> bool {
    let mut st = STATE.lock();
    if !st.secure_seeded {
        reseed_locked(&mut st);
    }
    st.secure_seeded
}

pub fn is_hw_seeded() -> bool {
    has_rdseed() || has_rdrand()
}

pub fn u64() -> u64 {
    let mut b = [0u8; 8];
    fill(&mut b);
    u64::from_le_bytes(b)
}

/// Adaptador `rand_core` para bibliotecas (ex.: embedded-tls).
#[derive(Clone, Copy, Default)]
pub struct KernelRng;

impl RngCore for KernelRng {
    fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }
    fn next_u64(&mut self) -> u64 {
        u64()
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        fill(dest);
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        fill(dest);
        Ok(())
    }
}

impl CryptoRng for KernelRng {}
