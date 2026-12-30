//! VirtIO-Blk (`1AF4:1001` legacy / `1AF4:1042` modern) PCI discovery and capacity reader.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use spin::Mutex;
use x86_64::instructions::port::Port;

use crate::drivers::pci;
use crate::serial_println;

const VIRTIO_VENDOR: u16 = 0x1AF4;
const VIRTIO_BLK_LEGACY: u16 = 0x1001;
const VIRTIO_BLK_MODERN: u16 = 0x1042;
const REG_BLK_CAPACITY_LO: u16 = 0x14;
const REG_BLK_CAPACITY_HI: u16 = 0x18;

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct VirtioBlkInfo {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub device_id: u16,
    pub modern: bool,
    pub io_base: u16,
    pub capacity_sectors: u64,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static CAPACITY_SECTORS: AtomicU64 = AtomicU64::new(0);
static INFO: Mutex<Option<VirtioBlkInfo>> = Mutex::new(None);

/// Scans PCI for VirtIO-Blk controllers and reads legacy capacity when I/O BAR0 is present.
#[allow(dead_code)]
pub fn init() -> Option<VirtioBlkInfo> {
    let dev = pci::devices_snapshot().into_iter().find(|d| {
        d.vendor_id == VIRTIO_VENDOR
            && (d.device_id == VIRTIO_BLK_LEGACY || d.device_id == VIRTIO_BLK_MODERN)
    })?;

    pci::enable_bus_master(&dev);
    let modern = dev.device_id == VIRTIO_BLK_MODERN;
    let bar0 = pci::read_u32(dev.bus, dev.dev, dev.func, 0x10);
    let (io_base, cap) = if !modern && (bar0 & 1) != 0 {
        let base = (bar0 & 0xFFFC) as u16;
        let lo = unsafe { Port::<u32>::new(base + REG_BLK_CAPACITY_LO).read() } as u64;
        let hi = unsafe { Port::<u32>::new(base + REG_BLK_CAPACITY_HI).read() } as u64;
        (base, (hi << 32) | lo)
    } else {
        (0, 0)
    };

    let info = VirtioBlkInfo {
        bus: dev.bus,
        dev: dev.dev,
        func: dev.func,
        device_id: dev.device_id,
        modern,
        io_base,
        capacity_sectors: cap,
    };
    *INFO.lock() = Some(info);
    CAPACITY_SECTORS.store(cap, Ordering::Release);
    ACTIVE.store(true, Ordering::Release);
    serial_println!(
        "[VIRTIO-BLK] Detectado {:02x}:{:02x}.{} ({:04x}:{:04x}) modern={} cap={} setores",
        info.bus, info.dev, info.func, VIRTIO_VENDOR, info.device_id, modern, cap
    );
    Some(info)
}

#[allow(dead_code)]
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

#[allow(dead_code)]
pub fn capacity_sectors() -> u64 {
    CAPACITY_SECTORS.load(Ordering::Acquire)
}

#[allow(dead_code)]
pub fn info() -> Option<VirtioBlkInfo> {
    *INFO.lock()
}
