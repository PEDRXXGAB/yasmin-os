use alloc::vec::Vec;
use spin::Mutex;
use x86_64::instructions::port::Port;

const PCI_CONFIG_ADDR: u16 = 0xCF8;
const PCI_CONFIG_DATA: u16 = 0xCFC;

#[derive(Clone, Copy, Debug)]
pub struct PciDevice {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class_code: u8,
    pub subclass: u8,
    pub prog_if: u8,
    #[allow(dead_code)]
    pub bar0: u32,
    pub bar5: u32,
}

impl PciDevice {
    pub fn vendor_name(&self) -> &'static str {
        match self.vendor_id {
            0x8086 => "INTEL",
            0x10DE => "NVIDIA",
            0x1002 | 0x1022 => "AMD",
            0x10EC => "REALTEK",
            0x1234 => "QEMU",
            0x1AF4 | 0x1B36 => "QEMU/REDHAT",
            0x168C => "QUALCOMM",
            0x14E4 => "BROADCOM",
            0x80EE => "VIRTUALBOX",
            _ => "OUTRO",
        }
    }

    pub fn class_name(&self) -> &'static str {
        match (self.class_code, self.subclass) {
            (0x01, 0x06) => "SATA AHCI",
            (0x01, 0x08) => "NVME SSD",
            (0x01, 0x01) => "IDE",
            (0x01, _) => "STORAGE",
            (0x02, 0x00) => "ETHERNET",
            (0x02, 0x80) => "WI-FI",
            (0x02, _) => "REDE",
            (0x03, 0x00) => "GPU VGA",
            (0x03, 0x02) => "GPU 3D",
            (0x03, _) => "VIDEO",
            (0x04, 0x03) => "HD AUDIO",
            (0x04, _) => "AUDIO",
            (0x06, 0x00) => "HOST BRIDGE",
            (0x06, 0x01) => "ISA BRIDGE",
            (0x06, 0x04) => "PCI BRIDGE",
            (0x06, _) => "BRIDGE",
            (0x0C, 0x03) => "USB",
            (0x0C, 0x05) => "SMBUS",
            _ => "DISPOSITIVO",
        }
    }

    pub fn is_ahci(&self) -> bool {
        self.class_code == 0x01 && self.subclass == 0x06 && self.prog_if == 0x01
    }

    pub fn is_nvme(&self) -> bool {
        self.class_code == 0x01 && self.subclass == 0x08 && self.prog_if == 0x02
    }

    pub fn is_xhci(&self) -> bool {
        self.class_code == 0x0C && self.subclass == 0x03 && self.prog_if == 0x30
    }

    pub fn is_intel_e1000(&self) -> bool {
        self.vendor_id == 0x8086 && self.class_code == 0x02 && self.subclass == 0x00
    }

    pub fn bar0_phys(&self) -> u64 {
        let low = read_u32(self.bus, self.dev, self.func, 0x10);
        if (low & 0x01) != 0 {
            return 0; // I/O BAR
        }
        let is_64 = ((low >> 1) & 0x03) == 2;
        let base_low = (low & 0xFFFF_FFF0) as u64;
        if is_64 {
            let high = read_u32(self.bus, self.dev, self.func, 0x14) as u64;
            (high << 32) | base_low
        } else {
            base_low
        }
    }
}

static PCI_DEVICES: Mutex<Vec<PciDevice>> = Mutex::new(Vec::new());

pub fn read_u32(bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
    let addr: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((dev as u32) << 11)
        | ((func as u32) << 8)
        | ((offset as u32) & 0xFC);
    unsafe {
        let mut cfg_addr: Port<u32> = Port::new(PCI_CONFIG_ADDR);
        let mut cfg_data: Port<u32> = Port::new(PCI_CONFIG_DATA);
        cfg_addr.write(addr);
        cfg_data.read()
    }
}

pub fn scan_all() -> usize {
    let mut list = Vec::new();
    for bus in 0u16..=255 {
        for dev in 0u8..32 {
            let id0 = read_u32(bus as u8, dev, 0, 0x00);
            if (id0 & 0xFFFF) == 0xFFFF {
                continue;
            }

            let hdr = ((read_u32(bus as u8, dev, 0, 0x0C) >> 16) & 0xFF) as u8;
            let max_func = if (hdr & 0x80) != 0 { 8 } else { 1 };

            for func in 0u8..max_func {
                let id = read_u32(bus as u8, dev, func, 0x00);
                let vendor_id = (id & 0xFFFF) as u16;
                if vendor_id == 0xFFFF {
                    continue;
                }
                let device_id = ((id >> 16) & 0xFFFF) as u16;
                let class_reg = read_u32(bus as u8, dev, func, 0x08);
                let class_code = ((class_reg >> 24) & 0xFF) as u8;
                let subclass = ((class_reg >> 16) & 0xFF) as u8;
                let prog_if = ((class_reg >> 8) & 0xFF) as u8;
                let bar0 = read_u32(bus as u8, dev, func, 0x10);
                let bar5 = read_u32(bus as u8, dev, func, 0x24);

                list.push(PciDevice {
                    bus: bus as u8,
                    dev,
                    func,
                    vendor_id,
                    device_id,
                    class_code,
                    subclass,
                    prog_if,
                    bar0,
                    bar5,
                });
            }
        }
    }

    let count = list.len();
    *PCI_DEVICES.lock() = list;
    count
}

pub fn devices_snapshot() -> Vec<PciDevice> {
    PCI_DEVICES.lock().clone()
}

pub fn find_ahci() -> Option<PciDevice> {
    PCI_DEVICES.lock().iter().copied().find(|d| d.is_ahci())
}

pub fn find_nvme() -> Option<PciDevice> {
    PCI_DEVICES.lock().iter().copied().find(|d| d.is_nvme())
}

pub fn find_xhci() -> Option<PciDevice> {
    PCI_DEVICES.lock().iter().copied().find(|d| d.is_xhci())
}

pub fn find_intel_e1000() -> Option<PciDevice> {
    PCI_DEVICES.lock().iter().copied().find(|d| d.is_intel_e1000())
}

pub fn write_u32(bus: u8, dev: u8, func: u8, offset: u8, value: u32) {
    let addr: u32 = 0x8000_0000
        | ((bus as u32) << 16)
        | ((dev as u32) << 11)
        | ((func as u32) << 8)
        | ((offset as u32) & 0xFC);
    unsafe {
        let mut cfg_addr: Port<u32> = Port::new(PCI_CONFIG_ADDR);
        let mut cfg_data: Port<u32> = Port::new(PCI_CONFIG_DATA);
        cfg_addr.write(addr);
        cfg_data.write(value);
    }
}

/// Habilita Memory Space (bit 1) e Bus Master DMA (bit 2) para controladoras como AHCI
pub fn enable_bus_master(d: &PciDevice) {
    let cmd = read_u32(d.bus, d.dev, d.func, 0x04);
    write_u32(d.bus, d.dev, d.func, 0x04, cmd | 0x06);
}
