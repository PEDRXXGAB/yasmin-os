//! Common zeroed, page-aligned DMA memory allocation and diagnostics.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use crate::memory::pmm::{PAGE_SIZE, PMM};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);

pub fn alloc_zeroed_pages(pages: usize) -> Option<(u64, u64)> {
    alloc_zeroed_pages_below(pages, u64::MAX)
}

pub fn alloc_zeroed_pages_below(pages: usize, max_phys_exclusive: u64) -> Option<(u64, u64)> {
    if pages == 0 || pages.checked_mul(PAGE_SIZE as usize).is_none() { return None; }
    let bytes = pages * PAGE_SIZE as usize;
    let (phys, virt) = {
        let mut guard = PMM.lock();
        let pmm = guard.as_mut()?;
        let phys = if pages == 1 { pmm.alloc_frame()? } else { pmm.alloc_contiguous(pages)? };
        let Some(end) = phys.checked_add(bytes as u64) else {
            for page in 0..pages { pmm.free_frame(phys + page as u64 * PAGE_SIZE); }
            return None;
        };
        if end > max_phys_exclusive {
            for page in 0..pages { pmm.free_frame(phys + page as u64 * PAGE_SIZE); }
            return None;
        }
        (phys, pmm.phys_to_virt(phys))
    };
    if phys & (PAGE_SIZE - 1) != 0 { return None; }
    unsafe { core::ptr::write_bytes(virt as *mut u8, 0, bytes); }
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    ALLOCATED_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    Some((phys, virt))
}

pub fn stats() -> (usize, u64) {
    (ALLOCATIONS.load(Ordering::Relaxed), ALLOCATED_BYTES.load(Ordering::Relaxed))
}
