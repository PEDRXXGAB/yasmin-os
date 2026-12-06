use core::sync::atomic::{AtomicU64, Ordering};
use spin::Mutex;
use x86_64::registers::control::Cr3;
use x86_64::structures::paging::{
    Mapper, OffsetPageTable, Page, PageTable, PageTableFlags, PhysFrame, Size4KiB,
};
use x86_64::{PhysAddr, VirtAddr};

use crate::memory::pmm::PMM;

/// Janela virtual dedicada para hardware MMIO (LAPIC, IOAPIC, AHCI...)
const MMIO_VIRT_BASE: u64 = 0xFFFF_FF00_0000_0000;
static NEXT_MMIO_VIRT: AtomicU64 = AtomicU64::new(MMIO_VIRT_BASE);
static HHDM_OFFSET: AtomicU64 = AtomicU64::new(0);
static VMM_LOCK: Mutex<()> = Mutex::new(());

pub fn init(hhdm_offset: u64) {
    HHDM_OFFSET.store(hhdm_offset, Ordering::SeqCst);
}

/// Mapeia uma pagina fisica de 4 KiB de registradores MMIO (NO_CACHE) e retorna o endereco virtual.
pub fn map_mmio_page(phys_addr: u64) -> Option<u64> {
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let page_offset = phys_addr & 0xFFF;
    let phys_aligned = phys_addr & !0xFFF;

    let virt_aligned = NEXT_MMIO_VIRT.fetch_add(4096, Ordering::SeqCst);

    let (l4_frame, _) = Cr3::read();
    let l4_virt = VirtAddr::new(l4_frame.start_address().as_u64() + hhdm);
    let l4_table: &'static mut PageTable = unsafe { &mut *l4_virt.as_mut_ptr() };
    let mut mapper = unsafe { OffsetPageTable::new(l4_table, VirtAddr::new(hhdm)) };

    let mut pmm_guard = PMM.lock();
    let pmm = pmm_guard.as_mut()?;

    let page = Page::<Size4KiB>::containing_address(VirtAddr::new(virt_aligned));
    let frame = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(phys_aligned));
    let flags = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::NO_CACHE;

    unsafe {
        mapper.map_to(page, frame, flags, pmm).ok()?.flush();
    }

    Some(virt_aligned + page_offset)
}
