use core::sync::atomic::{AtomicU64, Ordering};
use spin::Mutex;
use x86_64::registers::control::Cr3;
use x86_64::structures::paging::{
    Mapper, OffsetPageTable, Page, PageTable, PageTableFlags, PhysFrame, Size4KiB,
};
use x86_64::{PhysAddr, VirtAddr};

use crate::memory::pmm::PMM;

const MMIO_VIRT_BASE: u64 = 0xFFFF_FF00_0000_0000;
static NEXT_MMIO_VIRT: AtomicU64 = AtomicU64::new(MMIO_VIRT_BASE);
static HHDM_OFFSET: AtomicU64 = AtomicU64::new(0);
static VMM_LOCK: Mutex<()> = Mutex::new(());

pub fn init(hhdm_offset: u64) {
    HHDM_OFFSET.store(hhdm_offset, Ordering::SeqCst);
}

pub fn map_mmio_page(phys_addr: u64) -> Option<u64> {
    map_mmio_region(phys_addr, 4096)
}

/// Mapeia uma regiao contigua de hardware MMIO (ex: 8 KB do AHCI) como NO_CACHE.
pub fn map_mmio_region(phys_addr: u64, size: usize) -> Option<u64> {
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let page_offset = phys_addr & 0xFFF;
    let phys_aligned = phys_addr & !0xFFF;
    let total_size = (page_offset as usize) + size.max(1);
    let pages = total_size.div_ceil(4096);

    let virt_base = NEXT_MMIO_VIRT.fetch_add((pages as u64) * 4096, Ordering::SeqCst);

    let (l4_frame, _) = Cr3::read();
    let l4_virt = VirtAddr::new(l4_frame.start_address().as_u64() + hhdm);
    let l4_table: &'static mut PageTable = unsafe { &mut *l4_virt.as_mut_ptr() };
    let mut mapper = unsafe { OffsetPageTable::new(l4_table, VirtAddr::new(hhdm)) };

    let mut pmm_guard = PMM.lock();
    let pmm = pmm_guard.as_mut()?;

    let flags = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::NO_CACHE;

    for i in 0..pages {
        let off = (i as u64) * 4096;
        let page = Page::<Size4KiB>::containing_address(VirtAddr::new(virt_base + off));
        let frame = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(phys_aligned + off));
        unsafe {
            mapper.map_to(page, frame, flags, pmm).ok()?.flush();
        }
    }

    Some(virt_base + page_offset)
}
