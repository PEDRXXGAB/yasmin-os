use limine::memmap;
use limine::request::MemmapResponse;
use spin::Mutex;
use x86_64::PhysAddr;
use x86_64::structures::paging::{FrameAllocator, PhysFrame, Size4KiB};

pub const PAGE_SIZE: u64 = 4096;

#[derive(Clone, Copy)]
pub struct MemoryStats {
    pub total_usable_bytes: u64,
    pub free_bytes: u64,
    #[allow(dead_code)]
    pub pmm_bitmap_bytes: u64,
    pub allocated_by_kernel_bytes: u64,
}

pub struct PhysicalMemoryManager {
    bitmap: &'static mut [u8],
    total_span_frames: usize,
    total_usable_frames: usize,
    free_frames: usize,
    bitmap_frames: usize,
    next_hint: usize,
    hhdm_offset: u64,
}

impl PhysicalMemoryManager {
    fn init(memmap_resp: &MemmapResponse, hhdm_offset: u64) -> Option<Self> {
        let mut highest_usable_addr = 0u64;
        let mut total_usable_frames = 0usize;

        for entry in memmap_resp.entries() {
            if entry.type_ == memmap::MEMMAP_USABLE {
                let end = entry.base + entry.length;
                if end > highest_usable_addr {
                    highest_usable_addr = end;
                }
                total_usable_frames += (entry.length / PAGE_SIZE) as usize;
            }
        }

        if highest_usable_addr == 0 {
            return None;
        }

        let total_span_frames = (highest_usable_addr / PAGE_SIZE) as usize;
        let bitmap_bytes = total_span_frames.div_ceil(8);
        let bitmap_frames = bitmap_bytes.div_ceil(PAGE_SIZE as usize);
        let bitmap_alloc_bytes = (bitmap_frames as u64) * PAGE_SIZE;

        let mut bitmap_phys: Option<u64> = None;
        for entry in memmap_resp.entries() {
            if entry.type_ == memmap::MEMMAP_USABLE && entry.length >= bitmap_alloc_bytes && entry.base >= PAGE_SIZE {
                bitmap_phys = Some(entry.base);
                break;
            }
        }

        let bitmap_phys = bitmap_phys?;
        let bitmap_virt = (bitmap_phys + hhdm_offset) as *mut u8;
        let bitmap = unsafe { core::slice::from_raw_parts_mut(bitmap_virt, bitmap_bytes) };
        bitmap.fill(0xFF);

        let mut pmm = Self {
            bitmap,
            total_span_frames,
            total_usable_frames,
            free_frames: 0,
            bitmap_frames,
            next_hint: 1,
            hhdm_offset,
        };

        for entry in memmap_resp.entries() {
            if entry.type_ == memmap::MEMMAP_USABLE {
                let start_frame = (entry.base / PAGE_SIZE) as usize;
                let count = (entry.length / PAGE_SIZE) as usize;
                for frame in start_frame..(start_frame + count) {
                    if frame > 0 && frame < pmm.total_span_frames {
                        pmm.clear_bit(frame);
                        pmm.free_frames += 1;
                    }
                }
            }
        }

        let bm_start = (bitmap_phys / PAGE_SIZE) as usize;
        for frame in bm_start..(bm_start + bitmap_frames) {
            if !pmm.is_used(frame) {
                pmm.set_bit(frame);
                pmm.free_frames = pmm.free_frames.saturating_sub(1);
            }
        }

        Some(pmm)
    }

    #[inline]
    fn is_used(&self, frame: usize) -> bool {
        if frame >= self.total_span_frames {
            return true;
        }
        (self.bitmap[frame / 8] & (1 << (frame % 8))) != 0
    }

    #[inline]
    fn set_bit(&mut self, frame: usize) {
        if frame < self.total_span_frames {
            self.bitmap[frame / 8] |= 1 << (frame % 8);
        }
    }

    #[inline]
    fn clear_bit(&mut self, frame: usize) {
        if frame < self.total_span_frames {
            self.bitmap[frame / 8] &= !(1 << (frame % 8));
        }
    }

    pub fn alloc_frame(&mut self) -> Option<u64> {
        for offset in 0..self.total_span_frames {
            let idx = (self.next_hint + offset) % self.total_span_frames;
            if idx == 0 {
                continue;
            }
            if !self.is_used(idx) {
                self.set_bit(idx);
                self.free_frames = self.free_frames.saturating_sub(1);
                self.next_hint = (idx + 1) % self.total_span_frames;
                return Some((idx as u64) * PAGE_SIZE);
            }
        }
        None
    }

    pub fn alloc_contiguous(&mut self, pages: usize) -> Option<u64> {
        if pages == 0 {
            return None;
        }
        let mut run_start = 1usize;
        let mut run_len = 0usize;
        for idx in 1..self.total_span_frames {
            if !self.is_used(idx) {
                if run_len == 0 {
                    run_start = idx;
                }
                run_len += 1;
                if run_len == pages {
                    for f in run_start..(run_start + pages) {
                        self.set_bit(f);
                    }
                    self.free_frames = self.free_frames.saturating_sub(pages);
                    return Some((run_start as u64) * PAGE_SIZE);
                }
            } else {
                run_len = 0;
            }
        }
        None
    }

    #[allow(dead_code)]
    pub fn free_frame(&mut self, phys_addr: u64) {
        let idx = (phys_addr / PAGE_SIZE) as usize;
        if idx > 0 && idx < self.total_span_frames && self.is_used(idx) {
            self.clear_bit(idx);
            self.free_frames += 1;
            if idx < self.next_hint {
                self.next_hint = idx;
            }
        }
    }

    pub fn phys_to_virt(&self, phys: u64) -> u64 {
        phys + self.hhdm_offset
    }

    pub fn stats(&self) -> MemoryStats {
        let used_frames = self.total_usable_frames.saturating_sub(self.free_frames);
        MemoryStats {
            total_usable_bytes: (self.total_usable_frames as u64) * PAGE_SIZE,
            free_bytes: (self.free_frames as u64) * PAGE_SIZE,
            pmm_bitmap_bytes: (self.bitmap_frames as u64) * PAGE_SIZE,
            allocated_by_kernel_bytes: (used_frames as u64) * PAGE_SIZE,
        }
    }
}

unsafe impl FrameAllocator<Size4KiB> for PhysicalMemoryManager {
    fn allocate_frame(&mut self) -> Option<PhysFrame<Size4KiB>> {
        let phys = self.alloc_frame()?;
        let virt = self.phys_to_virt(phys) as *mut u8;
        unsafe {
            core::ptr::write_bytes(virt, 0, PAGE_SIZE as usize);
        }
        Some(PhysFrame::containing_address(PhysAddr::new(phys)))
    }
}

pub static PMM: Mutex<Option<PhysicalMemoryManager>> = Mutex::new(None);

pub fn init(memmap_resp: &MemmapResponse, hhdm_offset: u64) -> Option<MemoryStats> {
    let pmm = PhysicalMemoryManager::init(memmap_resp, hhdm_offset)?;
    let stats = pmm.stats();
    *PMM.lock() = Some(pmm);
    Some(stats)
}

pub fn current_stats() -> Option<MemoryStats> {
    PMM.lock().as_ref().map(|p| p.stats())
}

/// Returns the largest contiguous free frame run hint (for HugePage 2 MiB readiness).
#[allow(dead_code)]
pub fn largest_free_run_frames() -> usize {
    let guard = PMM.lock();
    let Some(pmm) = guard.as_ref() else {
        return 0;
    };
    let mut best = 0usize;
    let mut cur = 0usize;
    let span = pmm.bitmap.len() * 8;
    for idx in 0..span {
        if !pmm.is_used(idx) {
            cur += 1;
            if cur > best {
                best = cur;
            }
        } else {
            cur = 0;
        }
    }
    best
}

static SWAP_CONFIGURED_BYTES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static SWAP_USED_BYTES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

#[allow(dead_code)]
pub fn configure_swap(total_bytes: u64) {
    SWAP_CONFIGURED_BYTES.store(total_bytes, core::sync::atomic::Ordering::Release);
    SWAP_USED_BYTES.store(0, core::sync::atomic::Ordering::Release);
}

#[allow(dead_code)]
pub fn swap_status() -> (u64, u64) {
    (
        SWAP_CONFIGURED_BYTES.load(core::sync::atomic::Ordering::Acquire),
        SWAP_USED_BYTES.load(core::sync::atomic::Ordering::Acquire),
    )
}
