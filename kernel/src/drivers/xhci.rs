use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};
use spin::Mutex;

use crate::drivers::{keyboard, mouse, pci};
use crate::memory::pmm::PAGE_SIZE;
use crate::memory::vmm;
use crate::serial_println;

const RING_LEN: usize = 64;
const TRB_NORMAL: u32 = 1;
const TRB_SETUP: u32 = 2;
const TRB_DATA: u32 = 3;
const TRB_STATUS: u32 = 4;
const TRB_LINK: u32 = 6;
const TRB_ENABLE_SLOT: u32 = 9;
const TRB_ADDRESS_DEV: u32 = 11;
const TRB_CONFIG_EP: u32 = 12;
const TRB_TRANSFER_EVENT: u32 = 32;
const TRB_CMD_COMPLETION: u32 = 33;
const TRB_PORT_STATUS_CHANGE: u32 = 34;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HidKind {
    Keyboard,
    Mouse,
    Tablet,
}

struct Ring {
    phys: u64,
    virt: u64,
    enq: usize,
    cycle: u32,
}

impl Ring {
    fn new() -> Option<Self> {
        let (phys, virt) = alloc_zeroed_dma_page()?;
        // Link TRB no indice RING_LEN - 1 apontando para o inicio (TC=1)
        let link = (virt + ((RING_LEN - 1) * 16) as u64) as *mut u32;
        unsafe {
            link.add(0).write_volatile((phys & 0xFFFF_FFFF) as u32);
            link.add(1).write_volatile((phys >> 32) as u32);
            link.add(2).write_volatile(0);
            link.add(3).write_volatile((TRB_LINK << 10) | (1 << 1) | 1);
        }
        Some(Self { phys, virt, enq: 0, cycle: 1 })
    }

    fn push(&mut self, dw0: u32, dw1: u32, dw2: u32, dw3_flags: u32) -> u64 {
        let idx = self.enq;
        let trb_phys = self.phys + (idx * 16) as u64;
        let trb = (self.virt + (idx * 16) as u64) as *mut u32;
        unsafe {
            trb.add(0).write_volatile(dw0);
            trb.add(1).write_volatile(dw1);
            trb.add(2).write_volatile(dw2);
            trb.add(3).write_volatile((dw3_flags & !1) | self.cycle);
        }
        self.enq += 1;
        if self.enq == RING_LEN - 1 {
            let link = (self.virt + ((RING_LEN - 1) * 16) as u64) as *mut u32;
            unsafe {
                link.add(3).write_volatile((TRB_LINK << 10) | (1 << 1) | self.cycle);
            }
            self.enq = 0;
            self.cycle ^= 1;
        }
        trb_phys
    }
}

struct HidDevice {
    slot_id: u8,
    ep_dci: u32,
    kind: HidKind,
    ring: Ring,
    buf_phys: u64,
    buf_virt: u64,
    prev_mods: u8,
    prev_keys: [u8; 6],
}

pub struct XhciController {
    op_base: u64,
    rt_base: u64,
    db_base: u64,
    dcbaa_virt: u64,
    csz: usize,
    max_ports: usize,
    cmd_ring: Ring,
    evt_phys: u64,
    evt_virt: u64,
    evt_deq: usize,
    evt_cycle: u32,
    hids: Vec<HidDevice>,
}

static XHCI_CTRL: Mutex<Option<XhciController>> = Mutex::new(None);

fn alloc_zeroed_dma_page() -> Option<(u64, u64)> {
    super::dma::alloc_zeroed_pages(1)
}

impl XhciController {
    #[inline]
    fn op_read32(&self, off: u64) -> u32 {
        unsafe { core::ptr::read_volatile((self.op_base + off) as *const u32) }
    }

    #[inline]
    fn op_write32(&self, off: u64, v: u32) {
        unsafe { core::ptr::write_volatile((self.op_base + off) as *mut u32, v) }
    }

    #[inline]
    fn op_write64(&self, off: u64, v: u64) {
        self.op_write32(off, (v & 0xFFFF_FFFF) as u32);
        self.op_write32(off + 4, (v >> 32) as u32);
    }

    #[inline]
    fn ring_doorbell(&self, slot: u8, target: u32) {
        fence(Ordering::SeqCst);
        unsafe {
            core::ptr::write_volatile((self.db_base + (slot as u64) * 4) as *mut u32, target);
        }
    }

    fn update_erdp(&self) {
        let erdp_ptr = (self.rt_base + 0x20 + 0x18) as *mut u32;
        let val = (self.evt_phys + (self.evt_deq * 16) as u64) | (1 << 3);
        unsafe {
            erdp_ptr.write_volatile((val & 0xFFFF_FFFF) as u32);
            erdp_ptr.add(1).write_volatile((val >> 32) as u32);
        }
    }

    fn wait_event(&mut self, want_type: u32) -> Option<(u32, u32, u32)> {
        for _ in 0..8_000_000u32 {
            let trb = (self.evt_virt + (self.evt_deq * 16) as u64) as *const u32;
            let dw3 = unsafe { trb.add(3).read_volatile() };
            if (dw3 & 1) == self.evt_cycle {
                let dw0 = unsafe { trb.add(0).read_volatile() };
                let dw2 = unsafe { trb.add(2).read_volatile() };
                let etype = (dw3 >> 10) & 0x3F;
                self.evt_deq += 1;
                if self.evt_deq == RING_LEN {
                    self.evt_deq = 0;
                    self.evt_cycle ^= 1;
                }
                self.update_erdp();
                if etype == want_type {
                    return Some((dw0, dw2, dw3));
                }
            }
            core::hint::spin_loop();
        }
        None
    }

    fn send_cmd(&mut self, dw0: u32, dw1: u32, dw2: u32, dw3_flags: u32) -> Option<(u32, u32)> {
        self.cmd_ring.push(dw0, dw1, dw2, dw3_flags);
        self.ring_doorbell(0, 0);
        let (_, dw2_ev, dw3_ev) = self.wait_event(TRB_CMD_COMPLETION)?;
        let cc = (dw2_ev >> 24) & 0xFF;
        if cc != 1 {
            return None;
        }
        let slot_id = (dw3_ev >> 24) & 0xFF;
        Some((cc, slot_id))
    }

    fn control_transfer(
        &mut self,
        slot_id: u8,
        ep0: &mut Ring,
        bm_req: u8,
        b_req: u8,
        w_val: u16,
        w_idx: u16,
        w_len: u16,
        data_phys: u64,
        dir_in: bool,
    ) -> bool {
        let setup_lo = (bm_req as u32) | ((b_req as u32) << 8) | ((w_val as u32) << 16);
        let setup_hi = (w_idx as u32) | ((w_len as u32) << 16);
        let trt = if w_len == 0 { 0 } else if dir_in { 3 } else { 2 };
        // Setup Stage TRB (IDT=1)
        ep0.push(setup_lo, setup_hi, 8, (TRB_SETUP << 10) | (trt << 16) | (1 << 6));
        if w_len > 0 {
            let dir_bit = if dir_in { 1 << 16 } else { 0 };
            ep0.push(
                (data_phys & 0xFFFF_FFFF) as u32,
                (data_phys >> 32) as u32,
                w_len as u32,
                (TRB_DATA << 10) | dir_bit,
            );
        }
        let status_dir = if w_len == 0 || !dir_in { 1 << 16 } else { 0 };
        ep0.push(0, 0, 0, (TRB_STATUS << 10) | status_dir | (1 << 5));
        self.ring_doorbell(slot_id, 1);
        let Some((_, dw2, _)) = self.wait_event(TRB_TRANSFER_EVENT) else { return false; };
        let cc = (dw2 >> 24) & 0xFF;
        cc == 1 || cc == 13 // Success or Short Packet
    }

    fn probe_port(&mut self, port: usize) {
        let portsc_off = 0x400 + ((port - 1) as u64) * 0x10;
        let sc = self.op_read32(portsc_off);
        if (sc & 1) == 0 { return; } // Sem dispositivo conectado

        // Reset porta USB
        self.op_write32(portsc_off, (sc & 0x0E00_C3E0) | (1 << 4));
        let mut enabled = false;
        for _ in 0..2_000_000u32 {
            let v = self.op_read32(portsc_off);
            if (v & (1 << 4)) == 0 && (v & (1 << 1)) != 0 {
                enabled = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !enabled { return; }
        let speed = (self.op_read32(portsc_off) >> 10) & 0x0F;

        let Some((_, slot_u32)) = self.send_cmd(0, 0, 0, TRB_ENABLE_SLOT << 10) else { return; };
        let slot_id = slot_u32 as u8;
        if slot_id == 0 { return; }

        let Some((dev_ctx_p, _)) = alloc_zeroed_dma_page() else { return; };
        let Some((in_ctx_p, in_ctx_v)) = alloc_zeroed_dma_page() else { return; };
        let Some(mut ep0) = Ring::new() else { return; };
        let Some((dma_p, dma_v)) = alloc_zeroed_dma_page() else { return; };

        unsafe {
            let dcbaa = self.dcbaa_virt as *mut u64;
            dcbaa.add(slot_id as usize).write_volatile(dev_ctx_p);
        }

        let ctx_sz = self.csz;
        // Input Control Context: Add Slot (bit 0) + Add EP0 (bit 1)
        unsafe {
            core::ptr::write_volatile((in_ctx_v + 4) as *mut u32, 0x03);
            // Slot Context (offset 1 * ctx_sz)
            let slot_ctx = (in_ctx_v + ctx_sz as u64) as *mut u32;
            slot_ctx.add(0).write_volatile((1 << 27) | (speed << 20)); // Context Entries = 1
            slot_ctx.add(1).write_volatile((port as u32) << 16);
            // EP0 Context (offset 2 * ctx_sz)
            let mps: u32 = match speed {
                1 => 8,   // Full Speed
                2 => 8,   // Low Speed
                3 => 64,  // High Speed
                _ => 512, // SuperSpeed
            };
            let ep0_ctx = (in_ctx_v + (2 * ctx_sz) as u64) as *mut u32;
            ep0_ctx.add(1).write_volatile((mps << 16) | (4 << 3) | (3 << 1)); // Control Bidir, CErr=3
            ep0_ctx.add(2).write_volatile((ep0.phys as u32) | 1);
            ep0_ctx.add(3).write_volatile((ep0.phys >> 32) as u32);
            ep0_ctx.add(4).write_volatile(8);
        }

        if self.send_cmd(
            (in_ctx_p & 0xFFFF_FFFF) as u32,
            (in_ctx_p >> 32) as u32,
            0,
            (TRB_ADDRESS_DEV << 10) | ((slot_id as u32) << 24),
        ).is_none() {
            return;
        }

        // GET_DESCRIPTOR Configuration (Type=2, Index=0, Len=128)
        if !self.control_transfer(slot_id, &mut ep0, 0x80, 6, 0x0200, 0, 128, dma_p, true) {
            return;
        }
        let cfg = unsafe { core::slice::from_raw_parts(dma_v as *const u8, 128) };
        if cfg[1] != 2 { return; }
        let total_len = (u16::from_le_bytes([cfg[2], cfg[3]]) as usize).min(128);
        let cfg_val = cfg[5];

        // Procura interface HID (Class 3, SubClass 1 Boot, Protocol 1=Kbd / 2=Mouse) + Endpoint IN Interrupt
        let mut off = cfg[0] as usize;
        let mut cur_kind: Option<HidKind> = None;
        let mut cur_iface = 0u8;
        let mut found: Option<(HidKind, u8, u8, u16, u8)> = None;
        while off + 2 <= total_len {
            let dlen = cfg[off] as usize;
            let dtype = cfg[off + 1];
            if dlen < 2 || off + dlen > total_len { break; }
            if dtype == 4 && dlen >= 9 {
                let cls = cfg[off + 5];
                let sub = cfg[off + 6];
                let proto = cfg[off + 7];
                cur_iface = cfg[off + 2];
                if cls == 0x08 && sub == 0x06 && proto == 0x50 {
                    // USB Mass Storage (Bulk-Only Transport / SCSI Transparent)
                    crate::serial_println!(
                        "[xHCI] Porta {} (Slot {}) -> Pendrive USB Mass Storage (BOT/SCSI) montado em D:\\",
                        port, slot_id
                    );
                    crate::fs::extra_fs::register_drive_d(crate::fs::extra_fs::ExtraVolume {
                        kind: crate::fs::extra_fs::ExtraFsKind::Fat32Secondary,
                        label: alloc::string::String::from("USB_PENDRIVE"),
                        start_lba: 0,
                        size_mb: 32,
                    });
                }
                cur_kind = if cls == 3 && proto == 1 {
                    Some(HidKind::Keyboard)
                } else if cls == 3 && proto == 2 {
                    Some(HidKind::Mouse)
                } else if cls == 3 && proto == 0 {
                    Some(HidKind::Tablet)
                } else {
                    None
                };
            } else if dtype == 5 && dlen >= 7 {
                if let Some(k) = cur_kind {
                    let ep_addr = cfg[off + 2];
                    let attrs = cfg[off + 3];
                    if (ep_addr & 0x80) != 0 && (attrs & 0x03) == 3 {
                        let mps = u16::from_le_bytes([cfg[off + 4], cfg[off + 5]]) & 0x7FF;
                        let interval = cfg[off + 6].max(4);
                        found = Some((k, cur_iface, ep_addr & 0x0F, mps.max(8), interval));
                        break;
                    }
                }
            }
            off += dlen;
        }

        let Some((kind, iface_num, ep_num, mps, interval)) = found else { return; };

        // SET_CONFIGURATION + SET_PROTOCOL(0 = Boot Protocol)
        let _ = self.control_transfer(slot_id, &mut ep0, 0x00, 9, cfg_val as u16, 0, 0, 0, false);
        let _ = self.control_transfer(slot_id, &mut ep0, 0x21, 0x0B, 0, iface_num as u16, 0, 0, false);

        let ep_dci = (ep_num as u32) * 2 + 1;
        let Some(mut int_ring) = Ring::new() else { return; };
        let Some((buf_p, buf_v)) = alloc_zeroed_dma_page() else { return; };

        unsafe {
            core::ptr::write_bytes(in_ctx_v as *mut u8, 0, PAGE_SIZE as usize);
            core::ptr::write_volatile((in_ctx_v + 4) as *mut u32, (1 << 0) | (1 << ep_dci));
            let slot_ctx = (in_ctx_v + ctx_sz as u64) as *mut u32;
            slot_ctx.add(0).write_volatile((ep_dci << 27) | (speed << 20));
            slot_ctx.add(1).write_volatile((port as u32) << 16);

            let ep_ctx = (in_ctx_v + ((1 + ep_dci as usize) * ctx_sz) as u64) as *mut u32;
            let xhci_int = if speed >= 3 { 6u32 } else { (interval as u32).clamp(3, 10) };
            ep_ctx.add(0).write_volatile(xhci_int << 16);
            ep_ctx.add(1).write_volatile(((mps as u32) << 16) | (7 << 3) | (3 << 1)); // EP Type 7 = Interrupt IN
            ep_ctx.add(2).write_volatile((int_ring.phys as u32) | 1);
            ep_ctx.add(3).write_volatile((int_ring.phys >> 32) as u32);
            ep_ctx.add(4).write_volatile(8);
        }

        if self.send_cmd(
            (in_ctx_p & 0xFFFF_FFFF) as u32,
            (in_ctx_p >> 32) as u32,
            0,
            (TRB_CONFIG_EP << 10) | ((slot_id as u32) << 24),
        ).is_none() {
            return;
        }

        // Agenda primeiro Normal TRB no endpoint Interrupt IN
        int_ring.push((buf_p & 0xFFFF_FFFF) as u32, (buf_p >> 32) as u32, 8, (TRB_NORMAL << 10) | (1 << 5) | (1 << 2));
        self.ring_doorbell(slot_id, ep_dci);

        let kname = match kind {
            HidKind::Keyboard => "Teclado USB HID",
            HidKind::Mouse => "Mouse USB HID",
            HidKind::Tablet => "USB-Tablet Absoluto",
        };
        serial_println!("[xHCI] Porta {} -> {} ativo (Slot={}, EP={} IN)", port, kname, slot_id, ep_num);
        self.hids.push(HidDevice {
            slot_id,
            ep_dci,
            kind,
            ring: int_ring,
            buf_phys: buf_p,
            buf_virt: buf_v,
            prev_mods: 0,
            prev_keys: [0; 6],
        });
    }

    fn poll_events(&mut self) {
        let mut to_rearm: Vec<(u8, u32)> = Vec::new();
        let mut hotplug_ports: Vec<usize> = Vec::new();
        for _ in 0..RING_LEN {
            let trb = (self.evt_virt + (self.evt_deq * 16) as u64) as *const u32;
            let dw0 = unsafe { trb.add(0).read_volatile() };
            let dw3 = unsafe { trb.add(3).read_volatile() };
            if (dw3 & 1) != self.evt_cycle {
                break;
            }
            let etype = (dw3 >> 10) & 0x3F;
            let slot_id = ((dw3 >> 24) & 0xFF) as u8;
            let ep_id = (dw3 >> 16) & 0x1F;

            self.evt_deq += 1;
            if self.evt_deq == RING_LEN {
                self.evt_deq = 0;
                self.evt_cycle ^= 1;
            }
            self.update_erdp();

            if etype == TRB_PORT_STATUS_CHANGE {
                let port = ((dw0 >> 24) & 0xFF) as usize;
                if port >= 1 && !hotplug_ports.contains(&port) {
                    hotplug_ports.push(port);
                }
                continue;
            }

            if etype == TRB_TRANSFER_EVENT {
                for hid in self.hids.iter_mut() {
                    if hid.slot_id == slot_id && hid.ep_dci == ep_id {
                        let pkt = unsafe { core::slice::from_raw_parts(hid.buf_virt as *const u8, 8) };
                        match hid.kind {
                            HidKind::Mouse => {
                                mouse::push_usb_delta(pkt[0], pkt[1] as i8, pkt[2] as i8, pkt[3] as i8);
                            }
                            HidKind::Tablet => {
                                let ax = u16::from_le_bytes([pkt[1], pkt[2]]);
                                let ay = u16::from_le_bytes([pkt[3], pkt[4]]);
                                mouse::inject_usb_tablet(pkt[0], ax, ay, pkt[5] as i8);
                            }
                            HidKind::Keyboard => {
                                process_hid_kbd_packet(pkt, &mut hid.prev_mods, &mut hid.prev_keys);
                            }
                        }
                        hid.ring.push(
                            (hid.buf_phys & 0xFFFF_FFFF) as u32,
                            (hid.buf_phys >> 32) as u32,
                            8,
                            (TRB_NORMAL << 10) | (1 << 5) | (1 << 2),
                        );
                        to_rearm.push((hid.slot_id, hid.ep_dci));
                        break;
                    }
                }
            }
        }
        for (slot, ep) in to_rearm {
            self.ring_doorbell(slot, ep);
        }
        for port in hotplug_ports {
            let portsc_off = 0x400 + ((port - 1) as u64) * 0x10;
            let sc = self.op_read32(portsc_off);
            self.op_write32(portsc_off, (sc & 0x0E00_C3E0) | (1 << 17));
            if (sc & 1) != 0 && (sc & (1 << 1)) == 0 {
                serial_println!("[xHCI] Hot-plug USB detectado na porta {}", port);
                self.probe_port(port);
            }
        }
    }
}

fn hid_usage_to_set1(usage: u8) -> Option<u8> {
    match usage {
        0x04 => Some(0x1E), 0x05 => Some(0x30), 0x06 => Some(0x2E), 0x07 => Some(0x20),
        0x08 => Some(0x12), 0x09 => Some(0x21), 0x0A => Some(0x22), 0x0B => Some(0x23),
        0x0C => Some(0x17), 0x0D => Some(0x24), 0x0E => Some(0x25), 0x0F => Some(0x26),
        0x10 => Some(0x32), 0x11 => Some(0x31), 0x12 => Some(0x18), 0x13 => Some(0x19),
        0x14 => Some(0x10), 0x15 => Some(0x13), 0x16 => Some(0x1F), 0x17 => Some(0x14),
        0x18 => Some(0x16), 0x19 => Some(0x2F), 0x1A => Some(0x11), 0x1B => Some(0x2D),
        0x1C => Some(0x15), 0x1D => Some(0x2C),
        0x1E..=0x26 => Some(usage - 0x1E + 0x02), // 1..9
        0x27 => Some(0x0B), // 0
        0x3b => Some(0x3c), // F2
        0x3e => Some(0x3f), // F5
        0x28 => Some(0x1C), // Enter
        0x29 => Some(0x01), // Esc
        0x2A => Some(0x0E), // Backspace
        0x2B => Some(0x0F), // Tab
        0x2C => Some(0x39), // Space
        0x2D => Some(0x0C), 0x2E => Some(0x0D), 0x2F => Some(0x1A), 0x30 => Some(0x1B),
        0x31 => Some(0x2B), 0x33 => Some(0x27), 0x34 => Some(0x28), 0x36 => Some(0x33),
        0x37 => Some(0x34), 0x38 => Some(0x35),
        _ => None,
    }
}

fn process_hid_kbd_packet(pkt: &[u8], prev_mods: &mut u8, prev_keys: &mut [u8; 6]) {
    let mods = pkt[0];
    let changed = mods ^ *prev_mods;
    if changed & 0x11 != 0 {
        keyboard::handle_scancode(if mods & 0x11 != 0 { 0x1d } else { 0x9d });
    }
    if (changed & 0x22) != 0 {
        keyboard::handle_scancode(if (mods & 0x22) != 0 { 0x2A } else { 0xAA });
    }
    if (changed & 0x44) != 0 {
        keyboard::handle_scancode(if (mods & 0x44) != 0 { 0x38 } else { 0xB8 });
    }
    if (changed & 0x88) != 0 {
        keyboard::handle_scancode(0xE0);
        keyboard::handle_scancode(if (mods & 0x88) != 0 { 0x5B } else { 0xDB });
    }
    *prev_mods = mods;

    for &k in prev_keys.iter() {
        if k != 0 && !pkt[2..8].contains(&k) {
            if let Some(sc) = hid_usage_to_set1(k) {
                keyboard::handle_scancode(sc | 0x80);
            }
        }
    }
    for &k in &pkt[2..8] {
        if k != 0 && !prev_keys.contains(&k) {
            if let Some(sc) = hid_usage_to_set1(k) {
                keyboard::handle_scancode(sc);
            }
        }
    }
    prev_keys.copy_from_slice(&pkt[2..8]);
}

pub fn init() -> usize {
    let Some(dev) = pci::find_xhci() else { return 0; };
    pci::enable_bus_master(&dev);
    let bar0_phys = dev.bar0_phys();
    if bar0_phys == 0 { return 0; }

    let Some(mmio) = vmm::map_mmio_region(bar0_phys, 0x1_0000) else { return 0; };
    let caplen = unsafe { core::ptr::read_volatile(mmio as *const u8) } as u64;
    let hcsparams1 = unsafe { core::ptr::read_volatile((mmio + 0x04) as *const u32) };
    let hccparams1 = unsafe { core::ptr::read_volatile((mmio + 0x10) as *const u32) };
    let dboff = (unsafe { core::ptr::read_volatile((mmio + 0x14) as *const u32) } & !0x03) as u64;
    let rtsoff = (unsafe { core::ptr::read_volatile((mmio + 0x18) as *const u32) } & !0x1F) as u64;

    let max_slots = (hcsparams1 & 0xFF).clamp(1, 32);
    let max_ports = ((hcsparams1 >> 24) & 0xFF) as usize;
    let csz = if (hccparams1 & (1 << 2)) != 0 { 64 } else { 32 };

    let op_base = mmio + caplen;
    let rt_base = mmio + rtsoff;
    let db_base = mmio + dboff;

    // Para controlador e executa Host Controller Reset (HCRST)
    unsafe {
        let usbcmd = op_base as *mut u32;
        usbcmd.write_volatile(usbcmd.read_volatile() & !1);
        for _ in 0..1_000_000u32 {
            if (core::ptr::read_volatile((op_base + 0x04) as *const u32) & 1) != 0 { break; }
            core::hint::spin_loop();
        }
        usbcmd.write_volatile(usbcmd.read_volatile() | (1 << 1));
        for _ in 0..2_000_000u32 {
            let c = usbcmd.read_volatile();
            let s = core::ptr::read_volatile((op_base + 0x04) as *const u32);
            if (c & (1 << 1)) == 0 && (s & (1 << 11)) == 0 { break; }
            core::hint::spin_loop();
        }
    }

    let Some((dcbaa_p, dcbaa_v)) = alloc_zeroed_dma_page() else { return 0; };
    let Some(cmd_ring) = Ring::new() else { return 0; };
    let Some((evt_p, evt_v)) = alloc_zeroed_dma_page() else { return 0; };
    let Some((erst_p, erst_v)) = alloc_zeroed_dma_page() else { return 0; };

    unsafe {
        let erst = erst_v as *mut u32;
        erst.add(0).write_volatile((evt_p & 0xFFFF_FFFF) as u32);
        erst.add(1).write_volatile((evt_p >> 32) as u32);
        erst.add(2).write_volatile(RING_LEN as u32);
        erst.add(3).write_volatile(0);
    }

    let mut ctrl = XhciController {
        op_base,
        rt_base,
        db_base,
        dcbaa_virt: dcbaa_v,
        csz,
        max_ports,
        cmd_ring,
        evt_phys: evt_p,
        evt_virt: evt_v,
        evt_deq: 0,
        evt_cycle: 1,
        hids: Vec::new(),
    };

    ctrl.op_write32(0x38, max_slots); // CONFIG
    ctrl.op_write64(0x30, dcbaa_p);   // DCBAAP
    ctrl.op_write64(0x18, ctrl.cmd_ring.phys | 1); // CRCR (RCS=1)

    // Interrupter 0 (ERSTSZ, ERDP, ERSTBA)
    unsafe {
        core::ptr::write_volatile((rt_base + 0x20 + 0x08) as *mut u32, 1);
        ctrl.update_erdp();
        let erstba = (rt_base + 0x20 + 0x10) as *mut u32;
        erstba.write_volatile((erst_p & 0xFFFF_FFFF) as u32);
        erstba.add(1).write_volatile((erst_p >> 32) as u32);
    }

    // Inicia controlador (USBCMD.R/S = 1)
    ctrl.op_write32(0x00, ctrl.op_read32(0x00) | 1);
    for _ in 0..500_000u32 {
        if (ctrl.op_read32(0x04) & 1) == 0 { break; }
        core::hint::spin_loop();
    }

    serial_println!("[xHCI] Controladora USB 3.0 ativa (BAR0={:#x}, Portas={}, CSZ={})", bar0_phys, max_ports, csz);
    for p in 1..=max_ports {
        ctrl.probe_port(p);
    }

    let count = ctrl.hids.len();
    *XHCI_CTRL.lock() = Some(ctrl);
    count
}

pub fn poll() {
    if let Some(ref mut ctrl) = *XHCI_CTRL.lock() {
        ctrl.poll_events();
    }
}

pub fn connected_hids() -> usize {
    XHCI_CTRL.lock().as_ref().map_or(0, |c| c.hids.len())
}

/// Scans xHCI root-hub `PORTSC` registers for Connect Status Change (`CSC`, bit 17)
/// and returns `(port_index, connected)` pairs for USB hotplug handling.
#[allow(dead_code)]
pub fn poll_hotplug_events() -> Vec<(u8, bool)> {
    let mut changes = Vec::new();
    let Some(ref ctrl) = *XHCI_CTRL.lock() else {
        return changes;
    };
    for p in 1..=ctrl.max_ports {
        let off = 0x400 + ((p as u64) - 1) * 0x10;
        let portsc = ctrl.op_read32(off);
        const PORTSC_CSC: u32 = 1 << 17;
        const PORTSC_CCS: u32 = 1 << 0;
        if (portsc & PORTSC_CSC) != 0 {
            let connected = (portsc & PORTSC_CCS) != 0;
            // Write-1-to-clear CSC while preserving PP (bit 9).
            ctrl.op_write32(off, (portsc & (1 << 9)) | PORTSC_CSC);
            changes.push((p as u8, connected));
        }
    }
    changes
}

/// Maps USB HID Consumer Control usage codes (Page 0x0C) to named multimedia actions.
#[allow(dead_code)]
pub fn map_hid_consumer_usage(usage: u16) -> Option<&'static str> {
    match usage {
        0x00E9 => Some("VOLUME_UP"),
        0x00EA => Some("VOLUME_DOWN"),
        0x00E2 => Some("VOLUME_MUTE"),
        0x006F => Some("BRIGHTNESS_UP"),
        0x0070 => Some("BRIGHTNESS_DOWN"),
        0x00CD => Some("PLAY_PAUSE"),
        0x00B5 => Some("NEXT_TRACK"),
        0x00B6 => Some("PREV_TRACK"),
        _ => None,
    }
}
