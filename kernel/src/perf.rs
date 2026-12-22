use core::sync::atomic::{AtomicU64, Ordering};

use crate::{arch::cpu_meter, memory};

static TAG: AtomicU64 = AtomicU64::new(0);
static LAST_TSC: AtomicU64 = AtomicU64::new(0);
static IDLE_CYCLES: AtomicU64 = AtomicU64::new(0);
static REDRAW_ALL: AtomicU64 = AtomicU64::new(0);
static FULL_PRESENTS: AtomicU64 = AtomicU64::new(0);
static PARTIAL_PRESENTS: AtomicU64 = AtomicU64::new(0);
static PIXELS_PRESENTED: AtomicU64 = AtomicU64::new(0);
static BLUR_CALLS: AtomicU64 = AtomicU64::new(0);
static BLUR_PIXELS: AtomicU64 = AtomicU64::new(0);
static BLUR_CYCLES: AtomicU64 = AtomicU64::new(0);
static SHADOW_CALLS: AtomicU64 = AtomicU64::new(0);
static SHADOW_CYCLES: AtomicU64 = AtomicU64::new(0);
static Z_ORDER_CLONES: AtomicU64 = AtomicU64::new(0);
static SYNC_APP_CALLS: AtomicU64 = AtomicU64::new(0);
static SYNC_APP_NOOP: AtomicU64 = AtomicU64::new(0);
static SYNC_APP_REDRAW_ALL: AtomicU64 = AtomicU64::new(0);
static SIDEBAR_GADGET_DRAWS: AtomicU64 = AtomicU64::new(0);
static FLOATING_TICK_REDRAWS: AtomicU64 = AtomicU64::new(0);
static LOOP_ITERS: AtomicU64 = AtomicU64::new(0);
static HLT_ENTRIES: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn init() {
    LAST_TSC.store(cpu_meter::rdtsc(), Ordering::Relaxed);
}

#[inline]
pub fn add_idle_cycles(c: u64) {
    IDLE_CYCLES.fetch_add(c, Ordering::Relaxed);
}

#[inline]
pub fn inc_redraw_all() {
    REDRAW_ALL.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn record_present(pixels: usize, is_full: bool) {
    PIXELS_PRESENTED.fetch_add(pixels as u64, Ordering::Relaxed);
    if is_full {
        FULL_PRESENTS.fetch_add(1, Ordering::Relaxed);
    } else {
        PARTIAL_PRESENTS.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub fn record_blur(pixels: usize, cycles: u64) {
    BLUR_CALLS.fetch_add(1, Ordering::Relaxed);
    BLUR_PIXELS.fetch_add(pixels as u64, Ordering::Relaxed);
    BLUR_CYCLES.fetch_add(cycles, Ordering::Relaxed);
}

#[inline]
pub fn record_shadow(cycles: u64) {
    SHADOW_CALLS.fetch_add(1, Ordering::Relaxed);
    SHADOW_CYCLES.fetch_add(cycles, Ordering::Relaxed);
}

#[allow(dead_code)]
#[inline]
pub fn inc_z_order_clone() {
    Z_ORDER_CLONES.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn inc_sync_app_call() {
    SYNC_APP_CALLS.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn inc_sync_app_noop() {
    SYNC_APP_NOOP.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn inc_sync_app_redraw_all() {
    SYNC_APP_REDRAW_ALL.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn inc_sidebar_gadget_draw() {
    SIDEBAR_GADGET_DRAWS.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn inc_floating_tick_redraw() {
    FLOATING_TICK_REDRAWS.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn inc_loop_iter() {
    LOOP_ITERS.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn inc_hlt_entry() {
    HLT_ENTRIES.fetch_add(1, Ordering::Relaxed);
}

pub fn dump_and_reset(preview_cache_bytes: usize, width: usize, height: usize) {
    let tag = TAG.fetch_add(1, Ordering::Relaxed);
    let now = cpu_meter::rdtsc();
    let prev = LAST_TSC.swap(now, Ordering::Relaxed);
    let total = now.saturating_sub(prev);
    let idle = IDLE_CYCLES.swap(0, Ordering::Relaxed);
    let cpu_permille = if total == 0 {
        0u64
    } else {
        1000u64.saturating_sub((idle.saturating_mul(1000) / total).min(1000))
    };

    let redraw_all = REDRAW_ALL.swap(0, Ordering::Relaxed);
    let full_pres = FULL_PRESENTS.swap(0, Ordering::Relaxed);
    let part_pres = PARTIAL_PRESENTS.swap(0, Ordering::Relaxed);
    let px = PIXELS_PRESENTED.swap(0, Ordering::Relaxed);
    let blur_calls = BLUR_CALLS.swap(0, Ordering::Relaxed);
    let blur_px = BLUR_PIXELS.swap(0, Ordering::Relaxed);
    let blur_kcyc = BLUR_CYCLES.swap(0, Ordering::Relaxed) / 1000;
    let shadow_calls = SHADOW_CALLS.swap(0, Ordering::Relaxed);
    let shadow_kcyc = SHADOW_CYCLES.swap(0, Ordering::Relaxed) / 1000;
    let zclone = Z_ORDER_CLONES.swap(0, Ordering::Relaxed);
    let sync_calls = SYNC_APP_CALLS.swap(0, Ordering::Relaxed);
    let sync_noop = SYNC_APP_NOOP.swap(0, Ordering::Relaxed);
    let sync_ra = SYNC_APP_REDRAW_ALL.swap(0, Ordering::Relaxed);
    let sb_draws = SIDEBAR_GADGET_DRAWS.swap(0, Ordering::Relaxed);
    let fl_ra = FLOATING_TICK_REDRAWS.swap(0, Ordering::Relaxed);
    let loops = LOOP_ITERS.swap(0, Ordering::Relaxed);
    let hlts = HLT_ENTRIES.swap(0, Ordering::Relaxed);

    let pmm_pages = memory::pmm::current_stats()
        .map_or(0, |m| m.allocated_by_kernel_bytes / memory::pmm::PAGE_SIZE);
    let heap_b = memory::heap::used_bytes();

    crate::serial_println!(
        "[PERF] tag={} res={}x{} cpu_pm={} redraw_all={} full_pres={} part_pres={} px={} blur={}/{}/{}k shadow={}/{}k zclone={} appsync={}/{}/{} sidebar={}/{} loop={}/{} pmm_pages={} heap_b={} cache_b={}",
        tag,
        width,
        height,
        cpu_permille,
        redraw_all,
        full_pres,
        part_pres,
        px,
        blur_calls,
        blur_px,
        blur_kcyc,
        shadow_calls,
        shadow_kcyc,
        zclone,
        sync_calls,
        sync_noop,
        sync_ra,
        sb_draws,
        fl_ra,
        loops,
        hlts,
        pmm_pages,
        heap_b,
        preview_cache_bytes,
    );
}
