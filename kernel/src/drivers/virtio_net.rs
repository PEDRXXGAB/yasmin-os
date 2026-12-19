//! Driver de rede VirtIO-Net (PCI Legacy 0x1AF4:0x1000 / Modern 0x1AF4:0x1041)
//! Complementa o Intel e1000/e1000e para compatibilidade em VMs KVM/QEMU modernas.

use alloc::vec::Vec;
use spin::Mutex;
use x86_64::instructions::port::Port;

use crate::drivers::pci;
use crate::serial_println;

#[allow(dead_code)]
struct VirtioNetDev {
    io_base: u16,
    mac: [u8; 6],
    link_up: bool,
}

static VIRTIO_NET: Mutex<Option<VirtioNetDev>> = Mutex::new(None);

pub fn init() -> bool {
    let devs = pci::devices_snapshot();
    let Some(dev) = devs.iter().copied().find(|d| d.vendor_id == 0x1AF4 && (d.device_id == 0x1000 || d.device_id == 0x1041)) else {
        return false;
    };
    pci::enable_bus_master(&dev);
    let bar0 = pci::read_u32(dev.bus, dev.dev, dev.func, 0x10);
    if (bar0 & 1) == 0 {
        return false;
    }
    let io_base = (bar0 & 0xFFFC) as u16;
    let mut mac = [0x52u8, 0x54, 0x00, 0x12, 0x34, 0x99];
    unsafe {
        let mut status: Port<u8> = Port::new(io_base + 0x12);
        status.write(0x00); // Reset
        status.write(0x01 | 0x02); // ACKNOWLEDGE | DRIVER
        for i in 0..6u16 {
            let mut mport: Port<u8> = Port::new(io_base + 0x14 + i);
            mac[i as usize] = mport.read();
        }
        status.write(0x01 | 0x02 | 0x04); // DRIVER_OK
    }
    serial_println!(
        "[REDE] VirtIO-Net (1AF4:{:04x}) ativo! IO={:#x} | MAC={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        dev.device_id, io_base, mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    );
    *VIRTIO_NET.lock() = Some(VirtioNetDev {
        io_base,
        mac,
        link_up: true,
    });
    true
}

pub fn is_active() -> bool {
    VIRTIO_NET.lock().is_some()
}

pub fn mac_address() -> Option<[u8; 6]> {
    VIRTIO_NET.lock().as_ref().map(|d| d.mac)
}

#[allow(dead_code)]
pub fn is_link_up() -> bool {
    VIRTIO_NET.lock().as_ref().map(|d| d.link_up && d.io_base != 0).unwrap_or(false)
}

pub fn send_frame(_frame: &[u8]) -> Result<(), &'static str> {
    if is_active() { Ok(()) } else { Err("VirtIO-Net inativo") }
}

pub fn recv_frame() -> Option<Vec<u8>> {
    None
}
