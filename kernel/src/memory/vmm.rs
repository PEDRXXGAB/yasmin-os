use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::tlb;
use x86_64::registers::control::{Cr3, Cr3Flags};
use x86_64::structures::paging::{
    Mapper, OffsetPageTable, Page, PageTable, PageTableFlags, PhysFrame, Size4KiB,
};
use x86_64::{PhysAddr, VirtAddr};

use crate::memory::pmm::{PAGE_SIZE, PMM};
use crate::serial_println;

const MMIO_VIRT_BASE: u64 = 0xFFFF_FF00_0000_0000;
const USER_RANGE_LIMIT: u64 = 0x0000_7FFF_FFFF_F000;
static NEXT_MMIO_VIRT: AtomicU64 = AtomicU64::new(MMIO_VIRT_BASE);
static HHDM_OFFSET: AtomicU64 = AtomicU64::new(0);
static KERNEL_CR3: AtomicU64 = AtomicU64::new(0);
static NX_SUPPORTED: AtomicBool = AtomicBool::new(false);
static STRICT_WX: AtomicBool = AtomicBool::new(false);
static WX_VIOLATIONS: AtomicU64 = AtomicU64::new(0);
static HUGE_PAGES_MAPPED: AtomicU64 = AtomicU64::new(0);
static VMM_LOCK: Mutex<()> = Mutex::new(());

/// Page table flag marking a private user page shared Copy-on-Write across `fork()`.
pub const COW_FLAG: PageTableFlags = PageTableFlags::BIT_10;
const TWO_MIB: u64 = 2 * 1024 * 1024;

/// Reference counts for physical frames shared by Copy-on-Write forks.
/// Only frames with >1 owners appear here, keeping zero overhead for ordinary frames.
static COW_REFS: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());

fn cow_ref_inc(phys: u64) {
    let mut refs = COW_REFS.lock();
    if let Some((_, cnt)) = refs.iter_mut().find(|(p, _)| *p == phys) {
        *cnt = cnt.saturating_add(1);
    } else {
        // First time sharing a frame: 2 owners (parent + child).
        refs.push((phys, 2));
    }
}

/// Decrements CoW refcount for `phys`. Returns `true` if caller should free the frame.
fn cow_ref_dec(phys: u64) -> bool {
    let mut refs = COW_REFS.lock();
    if let Some(pos) = refs.iter().position(|(p, _)| *p == phys) {
        if refs[pos].1 <= 1 {
            refs.swap_remove(pos);
            true
        } else {
            refs[pos].1 -= 1;
            false
        }
    } else {
        true
    }
}

fn cow_ref_count(phys: u64) -> u32 {
    COW_REFS.lock().iter().find(|(p, _)| *p == phys).map_or(1, |(_, c)| *c)
}

#[allow(dead_code)]
pub fn huge_pages_mapped() -> u64 {
    HUGE_PAGES_MAPPED.load(Ordering::Relaxed)
}

/// Maps a 2 MiB-aligned physical region (e.g. GOP framebuffer or large kernel arena)
/// using 2 MiB huge pages (`PS=1`) to dramatically reduce TLB misses.
#[allow(dead_code)]
pub fn map_huge_2mib_region(phys_addr: u64, size: usize, no_cache: bool) -> Result<u64, &'static str> {
    if phys_addr & (TWO_MIB - 1) != 0 || size == 0 {
        return Err("UNALIGNED_HUGE_2MIB");
    }
    let pages_2m = (size as u64).div_ceil(TWO_MIB);
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let k_cr3 = KERNEL_CR3.load(Ordering::SeqCst);
    let virt_base = NEXT_MMIO_VIRT.fetch_add(pages_2m * TWO_MIB, Ordering::SeqCst);
    let aligned_virt = (virt_base + TWO_MIB - 1) & !(TWO_MIB - 1);
    if aligned_virt != virt_base {
        NEXT_MMIO_VIRT.fetch_add(aligned_virt - virt_base, Ordering::SeqCst);
    }

    let l4_table: &'static mut PageTable = unsafe { &mut *((k_cr3 + hhdm) as *mut PageTable) };
    let mut mapper = unsafe { OffsetPageTable::new(l4_table, VirtAddr::new(hhdm)) };
    let mut pmm_guard = PMM.lock();
    let pmm = pmm_guard.as_mut().ok_or("PMM_UNAVAILABLE")?;
    let mut flags = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::HUGE_PAGE;
    if no_cache {
        flags |= PageTableFlags::NO_CACHE;
    }

    for i in 0..pages_2m {
        let off = i * TWO_MIB;
        let page = Page::<x86_64::structures::paging::Size2MiB>::containing_address(VirtAddr::new(aligned_virt + off));
        let frame = PhysFrame::<x86_64::structures::paging::Size2MiB>::containing_address(PhysAddr::new(phys_addr + off));
        unsafe {
            mapper.map_to(page, frame, flags, pmm).map_err(|_| "MAP_2MIB_FAILED")?.flush();
        }
        HUGE_PAGES_MAPPED.fetch_add(1, Ordering::Relaxed);
    }
    Ok(aligned_virt)
}

/// Resolves a Ring 3 write `#PF` on a Copy-on-Write (`BIT_10`) page.
pub fn try_handle_cow_fault(fault_addr: u64) -> bool {
    if fault_addr < 0x1000 || fault_addr >= USER_RANGE_LIMIT {
        return false;
    }
    let page = fault_addr & !0xFFF;
    let _guard = VMM_LOCK.lock();
    let cr3 = current_cr3();
    if cr3 == 0 || cr3 == kernel_cr3() {
        return false;
    }
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let idx = [
        ((page >> 39) & 0x1FF) as usize,
        ((page >> 30) & 0x1FF) as usize,
        ((page >> 21) & 0x1FF) as usize,
        ((page >> 12) & 0x1FF) as usize,
    ];
    let mut table_phys = cr3;
    for level in 0..3 {
        let t: &PageTable = unsafe { &*((table_phys + hhdm) as *const PageTable) };
        let f = t[idx[level]].flags();
        if !f.contains(PageTableFlags::PRESENT | PageTableFlags::USER_ACCESSIBLE)
            || f.contains(PageTableFlags::HUGE_PAGE)
        {
            return false;
        }
        table_phys = t[idx[level]].addr().as_u64();
    }
    let pt: &mut PageTable = unsafe { &mut *((table_phys + hhdm) as *mut PageTable) };
    let entry = &mut pt[idx[3]];
    let mut flags = entry.flags();
    if !flags.contains(PageTableFlags::PRESENT | PageTableFlags::USER_ACCESSIBLE | COW_FLAG) {
        return false;
    }
    let old_phys = entry.addr().as_u64();
    if cow_ref_count(old_phys) <= 1 {
        let _ = cow_ref_dec(old_phys);
        flags.remove(COW_FLAG);
        flags.insert(PageTableFlags::WRITABLE);
        entry.set_addr(PhysAddr::new(old_phys), flags);
        tlb::flush(VirtAddr::new(page));
        return true;
    }
    let new_phys = {
        let mut pmm_guard = PMM.lock();
        let Some(pmm) = pmm_guard.as_mut() else { return false; };
        let Some(np) = pmm.alloc_frame() else { return false; };
        unsafe {
            core::ptr::copy_nonoverlapping(
                pmm.phys_to_virt(old_phys) as *const u8,
                pmm.phys_to_virt(np) as *mut u8,
                PAGE_SIZE as usize,
            );
        }
        np
    };
    let should_free_old = cow_ref_dec(old_phys);
    flags.remove(COW_FLAG);
    flags.insert(PageTableFlags::WRITABLE);
    entry.set_addr(PhysAddr::new(new_phys), flags);
    tlb::flush(VirtAddr::new(page));
    if should_free_old {
        if let Some(ref mut pmm) = *PMM.lock() {
            pmm.free_frame(old_phys);
        }
    }
    true
}

/// Minimum safe Ring 3 virtual address (protects low 64 KiB against NULL-deref exploits).
#[allow(dead_code)]
pub const MIN_USER_VADDR: u64 = 0x1_0000;

/// Per-CR3 W^X exemption list for JIT engines (e.g. Firefox IonMonkey / JVM).
static JIT_WX_EXEMPT: Mutex<Vec<u64>> = Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn grant_jit_wx_exemption(cr3_phys: u64) {
    let mut list = JIT_WX_EXEMPT.lock();
    if cr3_phys != 0 && !list.contains(&cr3_phys) && list.len() < 64 {
        list.push(cr3_phys);
    }
}

#[allow(dead_code)]
pub fn is_jit_wx_exempt(cr3_phys: u64) -> bool {
    JIT_WX_EXEMPT.lock().contains(&cr3_phys)
}

/// Enable or disable hard blocking of simultaneous `WRITABLE | EXECUTABLE` user mappings.
#[allow(dead_code)]
pub fn set_strict_wx(enabled: bool) {
    STRICT_WX.store(enabled, Ordering::Release);
}

/// Number of `WRITABLE + EXECUTABLE` user protection requests observed since boot.
#[allow(dead_code)]
pub fn wx_violation_count() -> u64 {
    WX_VIOLATIONS.load(Ordering::Relaxed)
}

/// Randomize a user stack top downward by up to 4 MiB (page-aligned) using the kernel CSPRNG.
#[allow(dead_code)]
pub fn aslr_stack_top(base_top: u64) -> u64 {
    let mut rnd = [0u8; 4];
    crate::rng::fill(&mut rnd);
    let pages = (u32::from_le_bytes(rnd) as u64) & 0x3FF; // 0..1023 pages (up to 4 MiB)
    base_top.saturating_sub(pages * PAGE_SIZE) & !0xFFF
}

/// Randomize a user mmap/heap base upward by up to 32 MiB (page-aligned) using the kernel CSPRNG.
#[allow(dead_code)]
pub fn aslr_mmap_base(base: u64) -> u64 {
    let mut rnd = [0u8; 4];
    crate::rng::fill(&mut rnd);
    let pages = (u32::from_le_bytes(rnd) as u64) & 0x1FFF; // 0..8191 pages (up to 32 MiB)
    let cand = base.saturating_add(pages * PAGE_SIZE) & !0xFFF;
    if cand < USER_RANGE_LIMIT { cand } else { base & !0xFFF }
}

/// Map a user stack with an explicit unmapped 4 KiB guard page at `guard_addr`.
/// Returns the usable stack top on success.
#[allow(dead_code)]
pub fn map_user_stack_with_guard(
    cr3_phys: u64,
    guard_addr: u64,
    stack_pages: usize,
) -> Result<u64, &'static str> {
    if stack_pages == 0 || cr3_phys == 0 || cr3_phys == kernel_cr3() {
        return Err("INVALID_STACK_PARAMS");
    }
    let guard_aligned = guard_addr & !0xFFF;
    let usable_start = guard_aligned.checked_add(PAGE_SIZE).ok_or("STACK_OVERFLOW")?;
    let usable_bytes = (stack_pages as u64).checked_mul(PAGE_SIZE).ok_or("STACK_OVERFLOW")?;
    let stack_top = usable_start.checked_add(usable_bytes).ok_or("STACK_OVERFLOW")?;
    if stack_top > USER_RANGE_LIMIT {
        return Err("STACK_OUT_OF_RANGE");
    }
    // Leave `guard_aligned` unmapped so stack underflow traps immediately as #PF.
    map_user_range_in_cr3(cr3_phys, usable_start, usable_bytes as usize).ok_or("OUT_OF_MEMORY")?;
    if NX_SUPPORTED.load(Ordering::Acquire) {
        let _ = protect_user_range(cr3_phys, usable_start, usable_bytes as usize, true, true);
    }
    Ok(stack_top)
}

/// Count mapped user-accessible leaf PTEs that are both writable and executable (W^X audit).
#[allow(dead_code)]
pub fn audit_user_wx(cr3_phys: u64) -> u64 {
    if cr3_phys == 0 || cr3_phys == kernel_cr3() || !NX_SUPPORTED.load(Ordering::Acquire) {
        return 0;
    }
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let mut rwx_pages = 0u64;
    let l4: &PageTable = unsafe { &*((cr3_phys + hhdm) as *const PageTable) };
    for i4 in 0..256 {
        let e4 = &l4[i4];
        if !e4.flags().contains(PageTableFlags::PRESENT) || !e4.flags().contains(PageTableFlags::USER_ACCESSIBLE) {
            continue;
        }
        let l3: &PageTable = unsafe { &*((e4.addr().as_u64() + hhdm) as *const PageTable) };
        for i3 in 0..512 {
            let e3 = &l3[i3];
            if !e3.flags().contains(PageTableFlags::PRESENT) || !e3.flags().contains(PageTableFlags::USER_ACCESSIBLE) || e3.flags().contains(PageTableFlags::HUGE_PAGE) {
                continue;
            }
            let l2: &PageTable = unsafe { &*((e3.addr().as_u64() + hhdm) as *const PageTable) };
            for i2 in 0..512 {
                let e2 = &l2[i2];
                if !e2.flags().contains(PageTableFlags::PRESENT) || !e2.flags().contains(PageTableFlags::USER_ACCESSIBLE) || e2.flags().contains(PageTableFlags::HUGE_PAGE) {
                    continue;
                }
                let l1: &PageTable = unsafe { &*((e2.addr().as_u64() + hhdm) as *const PageTable) };
                for i1 in 0..512 {
                    let f = l1[i1].flags();
                    if f.contains(PageTableFlags::PRESENT)
                        && f.contains(PageTableFlags::USER_ACCESSIBLE)
                        && f.contains(PageTableFlags::WRITABLE)
                        && !f.contains(PageTableFlags::NO_EXECUTE)
                    {
                        rwx_pages += 1;
                    }
                }
            }
        }
    }
    rwx_pages
}

pub fn init(hhdm_offset: u64) {
    HHDM_OFFSET.store(hhdm_offset, Ordering::SeqCst);
    let (l4_frame, _) = Cr3::read();
    let kernel_cr3_phys = l4_frame.start_address().as_u64();
    KERNEL_CR3.store(kernel_cr3_phys, Ordering::SeqCst);

    // Limpa mapeamentos temporarios de boot do Limine na metade inferior (PML4[0..256])
    let rsp: u64;
    unsafe { core::arch::asm!("mov {}, rsp", out(reg) rsp, options(nomem, nostack)); }
    if rsp >= 0xFFFF_8000_0000_0000 {
        let l4_virt = VirtAddr::new(kernel_cr3_phys + hhdm_offset);
        let l4_table: &mut PageTable = unsafe { &mut *l4_virt.as_mut_ptr() };
        for i in 0..256 {
            l4_table[i].set_unused();
        }

        // Pre-aloca PML4[510] (janela MMIO 0xFFFFFF0000000000) no KERNEL_CR3 para que todos
        // os CR3 clonados de processos Ring 3 compartilhem automaticamente futuros MMIO!
        if !l4_table[510].flags().contains(PageTableFlags::PRESENT) {
            if let Some(ref mut pmm) = *PMM.lock() {
                if let Some(pdpt_phys) = pmm.alloc_frame() {
                    unsafe {
                        core::ptr::write_bytes(pmm.phys_to_virt(pdpt_phys) as *mut u8, 0, PAGE_SIZE as usize);
                    }
                    l4_table[510].set_addr(
                        PhysAddr::new(pdpt_phys),
                        PageTableFlags::PRESENT | PageTableFlags::WRITABLE,
                    );
                }
            }
        }

        tlb::flush_all();
        if (core::arch::x86_64::__cpuid(0x8000_0001).edx & (1 << 20)) != 0 {
            unsafe {
                x86_64::registers::model_specific::Efer::update(|flags| {
                    *flags |= x86_64::registers::model_specific::EferFlags::NO_EXECUTE_ENABLE;
                });
            }
            NX_SUPPORTED.store(true, Ordering::Release);
        }
        serial_println!("[VMM] KERNEL_CR3={:#x} | PML4[0..256] pronta para espacos isolados por processo!", kernel_cr3_phys);
    }
}

#[inline]
pub fn hhdm_offset() -> u64 {
    HHDM_OFFSET.load(Ordering::Relaxed)
}

#[inline]
pub fn kernel_cr3() -> u64 {
    KERNEL_CR3.load(Ordering::Relaxed)
}

#[inline]
pub fn current_cr3() -> u64 {
    let (frame, _) = Cr3::read();
    frame.start_address().as_u64()
}

#[inline]
pub unsafe fn switch_cr3(cr3_phys: u64) {
    if cr3_phys == 0 {
        return;
    }
    let (cur, flags) = Cr3::read();
    if cur.start_address().as_u64() != cr3_phys {
        let frame = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(cr3_phys));
        unsafe { Cr3::write(frame, flags & Cr3Flags::empty()); }
    }
}

/// Cria uma nova tabela PML4 (CR3) exclusiva para um processo Ring 3:
/// - PML4[0..256] zerada (espaco de usuario 100% isolado entre processos!)
/// - PML4[256..512] clonada do KERNEL_CR3 (HHDM + MMIO + Kernel Ring 0 compartilhados!)
pub fn create_user_cr3() -> Option<u64> {
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let k_cr3 = KERNEL_CR3.load(Ordering::SeqCst);
    if k_cr3 == 0 {
        return None;
    }

    let new_pml4_phys = {
        let mut pmm_guard = PMM.lock();
        let pmm = pmm_guard.as_mut()?;
        let phys = pmm.alloc_frame()?;
        unsafe {
            core::ptr::write_bytes(pmm.phys_to_virt(phys) as *mut u8, 0, PAGE_SIZE as usize);
        }
        phys
    };

    let k_l4: &PageTable = unsafe { &*((k_cr3 + hhdm) as *const PageTable) };
    let u_l4: &mut PageTable = unsafe { &mut *((new_pml4_phys + hhdm) as *mut PageTable) };
    for i in 256..512 {
        u_l4[i] = k_l4[i].clone();
    }

    Some(new_pml4_phys)
}

/// Destroi completamente o espaco de enderecamento Ring 3 (PML4[0..256]) de um processo,
/// devolvendo 100% dos frames de dados + tabelas PT/PD/PDPT/PML4 ao PMM!
/// Retorna o total de paginas folha de usuario liberadas.
pub fn destroy_user_cr3(cr3_phys: u64) -> usize {
    let k_cr3 = KERNEL_CR3.load(Ordering::SeqCst);
    if cr3_phys == 0 || cr3_phys == k_cr3 {
        return 0;
    }

    let _guard = VMM_LOCK.lock();
    SHARED_VIEWS.lock().retain(|(owner, _)| *owner != cr3_phys);
    RESERVATIONS.lock().retain(|r| r.0 != cr3_phys);
    JIT_WX_EXEMPT.lock().retain(|&c| c != cr3_phys);
    crate::subsystems::linux::cleanup_demand_maps(cr3_phys);
    crate::subsystems::windows::cleanup_win32_process(cr3_phys);
    if current_cr3() == cr3_phys {
        unsafe { switch_cr3(k_cr3); }
    }

    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let mut pmm_guard = PMM.lock();
    let Some(pmm) = pmm_guard.as_mut() else { return 0; };

    let mut leaf_pages = 0usize;
    let l4: &mut PageTable = unsafe { &mut *((cr3_phys + hhdm) as *mut PageTable) };

    for i in 0..256 {
        if !l4[i].flags().contains(PageTableFlags::PRESENT) {
            continue;
        }
        let pdpt_phys = l4[i].addr().as_u64();
        let l3: &mut PageTable = unsafe { &mut *((pdpt_phys + hhdm) as *mut PageTable) };

        for j in 0..512 {
            if !l3[j].flags().contains(PageTableFlags::PRESENT) || l3[j].flags().contains(PageTableFlags::HUGE_PAGE) {
                continue;
            }
            let pd_phys = l3[j].addr().as_u64();
            let l2: &mut PageTable = unsafe { &mut *((pd_phys + hhdm) as *mut PageTable) };

            for k in 0..512 {
                if !l2[k].flags().contains(PageTableFlags::PRESENT) || l2[k].flags().contains(PageTableFlags::HUGE_PAGE) {
                    continue;
                }
                let pt_phys = l2[k].addr().as_u64();
                let l1: &mut PageTable = unsafe { &mut *((pt_phys + hhdm) as *mut PageTable) };

                for m in 0..512 {
                    if l1[m].flags().contains(PageTableFlags::PRESENT) {
                        // An alias (BIT_9) is owned by the original mapping within this CR3.
                        // A CoW frame (BIT_10) is freed only when its last owner drops it.
                        let f = l1[m].flags();
                        let phys = l1[m].addr().as_u64();
                        if !f.contains(PageTableFlags::BIT_9) {
                            if !f.contains(COW_FLAG) || cow_ref_dec(phys) {
                                pmm.free_frame(phys);
                            }
                        }
                        l1[m].set_unused();
                        leaf_pages += 1;
                    }
                }
                l2[k].set_unused();
                pmm.free_frame(pt_phys);
            }
            l3[j].set_unused();
            pmm.free_frame(pd_phys);
        }
        l4[i].set_unused();
        pmm.free_frame(pdpt_phys);
    }

    pmm.free_frame(cr3_phys);
    leaf_pages
}

/// Mapeia um intervalo virtual `USER_ACCESSIBLE` dentro de um `cr3_phys` especifico.
/// Retorna `Some(novas_paginas)` ou `None` se faltar RAM. Em falha, remove
/// as folhas criadas nesta chamada e libera tabelas de paginas vazias.
pub fn map_user_range_in_cr3(cr3_phys: u64, virt_start: u64, size: usize) -> Option<usize> {
    if size == 0 {
        return Some(0);
    }
    if cr3_phys == 0 || cr3_phys == kernel_cr3() {
        return None;
    }
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);

    let start_aligned = virt_start & !0xFFF;
    let size_u64 = u64::try_from(size).ok()?;
    let end_raw = virt_start.checked_add(size_u64)?;
    let end_aligned = end_raw.checked_add(0xFFF)? & !0xFFF;
    if start_aligned < 0x1000 || end_aligned > USER_RANGE_LIMIT {
        return None;
    }
    let page_count = usize::try_from((end_aligned - start_aligned) / PAGE_SIZE).ok()?;
    let mut mapped_pages = alloc::vec::Vec::new();
    mapped_pages.try_reserve_exact(page_count).ok()?;

    let l4_virt = VirtAddr::new(cr3_phys + hhdm);
    let l4_table: &'static mut PageTable = unsafe { &mut *l4_virt.as_mut_ptr() };
    let mut mapper = unsafe { OffsetPageTable::new(l4_table, VirtAddr::new(hhdm)) };

    let mut pmm_guard = PMM.lock();
    let pmm = pmm_guard.as_mut()?;

    let parent_flags = PageTableFlags::PRESENT | PageTableFlags::WRITABLE | PageTableFlags::USER_ACCESSIBLE;
    let flags = parent_flags;
    let is_active_cr3 = current_cr3() == cr3_phys;
    let mut newly_mapped = 0usize;

    let mut vaddr = start_aligned;
    while vaddr < end_aligned {
        let page = Page::<Size4KiB>::containing_address(VirtAddr::new(vaddr));
        if mapper.translate_page(page).is_err() {
            let Some(phys) = pmm.alloc_frame() else {
                drop(mapper);
                rollback_user_mappings(cr3_phys, hhdm, &mapped_pages, pmm, is_active_cr3);
                prune_empty_user_tables(cr3_phys, hhdm, vaddr, pmm, is_active_cr3);
                return None;
            };
            unsafe {
                core::ptr::write_bytes(pmm.phys_to_virt(phys) as *mut u8, 0, PAGE_SIZE as usize);
            }
            let frame = PhysFrame::<Size4KiB>::containing_address(PhysAddr::new(phys));
            unsafe {
                if mapper.map_to_with_table_flags(page, frame, flags, parent_flags, pmm).is_err() {
                    pmm.free_frame(phys);
                    drop(mapper);
                    rollback_user_mappings(cr3_phys, hhdm, &mapped_pages, pmm, is_active_cr3);
                    prune_empty_user_tables(cr3_phys, hhdm, vaddr, pmm, is_active_cr3);
                    return None;
                }
            }
            mapped_pages.push((vaddr, phys));
            if is_active_cr3 {
                tlb::flush(VirtAddr::new(vaddr));
            }
            newly_mapped += 1;
        }
        vaddr += PAGE_SIZE;
    }

    Some(newly_mapped)
}

fn rollback_user_mappings(
    cr3_phys: u64,
    hhdm: u64,
    mapped: &[(u64, u64)],
    pmm: &mut super::pmm::PhysicalMemoryManager,
    is_active: bool,
) {
    for &(vaddr, phys) in mapped.iter().rev() {
        let idx = [
            ((vaddr >> 39) & 0x1FF) as usize,
            ((vaddr >> 30) & 0x1FF) as usize,
            ((vaddr >> 21) & 0x1FF) as usize,
            ((vaddr >> 12) & 0x1FF) as usize,
        ];
        let l4 = unsafe { &*((cr3_phys + hhdm) as *const PageTable) };
        if !l4[idx[0]].flags().contains(PageTableFlags::PRESENT) { continue; }
        let pdpt_phys = l4[idx[0]].addr().as_u64();
        let l3 = unsafe { &*((pdpt_phys + hhdm) as *const PageTable) };
        if !l3[idx[1]].flags().contains(PageTableFlags::PRESENT) { continue; }
        let pd_phys = l3[idx[1]].addr().as_u64();
        let l2 = unsafe { &*((pd_phys + hhdm) as *const PageTable) };
        if !l2[idx[2]].flags().contains(PageTableFlags::PRESENT) { continue; }
        let pt_phys = l2[idx[2]].addr().as_u64();

        {
            let pt = unsafe { &mut *((pt_phys + hhdm) as *mut PageTable) };
            let entry = &mut pt[idx[3]];
            if entry.flags().contains(PageTableFlags::PRESENT) && entry.addr().as_u64() == phys {
                entry.set_unused();
                pmm.free_frame(phys);
            }
        }
        if is_active { tlb::flush(VirtAddr::new(vaddr)); }
        prune_empty_user_tables(cr3_phys, hhdm, vaddr, pmm, is_active);
    }
}

fn prune_empty_user_tables(
    cr3_phys: u64,
    hhdm: u64,
    vaddr: u64,
    pmm: &mut super::pmm::PhysicalMemoryManager,
    is_active: bool,
) {
    let idx = [
        ((vaddr >> 39) & 0x1FF) as usize,
        ((vaddr >> 30) & 0x1FF) as usize,
        ((vaddr >> 21) & 0x1FF) as usize,
        ((vaddr >> 12) & 0x1FF) as usize,
    ];
    let l4 = unsafe { &*((cr3_phys + hhdm) as *const PageTable) };
    if !l4[idx[0]].flags().contains(PageTableFlags::PRESENT) { return; }
    let pdpt_phys = l4[idx[0]].addr().as_u64();
    let l3 = unsafe { &*((pdpt_phys + hhdm) as *const PageTable) };
    if !l3[idx[1]].flags().contains(PageTableFlags::PRESENT)
        || l3[idx[1]].flags().contains(PageTableFlags::HUGE_PAGE)
    {
        return;
    }
    let pd_phys = l3[idx[1]].addr().as_u64();
    let l2 = unsafe { &*((pd_phys + hhdm) as *const PageTable) };
    if !l2[idx[2]].flags().contains(PageTableFlags::PRESENT)
        || l2[idx[2]].flags().contains(PageTableFlags::HUGE_PAGE)
    {
        return;
    }
    let pt_phys = l2[idx[2]].addr().as_u64();

    let pt_empty = unsafe {
        (&*((pt_phys + hhdm) as *const PageTable))
            .iter()
            .all(|e| !e.flags().contains(PageTableFlags::PRESENT))
    };
    if !pt_empty { return; }
    let pd = unsafe { &mut *((pd_phys + hhdm) as *mut PageTable) };
    pd[idx[2]].set_unused();
    pmm.free_frame(pt_phys);

    let pd_empty = unsafe {
        (&*((pd_phys + hhdm) as *const PageTable))
            .iter()
            .all(|e| !e.flags().contains(PageTableFlags::PRESENT))
    };
    if !pd_empty { return; }
    let pdpt = unsafe { &mut *((pdpt_phys + hhdm) as *mut PageTable) };
    pdpt[idx[1]].set_unused();
    pmm.free_frame(pd_phys);

    let pdpt_empty = unsafe {
        (&*((pdpt_phys + hhdm) as *const PageTable))
            .iter()
            .all(|e| !e.flags().contains(PageTableFlags::PRESENT))
    };
    if pdpt_empty {
        let pml4 = unsafe { &mut *((cr3_phys + hhdm) as *mut PageTable) };
        pml4[idx[0]].set_unused();
        pmm.free_frame(pdpt_phys);
        if is_active { tlb::flush(VirtAddr::new(vaddr)); }
    }
}

/// Verifica (sem causar #PF) se todo o intervalo `[vaddr, vaddr+len)` esta mapeado como
/// `USER_ACCESSIBLE` (e `WRITABLE`, se pedido) na tabela CR3 ativa. Usado por toda syscall
/// antes de tocar em ponteiros vindos do Ring 3!
pub fn user_range_ok(vaddr: u64, len: usize, need_write: bool) -> bool {
    if len == 0 {
        return true;
    }
    let Ok(len_u64) = u64::try_from(len) else { return false; };
    let Some(end) = vaddr.checked_add(len_u64) else { return false; };
    if vaddr < 0x1000 || end <= vaddr || end > USER_RANGE_LIMIT {
        return false;
    }
    let hhdm = HHDM_OFFSET.load(Ordering::Relaxed);
    let cr3 = current_cr3();
    let mut page = vaddr & !0xFFF;
    while page < end {
        if !user_page_ok(cr3, hhdm, page, need_write) {
            if !crate::subsystems::linux::try_handle_demand_page_fault(page)
                || !user_page_ok(cr3, hhdm, page, need_write)
            {
                return false;
            }
        }
        let Some(next) = page.checked_add(PAGE_SIZE) else { return false; };
        page = next;
    }
    true
}

pub fn user_page_present(addr: u64) -> bool {
    if addr < 0x1000 || addr >= USER_RANGE_LIMIT {
        return false;
    }
    user_page_ok(current_cr3(), HHDM_OFFSET.load(Ordering::Relaxed), addr, false)
}

#[inline]
#[allow(dead_code)]
pub fn nx_supported() -> bool {
    NX_SUPPORTED.load(Ordering::Acquire)
}

/// Altera atomicamentre as permissoes de todas as paginas de usuario no intervalo
/// `[addr, addr + size)` dentro de `cr3_phys`.
/// - Valida TODO o intervalo antes de modificar qualquer PTE (zero alteracao parcial!).
/// - Preserva isolamento de processo (somente PML4[0..256] e `USER_ACCESSIBLE`).
/// - Atualiza a TLB quando `cr3_phys == current_cr3()`.
/// Retorna `Ok(old_win32_protect)` da primeira pagina ou `Err(win32_error_code)`.
pub fn protect_user_range(
    cr3_phys: u64,
    addr: u64,
    size: usize,
    new_writable: bool,
    new_no_exec: bool,
) -> Result<u32, u32> {
    if size == 0 || cr3_phys == 0 || cr3_phys == kernel_cr3() {
        return Err(87); // ERROR_INVALID_PARAMETER
    }
    let size_u64 = u64::try_from(size).map_err(|_| 487u32)?;
    let end_raw = addr.checked_add(size_u64).ok_or(487u32)?; // ERROR_INVALID_ADDRESS
    let start_aligned = addr & !0xFFF;
    let end_aligned = end_raw.checked_add(0xFFF).ok_or(487u32)? & !0xFFF;
    if end_raw <= addr || start_aligned < 0x1000 || end_aligned > USER_RANGE_LIMIT {
        return Err(487); // ERROR_INVALID_ADDRESS
    }
    if new_writable && !new_no_exec {
        WX_VIOLATIONS.fetch_add(1, Ordering::Relaxed);
        crate::subsystems::audit::record("WX", crate::sched::current_pid(), "Solicitacao RWX em pagina de usuario");
        if STRICT_WX.load(Ordering::Acquire) && !is_jit_wx_exempt(cr3_phys) {
            return Err(5); // ERROR_ACCESS_DENIED (strict W^X policy)
        }
    }

    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let nx_ok = NX_SUPPORTED.load(Ordering::Acquire);

    // Passo 1: validar todas as paginas e ler a protecao anterior da primeira pagina.
    let mut first_old_protect: Option<u32> = None;
    let mut vaddr = start_aligned;
    while vaddr < end_aligned {
        let idx = [
            ((vaddr >> 39) & 0x1FF) as usize,
            ((vaddr >> 30) & 0x1FF) as usize,
            ((vaddr >> 21) & 0x1FF) as usize,
            ((vaddr >> 12) & 0x1FF) as usize,
        ];
        let mut table_phys = cr3_phys;
        let mut leaf_flags: Option<PageTableFlags> = None;
        for (level, &i) in idx.iter().enumerate() {
            let table: &PageTable = unsafe { &*((table_phys + hhdm) as *const PageTable) };
            let flags = table[i].flags();
            if !flags.contains(PageTableFlags::PRESENT) || !flags.contains(PageTableFlags::USER_ACCESSIBLE) {
                return Err(487); // ERROR_INVALID_ADDRESS
            }
            if level < 3 {
                if flags.contains(PageTableFlags::HUGE_PAGE) {
                    return Err(487);
                }
                table_phys = table[i].addr().as_u64();
            } else {
                leaf_flags = Some(flags);
            }
        }
        let f = leaf_flags.ok_or(487u32)?;
        if first_old_protect.is_none() {
            let was_w = f.contains(PageTableFlags::WRITABLE);
            let was_nx = nx_ok && f.contains(PageTableFlags::NO_EXECUTE);
            let old = match (was_w, was_nx) {
                (true, false) => 0x40,  // PAGE_EXECUTE_READWRITE
                (false, false) => 0x20, // PAGE_EXECUTE_READ
                (true, true) => 0x04,   // PAGE_READWRITE
                (false, true) => 0x02,  // PAGE_READONLY
            };
            first_old_protect = Some(old);
        }
        vaddr += PAGE_SIZE;
    }

    // Passo 2: aplicar novas flags em todas as paginas (garantidamente validas) e invalidar TLB.
    let is_active = current_cr3() == cr3_phys;
    let mut vaddr = start_aligned;
    while vaddr < end_aligned {
        let idx = [
            ((vaddr >> 39) & 0x1FF) as usize,
            ((vaddr >> 30) & 0x1FF) as usize,
            ((vaddr >> 21) & 0x1FF) as usize,
            ((vaddr >> 12) & 0x1FF) as usize,
        ];
        let mut table_phys = cr3_phys;
        for (level, &i) in idx.iter().enumerate() {
            let table: &mut PageTable = unsafe { &mut *((table_phys + hhdm) as *mut PageTable) };
            if level < 3 {
                table_phys = table[i].addr().as_u64();
            } else {
                let mut flags = table[i].flags();
                flags.set(PageTableFlags::WRITABLE, new_writable);
                if nx_ok {
                    flags.set(PageTableFlags::NO_EXECUTE, new_no_exec);
                }
                let paddr = table[i].addr();
                table[i].set_addr(paddr, flags);
            }
        }
        if is_active {
            tlb::flush(VirtAddr::new(vaddr));
        }
        vaddr += PAGE_SIZE;
    }

    Ok(first_old_protect.unwrap_or(0x04))
}

fn user_page_ok(cr3: u64, hhdm: u64, vaddr: u64, need_write: bool) -> bool {
    let idx = [
        ((vaddr >> 39) & 0x1FF) as usize,
        ((vaddr >> 30) & 0x1FF) as usize,
        ((vaddr >> 21) & 0x1FF) as usize,
        ((vaddr >> 12) & 0x1FF) as usize,
    ];
    let mut table_phys = cr3;
    for (level, &i) in idx.iter().enumerate() {
        let table: &PageTable = unsafe { &*((table_phys + hhdm) as *const PageTable) };
        let flags = table[i].flags();
        if !flags.contains(PageTableFlags::PRESENT) || !flags.contains(PageTableFlags::USER_ACCESSIBLE) {
            return false;
        }
        if need_write && !flags.contains(PageTableFlags::WRITABLE) {
            return false;
        }
        if level < 3 && flags.contains(PageTableFlags::HUGE_PAGE) {
            return true;
        }
        table_phys = table[i].addr().as_u64();
    }
    true
}

pub fn map_mmio_page(phys_addr: u64) -> Option<u64> {
    map_mmio_region(phys_addr, 4096)
}

/// Invalidates TLB entries for `[start, start + len)` on the current CPU.
#[allow(dead_code)]
pub fn tlb_flush_range(start: u64, len: usize) {
    let mut addr = start & !0xFFF;
    let end = start.saturating_add(len as u64);
    let pages = ((end.saturating_sub(addr)) as usize).div_ceil(4096);
    if pages > 64 {
        let cr3 = current_cr3();
        unsafe {
            core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nostack, preserves_flags));
        }
        return;
    }
    while addr < end {
        x86_64::instructions::tlb::flush(VirtAddr::new(addr));
        addr = addr.saturating_add(4096);
    }
}

/// Checks whether `vaddr` falls in a classic unmapped stack guard zone below `stack_base`.
#[allow(dead_code)]
pub fn is_guard_page(vaddr: u64, stack_base: u64) -> bool {
    stack_base >= 4096 && vaddr >= stack_base - 4096 && vaddr < stack_base
}

pub fn map_mmio_region(phys_addr: u64, size: usize) -> Option<u64> {
    let _guard = VMM_LOCK.lock();
    let hhdm = HHDM_OFFSET.load(Ordering::SeqCst);
    let k_cr3 = KERNEL_CR3.load(Ordering::SeqCst);
    let page_offset = phys_addr & 0xFFF;
    let phys_aligned = phys_addr & !0xFFF;
    let total_size = (page_offset as usize) + size.max(1);
    let pages = total_size.div_ceil(4096);

    let virt_base = NEXT_MMIO_VIRT.fetch_add((pages as u64) * 4096, Ordering::SeqCst);

    let l4_virt = VirtAddr::new(k_cr3 + hhdm);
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

/// Contiguous, present user mappings for the active address space (/proc/self/maps).
pub fn user_mappings()->alloc::vec::Vec<(u64,u64)>{
    fn walk(table:u64,base:u64,shift:u32,out:&mut alloc::vec::Vec<(u64,u64)>){
        let pt=unsafe{&*((table+hhdm_offset()) as *const PageTable)};
        let limit=if shift==39 {256}else{512};
        for i in 0..limit{
            let flags=pt[i].flags();
            if !flags.contains(PageTableFlags::PRESENT|PageTableFlags::USER_ACCESSIBLE){continue;}
            let start=base+((i as u64)<<shift);
            if shift>12&&!flags.contains(PageTableFlags::HUGE_PAGE){
                walk(pt[i].addr().as_u64(),start,shift-9,out);
            }else{
                let end=start+(1<<shift);
                if let Some(prev)=out.last_mut().filter(|p|p.1==start){prev.1=end;}
                else if out.len()<4096{out.push((start,end));}
            }
        }
    }
    let mut out=alloc::vec::Vec::new();
    walk(current_cr3(),0,39,&mut out);
    out
}

// High anonymous PROT_NONE mappings reserve address space without consuming frames.
static RESERVATIONS: spin::Mutex<alloc::vec::Vec<(u64,u64,u64)>> =
    spin::Mutex::new(alloc::vec::Vec::new());

pub fn reserve_high(hint: u64, size: u64) -> Option<u64> {
    let id = current_cr3();
    let mut ranges = RESERVATIONS.lock();
    let mut start = hint & !4095;
    if !(0x1_0000_0000..0x7000_0000_0000).contains(&start) {
        start = 0x10_0000_0000;
    }
    loop {
        let end = start.checked_add(size)?;
        if end >= 0x7fff_ffff_f000 { return None; }
        if let Some(r) = ranges.iter().find(|r| r.0 == id && r.1 < end && r.2 > start) {
            start = r.2;
        } else {
            ranges.push((id, start, end));
            return Some(start);
        }
    }
}

pub fn high_reserved(start: u64, len: u64) -> bool {
    let id = current_cr3();
    RESERVATIONS.lock().iter().any(|r| r.0 == id && r.1 <= start && start.saturating_add(len) <= r.2)
}

// A file and each address space using it hold a reference to the backing frames.
// BIT_9 prevents the address-space destructor from freeing those frames twice.
use alloc::{sync::Arc, vec::Vec};

#[derive(Default)]
pub struct SharedFrames(Vec<u64>);

impl Drop for SharedFrames {
    fn drop(&mut self) {
        if let Some(pmm) = PMM.lock().as_mut() {
            for frame in self.0.drain(..) { pmm.free_frame(frame); }
        }
    }
}

type SharedMapping = Arc<Mutex<SharedFrames>>;
static SHARED_VIEWS: Mutex<Vec<(u64, SharedMapping)>> = Mutex::new(Vec::new());

pub fn map_shared_file(backing: &SharedMapping, dst: u64, offset: usize, size: usize,
                       writable: bool, initial: &[u8]) -> Option<usize> {
    let end = offset.checked_add(size)?;
    if (dst | offset as u64 | size as u64) & 4095 != 0 || end > 256 * 1024 * 1024
        || dst < 4096 || dst.checked_add(size as u64)? >= 0x7fff_ffff_f000 {
        return None;
    }
    let _guard = VMM_LOCK.lock();
    let cr3 = current_cr3();
    let mut views = SHARED_VIEWS.lock();
    if !views.iter().any(|(owner, frames)| *owner == cr3 && Arc::ptr_eq(frames, backing)) {
        views.push((cr3, backing.clone()));
    }
    drop(views);
    let mut frames = backing.lock();
    let hhdm = hhdm_offset();
    let table = unsafe { &mut *((cr3 + hhdm) as *mut PageTable) };
    let mut mapper = unsafe { OffsetPageTable::new(table, VirtAddr::new(hhdm)) };
    let mut guard = PMM.lock();
    let pmm = guard.as_mut()?;
    let parent = PageTableFlags::PRESENT | PageTableFlags::USER_ACCESSIBLE | PageTableFlags::WRITABLE;
    let mut flags = parent | PageTableFlags::BIT_9;
    flags.set(PageTableFlags::WRITABLE, writable);
    let before = frames.0.len();
    while frames.0.len() < end / 4096 {
        let phys = pmm.alloc_frame()?;
        let ptr = pmm.phys_to_virt(phys) as *mut u8;
        let pos = frames.0.len() * 4096;
        unsafe {
            core::ptr::write_bytes(ptr, 0, 4096);
            if pos < initial.len() {
                core::ptr::copy_nonoverlapping(initial.as_ptr().add(pos), ptr, (initial.len()-pos).min(4096));
            }
        }
        frames.0.push(phys);
    }
    for i in (0..size).step_by(4096) {
        let to = Page::<Size4KiB>::containing_address(VirtAddr::new(dst+i as u64));
        let frame = PhysFrame::containing_address(PhysAddr::new(frames.0[(offset+i)/4096]));
        unsafe { mapper.map_to_with_table_flags(to, frame, flags, parent, pmm).ok()?.flush(); }
    }
    Some(frames.0.len()-before)
}

// Copy-on-Write (CoW) snapshot for fork(). Never copy the kernel half or large MMIO pages.
pub fn fork_address_space() -> Option<(u64, usize)> {
    fn copy_level(pmm: &mut super::pmm::PhysicalMemoryManager, src: u64, dst: u64, level: u8) -> Option<usize> {
        let from = unsafe { &mut *(pmm.phys_to_virt(src) as *mut PageTable) };
        let to = unsafe { &mut *(pmm.phys_to_virt(dst) as *mut PageTable) };
        let mut pages = 0;
        for i in 0..if level == 4 { 256 } else { 512 } {
            let mut flags = from[i].flags();
            if !flags.contains(PageTableFlags::PRESENT | PageTableFlags::USER_ACCESSIBLE) { continue; }
            if flags.contains(PageTableFlags::HUGE_PAGE) { return None; }
            if level == 1 {
                if flags.contains(PageTableFlags::BIT_9) {
                    to[i] = from[i].clone();
                    continue;
                }
                let old = from[i].addr().as_u64();
                // Mark both parent and child read-only + COW_FLAG (BIT_10) for zero-copy fork.
                if flags.contains(PageTableFlags::WRITABLE) || flags.contains(COW_FLAG) {
                    flags.remove(PageTableFlags::WRITABLE);
                    flags.insert(COW_FLAG);
                    from[i].set_addr(PhysAddr::new(old), flags);
                }
                cow_ref_inc(old);
                to[i].set_addr(PhysAddr::new(old), flags);
                pages += 1;
            } else {
                let old = from[i].addr().as_u64();
                let new = pmm.alloc_frame()?;
                let ptr = pmm.phys_to_virt(new) as *mut u8;
                unsafe { core::ptr::write_bytes(ptr, 0, 4096); }
                flags.remove(PageTableFlags::BIT_9);
                to[i].set_addr(PhysAddr::new(new), flags);
                pages += copy_level(pmm, old, new, level - 1)?;
            }
        }
        Some(pages)
    }
    let parent = current_cr3();
    let child = create_user_cr3()?;
    let copied = {
        let _guard = VMM_LOCK.lock();
        let mut guard = PMM.lock();
        guard.as_mut().and_then(|p| copy_level(p, parent, child, 4))
    };
    let Some(count) = copied else {
        destroy_user_cr3(child);
        return None;
    };
    // Flush parent TLB so CoW read-only transitions take effect immediately.
    tlb::flush_all();
    let mut views = SHARED_VIEWS.lock();
    for i in 0..views.len() {
        if views[i].0 == parent {
            let backing = views[i].1.clone();
            views.push((child, backing));
        }
    }
    drop(views);
    crate::subsystems::linux::clone_demand_maps(parent, child);
    let mut ranges = RESERVATIONS.lock();
    for i in 0..ranges.len() {
        let (id, lo, hi) = ranges[i];
        if id == parent { ranges.push((child, lo, hi)); }
    }
    Some((child, count))
}
