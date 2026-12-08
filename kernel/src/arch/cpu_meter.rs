use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

static IDLE_CYCLES: AtomicU64 = AtomicU64::new(0);
static LAST_TSC: AtomicU64 = AtomicU64::new(0);
static LAST_CPU_PCT: AtomicU8 = AtomicU8::new(0);

#[inline]
pub fn rdtsc() -> u64 {
    #[allow(unused_unsafe)]
    unsafe { core::arch::x86_64::_rdtsc() }
}

pub fn init() {
    LAST_TSC.store(rdtsc(), Ordering::Relaxed);
    IDLE_CYCLES.store(0, Ordering::Relaxed);
}

#[inline]
pub fn add_idle_cycles(cycles: u64) {
    IDLE_CYCLES.fetch_add(cycles, Ordering::Relaxed);
}

/// Calcula a porcentagem REAL de uso de CPU comparando ciclos em HLT vs ciclos totais (RDTSC)
pub fn sample_percent() -> u8 {
    let now = rdtsc();
    let prev = LAST_TSC.swap(now, Ordering::Relaxed);
    let total = now.saturating_sub(prev);
    let idle = IDLE_CYCLES.swap(0, Ordering::Relaxed);

    let pct = if total == 0 {
        0
    } else {
        let idle_pct = (idle.saturating_mul(100) / total).min(100);
        (100 - idle_pct) as u8
    };
    LAST_CPU_PCT.store(pct, Ordering::Relaxed);
    pct
}

pub fn current_percent() -> u8 {
    LAST_CPU_PCT.load(Ordering::Relaxed)
}
