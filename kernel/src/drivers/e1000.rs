//! Driver Bare-Metal para placas de rede Intel Gigabit Ethernet (`e1000` / `e1000e`)
//! Suporta QEMU `e1000` (8086:100E), `e1000e` / 82574L (8086:10D3) e hardware real Intel!

use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};
use spin::Mutex;

use crate::drivers::pci;
use crate::memory::pmm::{PAGE_SIZE, PMM};
use crate::memory::vmm;
use crate::serial_println;

const REG_CTRL: u64 = 0x0000;
const REG_STATUS: u64 = 0x0008;
const REG_EERD: u64 = 0x0014;
const REG_IMS: u64 = 0x00D0;
const REG_IMC: u64 = 0x00D8;
const REG_RCTL: u64 = 0x0100;
const REG_TCTL: u64 = 0x0400;
const REG_TIPG: u64 = 0x0410;
const REG_RDBAL: u64 = 0x2800;
const REG_RDBAH: u64 = 0x2804;
const REG_RDLEN: u64 = 0x2808;
const REG_RDH: u64 = 0x2810;
const REG_RDT: u64 = 0x2818;
const REG_TDBAL: u64 = 0x3800;
const REG_TDBAH: u64 = 0x3804;
const REG_TDLEN: u64 = 0x3808;
const REG_TDH: u64 = 0x3810;
const REG_TDT: u64 = 0x3818;
const REG_MTA_BASE: u64 = 0x5200;
const REG_RAL0: u64 = 0x5400;
const REG_RAH0: u64 = 0x5404;

const RING_SIZE: usize = 16;
const BUF_SIZE: usize = 2048;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct RxDesc {
    addr: u64,
    length: u16,
    checksum: u16,
    status: u8,
    errors: u8,
    special: u16,
}

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct TxDesc {
    addr: u64,
    length: u16,
    cso: u8,
    cmd: u8,
    status: u8,
    css: u8,
    special: u16,
}

struct E1000Nic {
    mmio_virt: u64,
    device_id: u16,
    mac: [u8; 6],
    rx_descs: *mut RxDesc,
    rx_buf_virt: u64,
    rx_tail: usize,
    tx_descs: *mut TxDesc,
    tx_buf_virt: u64,
    tx_tail: usize,
}

unsafe impl Send for E1000Nic {}

static NIC: Mutex<Option<E1000Nic>> = Mutex::new(None);

fn alloc_dma_pages(pages: usize) -> Option<(u64, u64)> {
    let mut guard = PMM.lock();
    let pmm = guard.as_mut()?;
    let phys = pmm.alloc_contiguous(pages)?;
    let virt = pmm.phys_to_virt(phys);
    unsafe {
        core::ptr::write_bytes(virt as *mut u8, 0, pages * (PAGE_SIZE as usize));
    }
    Some((phys, virt))
}

impl E1000Nic {
    #[inline]
    fn rd(&self, reg: u64) -> u32 {
        unsafe { core::ptr::read_volatile((self.mmio_virt + reg) as *const u32) }
    }

    #[inline]
    fn wr(&self, reg: u64, val: u32) {
        unsafe { core::ptr::write_volatile((self.mmio_virt + reg) as *mut u32, val) }
    }

    fn read_eeprom(&self, addr: u8) -> Option<u16> {
        // EERD funciona em 8254x (e1000) e em muitos e1000e (82574L usa bit 1 como DONE, 8254x bit 4)
        self.wr(REG_EERD, 1 | ((addr as u32) << 8));
        for _ in 0..50_000 {
            let v = self.rd(REG_EERD);
            if (v & ((1 << 4) | (1 << 1))) != 0 {
                return Some((v >> 16) as u16);
            }
            core::hint::spin_loop();
        }
        None
    }

    fn detect_mac(&self) -> [u8; 6] {
        // 1. Tenta ler da EEPROM
        if let (Some(w0), Some(w1), Some(w2)) = (self.read_eeprom(0), self.read_eeprom(1), self.read_eeprom(2)) {
            let m = [
                (w0 & 0xFF) as u8, (w0 >> 8) as u8,
                (w1 & 0xFF) as u8, (w1 >> 8) as u8,
                (w2 & 0xFF) as u8, (w2 >> 8) as u8,
            ];
            if m != [0; 6] && m != [0xFF; 6] {
                return m;
            }
        }
        // 2. Fallback: le de RAL0 / RAH0 (pre-carregado pelo hardware/QEMU)
        let ral = self.rd(REG_RAL0);
        let rah = self.rd(REG_RAH0);
        let m = [
            (ral & 0xFF) as u8,
            ((ral >> 8) & 0xFF) as u8,
            ((ral >> 16) & 0xFF) as u8,
            ((ral >> 24) & 0xFF) as u8,
            (rah & 0xFF) as u8,
            ((rah >> 8) & 0xFF) as u8,
        ];
        if m != [0; 6] && m != [0xFF; 6] {
            return m;
        }
        // 3. Fallback deterministico caso EEPROM/RAL estejam zerados
        [0x52, 0x54, 0x00, 0x12, 0x34, 0x56]
    }

    fn send(&mut self, frame: &[u8]) -> Result<(), &'static str> {
        if frame.is_empty() || frame.len() > 1518 {
            return Err("TAMANHO DE FRAME ETHERNET INVALIDO");
        }
        let idx = self.tx_tail;
        let desc = unsafe { &mut *self.tx_descs.add(idx) };

        // Aguarda descritor anterior concluir se necessario
        for _ in 0..200_000 {
            if (desc.status & 0x01) != 0 {
                break;
            }
            core::hint::spin_loop();
        }

        let buf_ptr = (self.tx_buf_virt + (idx * BUF_SIZE) as u64) as *mut u8;
        unsafe {
            core::ptr::copy_nonoverlapping(frame.as_ptr(), buf_ptr, frame.len());
        }
        fence(Ordering::SeqCst);

        desc.length = frame.len() as u16;
        desc.cmd = (1 << 0) | (1 << 1) | (1 << 3); // EOP | IFCS | RS
        desc.status = 0;

        self.tx_tail = (idx + 1) % RING_SIZE;
        self.wr(REG_TDT, self.tx_tail as u32);
        Ok(())
    }

    fn recv(&mut self) -> Option<Vec<u8>> {
        let idx = self.rx_tail;
        let desc = unsafe { &mut *self.rx_descs.add(idx) };
        fence(Ordering::SeqCst);
        if (desc.status & 0x01) == 0 {
            return None;
        }

        let len = (desc.length as usize).min(BUF_SIZE);
        let buf_ptr = (self.rx_buf_virt + (idx * BUF_SIZE) as u64) as *const u8;
        let mut pkt = Vec::with_capacity(len);
        unsafe {
            pkt.extend_from_slice(core::slice::from_raw_parts(buf_ptr, len));
        }

        desc.status = 0;
        self.rx_tail = (idx + 1) % RING_SIZE;
        self.wr(REG_RDT, idx as u32);
        Some(pkt)
    }
}

pub fn init() -> bool {
    let Some(dev) = pci::find_intel_e1000() else {
        serial_println!("[REDE] Nenhuma placa Intel Ethernet e1000/e1000e encontrada no PCI.");
        return false;
    };
    pci::enable_bus_master(&dev);
    let bar0_phys = dev.bar0_phys();
    if bar0_phys == 0 {
        return false;
    }
    let Some(mmio_virt) = vmm::map_mmio_region(bar0_phys, 0x20000) else {
        return false;
    };

    let Some((rx_desc_phys, rx_desc_virt)) = alloc_dma_pages(1) else { return false; };
    let Some((tx_desc_phys, tx_desc_virt)) = alloc_dma_pages(1) else { return false; };
    let Some((rx_buf_phys, rx_buf_virt)) = alloc_dma_pages((RING_SIZE * BUF_SIZE) / 4096) else { return false; };
    let Some((tx_buf_phys, tx_buf_virt)) = alloc_dma_pages((RING_SIZE * BUF_SIZE) / 4096) else { return false; };

    let mut nic = E1000Nic {
        mmio_virt,
        device_id: dev.device_id,
        mac: [0; 6],
        rx_descs: rx_desc_virt as *mut RxDesc,
        rx_buf_virt,
        rx_tail: 0,
        tx_descs: tx_desc_virt as *mut TxDesc,
        tx_buf_virt,
        tx_tail: 0,
    };

    // Le MAC antes do reset (caso RAL0 ja contenha o endereco)
    let initial_mac = nic.detect_mac();

    // Reset do controlador + desabilita interrupcoes (usamos polling cooperativo sem spam de IRQ)
    nic.wr(REG_IMC, 0xFFFF_FFFF);
    let ctrl = nic.rd(REG_CTRL);
    nic.wr(REG_CTRL, ctrl | (1 << 26)); // RST
    for _ in 0..100_000 {
        if (nic.rd(REG_CTRL) & (1 << 26)) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    nic.wr(REG_IMC, 0xFFFF_FFFF);

    // Set Link Up (SLU) + Auto-Speed Detection (ASDE)
    let ctrl2 = nic.rd(REG_CTRL);
    nic.wr(REG_CTRL, (ctrl2 | (1 << 6) | (1 << 5)) & !(1 << 31) & !(1 << 3));

    let mac = nic.detect_mac();
    nic.mac = if mac != [0x52, 0x54, 0x00, 0x12, 0x34, 0x56] { mac } else { initial_mac };

    // Programa RAL0 / RAH0 com o MAC e bit AV (Address Valid)
    let ral = (nic.mac[0] as u32)
        | ((nic.mac[1] as u32) << 8)
        | ((nic.mac[2] as u32) << 16)
        | ((nic.mac[3] as u32) << 24);
    let rah = (nic.mac[4] as u32) | ((nic.mac[5] as u32) << 8) | (1 << 31);
    nic.wr(REG_RAL0, ral);
    nic.wr(REG_RAH0, rah);

    for i in 0..128u64 {
        nic.wr(REG_MTA_BASE + i * 4, 0);
    }

    // Inicializa anel RX DMA
    for i in 0..RING_SIZE {
        unsafe {
            let d = &mut *nic.rx_descs.add(i);
            d.addr = rx_buf_phys + (i * BUF_SIZE) as u64;
            d.status = 0;
        }
    }
    nic.wr(REG_RDBAL, (rx_desc_phys & 0xFFFF_FFFF) as u32);
    nic.wr(REG_RDBAH, (rx_desc_phys >> 32) as u32);
    nic.wr(REG_RDLEN, (RING_SIZE * 16) as u32);
    nic.wr(REG_RDH, 0);
    nic.wr(REG_RDT, (RING_SIZE - 1) as u32);
    // RCTL: EN(1<<1) | UPE(1<<3) | MPE(1<<4) | BAM(1<<15) | BSIZE_2048(0) | SECRC(1<<26)
    nic.wr(REG_RCTL, (1 << 1) | (1 << 15) | (1 << 26));

    // Inicializa anel TX DMA
    for i in 0..RING_SIZE {
        unsafe {
            let d = &mut *nic.tx_descs.add(i);
            d.addr = tx_buf_phys + (i * BUF_SIZE) as u64;
            d.status = 0x01; // DD=1 inicialmente livre
        }
    }
    nic.wr(REG_TDBAL, (tx_desc_phys & 0xFFFF_FFFF) as u32);
    nic.wr(REG_TDBAH, (tx_desc_phys >> 32) as u32);
    nic.wr(REG_TDLEN, (RING_SIZE * 16) as u32);
    nic.wr(REG_TDH, 0);
    nic.wr(REG_TDT, 0);
    nic.wr(REG_TIPG, 0x0060_200A);
    // TCTL: EN(1<<1) | PSP(1<<3) | CT=0x10(<<4) | COLD=0x40(<<12)
    nic.wr(REG_TCTL, (1 << 1) | (1 << 3) | (0x10 << 4) | (0x40 << 12));
    nic.wr(REG_IMS, 0);

    let link_up = (nic.rd(REG_STATUS) & 0x02) != 0;
    serial_println!(
        "[REDE] Intel e1000/e1000e ({:04x}:{:04x}) ativo! MAC={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | Link={}",
        dev.vendor_id, dev.device_id,
        nic.mac[0], nic.mac[1], nic.mac[2], nic.mac[3], nic.mac[4], nic.mac[5],
        if link_up { "UP" } else { "DOWN" }
    );

    *NIC.lock() = Some(nic);
    true
}

pub fn mac_address() -> Option<[u8; 6]> {
    NIC.lock().as_ref().map(|n| n.mac)
}

pub fn device_id() -> Option<u16> {
    NIC.lock().as_ref().map(|n| n.device_id)
}

pub fn is_link_up() -> bool {
    NIC.lock().as_ref().is_some_and(|n| (n.rd(REG_STATUS) & 0x02) != 0)
}

pub fn send_frame(frame: &[u8]) -> Result<(), &'static str> {
    NIC.lock().as_mut().ok_or("PLACA DE REDE INDISPONIVEL")?.send(frame)
}

pub fn recv_frame() -> Option<Vec<u8>> {
    NIC.lock().as_mut()?.recv()
}
