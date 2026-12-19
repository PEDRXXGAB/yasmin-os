use alloc::string::String;
use core::sync::atomic::{Ordering, fence};
use spin::Mutex;

use crate::drivers::pci;
use crate::memory::pmm::{PAGE_SIZE, PMM};
use crate::memory::vmm;
use crate::serial_println;

const NVME_OPC_CREATE_IO_SQ: u8 = 0x01;
const NVME_OPC_CREATE_IO_CQ: u8 = 0x05;
const NVME_OPC_IDENTIFY: u8 = 0x06;
const NVME_NVM_WRITE: u8 = 0x01;
const NVME_NVM_READ: u8 = 0x02;

const QUEUE_DEPTH: usize = 64;

struct QueuePair {
    #[allow(dead_code)]
    sq_phys: u64,
    sq_virt: u64,
    #[allow(dead_code)]
    cq_phys: u64,
    cq_virt: u64,
    sq_tail: usize,
    cq_head: usize,
    cq_phase: u16,
    cid: u16,
    sq_dbl_off: u64,
    cq_dbl_off: u64,
}

pub struct NvmeController {
    mmio: u64,
    admin: QueuePair,
    io: QueuePair,
    dma_phys: u64,
    dma_virt: u64,
    pub sector_size: usize,
    pub total_sectors: u64,
    pub model: String,
}

static NVME_CTRL: Mutex<Option<NvmeController>> = Mutex::new(None);

fn alloc_zeroed_dma_page() -> Option<(u64, u64)> {
    let mut guard = PMM.lock();
    let pmm = guard.as_mut()?;
    let phys = pmm.alloc_frame()?;
    let virt = pmm.phys_to_virt(phys);
    unsafe { core::ptr::write_bytes(virt as *mut u8, 0, PAGE_SIZE as usize); }
    Some((phys, virt))
}

impl NvmeController {
    #[inline]
    fn read32(&self, off: u64) -> u32 {
        unsafe { core::ptr::read_volatile((self.mmio + off) as *const u32) }
    }

    #[inline]
    fn write32(&self, off: u64, v: u32) {
        unsafe { core::ptr::write_volatile((self.mmio + off) as *mut u32, v) }
    }

    #[allow(dead_code)]
    #[inline]
    fn read64(&self, off: u64) -> u64 {
        let lo = self.read32(off) as u64;
        let hi = self.read32(off + 4) as u64;
        (hi << 32) | lo
    }

    #[inline]
    fn write64(&self, off: u64, v: u64) {
        self.write32(off, (v & 0xFFFF_FFFF) as u32);
        self.write32(off + 4, (v >> 32) as u32);
    }

    fn submit_sync(
        mmio: u64,
        qp: &mut QueuePair,
        opc: u8,
        nsid: u32,
        prp1: u64,
        cdw10: u32,
        cdw11: u32,
        cdw12: u32,
    ) -> Result<(), &'static str> {
        let cid = qp.cid;
        qp.cid = qp.cid.wrapping_add(1);
        let sqe = (qp.sq_virt + (qp.sq_tail * 64) as u64) as *mut u32;
        unsafe {
            core::ptr::write_bytes(sqe as *mut u8, 0, 64);
            sqe.add(0).write_volatile((opc as u32) | ((cid as u32) << 16));
            sqe.add(1).write_volatile(nsid);
            sqe.add(6).write_volatile((prp1 & 0xFFFF_FFFF) as u32);
            sqe.add(7).write_volatile((prp1 >> 32) as u32);
            sqe.add(10).write_volatile(cdw10);
            sqe.add(11).write_volatile(cdw11);
            sqe.add(12).write_volatile(cdw12);
        }

        qp.sq_tail = (qp.sq_tail + 1) % QUEUE_DEPTH;
        fence(Ordering::SeqCst);
        unsafe {
            core::ptr::write_volatile((mmio + qp.sq_dbl_off) as *mut u32, qp.sq_tail as u32);
        }

        for _ in 0..10_000_000u32 {
            let cqe = (qp.cq_virt + (qp.cq_head * 16) as u64) as *const u32;
            let dw3 = unsafe { cqe.add(3).read_volatile() };
            let phase = ((dw3 >> 16) & 1) as u16;
            if phase == qp.cq_phase {
                let status = (dw3 >> 17) & 0x7FFF;
                qp.cq_head += 1;
                if qp.cq_head == QUEUE_DEPTH {
                    qp.cq_head = 0;
                    qp.cq_phase ^= 1;
                }
                unsafe {
                    core::ptr::write_volatile((mmio + qp.cq_dbl_off) as *mut u32, qp.cq_head as u32);
                }
                if status != 0 {
                    return Err("ERRO COMANDO NVME");
                }
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err("TIMEOUT NVME")
    }

    pub fn read_sectors(&mut self, lba: u64, count: u16, out: &mut [u8]) -> Result<(), &'static str> {
        let total = count as usize;
        let max_per_page = (PAGE_SIZE as usize) / self.sector_size.max(512);
        let mut done = 0usize;
        while done < total {
            let chunk = (total - done).min(max_per_page);
            Self::submit_sync(
                self.mmio,
                &mut self.io,
                NVME_NVM_READ,
                1,
                self.dma_phys,
                (lba + done as u64) as u32,
                ((lba + done as u64) >> 32) as u32,
                (chunk - 1) as u32,
            )?;
            fence(Ordering::SeqCst);
            let bytes = chunk * 512;
            let off = done * 512;
            unsafe {
                core::ptr::copy_nonoverlapping(self.dma_virt as *const u8, out[off..off + bytes].as_mut_ptr(), bytes);
            }
            done += chunk;
        }
        Ok(())
    }

    pub fn write_sectors(&mut self, lba: u64, count: u16, data: &[u8]) -> Result<(), &'static str> {
        let total = count as usize;
        let max_per_page = (PAGE_SIZE as usize) / self.sector_size.max(512);
        let mut done = 0usize;
        while done < total {
            let chunk = (total - done).min(max_per_page);
            let bytes = chunk * 512;
            let off = done * 512;
            unsafe {
                core::ptr::copy_nonoverlapping(data[off..off + bytes].as_ptr(), self.dma_virt as *mut u8, bytes);
            }
            Self::submit_sync(
                self.mmio,
                &mut self.io,
                NVME_NVM_WRITE,
                1,
                self.dma_phys,
                (lba + done as u64) as u32,
                ((lba + done as u64) >> 32) as u32,
                (chunk - 1) as u32,
            )?;
            done += chunk;
        }
        Ok(())
    }
}

pub fn init() -> Option<String> {
    let dev = pci::find_nvme()?;
    pci::enable_bus_master(&dev);
    let bar0_phys = dev.bar0_phys();
    if bar0_phys == 0 { return None; }

    let mmio = vmm::map_mmio_region(bar0_phys, 0x4000)?;
    let cap_lo = unsafe { core::ptr::read_volatile(mmio as *const u32) } as u64;
    let cap_hi = unsafe { core::ptr::read_volatile((mmio + 4) as *const u32) } as u64;
    let cap = (cap_hi << 32) | cap_lo;
    let dstrd = ((cap >> 32) & 0x0F) as usize;
    let stride = 4u64 << dstrd;

    // Desabilita controlador (CC.EN = 0) e espera CSTS.RDY = 0
    unsafe {
        let cc = (mmio + 0x14) as *mut u32;
        if (cc.read_volatile() & 1) != 0 {
            cc.write_volatile(cc.read_volatile() & !1);
            for _ in 0..5_000_000u32 {
                if (core::ptr::read_volatile((mmio + 0x1C) as *const u32) & 1) == 0 {
                    break;
                }
                core::hint::spin_loop();
            }
        }
    }

    let (asq_p, asq_v) = alloc_zeroed_dma_page()?;
    let (acq_p, acq_v) = alloc_zeroed_dma_page()?;
    let (iosq_p, iosq_v) = alloc_zeroed_dma_page()?;
    let (iocq_p, iocq_v) = alloc_zeroed_dma_page()?;
    let (dma_p, dma_v) = alloc_zeroed_dma_page()?;

    let mut ctrl = NvmeController {
        mmio,
        admin: QueuePair {
            sq_phys: asq_p, sq_virt: asq_v, cq_phys: acq_p, cq_virt: acq_v,
            sq_tail: 0, cq_head: 0, cq_phase: 1, cid: 1,
            sq_dbl_off: 0x1000, cq_dbl_off: 0x1000 + stride,
        },
        io: QueuePair {
            sq_phys: iosq_p, sq_virt: iosq_v, cq_phys: iocq_p, cq_virt: iocq_v,
            sq_tail: 0, cq_head: 0, cq_phase: 1, cid: 1,
            sq_dbl_off: 0x1000 + 2 * stride, cq_dbl_off: 0x1000 + 3 * stride,
        },
        dma_phys: dma_p,
        dma_virt: dma_v,
        sector_size: 512,
        total_sectors: 0,
        model: String::from("NVMe SSD"),
    };

    ctrl.write32(0x24, (((QUEUE_DEPTH - 1) as u32) << 16) | ((QUEUE_DEPTH - 1) as u32));
    ctrl.write64(0x28, asq_p);
    ctrl.write64(0x30, acq_p);
    ctrl.write32(0x14, (4 << 20) | (6 << 16) | 1);

    let mut ready = false;
    for _ in 0..5_000_000u32 {
        if (ctrl.read32(0x1C) & 1) != 0 {
            ready = true;
            break;
        }
        core::hint::spin_loop();
    }
    if !ready {
        serial_println!("[NVMe] Timeout aguardando CSTS.RDY=1");
        return None;
    }

    // Identify Controller (CNS=1)
    if NvmeController::submit_sync(mmio, &mut ctrl.admin, NVME_OPC_IDENTIFY, 0, dma_p, 1, 0, 0).is_ok() {
        let raw = unsafe { core::slice::from_raw_parts(dma_v as *const u8, 64) };
        if let Ok(s) = core::str::from_utf8(&raw[24..64]) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                ctrl.model = String::from(trimmed);
            }
        }
    }

    // Identify Namespace 1 (CNS=0)
    if NvmeController::submit_sync(mmio, &mut ctrl.admin, NVME_OPC_IDENTIFY, 1, dma_p, 0, 0, 0).is_ok() {
        let raw = unsafe { core::slice::from_raw_parts(dma_v as *const u8, 256) };
        let nsze = u64::from_le_bytes([raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7]]);
        let flbas = (raw[26] & 0x0F) as usize;
        let lbads = raw.get(128 + flbas * 4 + 2).copied().unwrap_or(9);
        ctrl.sector_size = 1usize << (lbads.clamp(9, 12));
        ctrl.total_sectors = nsze;
    }

    // Create I/O CQ (QID=1) e SQ (QID=1, CQID=1)
    if NvmeController::submit_sync(
        mmio, &mut ctrl.admin, NVME_OPC_CREATE_IO_CQ, 0, iocq_p,
        (((QUEUE_DEPTH - 1) as u32) << 16) | 1, 1, 0,
    ).is_err() {
        serial_println!("[NVMe] Falha ao criar I/O CQ");
        return None;
    }
    if NvmeController::submit_sync(
        mmio, &mut ctrl.admin, NVME_OPC_CREATE_IO_SQ, 0, iosq_p,
        (((QUEUE_DEPTH - 1) as u32) << 16) | 1, (1 << 16) | 1, 0,
    ).is_err() {
        serial_println!("[NVMe] Falha ao criar I/O SQ");
        return None;
    }

    let model_ret = ctrl.model.clone();
    serial_println!(
        "[NVMe] SSD ativo: '{}' | BAR0={:#x} | Setor={}B | {} MB",
        ctrl.model,
        bar0_phys,
        ctrl.sector_size,
        (ctrl.total_sectors * ctrl.sector_size as u64) / (1024 * 1024)
    );
    *NVME_CTRL.lock() = Some(ctrl);
    Some(model_ret)
}

pub fn is_active() -> bool {
    NVME_CTRL.lock().is_some()
}

#[allow(dead_code)]
pub fn model_name() -> Option<String> {
    NVME_CTRL.lock().as_ref().map(|c| c.model.clone())
}

pub fn read_sectors(lba: u64, count: u16, out: &mut [u8]) -> Result<(), &'static str> {
    let mut guard = NVME_CTRL.lock();
    let ctrl = guard.as_mut().ok_or("NVMe indisponivel")?;
    ctrl.read_sectors(lba, count, out)
}

pub fn write_sectors(lba: u64, count: u16, data: &[u8]) -> Result<(), &'static str> {
    let mut guard = NVME_CTRL.lock();
    let ctrl = guard.as_mut().ok_or("NVMe indisponivel")?;
    ctrl.write_sectors(lba, count, data)
}
