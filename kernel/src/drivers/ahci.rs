use core::sync::atomic::{Ordering, fence};
use spin::Mutex;

use crate::drivers::pci;
use crate::memory::pmm::{PAGE_SIZE, PMM};
use crate::memory::vmm;
use crate::serial_println;

// A single transfer covers the EXT2 read-ahead window when contiguous.
const DMA_PAGES: usize = 16;
const SATA_SIG_ATA: u32 = 0x0000_0101;
const ATA_CMD_READ_DMA_EX: u8 = 0x25;
const ATA_CMD_WRITE_DMA_EX: u8 = 0x35;
const ATA_CMD_CACHE_FLUSH_EXT: u8 = 0xEA;

pub struct AhciDrive {
    pub port_num: usize,
    port_base: u64,
    clb_virt: u64,
    ctba_phys: u64,
    ctba_virt: u64,
    dma_phys: u64,
    dma_virt: u64,
    dma_sectors: u16,
}

impl AhciDrive {
    #[inline]
    fn read_port(&self, reg: u64) -> u32 {
        unsafe { core::ptr::read_volatile((self.port_base + reg) as *const u32) }
    }

    #[inline]
    fn write_port(&self, reg: u64, val: u32) {
        unsafe { core::ptr::write_volatile((self.port_base + reg) as *mut u32, val) }
    }

    fn wait_ready(&self) -> Result<(), &'static str> {
        for _ in 0..2_000_000u32 {
            if (self.read_port(0x20) & 0x88) == 0 {
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err("DISCO SATA OCUPADO")
    }

    fn issue_and_wait(&self) -> Result<(), &'static str> {
        fence(Ordering::SeqCst);
        self.write_port(0x38, 1);

        for _ in 0..8_000_000u32 {
            if (self.read_port(0x38) & 1) == 0 {
                break;
            }
            if (self.read_port(0x10) & (1 << 30)) != 0 {
                return Err("ERRO DMA AHCI");
            }
            core::hint::spin_loop();
        }
        if (self.read_port(0x38) & 1) != 0 {
            return Err("TIMEOUT AHCI");
        }
        if (self.read_port(0x10) & (1 << 30)) != 0 {
            return Err("ERRO TASK FILE AHCI");
        }
        fence(Ordering::SeqCst);
        Ok(())
    }

    pub fn read_sectors(&self, mut lba: u64, mut count: u16, out: &mut [u8]) -> Result<(), &'static str> {
        if out.len() < (count as usize) * 512 {
            return Err("BUFFER PEQUENO");
        }
        let mut off = 0usize;
        while count > 0 {
            let chunk = count.min(self.dma_sectors);
            let bytes = (chunk as usize) * 512;
            self.dma_transfer(lba, chunk, false)?;
            unsafe {
                core::ptr::copy_nonoverlapping(self.dma_virt as *const u8, out[off..off + bytes].as_mut_ptr(), bytes);
            }
            lba += chunk as u64;
            count -= chunk;
            off += bytes;
        }
        Ok(())
    }

    pub fn write_sectors(&self, mut lba: u64, mut count: u16, data: &[u8]) -> Result<(), &'static str> {
        if data.len() < (count as usize) * 512 {
            return Err("DADOS INSUFICIENTES PARA ESCRITA");
        }
        let mut off = 0usize;
        while count > 0 {
            let chunk = count.min(8);
            let bytes = (chunk as usize) * 512;
            unsafe {
                core::ptr::copy_nonoverlapping(data[off..off + bytes].as_ptr(), self.dma_virt as *mut u8, bytes);
            }
            self.dma_transfer(lba, chunk, true)?;
            lba += chunk as u64;
            count -= chunk;
            off += bytes;
        }
        self.flush_cache()
    }

    fn dma_transfer(&self, lba: u64, sectors: u16, is_write: bool) -> Result<(), &'static str> {
        self.wait_ready()?;
        self.write_port(0x10, 0xFFFF_FFFF);

        let write_bit = if is_write { 1u32 << 6 } else { 0 };
        let cmd_byte = if is_write { ATA_CMD_WRITE_DMA_EX } else { ATA_CMD_READ_DMA_EX };

        unsafe {
            let hdr = self.clb_virt as *mut u32;
            hdr.add(0).write_volatile((1u32 << 16) | write_bit | 5u32);
            hdr.add(1).write_volatile(0);
            hdr.add(2).write_volatile((self.ctba_phys & 0xFFFF_FFFF) as u32);
            hdr.add(3).write_volatile((self.ctba_phys >> 32) as u32);

            core::ptr::write_bytes(self.ctba_virt as *mut u8, 0, 256);
            let fis = self.ctba_virt as *mut u8;
            fis.add(0).write_volatile(0x27);
            fis.add(1).write_volatile(0x80);
            fis.add(2).write_volatile(cmd_byte);
            fis.add(4).write_volatile((lba & 0xFF) as u8);
            fis.add(5).write_volatile(((lba >> 8) & 0xFF) as u8);
            fis.add(6).write_volatile(((lba >> 16) & 0xFF) as u8);
            fis.add(7).write_volatile(0x40);
            fis.add(8).write_volatile(((lba >> 24) & 0xFF) as u8);
            fis.add(9).write_volatile(((lba >> 32) & 0xFF) as u8);
            fis.add(10).write_volatile(((lba >> 40) & 0xFF) as u8);
            fis.add(12).write_volatile((sectors & 0xFF) as u8);
            fis.add(13).write_volatile((sectors >> 8) as u8);

            let prdt = (self.ctba_virt + 0x80) as *mut u32;
            prdt.add(0).write_volatile((self.dma_phys & 0xFFFF_FFFF) as u32);
            prdt.add(1).write_volatile((self.dma_phys >> 32) as u32);
            prdt.add(2).write_volatile(0);
            prdt.add(3).write_volatile(((sectors as u32) * 512) - 1);
        }

        self.issue_and_wait()
    }

    fn flush_cache(&self) -> Result<(), &'static str> {
        self.wait_ready()?;
        self.write_port(0x10, 0xFFFF_FFFF);

        unsafe {
            let hdr = self.clb_virt as *mut u32;
            hdr.add(0).write_volatile(5u32); // CFL=5, PRDTL=0 (sem buffer DMA)
            hdr.add(1).write_volatile(0);
            hdr.add(2).write_volatile((self.ctba_phys & 0xFFFF_FFFF) as u32);
            hdr.add(3).write_volatile((self.ctba_phys >> 32) as u32);

            core::ptr::write_bytes(self.ctba_virt as *mut u8, 0, 64);
            let fis = self.ctba_virt as *mut u8;
            fis.add(0).write_volatile(0x27);
            fis.add(1).write_volatile(0x80);
            fis.add(2).write_volatile(ATA_CMD_CACHE_FLUSH_EXT);
            fis.add(7).write_volatile(0x40);
        }

        self.issue_and_wait()
    }
}

static AHCI_DRIVE: Mutex<Option<AhciDrive>> = Mutex::new(None);

fn alloc_zeroed_dma(pages: usize) -> Option<(u64, u64)> {
    let mut guard = PMM.lock();
    let pmm = guard.as_mut()?;
    let phys = if pages == 1 { pmm.alloc_frame()? } else { pmm.alloc_contiguous(pages)? };
    let virt = pmm.phys_to_virt(phys);
    unsafe { core::ptr::write_bytes(virt as *mut u8, 0, pages * PAGE_SIZE as usize); }
    Some((phys, virt))
}

fn stop_port_cmd(port_base: u64) {
    unsafe {
        let cmd_ptr = (port_base + 0x18) as *mut u32;
        let mut cmd = cmd_ptr.read_volatile();
        cmd &= !0x01;
        cmd &= !0x10;
        cmd_ptr.write_volatile(cmd);
        for _ in 0..1_000_000u32 {
            let c = cmd_ptr.read_volatile();
            if (c & (1 << 14)) == 0 && (c & (1 << 15)) == 0 { break; }
            core::hint::spin_loop();
        }
    }
}

fn start_port_cmd(port_base: u64) {
    unsafe {
        let cmd_ptr = (port_base + 0x18) as *mut u32;
        for _ in 0..1_000_000u32 {
            if (cmd_ptr.read_volatile() & (1 << 15)) == 0 { break; }
            core::hint::spin_loop();
        }
        let mut cmd = cmd_ptr.read_volatile();
        cmd |= 0x10;
        cmd_ptr.write_volatile(cmd);
        cmd |= 0x01;
        cmd_ptr.write_volatile(cmd);
    }
}

pub fn init() -> Option<usize> {
    let ahci_dev = pci::find_ahci()?;
    pci::enable_bus_master(&ahci_dev);
    let abar_phys = (ahci_dev.bar5 & 0xFFFF_FFF0) as u64;
    if abar_phys == 0 { return None; }

    let abar_virt = vmm::map_mmio_region(abar_phys, 0x2000)?;
    unsafe {
        let ghc = (abar_virt + 0x04) as *mut u32;
        ghc.write_volatile(ghc.read_volatile() | (1 << 31));
    }

    let pi = unsafe { core::ptr::read_volatile((abar_virt + 0x0C) as *const u32) };
    serial_println!("[AHCI] Controladora mapeada (ABAR={:#x}, PI={:#x})", abar_phys, pi);

    for port in 0usize..32 {
        if (pi & (1 << port)) == 0 { continue; }
        let port_base = abar_virt + 0x100 + (port as u64) * 0x80;
        let ssts = unsafe { core::ptr::read_volatile((port_base + 0x28) as *const u32) };
        if (ssts & 0x0F) != 3 || ((ssts >> 8) & 0x0F) != 1 { continue; }

        let sig = unsafe { core::ptr::read_volatile((port_base + 0x24) as *const u32) };
        if sig == SATA_SIG_ATA {
            stop_port_cmd(port_base);
            let (clb_phys, clb_virt) = alloc_zeroed_dma(1)?;
            let (fb_phys, _) = alloc_zeroed_dma(1)?;
            let (ctba_phys, ctba_virt) = alloc_zeroed_dma(1)?;
            let ((dma_phys, dma_virt), pages) = match alloc_zeroed_dma(DMA_PAGES) {
                Some(buffer) => (buffer, DMA_PAGES),
                None => (alloc_zeroed_dma(1)?, 1),
            };
            let dma_sectors = (pages * PAGE_SIZE as usize / 512) as u16;

            unsafe {
                core::ptr::write_volatile((port_base + 0x00) as *mut u32, (clb_phys & 0xFFFF_FFFF) as u32);
                core::ptr::write_volatile((port_base + 0x04) as *mut u32, (clb_phys >> 32) as u32);
                core::ptr::write_volatile((port_base + 0x08) as *mut u32, (fb_phys & 0xFFFF_FFFF) as u32);
                core::ptr::write_volatile((port_base + 0x0C) as *mut u32, (fb_phys >> 32) as u32);
                core::ptr::write_volatile((port_base + 0x30) as *mut u32, 0xFFFF_FFFF);
                core::ptr::write_volatile((port_base + 0x10) as *mut u32, 0xFFFF_FFFF);
            }

            start_port_cmd(port_base);
            *AHCI_DRIVE.lock() = Some(AhciDrive {
                port_num: port, port_base, clb_virt, ctba_phys, ctba_virt, dma_phys, dma_virt, dma_sectors,
            });
            serial_println!("[AHCI] Disco SATA (Leitura + Escrita DMA) montado na Porta {}!", port);
            return Some(port);
        }
    }
    None
}

const CACHE_SLOTS: usize = 128; // 64 KB direct-mapped sector read-ahead cache

struct SectorCache {
    tags: [u64; CACHE_SLOTS],
    data: alloc::vec::Vec<[u8; 512]>,
}

static SECTOR_CACHE: Mutex<Option<SectorCache>> = Mutex::new(None);

fn ensure_cache(guard: &mut Option<SectorCache>) -> &mut SectorCache {
    if guard.is_none() {
        *guard = Some(SectorCache {
            tags: [u64::MAX; CACHE_SLOTS],
            data: alloc::vec![[0u8; 512]; CACHE_SLOTS],
        });
    }
    guard.as_mut().unwrap()
}

pub fn read_sectors(lba: u64, count: u16, out: &mut [u8]) -> Result<(), &'static str> {
    let total_bytes = (count as usize) * 512;
    if count == 0 || out.len() < total_bytes {
        return AHCI_DRIVE.lock().as_ref().ok_or("SEM DISCO SATA AHCI")?.read_sectors(lba, count, out);
    }
    if count <= 16 {
        let mut cache_g = SECTOR_CACHE.lock();
        let cache = ensure_cache(&mut cache_g);
        let mut all_hit = true;
        for i in 0..(count as usize) {
            let cur = lba + i as u64;
            let slot = (cur as usize) & (CACHE_SLOTS - 1);
            if cache.tags[slot] != cur {
                all_hit = false;
                break;
            }
        }
        if all_hit {
            for i in 0..(count as usize) {
                let slot = ((lba + i as u64) as usize) & (CACHE_SLOTS - 1);
                out[i * 512..(i + 1) * 512].copy_from_slice(&cache.data[slot]);
            }
            return Ok(());
        }
    }
    let res = AHCI_DRIVE.lock().as_ref().ok_or("SEM DISCO SATA AHCI")?.read_sectors(lba, count, out);
    if res.is_ok() {
        let mut cache_g = SECTOR_CACHE.lock();
        let cache = ensure_cache(&mut cache_g);
        let fill = (count as usize).min(CACHE_SLOTS);
        for i in 0..fill {
            let cur = lba + i as u64;
            let slot = (cur as usize) & (CACHE_SLOTS - 1);
            cache.tags[slot] = cur;
            cache.data[slot].copy_from_slice(&out[i * 512..(i + 1) * 512]);
        }
    }
    res
}

pub fn write_sectors(lba: u64, count: u16, data: &[u8]) -> Result<(), &'static str> {
    // Invalida o cache antes da escrita para evitar dados antigos em caso de erro parcial.
    if let Some(ref mut cache) = *SECTOR_CACHE.lock() {
        for i in 0..(count as usize) {
            let Some(cur) = lba.checked_add(i as u64) else {
                break;
            };
            let slot = (cur as usize) & (CACHE_SLOTS - 1);
            if cache.tags[slot] == cur {
                cache.tags[slot] = u64::MAX;
            }
        }
    }
    AHCI_DRIVE
        .lock()
        .as_ref()
        .ok_or("SEM DISCO SATA AHCI")?
        .write_sectors(lba, count, data)
}

#[allow(dead_code)]
pub fn invalidate_cache() {
    if let Some(ref mut cache) = *SECTOR_CACHE.lock() {
        cache.tags.fill(u64::MAX);
    }
}

pub fn is_busy() -> bool {
    AHCI_DRIVE.try_lock().is_none()
}

pub fn active_port() -> Option<usize> {
    AHCI_DRIVE.lock().as_ref().map(|d| d.port_num)
}
