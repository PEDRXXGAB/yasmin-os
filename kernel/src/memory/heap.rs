use linked_list_allocator::LockedHeap;
use crate::memory::pmm::{PAGE_SIZE, PMM};

/// Heap de 32 MB para suportar multitarefa preemptiva, RootFS EXT2 e bibliotecas .so (glibc/GTK)
pub const HEAP_SIZE: usize = 32 * 1024 * 1024;

#[global_allocator]
static ALLOCATOR: LockedHeap = LockedHeap::empty();

pub fn init() -> bool {
    let pages = HEAP_SIZE / (PAGE_SIZE as usize);
    let mut guard = PMM.lock();
    let Some(pmm) = guard.as_mut() else {
        return false;
    };

    let Some(phys) = pmm.alloc_contiguous(pages) else {
        return false;
    };

    let virt = pmm.phys_to_virt(phys) as *mut u8;
    unsafe {
        ALLOCATOR.lock().init(virt, HEAP_SIZE);
    }
    true
}

pub fn used_bytes() -> usize {
    ALLOCATOR.lock().used()
}

pub fn free_bytes() -> usize {
    ALLOCATOR.lock().free()
}
