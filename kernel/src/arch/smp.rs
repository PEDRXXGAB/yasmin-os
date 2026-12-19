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
static AP_JOBS_DONE: AtomicUsize = AtomicUsize::new(0);
static AP_JOB_FN: AtomicU64 = AtomicU64::new(0);
static AP_JOB_ARG: AtomicU64 = AtomicU64::new(0);

/// Envia uma funcao de trabalho paralelo para execucao nos nucleos secundarios (APs)
#[allow(dead_code)]
pub fn dispatch_ap_job(func: fn(u64), arg: u64) {
    AP_JOB_ARG.store(arg, Ordering::Release);
    AP_JOB_FN.store(func as usize as u64, Ordering::Release);
}

#[allow(dead_code)]
pub fn ap_jobs_completed() -> usize {
    AP_JOBS_DONE.load(Ordering::Relaxed)
}

/// Ponto de entrada executado em hardware real em cada nucleo secundario (AP)!
unsafe extern "C" fn ap_entry(info: *const RawMpInfo) -> ! {
    crate::arch::enable_sse();
    let lapic_id = if !info.is_null() { unsafe { (*info).lapic_id } } else { 1 };
    ONLINE_CPUS.fetch_add(1, Ordering::SeqCst);
    loop {
        let f_addr = AP_JOB_FN.swap(0, Ordering::AcqRel);
        if f_addr != 0 {
            let arg = AP_JOB_ARG.load(Ordering::Acquire);
            let f: fn(u64) = unsafe { core::mem::transmute(f_addr as usize) };
            f(arg ^ (lapic_id as u64));
            AP_JOBS_DONE.fetch_add(1, Ordering::Relaxed);
        }
        core::hint::spin_loop();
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

#[allow(dead_code)]
pub fn total_cpus() -> usize {
    TOTAL_CPUS.load(Ordering::Relaxed)
}
