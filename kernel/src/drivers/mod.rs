pub mod ahci;
pub mod audio;
pub mod dma;
pub mod e1000;
pub mod keyboard;
pub mod mouse;
pub mod nvme;
pub mod pci;
pub mod rtc;
pub mod virtio_blk;
pub mod virtio_gpu;
pub mod virtio_net;
pub mod xhci;
pub mod wifi;

/// Display mode profile metadata for dynamic resolution / HiDPI scaling.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct DisplayMode {
    pub width: usize,
    pub height: usize,
    pub scale_pct: u16,
    pub label: &'static str,
}

#[allow(dead_code)]
pub const DISPLAY_MODE_PRESETS: [DisplayMode; 4] = [
    DisplayMode { width: 1024, height: 768, scale_pct: 100, label: "1024×768 (XGA)" },
    DisplayMode { width: 1280, height: 800, scale_pct: 100, label: "1280×800 (WXGA)" },
    DisplayMode { width: 1920, height: 1080, scale_pct: 125, label: "1920×1080 (Full HD)" },
    DisplayMode { width: 2560, height: 1440, scale_pct: 150, label: "2560×1440 (QHD HiDPI)" },
];

#[allow(dead_code)]
pub fn recommended_dpi_scale(width: usize, height: usize) -> u16 {
    if width >= 2560 || height >= 1440 {
        150
    } else if width >= 1920 || height >= 1080 {
        125
    } else {
        100
    }
}

use core::sync::atomic::{AtomicU64, Ordering};

static READ: AtomicU64 = AtomicU64::new(0);
static WRITTEN: AtomicU64 = AtomicU64::new(0);

pub fn sector_counts() -> (u64, u64) {
    (READ.load(Ordering::Relaxed), WRITTEN.load(Ordering::Relaxed))
}

#[allow(dead_code)]
pub fn has_storage() -> bool {
    ahci::active_port().is_some() || nvme::is_active()
}

pub fn read_sectors(lba: u64, count: u16, out: &mut [u8]) -> Result<(), &'static str> {
    if ahci::active_port().is_some() {
        ahci::read_sectors(lba, count, out)
    } else if nvme::is_active() {
        nvme::read_sectors(lba, count, out)
    } else {
        Err("Nenhum disco SATA ou NVMe ativo")
    }?;
    READ.fetch_add(count as u64, Ordering::Relaxed);
    Ok(())
}

pub fn write_sectors(lba: u64, count: u16, data: &[u8]) -> Result<(), &'static str> {
    if ahci::active_port().is_some() {
        ahci::write_sectors(lba, count, data)
    } else if nvme::is_active() {
        nvme::write_sectors(lba, count, data)
    } else {
        Err("Nenhum disco SATA ou NVMe ativo")
    }?;
    WRITTEN.fetch_add(count as u64, Ordering::Relaxed);
    Ok(())
}
