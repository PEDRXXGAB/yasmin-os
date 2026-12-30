//! VirtIO-GPU (`1AF4:1050`) PCI discovery and 2D capability descriptor stub.
//! Enables clean detection and capability reporting for QEMU `-device virtio-gpu-pci`.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use spin::Mutex;

use crate::drivers::pci;
use crate::serial_println;

const VIRTIO_VENDOR: u16 = 0x1AF4;
const VIRTIO_GPU_DEVICE_MODERN: u16 = 0x1050;

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct VirtioGpuInfo {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub device_id: u16,
    pub bar0_phys: u64,
    pub virgl_cap: bool,
}

static PRESENT: AtomicBool = AtomicBool::new(false);
static FRAMES_SUBMITTED: AtomicU32 = AtomicU32::new(0);
static INFO: Mutex<Option<VirtioGpuInfo>> = Mutex::new(None);

/// Scans PCI for VirtIO-GPU (`1AF4:1050`) and records basic device metadata.
#[allow(dead_code)]
pub fn init() -> Option<VirtioGpuInfo> {
    let dev = pci::devices_snapshot()
        .into_iter()
        .find(|d| d.vendor_id == VIRTIO_VENDOR && d.device_id == VIRTIO_GPU_DEVICE_MODERN)?;

    pci::enable_bus_master(&dev);
    let info = VirtioGpuInfo {
        bus: dev.bus,
        dev: dev.dev,
        func: dev.func,
        device_id: dev.device_id,
        bar0_phys: dev.bar0_phys(),
        virgl_cap: dev.class_code == 0x03 && dev.subclass == 0x80,
    };
    *INFO.lock() = Some(info);
    PRESENT.store(true, Ordering::Release);
    serial_println!(
        "[VIRTIO-GPU] Detectado {:02x}:{:02x}.{} ({:04x}:{:04x}) BAR0={:#x}",
        info.bus, info.dev, info.func, VIRTIO_VENDOR, info.device_id, info.bar0_phys
    );
    Some(info)
}

#[allow(dead_code)]
pub fn is_present() -> bool {
    PRESENT.load(Ordering::Acquire)
}

#[allow(dead_code)]
pub fn info() -> Option<VirtioGpuInfo> {
    *INFO.lock()
}

#[allow(dead_code)]
pub fn record_frame_flush() {
    FRAMES_SUBMITTED.fetch_add(1, Ordering::Relaxed);
}

#[allow(dead_code)]
pub fn frames_submitted() -> u32 {
    FRAMES_SUBMITTED.load(Ordering::Relaxed)
}
