use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize, Ordering};
use x86_64::registers::model_specific::Msr;

use crate::serial_println;

pub const MAX_CPUS: usize = 16;
const IA32_KERNEL_GS_BASE: u32 = 0xC000_0102;

#[repr(C, align(64))]
pub struct PerCpuData {
    // Fixos nos offsets 0 e 8 para acesso direto via `gs:[0]` / `gs:[8]` em `yasmin_syscall_entry`.
    pub kernel_rsp: AtomicU64,
    pub user_rsp_scratch: AtomicU64,
    pub cpu_id: AtomicUsize,
    pub lapic_id: AtomicUsize,
    pub online: AtomicBool,
    pub idle_ticks: AtomicU64,
    pub jobs_run: AtomicU64,
    pub current_pid: AtomicU64,
}

const _: () = assert!(core::mem::offset_of!(PerCpuData, kernel_rsp) == 0);
const _: () = assert!(core::mem::offset_of!(PerCpuData, user_rsp_scratch) == 8);

impl PerCpuData {
    const fn new() -> Self {
        Self {
            kernel_rsp: AtomicU64::new(0),
            user_rsp_scratch: AtomicU64::new(0),
            cpu_id: AtomicUsize::new(0),
            lapic_id: AtomicUsize::new(0),
            online: AtomicBool::new(false),
            idle_ticks: AtomicU64::new(0),
            jobs_run: AtomicU64::new(0),
            current_pid: AtomicU64::new(0),
        }
    }
}

static PER_CPU: [PerCpuData; MAX_CPUS] = [const { PerCpuData::new() }; MAX_CPUS];

fn bind_per_cpu_gs(slot: usize, lapic_id: u32) {
    let idx = slot.min(MAX_CPUS - 1);
    PER_CPU[idx].cpu_id.store(idx, Ordering::Relaxed);
    PER_CPU[idx].lapic_id.store(lapic_id as usize, Ordering::Relaxed);
    PER_CPU[idx].online.store(true, Ordering::Release);
    let ptr = &PER_CPU[idx] as *const PerCpuData as u64;
    let mut kgs = Msr::new(IA32_KERNEL_GS_BASE);
    unsafe {
        kgs.write(ptr);
    }
}

/// Garante que o BSP tenha `IA32_KERNEL_GS_BASE` apontando para `PER_CPU[0]`
/// mesmo antes de `smp::init()` rodar (evita #GP/deref nula em `swapgs`).
pub fn ensure_bsp_gs_bound() {
    let cur = unsafe { Msr::new(IA32_KERNEL_GS_BASE).read() };
    if cur == 0 {
        bind_per_cpu_gs(0, 0);
    }
}

/// Atualiza o `kernel_rsp` per-CPU da CPU logica atual (usado em `SYSCALL` via `gs:[0]`).
#[inline]
pub fn set_current_kernel_rsp(rsp0: u64) {
    let kgs = unsafe { Msr::new(IA32_KERNEL_GS_BASE).read() };
    if kgs != 0 {
        let ptr = kgs as *const PerCpuData;
        unsafe { (*ptr).kernel_rsp.store(rsp0, Ordering::Release); }
    } else {
        PER_CPU[0].kernel_rsp.store(rsp0, Ordering::Release);
    }
}

#[allow(dead_code)]
pub fn per_cpu(cpu_id: usize) -> Option<&'static PerCpuData> {
    PER_CPU.get(cpu_id)
}

/// Read the logical CPU ID via `swapgs` when available, defaulting to 0 (BSP).
#[allow(dead_code)]
pub fn current_cpu_id() -> usize {
    let kgs = unsafe { Msr::new(IA32_KERNEL_GS_BASE).read() };
    if kgs == 0 {
        return 0;
    }
    let ptr = kgs as *const PerCpuData;
    unsafe { (*ptr).cpu_id.load(Ordering::Relaxed).min(MAX_CPUS - 1) }
}

/// Toggle `GS` and `IA32_KERNEL_GS_BASE` around a kernel closure that needs per-CPU access.
#[allow(dead_code)]
#[inline]
pub fn with_swapgs<R>(f: impl FnOnce() -> R) -> R {
    unsafe { core::arch::asm!("swapgs", options(nostack, preserves_flags)); }
    let res = f();
    unsafe { core::arch::asm!("swapgs", options(nostack, preserves_flags)); }
    res
}

#[allow(dead_code)]
pub fn cpu_load_snapshot() -> [(bool, u64, u64); MAX_CPUS] {
    let mut out = [(false, 0u64, 0u64); MAX_CPUS];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = (
            PER_CPU[i].online.load(Ordering::Relaxed),
            PER_CPU[i].jobs_run.load(Ordering::Relaxed),
            PER_CPU[i].idle_ticks.load(Ordering::Relaxed),
        );
    }
    out
}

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
static AP_JOB_GENERATION: AtomicU64 = AtomicU64::new(0);
static AP_JOB_EXPECTED: AtomicUsize = AtomicUsize::new(0);
static AP_JOB_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Envia um trabalho para cada AP online. Retorna false se outro trabalho ainda estiver rodando.
/// O callback recebe o processor_id e o argumento compartilhado; use wait_ap_jobs para aguardar.
#[allow(dead_code)]
pub fn dispatch_ap_job(func: fn(u32, u64), arg: u64) -> bool {
    let online = ONLINE_CPUS.load(Ordering::Acquire);
    if online <= 1 {
        func(0, arg);
        AP_JOBS_DONE.store(1, Ordering::Release);
        AP_JOB_EXPECTED.store(1, Ordering::Release);
        return true;
    }
    if AP_JOB_ACTIVE.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return false;
    }
    AP_JOBS_DONE.store(0, Ordering::Relaxed);
    AP_JOB_EXPECTED.store(online - 1, Ordering::Relaxed);
    AP_JOB_ARG.store(arg, Ordering::Release);
    AP_JOB_FN.store(func as usize as u64, Ordering::Release);
    AP_JOB_GENERATION.fetch_add(1, Ordering::Release);
    true
}

pub fn ap_jobs_completed() -> usize {
    AP_JOBS_DONE.load(Ordering::Relaxed)
}

pub fn wait_ap_jobs(max_spins: u32) -> bool {
    let expected = AP_JOB_EXPECTED.load(Ordering::Acquire);
    for _ in 0..max_spins {
        if AP_JOBS_DONE.load(Ordering::Acquire) >= expected { return true; }
        core::hint::spin_loop();
    }
    AP_JOBS_DONE.load(Ordering::Acquire) >= expected
}

fn startup_job(_cpu_id: u32, _arg: u64) {}

/// Ponto de entrada executado em hardware real em cada nucleo secundario (AP)!
unsafe extern "C" fn ap_entry(info: *const RawMpInfo) -> ! {
    crate::arch::enable_sse();
    let processor_id = if !info.is_null() { unsafe { (*info).processor_id } } else { 1 };
    let lapic_id = if !info.is_null() { unsafe { (*info).lapic_id } } else { processor_id };
    let slot = (processor_id as usize).min(MAX_CPUS - 1);
    bind_per_cpu_gs(slot, lapic_id);

    let mut last_generation = AP_JOB_GENERATION.load(Ordering::Acquire);
    let mut idle_spins: u32 = 0;
    ONLINE_CPUS.fetch_add(1, Ordering::SeqCst);
    loop {
        let generation = AP_JOB_GENERATION.load(Ordering::Acquire);
        if generation != last_generation {
            last_generation = generation;
            idle_spins = 0;
            let f_addr = AP_JOB_FN.load(Ordering::Acquire);
            let arg = AP_JOB_ARG.load(Ordering::Acquire);
            if f_addr != 0 {
                let f: fn(u32, u64) = unsafe { core::mem::transmute(f_addr as usize) };
                PER_CPU[slot].jobs_run.fetch_add(1, Ordering::Relaxed);
                f(processor_id, arg);
                let done = AP_JOBS_DONE.fetch_add(1, Ordering::AcqRel) + 1;
                if done >= AP_JOB_EXPECTED.load(Ordering::Acquire) {
                    AP_JOB_ACTIVE.store(false, Ordering::Release);
                }
            }
        } else {
            idle_spins = idle_spins.saturating_add(1);
            if idle_spins >= 256 {
                PER_CPU[slot].idle_ticks.fetch_add(1, Ordering::Relaxed);
                idle_spins = 0;
                // AP idle low-power backoff: HLT when interrupts are enabled, else pause loop.
                if x86_64::instructions::interrupts::are_enabled() {
                    x86_64::instructions::hlt();
                } else {
                    for _ in 0..64 {
                        core::hint::spin_loop();
                    }
                }
            } else {
                core::hint::spin_loop();
            }
        }
    }
}

/// Acorda todos os nucleos secundarios (SMP) via protocolo Limine MP!
pub fn init(mp_resp: *const RawMpResponse) {
    if mp_resp.is_null() {
        bind_per_cpu_gs(0, 0);
        serial_println!("[SMP] Resposta MP indisponivel (modo 1 nucleo).");
        return;
    }

    let resp = unsafe { &*mp_resp };
    let count = (resp.cpu_count as usize).clamp(1, 128);
    TOTAL_CPUS.store(count, Ordering::SeqCst);
    let bsp_id = resp.bsp_lapic_id;
    bind_per_cpu_gs(0, bsp_id);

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
    if dispatch_ap_job(startup_job, 0) {
        let completed = wait_ap_jobs(5_000_000);
        serial_println!("[SMP] Worker pool inicial: {}/{} concluídos.", ap_jobs_completed(), AP_JOB_EXPECTED.load(Ordering::Relaxed));
        if !completed { serial_println!("[SMP] Um AP não respondeu ao primeiro trabalho; pool marcado como ocupado para evitar sobrescrita."); }
    }
}

pub fn online_cpus() -> usize {
    ONLINE_CPUS.load(Ordering::Relaxed)
}

#[allow(dead_code)]
pub fn total_cpus() -> usize {
    TOTAL_CPUS.load(Ordering::Relaxed)
}
