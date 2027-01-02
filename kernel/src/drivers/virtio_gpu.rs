//! VirtIO-GPU (`1AF4:1050`) PCI Modern 1.0 driver with real 2D `controlq` commands:
//! `RESOURCE_CREATE_2D`, `RESOURCE_ATTACH_BACKING`, `SET_SCANOUT`,
//! `TRANSFER_TO_HOST_2D`, and `RESOURCE_FLUSH`.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering, fence};
use spin::Mutex;

use crate::drivers::pci;
use crate::drivers::virtio_net::scan_modern_caps;
use crate::memory::pmm::PAGE_SIZE;
use crate::memory::vmm;
use crate::serial_println;

const VIRTIO_VENDOR: u16 = 0x1AF4;
const VIRTIO_GPU_DEVICE_MODERN: u16 = 0x1050;

const STATUS_ACKNOWLEDGE: u8 = 0x01;
const STATUS_DRIVER: u8 = 0x02;
const STATUS_DRIVER_OK: u8 = 0x04;
const STATUS_FEATURES_OK: u8 = 0x08;
const STATUS_FAILED: u8 = 0x80;

const VIRTIO_F_VERSION_1_HI: u32 = 1 << 0;

// Offsets de virtio_pci_common_cfg (VirtIO 1.0 §4.1.4.3)
const COMMON_DEV_FEAT_SEL: u64 = 0x00;
const COMMON_DEV_FEAT: u64 = 0x04;
const COMMON_DRV_FEAT_SEL: u64 = 0x08;
const COMMON_DRV_FEAT: u64 = 0x0C;
const COMMON_DEVICE_STATUS: u64 = 0x14;
const COMMON_QUEUE_SELECT: u64 = 0x16;
const COMMON_QUEUE_SIZE: u64 = 0x18;
const COMMON_QUEUE_ENABLE: u64 = 0x1C;
const COMMON_QUEUE_NOTIFY_OFF: u64 = 0x1E;
const COMMON_QUEUE_DESC: u64 = 0x20;
const COMMON_QUEUE_AVAIL: u64 = 0x28;
const COMMON_QUEUE_USED: u64 = 0x30;

const VIRTQ_DESC_F_NEXT: u16 = 1;
const VIRTQ_DESC_F_WRITE: u16 = 2;

// Comandos VirtIO-GPU 2D (VirtIO 1.0 §5.7.6)
pub const VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM: u32 = 2;
const VIRTIO_GPU_CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
const VIRTIO_GPU_CMD_SET_SCANOUT: u32 = 0x0103;
const VIRTIO_GPU_CMD_RESOURCE_FLUSH: u32 = 0x0104;
const VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
const VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;
const VIRTIO_GPU_RESP_OK_NODATA: u32 = 0x1100;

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

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VirtioGpuCtrlHdr {
    ctrl_type: u32,
    flags: u32,
    fence_id: u64,
    ctx_id: u32,
    padding: u32,
}

impl VirtioGpuCtrlHdr {
    const fn new(ctrl_type: u32) -> Self {
        Self {
            ctrl_type,
            flags: 0,
            fence_id: 0,
            ctx_id: 0,
            padding: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VirtioGpuRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceCreate2d {
    hdr: VirtioGpuCtrlHdr,
    resource_id: u32,
    format: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceAttachBacking {
    hdr: VirtioGpuCtrlHdr,
    resource_id: u32,
    nr_entries: u32,
    addr: u64,
    length: u32,
    padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SetScanout {
    hdr: VirtioGpuCtrlHdr,
    r: VirtioGpuRect,
    scanout_id: u32,
    resource_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TransferToHost2d {
    hdr: VirtioGpuCtrlHdr,
    r: VirtioGpuRect,
    offset: u64,
    resource_id: u32,
    padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceFlush {
    hdr: VirtioGpuCtrlHdr,
    r: VirtioGpuRect,
    resource_id: u32,
    padding: u32,
}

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

struct VirtioGpuDev {
    notify_base: u64,
    notify_mult: u32,
    notify_off: u16,
    qsize: u16,
    desc: *mut VirtqDesc,
    avail_idx: *mut u16,
    avail_ring: *mut u16,
    used_idx: *const u16,
    _used_ring: *const VirtqUsedElem,
    next_avail: u16,
    last_used: u16,
    cmd_phys: u64,
    cmd_virt: u64,
}

unsafe impl Send for VirtioGpuDev {}

static PRESENT: AtomicBool = AtomicBool::new(false);
static READY_2D: AtomicBool = AtomicBool::new(false);
static FRAMES_SUBMITTED: AtomicU32 = AtomicU32::new(0);
static INFO: Mutex<Option<VirtioGpuInfo>> = Mutex::new(None);
static GPU_DEV: Mutex<Option<VirtioGpuDev>> = Mutex::new(None);

#[inline]
fn align_up(val: usize, align: usize) -> usize {
    (val + align - 1) & !(align - 1)
}

fn pci_bar_mmio_phys(dev: &pci::PciDevice, bar_idx: u8) -> Option<u64> {
    if bar_idx >= 6 {
        return None;
    }
    let reg = 0x10 + bar_idx * 4;
    let lo = pci::read_u32(dev.bus, dev.dev, dev.func, reg);
    if (lo & 1) != 0 {
        return None;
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

fn map_cap(dev: &pci::PciDevice, bar: u8, offset: u32, length: u32) -> Option<u64> {
    let bar_phys = pci_bar_mmio_phys(dev, bar)?;
    let cap_phys = bar_phys.checked_add(offset as u64)?;
    let page_off = cap_phys & (PAGE_SIZE - 1);
    let aligned_phys = cap_phys & !(PAGE_SIZE - 1);
    let map_len = align_up((length as usize).max(16) + page_off as usize, PAGE_SIZE as usize);
    let virt = vmm::map_mmio_region(aligned_phys, map_len)?;
    Some(virt + page_off)
}

fn setup_controlq(dev: &pci::PciDevice) -> Option<VirtioGpuDev> {
    let caps = scan_modern_caps(dev);
    let (Some((cb, co, cl)), Some((nb, no, nl, nmult))) = (caps.common_cfg, caps.notify_cfg) else {
        return None;
    };
    let common_cfg = map_cap(dev, cb, co, cl)?;
    let notify_base = map_cap(dev, nb, no, nl)?;

    unsafe {
        let st_ptr = (common_cfg + COMMON_DEVICE_STATUS) as *mut u8;
        core::ptr::write_volatile(st_ptr, 0x00);
        core::ptr::write_volatile(st_ptr, STATUS_ACKNOWLEDGE | STATUS_DRIVER);

        core::ptr::write_volatile((common_cfg + COMMON_DEV_FEAT_SEL) as *mut u32, 0);
        let _host_lo = core::ptr::read_volatile((common_cfg + COMMON_DEV_FEAT) as *const u32);
        core::ptr::write_volatile((common_cfg + COMMON_DRV_FEAT_SEL) as *mut u32, 0);
        core::ptr::write_volatile((common_cfg + COMMON_DRV_FEAT) as *mut u32, 0);

        core::ptr::write_volatile((common_cfg + COMMON_DEV_FEAT_SEL) as *mut u32, 1);
        let host_hi = core::ptr::read_volatile((common_cfg + COMMON_DEV_FEAT) as *const u32);
        if (host_hi & VIRTIO_F_VERSION_1_HI) == 0 {
            core::ptr::write_volatile(st_ptr, STATUS_FAILED);
            return None;
        }
        core::ptr::write_volatile((common_cfg + COMMON_DRV_FEAT_SEL) as *mut u32, 1);
        core::ptr::write_volatile((common_cfg + COMMON_DRV_FEAT) as *mut u32, VIRTIO_F_VERSION_1_HI);

        core::ptr::write_volatile(st_ptr, STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK);
        if (core::ptr::read_volatile(st_ptr) & STATUS_FEATURES_OK) == 0 {
            core::ptr::write_volatile(st_ptr, STATUS_FAILED);
            return None;
        }

        core::ptr::write_volatile((common_cfg + COMMON_QUEUE_SELECT) as *mut u16, 0);
        let qsize = core::ptr::read_volatile((common_cfg + COMMON_QUEUE_SIZE) as *const u16);
        if qsize < 2 || qsize > 1024 || !qsize.is_power_of_two() {
            core::ptr::write_volatile(st_ptr, STATUS_FAILED);
            return None;
        }

        let n = qsize as usize;
        let desc_bytes = n * core::mem::size_of::<VirtqDesc>();
        let avail_off = desc_bytes;
        let avail_bytes = 6 + 2 * n;
        let used_off = align_up(avail_off + avail_bytes, PAGE_SIZE as usize);
        let used_bytes = 6 + n * core::mem::size_of::<VirtqUsedElem>();
        let ring_pages = align_up(used_off + used_bytes, PAGE_SIZE as usize) / (PAGE_SIZE as usize);

        let (ring_phys, ring_virt) = super::dma::alloc_zeroed_pages(ring_pages)?;
        let (cmd_phys, cmd_virt) = super::dma::alloc_zeroed_pages(1)?;

        core::ptr::write_volatile((common_cfg + COMMON_QUEUE_DESC) as *mut u64, ring_phys);
        core::ptr::write_volatile((common_cfg + COMMON_QUEUE_AVAIL) as *mut u64, ring_phys + avail_off as u64);
        core::ptr::write_volatile((common_cfg + COMMON_QUEUE_USED) as *mut u64, ring_phys + used_off as u64);
        let notify_off = core::ptr::read_volatile((common_cfg + COMMON_QUEUE_NOTIFY_OFF) as *const u16);
        core::ptr::write_volatile((common_cfg + COMMON_QUEUE_ENABLE) as *mut u16, 1);

        core::ptr::write_volatile(
            st_ptr,
            STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK | STATUS_DRIVER_OK,
        );

        let desc = ring_virt as *mut VirtqDesc;
        let avail_base = (ring_virt + avail_off as u64) as *mut u16;
        let used_base = (ring_virt + used_off as u64) as *const u8;

        Some(VirtioGpuDev {
            notify_base,
            notify_mult: nmult,
            notify_off,
            qsize,
            desc,
            avail_idx: avail_base.add(1),
            avail_ring: avail_base.add(2),
            used_idx: used_base.add(2) as *const u16,
            _used_ring: used_base.add(4) as *const VirtqUsedElem,
            next_avail: 0,
            last_used: 0,
            cmd_phys,
            cmd_virt,
        })
    }
}

fn submit_ctrl_cmd<T: Copy>(req: &T) -> Result<(), &'static str> {
    let req_len = core::mem::size_of::<T>();
    let resp_len = core::mem::size_of::<VirtioGpuCtrlHdr>();
    if req_len > 2048 || resp_len > 2048 {
        return Err("Comando VirtIO-GPU excede buffer DMA");
    }
    let mut guard = GPU_DEV.lock();
    let gpu = guard.as_mut().ok_or("VirtIO-GPU 2D inativo")?;

    let req_ptr = gpu.cmd_virt as *mut u8;
    let resp_ptr = (gpu.cmd_virt + 2048) as *mut u8;
    let resp_phys = gpu.cmd_phys + 2048;

    unsafe {
        core::ptr::copy_nonoverlapping(req as *const T as *const u8, req_ptr, req_len);
        core::ptr::write_bytes(resp_ptr, 0, resp_len);

        core::ptr::write_volatile(
            gpu.desc.add(0),
            VirtqDesc {
                addr: gpu.cmd_phys,
                len: req_len as u32,
                flags: VIRTQ_DESC_F_NEXT,
                next: 1,
            },
        );
        core::ptr::write_volatile(
            gpu.desc.add(1),
            VirtqDesc {
                addr: resp_phys,
                len: resp_len as u32,
                flags: VIRTQ_DESC_F_WRITE,
                next: 0,
            },
        );

        let slot = (gpu.next_avail % gpu.qsize) as usize;
        core::ptr::write_volatile(gpu.avail_ring.add(slot), 0);
        gpu.next_avail = gpu.next_avail.wrapping_add(1);
        fence(Ordering::Release);
        core::ptr::write_volatile(gpu.avail_idx, gpu.next_avail);
        fence(Ordering::SeqCst);

        let notify_addr = (gpu.notify_base + (gpu.notify_off as u64) * (gpu.notify_mult as u64)) as *mut u16;
        core::ptr::write_volatile(notify_addr, 0);

        for _ in 0..500_000u32 {
            let used = core::ptr::read_volatile(gpu.used_idx);
            if used != gpu.last_used {
                fence(Ordering::Acquire);
                gpu.last_used = used;
                let hdr = core::ptr::read_volatile(resp_ptr as *const VirtioGpuCtrlHdr);
                return if hdr.ctrl_type == VIRTIO_GPU_RESP_OK_NODATA {
                    Ok(())
                } else {
                    Err("VirtIO-GPU retornou erro no comando 2D")
                };
            }
            core::hint::spin_loop();
        }
    }
    Err("Timeout aguardando resposta VirtIO-GPU")
}

/// Scans PCI for VirtIO-GPU (`1AF4:1050`), records device metadata, and initializes 2D `controlq`.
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

    if let Some(gpu_dev) = setup_controlq(&dev) {
        *GPU_DEV.lock() = Some(gpu_dev);
        READY_2D.store(true, Ordering::Release);
        serial_println!(
            "[VIRTIO-GPU] 2D controlq ativo em {:02x}:{:02x}.{} ({:04x}:{:04x}) BAR0={:#x}",
            info.bus, info.dev, info.func, VIRTIO_VENDOR, info.device_id, info.bar0_phys
        );
    } else {
        serial_println!(
            "[VIRTIO-GPU] Detectado {:02x}:{:02x}.{} ({:04x}:{:04x}) BAR0={:#x} (controlq indisponivel)",
            info.bus, info.dev, info.func, VIRTIO_VENDOR, info.device_id, info.bar0_phys
        );
    }
    Some(info)
}

#[allow(dead_code)]
pub fn is_present() -> bool {
    PRESENT.load(Ordering::Acquire)
}

#[allow(dead_code)]
pub fn is_2d_ready() -> bool {
    READY_2D.load(Ordering::Acquire)
}

#[allow(dead_code)]
pub fn info() -> Option<VirtioGpuInfo> {
    *INFO.lock()
}

#[allow(dead_code)]
pub fn create_resource_2d(resource_id: u32, format: u32, width: u32, height: u32) -> Result<(), &'static str> {
    submit_ctrl_cmd(&ResourceCreate2d {
        hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_CREATE_2D),
        resource_id,
        format,
        width,
        height,
    })
}

#[allow(dead_code)]
pub fn attach_backing(resource_id: u32, backing_phys: u64, byte_len: u32) -> Result<(), &'static str> {
    submit_ctrl_cmd(&ResourceAttachBacking {
        hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING),
        resource_id,
        nr_entries: 1,
        addr: backing_phys,
        length: byte_len,
        padding: 0,
    })
}

#[allow(dead_code)]
pub fn set_scanout(
    scanout_id: u32,
    resource_id: u32,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Result<(), &'static str> {
    submit_ctrl_cmd(&SetScanout {
        hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_SET_SCANOUT),
        r: VirtioGpuRect { x, y, width, height },
        scanout_id,
        resource_id,
    })
}

#[allow(dead_code)]
pub fn transfer_to_host_2d(
    resource_id: u32,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    offset: u64,
) -> Result<(), &'static str> {
    submit_ctrl_cmd(&TransferToHost2d {
        hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D),
        r: VirtioGpuRect { x, y, width, height },
        offset,
        resource_id,
        padding: 0,
    })
}

#[allow(dead_code)]
pub fn resource_flush(
    resource_id: u32,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Result<(), &'static str> {
    let res = submit_ctrl_cmd(&ResourceFlush {
        hdr: VirtioGpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_FLUSH),
        r: VirtioGpuRect { x, y, width, height },
        resource_id,
        padding: 0,
    });
    if res.is_ok() {
        FRAMES_SUBMITTED.fetch_add(1, Ordering::Relaxed);
    }
    res
}

#[allow(dead_code)]
pub fn record_frame_flush() {
    FRAMES_SUBMITTED.fetch_add(1, Ordering::Relaxed);
}

#[allow(dead_code)]
pub fn frames_submitted() -> u32 {
    FRAMES_SUBMITTED.load(Ordering::Relaxed)
}
