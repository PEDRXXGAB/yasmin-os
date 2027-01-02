use core::alloc::{GlobalAlloc, Layout};
use core::ptr;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use linked_list_allocator::LockedHeap;
use spin::Mutex;
use crate::memory::pmm::{PAGE_SIZE, PMM};

const MIB: usize = 1024 * 1024;
const SLAB_CLASSES: [usize; 8] = [16, 32, 64, 128, 256, 512, 1024, 2048];
const MAX_CACHED_PER_CLASS: usize = 256;

struct SlabBin {
    head: *mut usize,
    cached: usize,
}
unsafe impl Send for SlabBin {}

struct SlabAllocator {
    bins: Mutex<[SlabBin; 8]>,
    fallback: LockedHeap,
    hits: AtomicU64,
    misses: AtomicU64,
    cached_bytes: AtomicUsize,
}

impl SlabAllocator {
    const fn empty() -> Self {
        Self {
            bins: Mutex::new([const { SlabBin { head: ptr::null_mut(), cached: 0 } }; 8]),
            fallback: LockedHeap::empty(),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            cached_bytes: AtomicUsize::new(0),
        }
    }

    #[inline]
    fn class_index(layout: Layout) -> Option<(usize, usize)> {
        let size = layout.size().max(layout.align()).max(core::mem::size_of::<usize>());
        if size > 2048 {
            return None;
        }
        for (idx, &cls) in SLAB_CLASSES.iter().enumerate() {
            if size <= cls && layout.align() <= cls {
                return Some((idx, cls));
            }
        }
        None
    }
}

unsafe impl GlobalAlloc for SlabAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if let Some((idx, cls)) = Self::class_index(layout) {
            if let Some(mut bins) = self.bins.try_lock() {
                let node = bins[idx].head;
                if !node.is_null() {
                    bins[idx].head = unsafe { (*node) as *mut usize };
                    bins[idx].cached = bins[idx].cached.saturating_sub(1);
                    self.cached_bytes.fetch_sub(cls, Ordering::Relaxed);
                    self.hits.fetch_add(1, Ordering::Relaxed);
                    return node as *mut u8;
                }
            }
            self.misses.fetch_add(1, Ordering::Relaxed);
            if let Ok(cls_layout) = Layout::from_size_align(cls, cls) {
                return unsafe { self.fallback.alloc(cls_layout) };
            }
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        unsafe { self.fallback.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ptr.is_null() {
            return;
        }
        if let Some((idx, cls)) = Self::class_index(layout) {
            if let Some(mut bins) = self.bins.try_lock() {
                if bins[idx].cached < MAX_CACHED_PER_CLASS {
                    let node = ptr as *mut usize;
                    unsafe { *node = bins[idx].head as usize; }
                    bins[idx].head = node;
                    bins[idx].cached += 1;
                    self.cached_bytes.fetch_add(cls, Ordering::Relaxed);
                    return;
                }
            }
            if let Ok(cls_layout) = Layout::from_size_align(cls, cls) {
                unsafe { self.fallback.dealloc(ptr, cls_layout); }
                return;
            }
        }
        unsafe { self.fallback.dealloc(ptr, layout); }
    }
}

#[global_allocator]
static ALLOCATOR: SlabAllocator = SlabAllocator::empty();
static HEAP_TOTAL: AtomicUsize = AtomicUsize::new(0);

pub fn init() -> bool {
    let mut guard = PMM.lock();
    let Some(pmm) = guard.as_mut() else {
        return false;
    };

    // Keep the small VM footprint, but allow concurrent browser buffers on larger guests.
    let budget = (pmm.stats().free_bytes as usize / 8).clamp(64 * MIB, 256 * MIB);
    for size in [256 * MIB, 128 * MIB, 64 * MIB] {
        if size > budget { continue; }
        if let Some(phys) = pmm.alloc_contiguous(size / PAGE_SIZE as usize) {
            let mut rnd = [0u8; 4];
            crate::rng::fill(&mut rnd);
            // Basic KASLR jitter: shift heap start by 0..255 pages (up to 1 MiB) inside the arena.
            let jitter_pages = (u32::from_le_bytes(rnd) as usize) & 0xFF;
            let jitter_bytes = jitter_pages * (PAGE_SIZE as usize);
            let usable = size.saturating_sub(jitter_bytes);
            let virt = (pmm.phys_to_virt(phys) as usize + jitter_bytes) as *mut u8;
            unsafe { ALLOCATOR.fallback.lock().init(virt, usable); }
            HEAP_TOTAL.store(usable, Ordering::Relaxed);
            return true;
        }
    }
    false
}

pub fn used_bytes() -> usize {
    ALLOCATOR.fallback.lock().used()
}

pub fn total_bytes() -> usize {
    HEAP_TOTAL.load(Ordering::Relaxed)
}

pub fn usage_percent() -> u8 {
    let total = total_bytes();
    if total == 0 {
        return 0;
    }
    ((used_bytes() as u128 * 100) / total as u128).min(100) as u8
}

pub fn free_bytes() -> usize {
    ALLOCATOR.fallback.lock().free().saturating_add(ALLOCATOR.cached_bytes.load(Ordering::Relaxed))
}

#[allow(dead_code)]
pub fn slab_stats() -> (u64, u64, usize) {
    (
        ALLOCATOR.hits.load(Ordering::Relaxed),
        ALLOCATOR.misses.load(Ordering::Relaxed),
        ALLOCATOR.cached_bytes.load(Ordering::Relaxed),
    )
}

/// Returns per-class slab cache diagnostics (`16..2048 B`) for `slabstat` / HUD.
#[allow(dead_code)]
pub fn slab_stats_summary() -> alloc::string::String {
    use alloc::fmt::Write;
    let mut out = alloc::string::String::new();
    let bins = ALLOCATOR.bins.lock();
    let hits = ALLOCATOR.hits.load(Ordering::Relaxed);
    let misses = ALLOCATOR.misses.load(Ordering::Relaxed);
    let total = hits.saturating_add(misses);
    let hit_pct = if total == 0 { 0 } else { (hits * 100) / total };
    let _ = writeln!(out, "Slab hits={} misses={} ({}%)", hits, misses, hit_pct);
    for (i, &cls) in SLAB_CLASSES.iter().enumerate() {
        let _ = writeln!(out, "  {}B: {} cached ({} B)", cls, bins[i].cached, bins[i].cached * cls);
    }
    out
}
