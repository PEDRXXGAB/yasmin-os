use core::sync::atomic::{Ordering, fence};
use spin::Mutex;

use crate::drivers::pci;
use crate::memory::pmm::{PAGE_SIZE, PMM};
use crate::memory::vmm;
use crate::serial_println;

const SATA_SIG_ATA: u32 = 0x0000_0101;

pub struct AhciDrive {
    pub port_num: usize,
    port_base: u64,
    clb_virt: u64,
    ctba_phys: u64,
    ctba_virt: u64,
    dma_phys: u64,
    dma_virt: u64,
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

    pub fn read_sectors(&self, mut lba: u64, mut count: u16, out: &mut [u8]) -> Result<(), &'static str> {
        if out.len() < (count as usize) * 512 {
            return Err("BUFFER PEQUENO");
        }

        let mut out_offset = 0usize;
        while count > 0 {
            // Le ate 8 setores (4096 bytes = 1 pagina DMA) por comando
            let chunk = count.min(8);
            let chunk_bytes = (chunk as usize) * 512;
            self.read_chunk(lba, chunk, &mut out[out_offset..out_offset + chunk_bytes])?;
            lba += chunk as u64;
            count -= chunk;
            out_offset += chunk_bytes;
        }
        Ok(())
    }

    fn read_chunk(&self, lba: u64, sectors: u16, dst: &mut [u8]) -> Result<(), &'static str> {
        // 1. Aguarda disco nao estar ocupado (BSY=bit 7, DRQ=bit 3 em PxTFD)
        for _ in 0..1_000_000u32 {
            if (self.read_port(0x20) & 0x88) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        if (self.read_port(0x20) & 0x88) != 0 {
            return Err("DISCO SATA OCUPADO");
        }

        // Limpa status de interrupcoes da porta (PxIS)
        self.write_port(0x10, 0xFFFF_FFFF);

        // 2. Preenche Command Header (Slot 0) em clb_virt
        unsafe {
            let hdr = self.clb_virt as *mut u32;
            // CFL = 5 dwords (20 bytes RegH2D), Write = 0, PRDTL = 1
            hdr.add(0).write_volatile((1u32 << 16) | 5u32);
            hdr.add(1).write_volatile(0); // PRDBC
            hdr.add(2).write_volatile((self.ctba_phys & 0xFFFF_FFFF) as u32);
            hdr.add(3).write_volatile((self.ctba_phys >> 32) as u32);
        }

        // 3. Zera Command Table e preenche FIS Reg H2D (ATA READ DMA EXT = 0x25)
        unsafe {
            core::ptr::write_bytes(self.ctba_virt as *mut u8, 0, 256);

            let fis = self.ctba_virt as *mut u8;
            fis.add(0).write_volatile(0x27); // FIS_TYPE_REG_H2D
            fis.add(1).write_volatile(0x80); // C = 1 (Comando)
            fis.add(2).write_volatile(0x25); // ATA_CMD_READ_DMA_EX (48-bit LBA)
            fis.add(4).write_volatile((lba & 0xFF) as u8);
            fis.add(5).write_volatile(((lba >> 8) & 0xFF) as u8);
            fis.add(6).write_volatile(((lba >> 16) & 0xFF) as u8);
            fis.add(7).write_volatile(0x40); // Modo LBA
            fis.add(8).write_volatile(((lba >> 24) & 0xFF) as u8);
            fis.add(9).write_volatile(((lba >> 32) & 0xFF) as u8);
            fis.add(10).write_volatile(((lba >> 40) & 0xFF) as u8);
            fis.add(12).write_volatile((sectors & 0xFF) as u8);
            fis.add(13).write_volatile((sectors >> 8) as u8);

            // PRDT[0] no offset 0x80
            let prdt = (self.ctba_virt + 0x80) as *mut u32;
            prdt.add(0).write_volatile((self.dma_phys & 0xFFFF_FFFF) as u32);
            prdt.add(1).write_volatile((self.dma_phys >> 32) as u32);
            prdt.add(2).write_volatile(0);
            prdt.add(3).write_volatile(((sectors as u32) * 512) - 1);
        }

        fence(Ordering::SeqCst);

        // 4. Dispara Slot 0 em PxCI (0x38)
        self.write_port(0x38, 1);

        // 5. Aguarda conclusao do DMA
        for _ in 0..5_000_000u32 {
            let ci = self.read_port(0x38);
            if (ci & 1) == 0 {
                break;
            }
            if (self.read_port(0x10) & (1 << 30)) != 0 {
                return Err("ERRO DE LEITURA DMA AHCI");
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
        unsafe {
            core::ptr::copy_nonoverlapping(self.dma_virt as *const u8, dst.as_mut_ptr(), dst.len());
        }
        Ok(())
    }
}

static AHCI_DRIVE: Mutex<Option<AhciDrive>> = Mutex::new(None);

fn alloc_zeroed_dma_page() -> Option<(u64, u64)> {
    let mut guard = PMM.lock();
    let pmm = guard.as_mut()?;
    let phys = pmm.alloc_frame()?;
    let virt = pmm.phys_to_virt(phys);
    unsafe {
        core::ptr::write_bytes(virt as *mut u8, 0, PAGE_SIZE as usize);
    }
    Some((phys, virt))
}

fn stop_port_cmd(port_base: u64) {
    unsafe {
        let cmd_ptr = (port_base + 0x18) as *mut u32;
        let mut cmd = cmd_ptr.read_volatile();
        cmd &= !0x01; // Limpa ST
        cmd &= !0x10; // Limpa FRE
        cmd_ptr.write_volatile(cmd);

        for _ in 0..1_000_000u32 {
            let c = cmd_ptr.read_volatile();
            if (c & (1 << 14)) == 0 && (c & (1 << 15)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
    }
}

fn start_port_cmd(port_base: u64) {
    unsafe {
        let cmd_ptr = (port_base + 0x18) as *mut u32;
        for _ in 0..1_000_000u32 {
            if (cmd_ptr.read_volatile() & (1 << 15)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        let mut cmd = cmd_ptr.read_volatile();
        cmd |= 0x10; // FRE
        cmd_ptr.write_volatile(cmd);
        cmd |= 0x01; // ST
        cmd_ptr.write_volatile(cmd);
    }
}

pub fn init() -> Option<usize> {
    let ahci_dev = pci::find_ahci()?;
    pci::enable_bus_master(&ahci_dev);

    let abar_phys = (ahci_dev.bar5 & 0xFFFF_FFF0) as u64;
    if abar_phys == 0 {
        return None;
    }

    // Mapeia 8 KB (HBA + todas as 32 portas SATA)
    let abar_virt = vmm::map_mmio_region(abar_phys, 0x2000)?;

    unsafe {
        // Garante AHCI Enable (GHC.AE = bit 31 em abar + 0x04)
        let ghc = (abar_virt + 0x04) as *mut u32;
        ghc.write_volatile(ghc.read_volatile() | (1 << 31));
    }

    let pi = unsafe { core::ptr::read_volatile((abar_virt + 0x0C) as *const u32) };
    serial_println!("[AHCI] Controladora mapeada (ABAR={:#x} -> {:#x}, PI={:#x})", abar_phys, abar_virt, pi);

    for port in 0usize..32 {
        if (pi & (1 << port)) == 0 {
            continue;
        }
        let port_base = abar_virt + 0x100 + (port as u64) * 0x80;
        let ssts = unsafe { core::ptr::read_volatile((port_base + 0x28) as *const u32) };
        let det = ssts & 0x0F;
        let ipm = (ssts >> 8) & 0x0F;
        if det != 3 || ipm != 1 {
            continue;
        }
        let sig = unsafe { core::ptr::read_volatile((port_base + 0x24) as *const u32) };
        serial_println!("[AHCI] Porta {} ativa | assinatura={:#010x}", port, sig);

        if sig == SATA_SIG_ATA {
            stop_port_cmd(port_base);

            let (clb_phys, clb_virt) = alloc_zeroed_dma_page()?;
            let (fb_phys, _fb_virt) = alloc_zeroed_dma_page()?;
            let (ctba_phys, ctba_virt) = alloc_zeroed_dma_page()?;
            let (dma_phys, dma_virt) = alloc_zeroed_dma_page()?;

            unsafe {
                core::ptr::write_volatile((port_base + 0x00) as *mut u32, (clb_phys & 0xFFFF_FFFF) as u32);
                core::ptr::write_volatile((port_base + 0x04) as *mut u32, (clb_phys >> 32) as u32);
                core::ptr::write_volatile((port_base + 0x08) as *mut u32, (fb_phys & 0xFFFF_FFFF) as u32);
                core::ptr::write_volatile((port_base + 0x0C) as *mut u32, (fb_phys >> 32) as u32);
                core::ptr::write_volatile((port_base + 0x30) as *mut u32, 0xFFFF_FFFF); // PxSERR
                core::ptr::write_volatile((port_base + 0x10) as *mut u32, 0xFFFF_FFFF); // PxIS
            }

            start_port_cmd(port_base);

            *AHCI_DRIVE.lock() = Some(AhciDrive {
                port_num: port,
                port_base,
                clb_virt,
                ctba_phys,
                ctba_virt,
                dma_phys,
                dma_virt,
            });
            serial_println!("[AHCI] Disco SATA (HD/SSD) montado na Porta {}!", port);
            return Some(port);
        }
    }

    serial_println!("[AHCI] Nenhum HD/SSD SATA encontrado.");
    None
}

pub fn read_sectors(lba: u64, count: u16, out: &mut [u8]) -> Result<(), &'static str> {
    let guard = AHCI_DRIVE.lock();
    let drive = guard.as_ref().ok_or("SEM DISCO SATA AHCI")?;
    drive.read_sectors(lba, count, out)
}

pub fn active_port() -> Option<usize> {
    AHCI_DRIVE.lock().as_ref().map(|d| d.port_num)
}
