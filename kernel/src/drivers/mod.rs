pub mod ahci;
pub mod audio;
pub mod e1000;
pub mod keyboard;
pub mod mouse;
pub mod nvme;
pub mod pci;
pub mod rtc;
pub mod virtio_net;
pub mod xhci;
pub mod wifi;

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
    }
}

pub fn write_sectors(lba: u64, count: u16, data: &[u8]) -> Result<(), &'static str> {
    if ahci::active_port().is_some() {
        ahci::write_sectors(lba, count, data)
    } else if nvme::is_active() {
        nvme::write_sectors(lba, count, data)
    } else {
        Err("Nenhum disco SATA ou NVMe ativo")
    }
}
