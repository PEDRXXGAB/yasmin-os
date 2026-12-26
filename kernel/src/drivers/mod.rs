pub mod ahci;
pub mod audio;
pub mod dma;
pub mod e1000;
pub mod keyboard;
pub mod mouse;
pub mod nvme;
pub mod pci;
pub mod rtc;
pub mod virtio_net;
pub mod xhci;
pub mod wifi;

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
