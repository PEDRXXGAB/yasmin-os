use linked_list_allocator::LockedHeap;
use crate::memory::pmm::{PAGE_SIZE, PMM};

const MIB: usize = 1024 * 1024;

#[global_allocator]
static ALLOCATOR: LockedHeap = LockedHeap::empty();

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
            let virt = pmm.phys_to_virt(phys) as *mut u8;
            unsafe { ALLOCATOR.lock().init(virt, size); }
            return true;
        }
    }
    false
}

pub fn used_bytes() -> usize {
    ALLOCATOR.lock().used()
}

pub fn free_bytes() -> usize {
    ALLOCATOR.lock().free()
}
