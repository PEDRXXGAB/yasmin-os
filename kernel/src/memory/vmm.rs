use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::tlb;
use x86_64::registers::control::Cr3;
use x86_64::structures::paging::{
    Mapper, OffsetPageTable, Page, PageTable, PageTableFlags, PhysFrame, Size4KiB,
};
use x86_64::{PhysAddr, VirtAddr};

use crate::memory::pmm::{PAGE_SIZE, PMM};
use crate::serial_println;

const MMIO_VIRT_BASE: u64 = 0xFFFF_FF00_0000_0000;
static NEXT_MMIO_VIRT: AtomicU64 = AtomicU64::new(MMIO_VIRT_BASE);
static HHDM_OFFSET: AtomicU64 = AtomicU64::new(0);
static VMM_LOCK: Mutex<()> = Mutex::new(());

pub fn init(hhdm_offset: u64) {
    HHDM_OFFSET.store(hhdm_offset, Ordering::SeqCst);

    // Limpa mapeamentos temporarios de boot do Limine na metade inferior (PML4[0..256])
    // deixando espaco 100% limpo para aplicativos de usuario em Ring 3!
    let rsp: u64;
    unsafe { core::arch::asm!("mov {}, rsp", out(reg) rsp, options(nomem, nostack)); }
    if rsp >= 0xFFFF_8000_0000_0000 {
        let (l4_frame, _) = Cr3::read();
        let l4_virt = VirtAddr::new(l4_frame.start_address().as_u64() + hhdm_offset);
        let l4_table: &mut PageTable = unsafe { &mut *l4_virt.as_mut_ptr() };
        for i in 0..256 {
            l4_table[i].set_unused();
        }
        tlb::flush_all();
        serial_println!("[VMM] Metade inferior (PML4[0..256]) limpa para Ring 3!");
    }
}

pub fn map_mmio_page(phys_addr: u64) -> Option<u64> {
    map_mmio_region(phys_addr, 4096)
}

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

/// Mapeia paginas virtuais em Ring 3 (USER_ACCESSIBLE nos 4 niveis) e devolve (virt, phys) alocadas.
pub fn map_user_range(virt_start: u64, size: usize, allocated: &mut Vec<(u64, u64)>) -> bool {
    if size == 0 {
        return true;
    }
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);

    let start_aligned = virt_start & !0xFFF;
    let end_aligned = (virt_start + size as u64 + 0xFFF) & !0xFFF;
    if end_aligned >= 0x0000_7FFF_FFFF_F000 {
        return false;
    }

    let (l4_frame, _) = Cr3::read();
    let l4_virt = VirtAddr::new(l4_frame.start_address().as_u64() + hhdm);
    let l4_table: &'static mut PageTable = unsafe { &mut *l4_virt.as_mut_ptr() };
    let mut mapper = unsafe { OffsetPageTable::new(l4_table, VirtAddr::new(hhdm)) };

    let mut pmm_guard = PMM.lock();
    let Some(pmm) = pmm_guard.as_mut() else { return false; };

    let flags = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::USER_ACCESSIBLE;

    let mut vaddr = start_aligned;
    while vaddr < end_aligned {
        let page = Page::<Size4KiB>::containing_address(VirtAddr::new(vaddr));
        if mapper.translate_page(page).is_err() {
            let Some(phys) = pmm.alloc_frame() else { return false; };
            let virt_zero = pmm.phys_to_virt(phys) as *mut u8;
            unsafe { core::ptr::write_bytes(virt_zero, 0, PAGE_SIZE as usize); }

            let frame = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(phys));
            unsafe {
                if mapper.map_to_with_table_flags(page, frame, flags, flags, pmm).is_err() {
                    pmm.free_frame(phys);
                    return false;
                }
            }
            tlb::flush(VirtAddr::new(vaddr));
            allocated.push((vaddr, phys));
        }
        vaddr += PAGE_SIZE;
    }

    true
}

/// Desmapeia e devolve ao PMM 100% das paginas fisicas usadas por um processo Ring 3!
pub fn unmap_user_pages(allocated: &[(u64, u64)]) {
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);

    let (l4_frame, _) = Cr3::read();
    let l4_virt = VirtAddr::new(l4_frame.start_address().as_u64() + hhdm);
    let l4_table: &'static mut PageTable = unsafe { &mut *l4_virt.as_mut_ptr() };
    let mut mapper = unsafe { OffsetPageTable::new(l4_table, VirtAddr::new(hhdm)) };

    let mut pmm_guard = PMM.lock();
    let Some(pmm) = pmm_guard.as_mut() else { return; };

    for &(vaddr, phys) in allocated {
        let page = Page::<Size4KiB>::containing_address(VirtAddr::new(vaddr));
        if let Ok((_f, flush)) = mapper.unmap(page) {
            flush.flush();
        }
        pmm.free_frame(phys);
    }
}
