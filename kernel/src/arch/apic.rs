use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use x86_64::instructions::port::Port;
use x86_64::registers::model_specific::Msr;

use crate::memory::vmm;
use crate::serial_println;

pub const VECTOR_TIMER: u8 = 32;
pub const VECTOR_KEYBOARD: u8 = 33;
#[allow(dead_code)]
pub const VECTOR_MOUSE: u8 = 44;
pub const VECTOR_SPURIOUS: u8 = 255;

const IOAPIC_DEFAULT_PHYS: u64 = 0xFEC0_0000;

static LAPIC_VIRT: AtomicU64 = AtomicU64::new(0);
static IOAPIC_VIRT: AtomicU64 = AtomicU64::new(0);
static CALIBRATED_TICKS_10MS: AtomicU32 = AtomicU32::new(100_000);
static TICKLESS_ACTIVE: AtomicBool = AtomicBool::new(false);

#[inline]
fn lapic_read(offset: u32) -> u32 {
    let base = LAPIC_VIRT.load(Ordering::Relaxed);
    unsafe { core::ptr::read_volatile((base + offset as u64) as *const u32) }
}

#[inline]
fn lapic_write(offset: u32, val: u32) {
    let base = LAPIC_VIRT.load(Ordering::Relaxed);
    unsafe { core::ptr::write_volatile((base + offset as u64) as *mut u32, val) }
}

#[inline]
fn ioapic_write(reg: u32, val: u32) {
    let base = IOAPIC_VIRT.load(Ordering::Relaxed);
    unsafe {
        core::ptr::write_volatile(base as *mut u32, reg);
        core::ptr::write_volatile((base + 0x10) as *mut u32, val);
    }
}

pub fn end_of_interrupt() {
    if LAPIC_VIRT.load(Ordering::Relaxed) != 0 {
        lapic_write(0xB0, 0);
    }
}

pub fn route_irq(gsi: u8, vector: u8, lapic_id: u8) {
    let low_reg = 0x10u32 + (gsi as u32) * 2;
    let high_reg = low_reg + 1;
    ioapic_write(low_reg, vector as u32);
    ioapic_write(high_reg, (lapic_id as u32) << 24);
}

fn calibrate_lapic_10ms() -> u32 {
    // Divide por 16
    lapic_write(0x3E0, 0x3);
    // Mascara o timer durante a calibracao
    lapic_write(0x320, 0x1_0000);
    // Carrega contador inicial maximo
    lapic_write(0x380, 0xFFFF_FFFF);

    // Usa o Canal 2 do PIT para aguardar exatamente 10 ms (100 Hz)
    unsafe {
        let mut port61: Port<u8> = Port::new(0x61);
        let mut pit_cmd: Port<u8> = Port::new(0x43);
        let mut pit_ch2: Port<u8> = Port::new(0x42);

        let val = (port61.read() & 0xFD) | 0x01;
        port61.write(val);

        pit_cmd.write(0xB0);
        let count: u16 = 11932;
        pit_ch2.write((count & 0xFF) as u8);
        pit_ch2.write((count >> 8) as u8);

        let v = port61.read() & 0xFE;
        port61.write(v);
        port61.write(v | 0x01);

        for _ in 0..50_000_000u32 {
            if (port61.read() & 0x20) != 0 {
                break;
            }
            core::hint::spin_loop();
        }
    }

    let current = lapic_read(0x390);
    let elapsed = 0xFFFF_FFFFu32.saturating_sub(current);
    if elapsed > 1_000 { elapsed } else { 100_000 }
}

pub fn init(ioapic_phys: u64) -> bool {
    // 1. Le o endereco fisico real do Local APIC via MSR 0x1B
    let mut apic_base_msr = Msr::new(0x1B);
    let msr_val = unsafe { apic_base_msr.read() };
    let lapic_phys = msr_val & 0xFFFF_F000;
    if (msr_val & (1 << 11)) == 0 {
        unsafe { apic_base_msr.write(msr_val | (1 << 11)); }
    }

    let Some(lapic_virt) = vmm::map_mmio_page(lapic_phys) else {
        serial_println!("[APIC] ERRO ao mapear Local APIC!");
        return false;
    };
    LAPIC_VIRT.store(lapic_virt, Ordering::SeqCst);

    // 2. Habilita o Local APIC (SVR) e zera TPR para aceitar todas as interrupcoes
    lapic_write(0xF0, 0x100 | (VECTOR_SPURIOUS as u32));
    lapic_write(0x80, 0);

    let lapic_id = (lapic_read(0x20) >> 24) as u8;
    serial_println!(
        "[APIC] Local APIC ativo! phys={:#x} -> virt={:#x} | LAPIC_ID={}",
        lapic_phys, lapic_virt, lapic_id
    );

    // 3. Calibra e liga o Local APIC Timer em modo periodico a 100 Hz (Vetor 32)
    let ticks_10ms = calibrate_lapic_10ms();
    CALIBRATED_TICKS_10MS.store(ticks_10ms, Ordering::Release);
    TICKLESS_ACTIVE.store(false, Ordering::Release);
    lapic_write(0x3E0, 0x3);
    lapic_write(0x320, 0x2_0000 | (VECTOR_TIMER as u32));
    lapic_write(0x380, ticks_10ms);
    serial_println!("[APIC] LAPIC Timer calibrado: {} ticks/10ms (100 Hz)", ticks_10ms);

    // 4. Mapeia I/O APIC (0xFEC0_0000) e roteia Teclado PS/2 (GSI 1 -> Vetor 33)
    if let Some(ioapic_virt) = vmm::map_mmio_page(if ioapic_phys != 0 { ioapic_phys } else { IOAPIC_DEFAULT_PHYS }) {
        IOAPIC_VIRT.store(ioapic_virt, Ordering::SeqCst);
        route_irq(1, VECTOR_KEYBOARD, lapic_id);
        route_irq(12, VECTOR_MOUSE, lapic_id);
        serial_println!(
            "[APIC] I/O APIC ativo! GSI 1 (Teclado)->{} | GSI 12 (Mouse)->{}",
            VECTOR_KEYBOARD, VECTOR_MOUSE
        );
    } else {
        serial_println!("[APIC] ERRO ao mapear I/O APIC!");
        return false;
    }

    true
}

/// Switches LAPIC Timer into one-shot mode for up to `max_ms` while the CPU is completely idle.
/// PS/2 keyboard/mouse and external IRQs continue to wake the CPU immediately from `HLT`.
pub fn enter_tickless_idle(max_ms: u32) {
    if LAPIC_VIRT.load(Ordering::Relaxed) == 0 {
        return;
    }
    if TICKLESS_ACTIVE.swap(true, Ordering::AcqRel) {
        return;
    }
    let base_10ms = CALIBRATED_TICKS_10MS.load(Ordering::Acquire).max(1_000);
    let slices = (max_ms / 10).clamp(1, 50);
    let count = base_10ms.saturating_mul(slices);
    // LVT Timer: one-shot (bit 17 = 0), unmasked (bit 16 = 0), vector 32.
    lapic_write(0x320, VECTOR_TIMER as u32);
    lapic_write(0x380, count);
}

/// Restores the periodic 100 Hz LAPIC timer after waking from tickless idle.
pub fn exit_tickless_idle() {
    if LAPIC_VIRT.load(Ordering::Relaxed) == 0 {
        return;
    }
    if !TICKLESS_ACTIVE.swap(false, Ordering::AcqRel) {
        return;
    }
    let base_10ms = CALIBRATED_TICKS_10MS.load(Ordering::Acquire).max(1_000);
    lapic_write(0x3E0, 0x3);
    lapic_write(0x320, 0x2_0000 | (VECTOR_TIMER as u32));
    lapic_write(0x380, base_10ms);
}

#[allow(dead_code)]
pub fn is_tickless_idle() -> bool {
    TICKLESS_ACTIVE.load(Ordering::Relaxed)
}

pub const VECTOR_RESCHEDULE_IPI: u8 = 0xF1;
pub const VECTOR_TLB_SHOOTDOWN_IPI: u8 = 0xF2;
static WATCHDOG_LAST_KICK: AtomicU64 = AtomicU64::new(0);
static WATCHDOG_TRIPPED: AtomicBool = AtomicBool::new(false);

/// Sends a fixed-delivery Inter-Processor Interrupt (IPI) via LAPIC ICR (`0x300`/`0x310`).
#[allow(dead_code)]
pub fn send_ipi(dest_lapic_id: u32, vector: u8) {
    if LAPIC_VIRT.load(Ordering::Relaxed) == 0 {
        return;
    }
    // Wait for any previous delivery to complete (bit 12 = Delivery Status).
    for _ in 0..10_000u32 {
        if (lapic_read(0x300) & (1 << 12)) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    lapic_write(0x310, dest_lapic_id << 24);
    lapic_write(0x300, vector as u32);
}

#[allow(dead_code)]
pub fn send_reschedule_ipi(dest_lapic_id: u32) {
    send_ipi(dest_lapic_id, VECTOR_RESCHEDULE_IPI);
}

/// Broadcasts a TLB shootdown IPI to all other CPUs (shorthand `all excluding self`).
#[allow(dead_code)]
pub fn broadcast_tlb_shootdown_ipi() {
    if LAPIC_VIRT.load(Ordering::Relaxed) == 0 {
        return;
    }
    for _ in 0..10_000u32 {
        if (lapic_read(0x300) & (1 << 12)) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    // Shorthand 0b11 (all excluding self) at bits 18..19, fixed delivery.
    lapic_write(0x300, (0b11u32 << 18) | (VECTOR_TLB_SHOOTDOWN_IPI as u32));
}

#[allow(dead_code)]
pub fn watchdog_kick(now_ticks: u64) {
    WATCHDOG_LAST_KICK.store(now_ticks, Ordering::Release);
    WATCHDOG_TRIPPED.store(false, Ordering::Release);
}

#[allow(dead_code)]
pub fn watchdog_check(now_ticks: u64, timeout_ticks: u64) -> bool {
    let last = WATCHDOG_LAST_KICK.load(Ordering::Acquire);
    if last == 0 {
        return false;
    }
    if now_ticks.saturating_sub(last) > timeout_ticks && !WATCHDOG_TRIPPED.swap(true, Ordering::AcqRel) {
        serial_println!(
            "[WATCHDOG] Possivel travamento detectado: sem kick ha {} ticks (limite={})",
            now_ticks.saturating_sub(last),
            timeout_ticks
        );
        return true;
    }
    false
}
