//! Driver de rede VirtIO-Net (PCI Legacy/Transitional 0x1AF4:0x1000)
//! Implementa virtqueues RX/TX reais (split virtqueue 0.9.5) para VMs KVM/QEMU.

use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{fence, Ordering};
use spin::Mutex;
use x86_64::instructions::port::Port;

use crate::drivers::pci;
use crate::memory::pmm::PAGE_SIZE;
use crate::serial_println;

const REG_HOST_FEATURES: u16 = 0x00;
const REG_GUEST_FEATURES: u16 = 0x04;
const REG_QUEUE_PFN: u16 = 0x08;
const REG_QUEUE_SIZE: u16 = 0x0C;
const REG_QUEUE_SELECT: u16 = 0x0E;
const REG_QUEUE_NOTIFY: u16 = 0x10;
const REG_DEVICE_STATUS: u16 = 0x12;
const REG_ISR_STATUS: u16 = 0x13;
const REG_MAC_BASE: u16 = 0x14;
const REG_LINK_STATUS: u16 = 0x1A;

const STATUS_ACKNOWLEDGE: u8 = 0x01;
const STATUS_DRIVER: u8 = 0x02;
const STATUS_DRIVER_OK: u8 = 0x04;
const STATUS_FEATURES_OK: u8 = 0x08;
const STATUS_FAILED: u8 = 0x80;

const VIRTIO_NET_F_MAC: u32 = 1 << 5;
const VIRTIO_NET_F_STATUS: u32 = 1 << 16;
const VIRTIO_F_VERSION_1_HI: u32 = 1 << 0; // bit 32 overall (word 1 bit 0)
const VIRTIO_NET_S_LINK_UP: u16 = 1;

const VIRTQ_DESC_F_WRITE: u16 = 2;

const VIRTIO_NET_HDR_SIZE_LEGACY: usize = 10;
const VIRTIO_NET_HDR_SIZE_MODERN: usize = 12;
const BUF_SIZE: usize = 2048;
const MAX_RX_BUFS: usize = 32;
const MAX_TX_BUFS: usize = 16;

// Offsets de virtio_pci_common_cfg (VirtIO 1.0 §4.1.4.3)
const COMMON_DEV_FEAT_SEL: usize = 0x00;
const COMMON_DEV_FEAT: usize = 0x04;
const COMMON_DRV_FEAT_SEL: usize = 0x08;
const COMMON_DRV_FEAT: usize = 0x0C;
const COMMON_DEVICE_STATUS: usize = 0x14;
const COMMON_QUEUE_SELECT: usize = 0x16;
const COMMON_QUEUE_SIZE: usize = 0x18;
const COMMON_QUEUE_ENABLE: usize = 0x1C;
const COMMON_QUEUE_NOTIFY_OFF: usize = 0x1E;
const COMMON_QUEUE_DESC: usize = 0x20;
const COMMON_QUEUE_AVAIL: usize = 0x28;
const COMMON_QUEUE_USED: usize = 0x30;

// Offsets de virtio_net_config (VirtIO 1.0 §5.1.4)
const MODERN_MAC_OFFSET: usize = 0x00;
const MODERN_STATUS_OFFSET: usize = 0x06;

enum VirtioTransport {
    LegacyIo {
        io_base: u16,
    },
    ModernMmio {
        common_cfg: u64,
        notify_base: u64,
        notify_mult: u32,
        isr_cfg: u64,
        device_cfg: u64,
    },
}

impl VirtioTransport {
    #[inline]
    fn kick(&self, queue_index: u16, notify_off: u16) {
        fence(Ordering::SeqCst);
        match *self {
            VirtioTransport::LegacyIo { io_base } => unsafe {
                let mut notify: Port<u16> = Port::new(io_base + REG_QUEUE_NOTIFY);
                notify.write(queue_index);
            },
            VirtioTransport::ModernMmio { notify_base, notify_mult, .. } => unsafe {
                let addr = (notify_base + (notify_off as u64) * (notify_mult as u64)) as *mut u16;
                core::ptr::write_volatile(addr, queue_index);
            },
        }
    }

    #[inline]
    fn read_isr(&self) -> u8 {
        match *self {
            VirtioTransport::LegacyIo { io_base } => unsafe {
                let mut isr: Port<u8> = Port::new(io_base + REG_ISR_STATUS);
                isr.read()
            },
            VirtioTransport::ModernMmio { isr_cfg, .. } => {
                if isr_cfg == 0 {
                    0
                } else {
                    unsafe { core::ptr::read_volatile(isr_cfg as *const u8) }
                }
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtqDesc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtqUsedElem {
    id: u32,
    len: u32,
}

struct VirtQueue {
    index: u16,
    notify_off: u16,
    size: u16,
    desc: *mut VirtqDesc,
    avail_idx: *mut u16,
    avail_ring: *mut u16,
    used_idx: *const u16,
    used_ring: *const VirtqUsedElem,
    next_avail_idx: u16,
    last_used_idx: u16,
    buf_phys: u64,
    buf_virt: u64,
    buf_count: usize,
}

struct VirtioNetDev {
    transport: VirtioTransport,
    hdr_size: usize,
    mac: [u8; 6],
    has_status_feature: bool,
    rx: VirtQueue,
    tx: VirtQueue,
    tx_cursor: usize,
    tx_in_flight: usize,
}

unsafe impl Send for VirtioNetDev {}

static VIRTIO_NET: Mutex<Option<VirtioNetDev>> = Mutex::new(None);

#[inline]
fn align_up(val: usize, align: usize) -> usize {
    (val + align - 1) & !(align - 1)
}

fn alloc_dma_pages(pages: usize) -> Option<(u64, u64)> {
    super::dma::alloc_zeroed_pages(pages)
}

impl VirtQueue {
    fn setup(io_base: u16, index: u16, max_bufs: usize) -> Option<Self> {
        let qsize = unsafe {
            let mut sel: Port<u16> = Port::new(io_base + REG_QUEUE_SELECT);
            sel.write(index);
            let mut sz_port: Port<u16> = Port::new(io_base + REG_QUEUE_SIZE);
            sz_port.read()
        };
        if qsize == 0 || qsize > 1024 || !qsize.is_power_of_two() {
            return None;
        }
        let n = qsize as usize;
        let desc_bytes = n * core::mem::size_of::<VirtqDesc>();
        let avail_off = desc_bytes;
        let avail_bytes = 6 + 2 * n;
        let used_off = align_up(avail_off + avail_bytes, PAGE_SIZE as usize);
        let used_bytes = 6 + n * core::mem::size_of::<VirtqUsedElem>();
        let ring_total = align_up(used_off + used_bytes, PAGE_SIZE as usize);
        let ring_pages = ring_total / (PAGE_SIZE as usize);

        let (ring_phys, ring_virt) = alloc_dma_pages(ring_pages)?;
        if (ring_phys >> 12) > u32::MAX as u64 {
            return None;
        }

        let buf_count = n.min(max_bufs);
        let buf_bytes = align_up(buf_count * BUF_SIZE, PAGE_SIZE as usize);
        let buf_pages = buf_bytes / (PAGE_SIZE as usize);
        let (buf_phys, buf_virt) = alloc_dma_pages(buf_pages)?;

        unsafe {
            let mut pfn_port: Port<u32> = Port::new(io_base + REG_QUEUE_PFN);
            pfn_port.write((ring_phys >> 12) as u32);
        }

        let desc = ring_virt as *mut VirtqDesc;
        let avail_base = (ring_virt + avail_off as u64) as *mut u16;
        let used_base = (ring_virt + used_off as u64) as *const u8;

        Some(Self {
            index,
            notify_off: index,
            size: qsize,
            desc,
            avail_idx: unsafe { avail_base.add(1) },
            avail_ring: unsafe { avail_base.add(2) },
            used_idx: unsafe { (used_base.add(2)) as *const u16 },
            used_ring: unsafe { (used_base.add(4)) as *const VirtqUsedElem },
            next_avail_idx: 0,
            last_used_idx: 0,
            buf_phys,
            buf_virt,
            buf_count,
        })
    }

    fn setup_modern(common_cfg: u64, index: u16, max_bufs: usize) -> Option<Self> {
        let qsize = unsafe {
            core::ptr::write_volatile((common_cfg + COMMON_QUEUE_SELECT as u64) as *mut u16, index);
            core::ptr::read_volatile((common_cfg + COMMON_QUEUE_SIZE as u64) as *const u16)
        };
        if qsize == 0 || qsize > 1024 || !qsize.is_power_of_two() {
            return None;
        }
        let n = qsize as usize;
        let desc_bytes = n * core::mem::size_of::<VirtqDesc>();
        let avail_off = desc_bytes;
        let avail_bytes = 6 + 2 * n;
        let used_off = align_up(avail_off + avail_bytes, PAGE_SIZE as usize);
        let used_bytes = 6 + n * core::mem::size_of::<VirtqUsedElem>();
        let ring_total = align_up(used_off + used_bytes, PAGE_SIZE as usize);
        let ring_pages = ring_total / (PAGE_SIZE as usize);

        let (ring_phys, ring_virt) = alloc_dma_pages(ring_pages)?;
        let buf_count = n.min(max_bufs);
        let buf_bytes = align_up(buf_count * BUF_SIZE, PAGE_SIZE as usize);
        let buf_pages = buf_bytes / (PAGE_SIZE as usize);
        let (buf_phys, buf_virt) = alloc_dma_pages(buf_pages)?;

        let avail_phys = ring_phys + avail_off as u64;
        let used_phys = ring_phys + used_off as u64;

        let notify_off = unsafe {
            core::ptr::write_volatile((common_cfg + COMMON_QUEUE_DESC as u64) as *mut u64, ring_phys);
            core::ptr::write_volatile((common_cfg + COMMON_QUEUE_AVAIL as u64) as *mut u64, avail_phys);
            core::ptr::write_volatile((common_cfg + COMMON_QUEUE_USED as u64) as *mut u64, used_phys);
            let off = core::ptr::read_volatile((common_cfg + COMMON_QUEUE_NOTIFY_OFF as u64) as *const u16);
            core::ptr::write_volatile((common_cfg + COMMON_QUEUE_ENABLE as u64) as *mut u16, 1);
            off
        };

        let desc = ring_virt as *mut VirtqDesc;
        let avail_base = (ring_virt + avail_off as u64) as *mut u16;
        let used_base = (ring_virt + used_off as u64) as *const u8;

        Some(Self {
            index,
            notify_off,
            size: qsize,
            desc,
            avail_idx: unsafe { avail_base.add(1) },
            avail_ring: unsafe { avail_base.add(2) },
            used_idx: unsafe { (used_base.add(2)) as *const u16 },
            used_ring: unsafe { (used_base.add(4)) as *const VirtqUsedElem },
            next_avail_idx: 0,
            last_used_idx: 0,
            buf_phys,
            buf_virt,
            buf_count,
        })
    }

    #[inline]
    fn kick(&self, transport: &VirtioTransport) {
        transport.kick(self.index, self.notify_off);
    }

    fn post_rx_desc(&mut self, desc_id: usize) {
        let addr = self.buf_phys + (desc_id * BUF_SIZE) as u64;
        unsafe {
            core::ptr::write_volatile(
                self.desc.add(desc_id),
                VirtqDesc {
                    addr,
                    len: BUF_SIZE as u32,
                    flags: VIRTQ_DESC_F_WRITE,
                    next: 0,
                },
            );
            let slot = (self.next_avail_idx % self.size) as usize;
            core::ptr::write_volatile(self.avail_ring.add(slot), desc_id as u16);
            self.next_avail_idx = self.next_avail_idx.wrapping_add(1);
            fence(Ordering::Release);
            core::ptr::write_volatile(self.avail_idx, self.next_avail_idx);
        }
    }
}

impl VirtioNetDev {
    fn reclaim_tx(&mut self) {
        for _ in 0..self.tx.size.max(1) {
            let used_idx = unsafe { core::ptr::read_volatile(self.tx.used_idx) };
            if self.tx.last_used_idx == used_idx {
                break;
            }
            fence(Ordering::Acquire);
            self.tx.last_used_idx = self.tx.last_used_idx.wrapping_add(1);
            if self.tx_in_flight > 0 {
                self.tx_in_flight -= 1;
            }
        }
    }

    fn link_is_up(&self) -> bool {
        if !self.has_status_feature {
            return true;
        }
        let st = match self.transport {
            VirtioTransport::LegacyIo { io_base } => {
                if io_base == 0 {
                    return false;
                }
                unsafe {
                    let mut p: Port<u16> = Port::new(io_base + REG_LINK_STATUS);
                    p.read()
                }
            }
            VirtioTransport::ModernMmio { device_cfg, .. } => {
                if device_cfg == 0 {
                    return true;
                }
                unsafe {
                    core::ptr::read_volatile((device_cfg + MODERN_STATUS_OFFSET as u64) as *const u16)
                }
            }
        };
        (st & VIRTIO_NET_S_LINK_UP) != 0
    }
}

fn pci_bar_mmio_phys(dev: &pci::PciDevice, bar_idx: u8) -> Option<u64> {
    if bar_idx >= 6 {
        return None;
    }
    let reg = 0x10 + bar_idx * 4;
    let lo = pci::read_u32(dev.bus, dev.dev, dev.func, reg);
    if (lo & 1) != 0 {
        return None; // I/O BAR
    }
    let bar_type = (lo >> 1) & 0x3;
    let base_lo = (lo & !0xFu32) as u64;
    if bar_type == 0x2 && bar_idx + 1 < 6 {
        let hi = pci::read_u32(dev.bus, dev.dev, dev.func, reg + 4) as u64;
        let phys = (hi << 32) | base_lo;
        (phys != 0).then_some(phys)
    } else {
        (base_lo != 0).then_some(base_lo)
    }
}

fn map_virtio_cap(dev: &pci::PciDevice, bar: u8, offset: u32, length: u32) -> Option<u64> {
    let bar_phys = pci_bar_mmio_phys(dev, bar)?;
    let cap_phys = bar_phys.checked_add(offset as u64)?;
    let page_off = cap_phys & (PAGE_SIZE - 1);
    let aligned_phys = cap_phys & !(PAGE_SIZE - 1);
    let map_len = align_up((length as usize).max(16) + page_off as usize, PAGE_SIZE as usize);
    let virt = crate::memory::vmm::map_mmio_region(aligned_phys, map_len)?;
    Some(virt + page_off)
}

fn init_modern(dev: &pci::PciDevice) -> bool {
    let caps = scan_modern_caps(dev);
    let (Some((cb, co, cl)), Some((nb, no, nl, nmult))) = (caps.common_cfg, caps.notify_cfg) else {
        serial_println!("[REDE] VirtIO-Net Modern (1AF4:{:04x}) sem caps common/notify", dev.device_id);
        return false;
    };
    let Some(common_cfg) = map_virtio_cap(dev, cb, co, cl) else {
        return false;
    };
    let Some(notify_base) = map_virtio_cap(dev, nb, no, nl) else {
        return false;
    };
    let isr_cfg = caps.isr_cfg.and_then(|(b, o, l)| map_virtio_cap(dev, b, o, l)).unwrap_or(0);
    let device_cfg = caps.device_cfg.and_then(|(b, o, l)| map_virtio_cap(dev, b, o, l)).unwrap_or(0);

    pci::enable_bus_master(dev);

    let has_status_feature = unsafe {
        let st_ptr = (common_cfg + COMMON_DEVICE_STATUS as u64) as *mut u8;
        core::ptr::write_volatile(st_ptr, 0x00); // Reset
        core::ptr::write_volatile(st_ptr, STATUS_ACKNOWLEDGE | STATUS_DRIVER);

        // Negocia feature word 0 (MAC/STATUS) e word 1 (VIRTIO_F_VERSION_1).
        core::ptr::write_volatile((common_cfg + COMMON_DEV_FEAT_SEL as u64) as *mut u32, 0);
        let host_lo = core::ptr::read_volatile((common_cfg + COMMON_DEV_FEAT as u64) as *const u32);
        let guest_lo = host_lo & (VIRTIO_NET_F_MAC | VIRTIO_NET_F_STATUS);
        core::ptr::write_volatile((common_cfg + COMMON_DRV_FEAT_SEL as u64) as *mut u32, 0);
        core::ptr::write_volatile((common_cfg + COMMON_DRV_FEAT as u64) as *mut u32, guest_lo);

        core::ptr::write_volatile((common_cfg + COMMON_DEV_FEAT_SEL as u64) as *mut u32, 1);
        let host_hi = core::ptr::read_volatile((common_cfg + COMMON_DEV_FEAT as u64) as *const u32);
        if (host_hi & VIRTIO_F_VERSION_1_HI) == 0 {
            core::ptr::write_volatile(st_ptr, STATUS_FAILED);
            serial_println!("[REDE] VirtIO-Net Modern nao anunciou VIRTIO_F_VERSION_1");
            return false;
        }
        core::ptr::write_volatile((common_cfg + COMMON_DRV_FEAT_SEL as u64) as *mut u32, 1);
        core::ptr::write_volatile((common_cfg + COMMON_DRV_FEAT as u64) as *mut u32, VIRTIO_F_VERSION_1_HI);

        core::ptr::write_volatile(st_ptr, STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK);
        if (core::ptr::read_volatile(st_ptr) & STATUS_FEATURES_OK) == 0 {
            core::ptr::write_volatile(st_ptr, STATUS_FAILED);
            serial_println!("[REDE] VirtIO-Net Modern rejeitou FEATURES_OK");
            return false;
        }
        (guest_lo & VIRTIO_NET_F_STATUS) != 0
    };

    let mut mac = [0x52u8, 0x54, 0x00, 0x12, 0x34, 0x99];
    if device_cfg != 0 {
        for i in 0..6usize {
            mac[i] = unsafe {
                core::ptr::read_volatile((device_cfg + (MODERN_MAC_OFFSET + i) as u64) as *const u8)
            };
        }
    }

    let (Some(mut rx), Some(tx)) = (
        VirtQueue::setup_modern(common_cfg, 0, MAX_RX_BUFS),
        VirtQueue::setup_modern(common_cfg, 1, MAX_TX_BUFS),
    ) else {
        unsafe {
            core::ptr::write_volatile((common_cfg + COMMON_DEVICE_STATUS as u64) as *mut u8, STATUS_FAILED);
        }
        serial_println!("[REDE] VirtIO-Net Modern falha ao configurar virtqueues RX/TX");
        return false;
    };

    for i in 0..rx.buf_count {
        rx.post_rx_desc(i);
    }

    let transport = VirtioTransport::ModernMmio {
        common_cfg,
        notify_base,
        notify_mult: nmult,
        isr_cfg,
        device_cfg,
    };

    unsafe {
        let st_ptr = (common_cfg + COMMON_DEVICE_STATUS as u64) as *mut u8;
        core::ptr::write_volatile(st_ptr, STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK | STATUS_DRIVER_OK);
    }
    rx.kick(&transport);

    serial_println!(
        "[REDE] VirtIO-Net Modern 1.0 (1AF4:{:04x}) ativo MMIO RX={}/TX={} | MAC={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        dev.device_id,
        rx.buf_count,
        tx.buf_count,
        mac[0],
        mac[1],
        mac[2],
        mac[3],
        mac[4],
        mac[5]
    );

    *VIRTIO_NET.lock() = Some(VirtioNetDev {
        transport,
        hdr_size: VIRTIO_NET_HDR_SIZE_MODERN,
        mac,
        has_status_feature,
        rx,
        tx,
        tx_cursor: 0,
        tx_in_flight: 0,
    });
    true
}

pub fn init() -> bool {
    let devs = pci::devices_snapshot();
    let Some(dev) = devs
        .iter()
        .copied()
        .find(|d| d.vendor_id == 0x1AF4 && (d.device_id == 0x1000 || d.device_id == 0x1041))
    else {
        return false;
    };

    let bar0 = pci::read_u32(dev.bus, dev.dev, dev.func, 0x10);
    if (bar0 & 1) == 0 {
        return init_modern(&dev);
    }

    pci::enable_bus_master(&dev);
    let io_base = (bar0 & 0xFFFC) as u16;
    let mut mac = [0x52u8, 0x54, 0x00, 0x12, 0x34, 0x99];

    let has_status_feature = unsafe {
        let mut status: Port<u8> = Port::new(io_base + REG_DEVICE_STATUS);
        status.write(0x00); // Reset
        status.write(STATUS_ACKNOWLEDGE | STATUS_DRIVER);

        let mut host_feat_port: Port<u32> = Port::new(io_base + REG_HOST_FEATURES);
        let host_feat = host_feat_port.read();
        let guest_feat = host_feat & (VIRTIO_NET_F_MAC | VIRTIO_NET_F_STATUS);
        let mut guest_feat_port: Port<u32> = Port::new(io_base + REG_GUEST_FEATURES);
        guest_feat_port.write(guest_feat);

        if (guest_feat & VIRTIO_NET_F_MAC) != 0 {
            for i in 0..6u16 {
                let mut mport: Port<u8> = Port::new(io_base + REG_MAC_BASE + i);
                mac[i as usize] = mport.read();
            }
        }
        (guest_feat & VIRTIO_NET_F_STATUS) != 0
    };

    let (Some(mut rx), Some(tx)) = (
        VirtQueue::setup(io_base, 0, MAX_RX_BUFS),
        VirtQueue::setup(io_base, 1, MAX_TX_BUFS),
    ) else {
        unsafe {
            let mut status: Port<u8> = Port::new(io_base + REG_DEVICE_STATUS);
            status.write(STATUS_FAILED);
        }
        serial_println!("[REDE] VirtIO-Net falha ao alocar virtqueues RX/TX");
        return false;
    };

    // Pre-popula todos os buffers de recepção antes de subir DRIVER_OK.
    for i in 0..rx.buf_count {
        rx.post_rx_desc(i);
    }

    let transport = VirtioTransport::LegacyIo { io_base };
    unsafe {
        let mut status: Port<u8> = Port::new(io_base + REG_DEVICE_STATUS);
        status.write(STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_DRIVER_OK);
    }
    rx.kick(&transport);

    serial_println!(
        "[REDE] VirtIO-Net (1AF4:{:04x}) ativo com virtqueues RX={}/TX={} | IO={:#x} | MAC={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        dev.device_id,
        rx.buf_count,
        tx.buf_count,
        io_base,
        mac[0],
        mac[1],
        mac[2],
        mac[3],
        mac[4],
        mac[5]
    );

    *VIRTIO_NET.lock() = Some(VirtioNetDev {
        transport,
        hdr_size: VIRTIO_NET_HDR_SIZE_LEGACY,
        mac,
        has_status_feature,
        rx,
        tx,
        tx_cursor: 0,
        tx_in_flight: 0,
    });
    true
}

pub fn is_active() -> bool {
    VIRTIO_NET.lock().is_some()
}

pub fn mac_address() -> Option<[u8; 6]> {
    VIRTIO_NET.lock().as_ref().map(|d| d.mac)
}

pub fn is_link_up() -> bool {
    VIRTIO_NET
        .lock()
        .as_ref()
        .map(|d| d.link_is_up())
        .unwrap_or(false)
}

pub fn send_frame(frame: &[u8]) -> Result<(), &'static str> {
    let mut guard = VIRTIO_NET.lock();
    let dev = guard.as_mut().ok_or("VirtIO-Net inativo")?;
    let hdr_size = dev.hdr_size;
    if frame.is_empty() || frame.len() > BUF_SIZE - hdr_size {
        return Err("Tamanho de quadro Ethernet invalido");
    }

    dev.reclaim_tx();
    if dev.tx_in_flight >= dev.tx.buf_count {
        for _ in 0..50_000 {
            dev.reclaim_tx();
            if dev.tx_in_flight < dev.tx.buf_count {
                break;
            }
            core::hint::spin_loop();
        }
        if dev.tx_in_flight >= dev.tx.buf_count {
            return Err("Fila TX VirtIO-Net cheia");
        }
    }

    let desc_id = dev.tx_cursor;
    dev.tx_cursor = (dev.tx_cursor + 1) % dev.tx.buf_count;

    let buf_virt = (dev.tx.buf_virt + (desc_id * BUF_SIZE) as u64) as *mut u8;
    let buf_phys = dev.tx.buf_phys + (desc_id * BUF_SIZE) as u64;
    let total_len = hdr_size + frame.len();

    unsafe {
        // Zera o cabeçalho VirtioNetHdr (10 bytes legacy / 12 bytes modern).
        core::ptr::write_bytes(buf_virt, 0, hdr_size);
        core::ptr::copy_nonoverlapping(frame.as_ptr(), buf_virt.add(hdr_size), frame.len());

        core::ptr::write_volatile(
            dev.tx.desc.add(desc_id),
            VirtqDesc {
                addr: buf_phys,
                len: total_len as u32,
                flags: 0,
                next: 0,
            },
        );

        let slot = (dev.tx.next_avail_idx % dev.tx.size) as usize;
        core::ptr::write_volatile(dev.tx.avail_ring.add(slot), desc_id as u16);
        dev.tx.next_avail_idx = dev.tx.next_avail_idx.wrapping_add(1);
        fence(Ordering::Release);
        core::ptr::write_volatile(dev.tx.avail_idx, dev.tx.next_avail_idx);
    }

    dev.tx_in_flight += 1;
    dev.tx.kick(&dev.transport);
    Ok(())
}

const VIRTIO_NET_MODERN_DEVICE_ID: u16 = 0x1041;
const PCI_CAP_ID_VENDOR_SPECIFIC: u8 = 0x09;
const VIRTIO_PCI_CAP_COMMON_CFG: u8 = 1;
const VIRTIO_PCI_CAP_NOTIFY_CFG: u8 = 2;
const VIRTIO_PCI_CAP_ISR_CFG: u8 = 3;
const VIRTIO_PCI_CAP_DEVICE_CFG: u8 = 4;

/// Parsed PCI capability offsets for VirtIO 1.0 modern devices (`1AF4:1041`).
#[derive(Clone, Copy, Debug, Default)]
#[allow(dead_code)]
pub struct VirtioModernCaps {
    pub common_cfg: Option<(u8, u32, u32)>,
    pub notify_cfg: Option<(u8, u32, u32, u32)>,
    pub isr_cfg: Option<(u8, u32, u32)>,
    pub device_cfg: Option<(u8, u32, u32)>,
}

/// Walks the PCI capability list of a VirtIO 1.0 modern device (`1AF4:1041`)
/// to locate MMIO `common`, `notify`, `isr`, and `device` configuration regions.
#[allow(dead_code)]
pub fn scan_modern_caps(dev: &pci::PciDevice) -> VirtioModernCaps {
    let mut caps = VirtioModernCaps::default();
    let status = (pci::read_u32(dev.bus, dev.dev, dev.func, 0x04) >> 16) as u16;
    if (status & (1 << 4)) == 0 {
        return caps;
    }
    let mut ptr = (pci::read_u32(dev.bus, dev.dev, dev.func, 0x34) & 0xFC) as u8;
    let mut steps = 0u8;
    while ptr != 0 && steps < 48 {
        steps += 1;
        let dw0 = pci::read_u32(dev.bus, dev.dev, dev.func, ptr);
        let cap_id = (dw0 & 0xFF) as u8;
        let next = ((dw0 >> 8) & 0xFC) as u8;
        if cap_id == PCI_CAP_ID_VENDOR_SPECIFIC {
            let cfg_type = ((dw0 >> 24) & 0xFF) as u8;
            let dw1 = pci::read_u32(dev.bus, dev.dev, dev.func, ptr + 4);
            let bar = (dw1 & 0xFF) as u8;
            let offset = pci::read_u32(dev.bus, dev.dev, dev.func, ptr + 8);
            let length = pci::read_u32(dev.bus, dev.dev, dev.func, ptr + 12);
            match cfg_type {
                VIRTIO_PCI_CAP_COMMON_CFG => caps.common_cfg = Some((bar, offset, length)),
                VIRTIO_PCI_CAP_NOTIFY_CFG => {
                    let mult = pci::read_u32(dev.bus, dev.dev, dev.func, ptr + 16);
                    caps.notify_cfg = Some((bar, offset, length, mult));
                }
                VIRTIO_PCI_CAP_ISR_CFG => caps.isr_cfg = Some((bar, offset, length)),
                VIRTIO_PCI_CAP_DEVICE_CFG => caps.device_cfg = Some((bar, offset, length)),
                _ => {}
            }
        }
        ptr = next;
    }
    caps
}

/// Probes for a VirtIO 1.0 modern NIC (`1AF4:1041`) and logs its MMIO capability map.
#[allow(dead_code)]
pub fn probe_modern_device() -> Option<VirtioModernCaps> {
    let dev = pci::devices_snapshot()
        .into_iter()
        .find(|d| d.vendor_id == 0x1AF4 && d.device_id == VIRTIO_NET_MODERN_DEVICE_ID)?;
    let caps = scan_modern_caps(&dev);
    serial_println!(
        "[VIRTIO-NET] Modern 1.0 (1AF4:1041) encontrado: common={:?} notify={:?} dev={:?}",
        caps.common_cfg, caps.notify_cfg, caps.device_cfg
    );
    Some(caps)
}

pub fn recv_frame() -> Option<Vec<u8>> {
    let mut guard = VIRTIO_NET.lock();
    let dev = guard.as_mut()?;
    let hdr_size = dev.hdr_size;

    // Reconhece/limpa qualquer ISR pendente no modo polling.
    let _ = dev.transport.read_isr();

    for _ in 0..dev.rx.size.max(64) {
        let used_idx = unsafe { core::ptr::read_volatile(dev.rx.used_idx) };
        if dev.rx.last_used_idx == used_idx {
            return None;
        }
        fence(Ordering::Acquire);

        let used_slot = (dev.rx.last_used_idx % dev.rx.size) as usize;
        let elem = unsafe { core::ptr::read_volatile(dev.rx.used_ring.add(used_slot)) };
        dev.rx.last_used_idx = dev.rx.last_used_idx.wrapping_add(1);

        let desc_id = elem.id as usize;
        let total_len = elem.len as usize;
        let mut frame = None;

        if desc_id < dev.rx.buf_count {
            if total_len > hdr_size {
                let payload_len = total_len.min(BUF_SIZE) - hdr_size;
                let mut out = vec![0u8; payload_len];
                let src = (dev.rx.buf_virt + (desc_id * BUF_SIZE + hdr_size) as u64)
                    as *const u8;
                unsafe {
                    core::ptr::copy_nonoverlapping(src, out.as_mut_ptr(), payload_len);
                }
                frame = Some(out);
            }
            dev.rx.post_rx_desc(desc_id);
            dev.rx.kick(&dev.transport);
        }

        if frame.is_some() {
            return frame;
        }
    }
    None
}
