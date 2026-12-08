use core::sync::atomic::{AtomicPtr, AtomicU64, AtomicUsize, Ordering};

use crate::serial_println;

#[repr(C)]
pub struct RawMpInfo {
    pub processor_id: u32,
    pub lapic_id: u32,
    pub reserved: u64,
    pub goto_address: AtomicU64,
    pub extra_argument: u64,
}

#[repr(C)]
pub struct RawMpResponse {
    pub revision: u64,
    pub flags: u32,
    pub bsp_lapic_id: u32,
    pub cpu_count: u64,
    pub cpus: *const *const RawMpInfo,
}

#[repr(C)]
pub struct RawMpRequest {
    pub id: [u64; 4],
    pub revision: u64,
    pub response: AtomicPtr<RawMpResponse>,
    pub flags: u64,
}
unsafe impl Sync for RawMpRequest {}

#[repr(C)]
pub struct RawRsdpResponse {
    pub revision: u64,
    pub address: u64,
}

#[repr(C)]
pub struct RawRsdpRequest {
    pub id: [u64; 4],
    pub revision: u64,
    pub response: AtomicPtr<RawRsdpResponse>,
}
unsafe impl Sync for RawRsdpRequest {}

static TOTAL_CPUS: AtomicUsize = AtomicUsize::new(1);
static ONLINE_CPUS: AtomicUsize = AtomicUsize::new(1);

/// Ponto de entrada executado em hardware real em cada nucleo secundario (AP)!
unsafe extern "C" fn ap_entry(_info: *const RawMpInfo) -> ! {
    crate::arch::enable_sse();
    ONLINE_CPUS.fetch_add(1, Ordering::SeqCst);
    loop {
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack));
        }
    }
}

/// Acorda todos os nucleos secundarios (SMP) via protocolo Limine MP!
pub fn init(mp_resp: *const RawMpResponse) {
    if mp_resp.is_null() {
        serial_println!("[SMP] Resposta MP indisponivel (modo 1 nucleo).");
        return;
    }

    let resp = unsafe { &*mp_resp };
    let count = (resp.cpu_count as usize).clamp(1, 128);
    TOTAL_CPUS.store(count, Ordering::SeqCst);
    let bsp_id = resp.bsp_lapic_id;

    if !resp.cpus.is_null() && count > 1 {
        let entry_addr = ap_entry as *const () as u64;
        for i in 0..count {
            let cpu_ptr = unsafe { *resp.cpus.add(i) };
            if cpu_ptr.is_null() { continue; }
            let cpu = unsafe { &*cpu_ptr };
            if cpu.lapic_id == bsp_id { continue; }
            cpu.goto_address.store(entry_addr, Ordering::Release);
        }

        // Aguarda ate todos os nucleos reportarem online (timeout seguro)
        for _ in 0..5_000_000u32 {
            if ONLINE_CPUS.load(Ordering::SeqCst) >= count {
                break;
            }
            core::hint::spin_loop();
        }
    }

    serial_println!(
        "[SMP] {} de {} nucleos/threads CPU acordados e online! (BSP LAPIC_ID={})",
        ONLINE_CPUS.load(Ordering::SeqCst),
        count,
        bsp_id
    );
}

pub fn online_cpus() -> usize {
    ONLINE_CPUS.load(Ordering::Relaxed)
}

pub fn total_cpus() -> usize {
    TOTAL_CPUS.load(Ordering::Relaxed)
}
