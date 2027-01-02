use alloc::format;
use alloc::sync::Arc;
type DescriptorTable = Arc<Mutex<[Option<FileHandle>; MAX_FDS]>>;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::arch::global_asm;
use core::sync::atomic::{AtomicUsize, Ordering};
use spin::Mutex;
use x86_64::instructions::interrupts;

use crate::arch::{gdt, idt, syscall};
use crate::fs::vfs::{self, FileHandle, MAX_FDS};
use crate::gui::app_host::{self, AppEvent};
use crate::memory::pmm::{PAGE_SIZE, PMM};
use crate::memory::vmm;
use crate::serial_println;
use crate::subsystems::windows::WinMessageBox;

/// Slot 0 = Compositor Desktop (Ring 0) | Slots 1..MAX_TASKS = Processos Ring 3 isolados!
// Firefox starts multiple process groups with their own worker pools.
pub const MAX_TASKS: usize = 193;
const KSTACK_PAGES: usize = 16; // 64 KB de pilha de kernel por processo Ring 3
const QUANTUM_TICKS: u8 = 2;    // Fatia preemptiva padrao de 20 ms (100 Hz)
const MLFQ_BOOST_INTERVAL_TICKS: u64 = 200; // Anti-starvation a cada 2s

#[inline]
fn quantum_for_level(level: u8) -> u8 {
    match level {
        0 => 2, // High / interactive: 20 ms for snappy GUI
        1 => 3, // Normal: 30 ms
        _ => 5, // Low / CPU-bound: 50 ms batch throughput
    }
}

#[inline]
fn priority_from_level(level: u8) -> TaskPriority {
    match level {
        0 => TaskPriority::High,
        1 => TaskPriority::Normal,
        _ => TaskPriority::Low,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProcKind {
    KernelDesktop,
    LinuxElf,
    WindowsPe,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProcState {
    Unused,
    Running,
    Ready,
    WaitingEvent,
    WaitingObject(Option<u64>),
    Sleeping(u64),
    Zombie,
}

impl ProcState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unused => "LIVRE",
            Self::Running => "EXEC",
            Self::Ready => "PRONTO",
            Self::WaitingEvent => "GUI/WAIT",
            Self::WaitingObject(_) => "OBJ/WAIT",
            Self::Sleeping(_) => "SLEEP",
            Self::Zombie => "ZOMBIE",
        }
    }
}

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct FxArea(pub [u8; 512]);

impl FxArea {
    pub const fn clean_sse() -> Self {
        let mut buf = [0u8; 512];
        // Intel/AMD SDM default power-on x87 FCW = 0x037F, SSE MXCSR = 0x1F80
        buf[0] = 0x7F;
        buf[1] = 0x03;
        buf[24] = 0x80;
        buf[25] = 0x1F;
        Self(buf)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum TaskPriority {
    High = 0,
    Normal = 1,
    Low = 2,
}

pub struct TaskSlot {
    pub state: ProcState,
    pub kind: ProcKind,
    pub priority: TaskPriority,
    pub nice: i8,
    pub mlfq_level: u8,
    pub consecutive_full_slices: u8,
    pub last_boost_tick: u64,
    pub last_event_tick: u64,
    pub pid: u64,
    pub uid: u32,
    pub gid: u32,
    pub umask: u16,
    pub name: String,
    pub cr3_phys: u64,
    pub kstack_phys: u64,
    pub kstack_top: u64,
    pub kstack_canary: u64,
    pub saved_krsp: u64,
    pub fx_area: FxArea,
    pub brk_or_heap: u64,
    pub linux_brk: u64,
    pub pages_mapped: usize,
    pub resolved_imports: usize,
    pub text_color_rgb: u32,
    pub win_slot: Option<usize>,
    pub stdout: Vec<u8>,
    pub message_box: Option<WinMessageBox>,
    pub exit_code: i64,
    pub cpu_ticks: u64,
    pub slice_left: u8,
    pub launched_from_shell: bool,
    pub cwd: String,
    pub cmdline: String,
    pub shared_cr3: bool,
    helper_process: bool,
    pub clear_tid: u64,
    pub fs_base: u64,
    gs_base: u64,
    pub tgid: u64,
    pub last_error: u32,
    pub wake_pending: bool,
    pub sigmask: u64,
    pub cpu_affinity: u64,
    pub minor_faults: u64,
    pub major_faults: u64,
    fds: Option<DescriptorTable>,
}

impl TaskSlot {
    const fn empty() -> Self {
        Self {
            state: ProcState::Unused,
            kind: ProcKind::LinuxElf,
            priority: TaskPriority::Normal,
            nice: 0,
            mlfq_level: 1,
            consecutive_full_slices: 0,
            last_boost_tick: 0,
            last_event_tick: 0,
            pid: 0,
            uid: 0,
            gid: 0,
            umask: 0o022,
            name: String::new(),
            cr3_phys: 0,
            kstack_phys: 0,
            kstack_top: 0,
            kstack_canary: 0,
            saved_krsp: 0,
            fx_area: FxArea::clean_sse(),
            brk_or_heap: 0,
            linux_brk: 0,
            pages_mapped: 0,
            resolved_imports: 0,
            text_color_rgb: 0x00122436,
            win_slot: None,
            stdout: Vec::new(),
            message_box: None,
            exit_code: 0,
            cpu_ticks: 0,
            slice_left: QUANTUM_TICKS,
            launched_from_shell: false,
            cwd: String::new(),
            cmdline: String::new(),
            shared_cr3: false, helper_process: false, clear_tid:0, fs_base:0, gs_base:0, tgid:0,
            last_error: 0,
            wake_pending: false,
            sigmask: 0,
            cpu_affinity: u64::MAX,
            minor_faults: 0,
            major_faults: 0,
            fds: None,
        }
    }
}

pub struct ProcSnapshot {
    pub tgid: u64,
    pub pid: u64,
    pub name: String,
    pub kind: ProcKind,
    pub state: ProcState,
    pub cr3_phys: u64,
    pub pages_mapped: usize,
    pub cpu_ticks: u64,
    #[allow(dead_code)]
    pub has_window: bool,
}

pub struct ReapedProc {
    pub pid: u64,
    pub name: String,
    pub kind: ProcKind,
    pub exit_code: i64,
    pub pages_freed: usize,
    pub resolved_imports: usize,
    pub output: String,
    pub message_box: Option<WinMessageBox>,
    pub had_gui_window: bool,
    pub launched_from_shell: bool,
}

struct Scheduler {
    initialized: bool,
    current: usize,
    rr_cursor: usize,
    tasks: [TaskSlot; MAX_TASKS],
}

static ACTIVE_USER_PROCS: AtomicUsize = AtomicUsize::new(0);
static ZOMBIE_COUNT: AtomicUsize = AtomicUsize::new(0);
static RUNNABLE_TASKS: AtomicUsize = AtomicUsize::new(0);

#[inline]
pub fn has_runnable_tasks() -> bool {
    RUNNABLE_TASKS.load(Ordering::Acquire) > 0
}

#[allow(dead_code)]
pub fn runnable_task_count() -> usize {
    RUNNABLE_TASKS.load(Ordering::Relaxed)
}

#[inline]
pub fn has_active_user_procs() -> bool {
    ACTIVE_USER_PROCS.load(Ordering::Acquire) > 0
}

#[inline]
pub fn has_zombies() -> bool {
    ZOMBIE_COUNT.load(Ordering::Acquire) > 0
}

static SCHED: Mutex<Scheduler> = Mutex::new(Scheduler {
    initialized: false,
    current: 0,
    rr_cursor: 1,
    tasks: [const { TaskSlot::empty() }; MAX_TASKS],
});

global_asm!(
    r#"
.global yasmin_switch_kstack
yasmin_switch_kstack:
    // rdi = old_rsp_ptr, rsi = new_rsp, rdx = old_fx_ptr, rcx = new_fx_ptr
    test rdx, rdx
    jz 1f
    fxsave64 [rdx]
1:
    push rbp
    push rbx
    push r12
    push r13
    push r14
    push r15

    mov [rdi], rsp
    mov rsp, rsi

    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp

    test rcx, rcx
    jz 2f
    fxrstor64 [rcx]
2:
    ret

.global yasmin_task_usermode_entry
yasmin_task_usermode_entry:
    // r12 = entry_rip, r13 = user_rsp, RSP = kstack_top, IF = 0
    xor rax, rax
    xor rbx, rbx
    xor rcx, rcx
    xor rdx, rdx
    xor rsi, rsi
    xor rdi, rdi
    xor rbp, rbp
    xor r8, r8
    xor r9, r9
    xor r10, r10
    xor r11, r11
    xor r14, r14
    xor r15, r15

    push 0x1B       // User SS (0x18 | RPL 3)
    push r13        // User RSP
    push 0x202      // RFLAGS (IF = 1)
    push 0x23       // User CS (0x20 | RPL 3)
    push r12        // User RIP
    xor r12, r12
    xor r13, r13
    iretq
"#
);

unsafe extern "C" {
    fn yasmin_switch_kstack(
        old_rsp_ptr: *mut u64,
        new_rsp: u64,
        old_fx_ptr: *mut u8,
        new_fx_ptr: *const u8,
    );
    fn yasmin_task_usermode_entry();
}

struct SwitchPlan {
    old_rsp_ptr: *mut u64,
    new_rsp: u64,
    old_fx_ptr: *mut u8,
    new_fx_ptr: *const u8,
    new_cr3: u64,
    new_kstack_top: u64,
}

pub fn init() {
    let mut sched = SCHED.lock();
    sched.tasks[0].state = ProcState::Running;
    sched.tasks[0].kind = ProcKind::KernelDesktop;
    sched.tasks[0].pid = 0;
    sched.tasks[0].name = String::from("yasmin-compositor");
    sched.tasks[0].cr3_phys = vmm::kernel_cr3();
    sched.tasks[0].kstack_top = gdt::default_rsp0();
    sched.current = 0;
    sched.initialized = true;
    serial_println!("[SCHED] Escalonador preemptivo Ring 3 ativo (ate {} processos simultaneos)!", MAX_TASKS - 1);
}

#[inline]
pub fn active_user_count() -> usize {
    ACTIVE_USER_PROCS.load(Ordering::Relaxed)
}

/// Registra um novo processo Ring 3 ja mapeado em seu `cr3_phys` exclusivo e pronto para escalonar!
pub fn register_spawned_task(
    pid: u64,
    name: &str,
    kind: ProcKind,
    cr3_phys: u64,
    entry_rip: u64,
    user_rsp: u64,
    brk_or_heap: u64,
    pages_mapped: usize,
    resolved_imports: usize,
    launched_from_shell: bool,
    cwd: &str,
    cmdline: &str,
    stdio_override: Option<[Option<FileHandle>; 3]>,
) -> Result<u64, &'static str> {
    let parent_pid = current_pid();
    let (parent_uid, parent_gid) = current_uid_gid();
    let parent_umask = current_umask();
    let (kstack_phys, kstack_virt) = {
        let mut pmm_guard = PMM.lock();
        let pmm = pmm_guard.as_mut().ok_or("PMM INDISPONIVEL")?;
        let phys = pmm.alloc_contiguous(KSTACK_PAGES).ok_or("SEM RAM PARA PILHA DE KERNEL")?;
        let virt = pmm.phys_to_virt(phys);
        unsafe {
            core::ptr::write_bytes(virt as *mut u8, 0, KSTACK_PAGES * (PAGE_SIZE as usize));
        }
        (phys, virt)
    };

    let kstack_top = kstack_virt + (KSTACK_PAGES as u64) * PAGE_SIZE;
    let mut canary_bytes = [0u8; 8];
    crate::rng::fill(&mut canary_bytes);
    let kstack_canary = u64::from_le_bytes(canary_bytes) | 0xA500_0000_0000_0001;
    unsafe {
        (kstack_virt as *mut u64).write_volatile(kstack_canary);
    }
    // Monta quadro inicial compativel com `yasmin_switch_kstack`:
    // [r15, r14, r13=user_rsp, r12=entry_rip, rbx, rbp, ret=yasmin_task_usermode_entry]
    let init_krsp = kstack_top - 56;
    unsafe {
        let sp = init_krsp as *mut u64;
        sp.add(0).write(0); // r15
        sp.add(1).write(0); // r14
        sp.add(2).write(user_rsp); // r13
        sp.add(3).write(entry_rip); // r12
        sp.add(4).write(0); // rbx
        sp.add(5).write(0); // rbp
        sp.add(6).write(yasmin_task_usermode_entry as *const () as u64);
    }

    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        let Some(slot_idx) = (1..MAX_TASKS).find(|&i| sched.tasks[i].state == ProcState::Unused) else {
            if let Some(ref mut pmm) = *PMM.lock() {
                for p in 0..KSTACK_PAGES {
                    pmm.free_frame(kstack_phys + (p as u64) * PAGE_SIZE);
                }
            }
            return Err("LIMITE DE PROCESSOS SIMULTANEOS ATINGIDO");
        };

        let mut fds = vfs::default_stdio_fds();
        if let Some(ov) = stdio_override {
            let [s0, s1, s2] = ov;
            if let Some(h0) = s0 { fds[0] = Some(h0); }
            if let Some(h1) = s1 { fds[1] = Some(h1); }
            if let Some(h2) = s2 { fds[2] = Some(h2); }
        }
        let norm_cwd = vfs::components_to_unix(&vfs::normalize_components("/", cwd));

        let slot = &mut sched.tasks[slot_idx];
        *slot = TaskSlot {
            state: ProcState::Ready,
            kind,
            priority: TaskPriority::High,
            nice: 0,
            mlfq_level: 0,
            consecutive_full_slices: 0,
            last_boost_tick: idt::ticks(),
            last_event_tick: 0,
            pid,
            uid: if parent_uid == 0 { 1000 } else { parent_uid },
            gid: if parent_uid == 0 { 1000 } else { parent_gid },
            umask: parent_umask,
            name: name.to_string(),
            cr3_phys,
            kstack_phys,
            kstack_top,
            kstack_canary,
            saved_krsp: init_krsp,
            fx_area: FxArea::clean_sse(),
            brk_or_heap,
            linux_brk: brk_or_heap,
            pages_mapped,
            resolved_imports,
            text_color_rgb: 0x00122436,
            win_slot: None,
            stdout: Vec::new(),
            message_box: None,
            exit_code: 0,
            cpu_ticks: 0,
            slice_left: QUANTUM_TICKS,
            launched_from_shell,
            cwd: norm_cwd,
            cmdline: cmdline.to_string(),
            shared_cr3: false, helper_process: false, clear_tid:0, fs_base:0, gs_base:0, tgid:pid,
            last_error: 0,
            wake_pending: false,
            sigmask: 0,
            cpu_affinity: u64::MAX,
            minor_faults: 0,
            major_faults: 0,
            fds: Some(Arc::new(Mutex::new(fds))),
        };

        ACTIVE_USER_PROCS.fetch_add(1, Ordering::Relaxed);
        crate::subsystems::pledge::inherit(parent_pid, pid);
        let target_cpu = crate::arch::smp::least_loaded_cpu();
        crate::arch::smp::enqueue_task_cpu(target_cpu, pid);
        Ok(pid)
    })
}

fn wake_ready_tasks_locked(sched: &mut Scheduler, now_ticks: u64) {
    let mut runnable = 0usize;
    for i in 1..MAX_TASKS {
        match sched.tasks[i].state {
            ProcState::Sleeping(until) if now_ticks >= until => {
                sched.tasks[i].state = ProcState::Ready;
            }
            ProcState::WaitingObject(Some(until)) if now_ticks >= until => {
                sched.tasks[i].state = ProcState::Ready;
            }
            ProcState::WaitingEvent => {
                if let Some(ws) = sched.tasks[i].win_slot {
                    if app_host::has_event(ws) {
                        sched.tasks[i].state = ProcState::Ready;
                        // Interactive boost: tasks waking for GUI/input get High priority.
                        sched.tasks[i].mlfq_level = 0;
                        sched.tasks[i].priority = TaskPriority::High;
                        sched.tasks[i].consecutive_full_slices = 0;
                        sched.tasks[i].last_boost_tick = now_ticks;
                    }
                }
            }
            _ => {}
        }
        if sched.tasks[i].state == ProcState::Ready {
            // Anti-starvation MLFQ boost every 200 ticks (2 s).
            if sched.tasks[i].mlfq_level > 0
                && now_ticks.saturating_sub(sched.tasks[i].last_boost_tick) >= MLFQ_BOOST_INTERVAL_TICKS
            {
                sched.tasks[i].mlfq_level = sched.tasks[i].mlfq_level.saturating_sub(1);
                sched.tasks[i].priority = priority_from_level(sched.tasks[i].mlfq_level);
                sched.tasks[i].last_boost_tick = now_ticks;
            }
            runnable += 1;
        }
    }
    RUNNABLE_TASKS.store(runnable, Ordering::Release);
}

#[allow(dead_code)]
pub fn set_nice(pid: u64, nice: i8) -> bool {
    let clamped = nice.clamp(-20, 19);
    let level = if clamped <= -5 {
        0
    } else if clamped <= 5 {
        1
    } else {
        2
    };
    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        for i in 1..MAX_TASKS {
            if sched.tasks[i].pid == pid && !matches!(sched.tasks[i].state, ProcState::Unused | ProcState::Zombie) {
                sched.tasks[i].nice = clamped;
                sched.tasks[i].mlfq_level = level;
                sched.tasks[i].priority = priority_from_level(level);
                return true;
            }
        }
        false
    })
}

/// Seleciona proxima tarefa:
/// - Se estamos em um processo Ring 3 e o Desktop (slot 0) esta Pronto, intercalamos o compositor
///   a cada fatia para manter cursor 60-100 FPS, arraste Aero suave e entrada PS/2 instantanea!
/// - Se estamos no Desktop (slot 0), escolhemos o proximo processo Ring 3 `Ready` em Round-Robin!
fn pick_next_locked(sched: &mut Scheduler, prefer_desktop: bool) -> Option<usize> {
    if prefer_desktop && sched.current != 0 && sched.tasks[0].state == ProcState::Ready {
        return Some(0);
    }

    // 1. Tenta consumir da runqueue per-CPU local ou via work-stealing.
    let cpu = crate::arch::smp::current_cpu_id();
    let candidate_pid = crate::arch::smp::pop_task_cpu(cpu)
        .or_else(|| crate::arch::smp::steal_task_for(cpu).map(|(_, pid)| pid));
    if let Some(pid) = candidate_pid {
        if let Some(idx) = (1..MAX_TASKS).find(|&i| sched.tasks[i].pid == pid && sched.tasks[i].state == ProcState::Ready) {
            sched.rr_cursor = 1 + (idx % (MAX_TASKS - 1));
            return Some(idx);
        }
    }

    // 2. Fallback MLFQ + Round-Robin classico (garante que nenhuma tarefa Ready fique parada).
    let start = sched.rr_cursor.clamp(1, MAX_TASKS - 1);
    for prio in [TaskPriority::High, TaskPriority::Normal, TaskPriority::Low] {
        for step in 0..(MAX_TASKS - 1) {
            let idx = 1 + ((start - 1 + step) % (MAX_TASKS - 1));
            if sched.tasks[idx].state == ProcState::Ready && sched.tasks[idx].priority == prio {
                sched.rr_cursor = 1 + (idx % (MAX_TASKS - 1));
                return Some(idx);
            }
        }
    }

    if sched.current != 0 && sched.tasks[0].state == ProcState::Ready {
        return Some(0);
    }
    None
}

fn prepare_switch_locked(sched: &mut Scheduler, next_idx: usize) -> Option<SwitchPlan> {
    let cur_idx = sched.current;
    if cur_idx == next_idx {
        return None;
    }

    if sched.tasks[cur_idx].state == ProcState::Running {
        sched.tasks[cur_idx].state = ProcState::Ready;
    }
    sched.tasks[next_idx].state = ProcState::Running;
    sched.tasks[next_idx].slice_left = if next_idx == 0 {
        QUANTUM_TICKS
    } else {
        quantum_for_level(sched.tasks[next_idx].mlfq_level)
    };
    sched.current = next_idx;

    let tasks_ptr = sched.tasks.as_mut_ptr();
    unsafe {
        let cur_ptr = tasks_ptr.add(cur_idx);
        let next_ptr = tasks_ptr.add(next_idx);
        if cur_idx != 0 && (*cur_ptr).kstack_canary != 0 && (*cur_ptr).kstack_top != 0 {
            let stack_bottom = (*cur_ptr).kstack_top - (KSTACK_PAGES as u64) * PAGE_SIZE;
            let live = (stack_bottom as *const u64).read_volatile();
            if live != (*cur_ptr).kstack_canary {
                crate::serial_println!(
                    "[SEC] STACK CANARY CORROMPIDO no PID {} ({})!",
                    (*cur_ptr).pid, (*cur_ptr).name
                );
                crate::subsystems::audit::record("STACK_CANARY", (*cur_ptr).pid, "Estouro de pilha de kernel detectado");
            }
        }
        let new_kstack_top = if next_idx == 0 {
            syscall::default_syscall_rsp()
        } else {
            (*next_ptr).kstack_top
        };
        let new_cr3 = if next_idx == 0 {
            vmm::kernel_cr3()
        } else {
            (*next_ptr).cr3_phys
        };
        use x86_64::registers::model_specific::{FsBase, GsBase};
        (*cur_ptr).gs_base = GsBase::read().as_u64();
        GsBase::write(x86_64::VirtAddr::new((*next_ptr).gs_base));
        (*cur_ptr).fs_base=FsBase::read().as_u64();
        FsBase::write(x86_64::VirtAddr::new((*next_ptr).fs_base));
        Some(SwitchPlan {
            old_rsp_ptr: &raw mut (*cur_ptr).saved_krsp,
            new_rsp: (*next_ptr).saved_krsp,
            old_fx_ptr: (*cur_ptr).fx_area.0.as_mut_ptr(),
            new_fx_ptr: (*next_ptr).fx_area.0.as_ptr(),
            new_cr3,
            new_kstack_top,
        })
    }
}

#[inline]
unsafe fn execute_switch(plan: SwitchPlan) {
    let tss_rsp0 = if plan.new_cr3 == vmm::kernel_cr3() {
        gdt::default_rsp0()
    } else {
        plan.new_kstack_top
    };
    gdt::set_tss_rsp0(tss_rsp0);
    syscall::set_syscall_kernel_rsp(plan.new_kstack_top);
    unsafe {
        vmm::switch_cr3(plan.new_cr3);
        yasmin_switch_kstack(plan.old_rsp_ptr, plan.new_rsp, plan.old_fx_ptr, plan.new_fx_ptr);
    }
}

/// Chamado pelo loop principal do Compositor Desktop (Task 0) para dar CPU aos processos Ring 3!
pub fn schedule_from_desktop() -> bool {
    let was_enabled = interrupts::are_enabled();
    interrupts::disable();

    let plan = {
        let mut sched = SCHED.lock();
        if !sched.initialized {
            None
        } else {
            wake_ready_tasks_locked(&mut sched, idt::ticks());
            pick_next_locked(&mut sched, false).and_then(|next| prepare_switch_locked(&mut sched, next))
        }
    };

    let switched = if let Some(p) = plan {
        unsafe { execute_switch(p); }
        true
    } else {
        false
    };

    if was_enabled {
        interrupts::enable();
    }
    switched
}

/// Chamado a cada tick (100 Hz) da ISR do Local APIC Timer!
/// Quando `from_user == true` (CPU interrompida em Ring 3), aplica preempcao real!
pub fn on_timer_tick(now_ticks: u64, from_user: bool) {
    let plan = {
        let Some(mut sched) = SCHED.try_lock() else { return; };
        if !sched.initialized {
            return;
        }
        wake_ready_tasks_locked(&mut sched, now_ticks);
        let cur = sched.current;
        sched.tasks[cur].cpu_ticks += 1;
        if cur != 0 {
            if from_user {
                sched.tasks[cur].slice_left = sched.tasks[cur].slice_left.saturating_sub(1);
                if sched.tasks[cur].slice_left == 0 {
                    // MLFQ demotion: CPU-bound tasks consuming two full slices drop one level.
                    let full = sched.tasks[cur].consecutive_full_slices.saturating_add(1);
                    sched.tasks[cur].consecutive_full_slices = full;
                    if full >= 2 && sched.tasks[cur].mlfq_level < 2 && sched.tasks[cur].nice >= 0 {
                        sched.tasks[cur].mlfq_level += 1;
                        sched.tasks[cur].priority = priority_from_level(sched.tasks[cur].mlfq_level);
                        sched.tasks[cur].consecutive_full_slices = 0;
                    }
                    pick_next_locked(&mut sched, true)
                        .and_then(|next| prepare_switch_locked(&mut sched, next))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some(p) = plan {
        unsafe { execute_switch(p); }
    }
}

/// Cede voluntariamente o restante da fatia de CPU (IF deve continuar desabilitado ao retornar para syscall).
pub fn yield_current() {
    interrupts::disable();
    let plan = {
        let mut sched = SCHED.lock();
        wake_ready_tasks_locked(&mut sched, idt::ticks());
        pick_next_locked(&mut sched, true).and_then(|next| prepare_switch_locked(&mut sched, next))
    };
    if let Some(p) = plan {
        unsafe { execute_switch(p); }
    }
}

/// Coloca o processo Ring 3 atual para dormir por `ms` milissegundos sem travar o Desktop nem outros apps!
pub fn sleep_current_ms(ms: u64) {
    interrupts::disable();
    let ticks_wait = (ms.div_ceil(10)).max(1);
    let until = idt::ticks() + ticks_wait;
    let plan = {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        if cur != 0 {
            sched.tasks[cur].state = ProcState::Sleeping(until);
        }
        wake_ready_tasks_locked(&mut sched, idt::ticks());
        pick_next_locked(&mut sched, true).and_then(|next| prepare_switch_locked(&mut sched, next))
    };
    if let Some(p) = plan {
        unsafe { execute_switch(p); }
    }
}

/// Bloqueia de forma cooperativa ate chegar evento de mouse/teclado/fechar na janela Aero do processo!
pub fn wait_window_event_for_current() -> AppEvent {
    loop {
        interrupts::disable();
        let win_slot = {
            let mut sched = SCHED.lock();
            let cur = sched.current;
            if cur == 0 {
                return AppEvent::Quit;
            }
            sched.tasks[cur].last_event_tick = crate::arch::idt::ticks();
            sched.tasks[cur].win_slot
        };

        let Some(ws) = win_slot else {
            return AppEvent::Quit;
        };

        if let Some(ev) = app_host::pop_event(ws) {
            return ev;
        }

        let plan = {
            let mut sched = SCHED.lock();
            let cur = sched.current;
            // Re-verifica com lock para evitar lost-wakeup
            if app_host::has_event(ws) {
                None
            } else {
                sched.tasks[cur].state = ProcState::WaitingEvent;
                pick_next_locked(&mut sched, true).and_then(|next| prepare_switch_locked(&mut sched, next))
            }
        };

        if let Some(p) = plan {
            unsafe { execute_switch(p); }
        }
    }
}

pub fn is_window_unresponsive(win_slot: usize) -> bool {
    let now = crate::arch::idt::ticks();
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        sched.tasks[1..MAX_TASKS].iter().any(|t| {
            t.win_slot == Some(win_slot)
                && matches!(t.state, ProcState::Ready | ProcState::Running)
                && t.last_event_tick != 0
                && now.saturating_sub(t.last_event_tick) > 500
        })
    })
}

pub fn wake_pid(pid: u64) {
    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        for i in 1..MAX_TASKS {
            if sched.tasks[i].pid == pid && matches!(sched.tasks[i].state, ProcState::WaitingEvent | ProcState::Sleeping(_) | ProcState::WaitingObject(_)) {
                sched.tasks[i].state = ProcState::Ready;
            }
        }
    });
}

/// Marca despertar pendente para `pid` (evita lost-wakeup em `WaitForSingleObject` e `EnterCriticalSection`)
/// e acorda a thread imediatamente se ela estiver em `WaitingObject`.
pub fn wake_object_waiter(pid: u64) {
    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        for i in 1..MAX_TASKS {
            if sched.tasks[i].pid == pid && !matches!(sched.tasks[i].state, ProcState::Unused | ProcState::Zombie) {
                sched.tasks[i].wake_pending = true;
                if matches!(sched.tasks[i].state, ProcState::WaitingObject(_)) {
                    sched.tasks[i].state = ProcState::Ready;
                }
                break;
            }
        }
    });
}

/// Limpa `wake_pending` da thread atual antes de verificar o estado do objeto.
pub fn clear_wake_pending() {
    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        if cur != 0 {
            sched.tasks[cur].wake_pending = false;
        }
    });
}

/// Bloqueia a thread atual ate `wake_object_waiter` ou `deadline` (em ticks),
/// retornando imediatamente sem dormir se `wake_pending` ja foi sinalizado (race-free!).
pub fn park_for_object(deadline: Option<u64>) {
    interrupts::disable();
    let plan = {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        if cur == 0 {
            return;
        }
        if sched.tasks[cur].wake_pending {
            sched.tasks[cur].wake_pending = false;
            None
        } else {
            sched.tasks[cur].state = ProcState::WaitingObject(deadline);
            wake_ready_tasks_locked(&mut sched, idt::ticks());
            pick_next_locked(&mut sched, true).and_then(|next| prepare_switch_locked(&mut sched, next))
        }
    };
    if let Some(p) = plan {
        unsafe { execute_switch(p); }
    }
}

pub fn current_sigmask() -> u64 {
    let sched = SCHED.lock();
    let cur = sched.current;
    if cur == 0 { 0 } else { sched.tasks[cur].sigmask }
}

pub fn set_current_name(name: &str) {
    let mut sched = SCHED.lock();
    let cur = sched.current;
    if cur != 0 {
        sched.tasks[cur].name = String::from(name);
    }
}

pub fn set_cpu_affinity(pid: u64, mask: u64) -> bool {
    if mask == 0 {
        return false;
    }
    let mut sched = SCHED.lock();
    for i in 1..MAX_TASKS {
        if (pid == 0 && i == sched.current) || sched.tasks[i].pid == pid {
            sched.tasks[i].cpu_affinity = mask;
            return true;
        }
    }
    false
}

pub fn get_cpu_affinity(pid: u64) -> Option<u64> {
    let sched = SCHED.lock();
    for i in 1..MAX_TASKS {
        if (pid == 0 && i == sched.current) || sched.tasks[i].pid == pid {
            return Some(sched.tasks[i].cpu_affinity);
        }
    }
    None
}

#[allow(dead_code)]
pub fn record_page_fault(major: bool) {
    let mut sched = SCHED.lock();
    let cur = sched.current;
    if cur != 0 {
        if major {
            sched.tasks[cur].major_faults = sched.tasks[cur].major_faults.saturating_add(1);
        } else {
            sched.tasks[cur].minor_faults = sched.tasks[cur].minor_faults.saturating_add(1);
        }
    }
}

#[allow(dead_code)]
pub fn current_fault_counts() -> (u64, u64) {
    let sched = SCHED.lock();
    let cur = sched.current;
    if cur == 0 {
        (0, 0)
    } else {
        (sched.tasks[cur].minor_faults, sched.tasks[cur].major_faults)
    }
}

pub fn set_current_sigmask(mask: u64) {
    const SIG_UNBLOCKABLE: u64 = (1u64 << 8) | (1u64 << 18); // SIGKILL(9), SIGSTOP(19)
    let mut sched = SCHED.lock();
    let cur = sched.current;
    if cur != 0 {
        sched.tasks[cur].sigmask = mask & !SIG_UNBLOCKABLE;
    }
}

pub fn get_last_error() -> u32 {
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        sched.tasks[sched.current].last_error
    })
}

pub fn set_last_error(code: u32) {
    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        if cur != 0 {
            sched.tasks[cur].last_error = code;
        }
    });
}

/// Encerra o processo Ring 3 em execucao, fecha todos os seus FDs/pipes e troca de tarefa!
pub fn exit_current(exit_code: i64) -> ! {
    interrupts::disable();
    let (pid, cr3_phys, clear_tid, win_slot, closed_fds) = {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        assert!(cur != 0, "Tentativa de encerrar Task 0!");
        let tid_ptr = sched.tasks[cur].clear_tid;
        let cr3_phys = sched.tasks[cur].cr3_phys;
        if tid_ptr != 0 {
            let _ = crate::memory::uaccess::write_i32(tid_ptr, 0);
        }
        sched.tasks[cur].exit_code = exit_code;
        sched.tasks[cur].state = ProcState::Zombie;
        ZOMBIE_COUNT.fetch_add(1, Ordering::Release);
        let fds = sched.tasks[cur].fds.take();
        (sched.tasks[cur].pid, cr3_phys, tid_ptr, sched.tasks[cur].win_slot, fds)
    };

    // Fecha FDs fora do lock do escalonador: da flush em arquivos FAT32 e sinaliza EOF nos pipes!
    drop(closed_fds);
    crate::arch::smp::remove_task_from_runqueues(pid);
    // Se nenhum outro processo/thread vivo compartilha este CR3, limpa DEMAND_MAPS e SIG_HANDLERS.
    let cr3_still_used = {
        let sched = SCHED.lock();
        (1..MAX_TASKS).any(|i| {
            sched.tasks[i].cr3_phys == cr3_phys
                && !matches!(sched.tasks[i].state, ProcState::Unused | ProcState::Zombie)
        })
    };
    if !cr3_still_used && cr3_phys != 0 {
        crate::subsystems::linux::cleanup_demand_maps(cr3_phys);
    }
    if clear_tid != 0 {
        crate::subsystems::linux::futex_wake_addr(cr3_phys, clear_tid, 1);
    }
    crate::subsystems::windows::notify_thread_exit(pid, exit_code);

    if win_slot.is_some() {
        app_host::close_windows_for_pid(pid);
    }

    let plan = {
        let mut sched = SCHED.lock();
        wake_ready_tasks_locked(&mut sched, idt::ticks());
        let next = pick_next_locked(&mut sched, true).unwrap_or(0);
        prepare_switch_locked(&mut sched, next).expect("Falha ao voltar para Task 0 no exit")
    };

    unsafe {
        execute_switch(plan);
    }
    unreachable!()
}

/// Chamado pelos handlers de excecao da IDT (#PF, #GP, #UD, #DE) quando um processo Ring 3 falha!
/// Record of the most recent Ring 3 fault captured for the graphical CrashReporter.
#[derive(Clone)]
pub struct CrashRecord {
    pub name: String,
    pub pid: u64,
    pub fault: String,
    pub rip: u64,
    pub sig: i64,
}

/// Per-process resource limits (`rlimit`) mitigating fork-bombs and runaway tasks.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct ProcessLimits {
    pub max_pages: usize,
    pub max_cpu_ticks: u64,
    pub max_fds: usize,
}

impl Default for ProcessLimits {
    fn default() -> Self {
        Self { max_pages: 131_072, max_cpu_ticks: 0, max_fds: MAX_FDS }
    }
}

/// Tracks user inactivity ticks for auto-locking the session and clearing clipboard secrets.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct IdleAutoLock {
    pub timeout_secs: u64,
    pub last_activity_tick: u64,
}

#[allow(dead_code)]
impl IdleAutoLock {
    pub const fn new(timeout_mins: u64) -> Self {
        Self { timeout_secs: timeout_mins * 60, last_activity_tick: 0 }
    }

    pub fn touch(&mut self, now_tick: u64) {
        self.last_activity_tick = now_tick;
    }

    pub fn should_lock(&self, now_tick: u64) -> bool {
        self.timeout_secs > 0
            && now_tick.saturating_sub(self.last_activity_tick) >= self.timeout_secs * 100
    }
}

/// WinRust-inspired efficiency mode for minimized Ring 3 windows:
/// lowers MLFQ priority (`nice = 10`) while minimized and restores normal speed on focus.
#[allow(dead_code)]
pub fn set_window_efficiency_mode(win_slot: usize, minimized: bool) -> bool {
    let target_pid = interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        sched.tasks[1..MAX_TASKS]
            .iter()
            .find(|t| t.win_slot == Some(win_slot) && !matches!(t.state, ProcState::Unused | ProcState::Zombie))
            .map(|t| t.pid)
    });
    let Some(pid) = target_pid else { return false; };
    set_nice(pid, if minimized { 10 } else { 0 })
}

/// System-wide performance profile (`Balanced`, `Game`, `Work`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
#[allow(dead_code)]
pub enum PerformanceProfile {
    Balanced = 0,
    Game = 1,
    Work = 2,
}

static PERF_PROFILE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[allow(dead_code)]
pub fn set_performance_profile(profile: PerformanceProfile) {
    PERF_PROFILE.store(profile as u8, Ordering::Release);
    crate::subsystems::audit::record("PERF", current_pid(), &format!("Perfil de desempenho -> {:?}", profile));
}

#[allow(dead_code)]
pub fn performance_profile() -> PerformanceProfile {
    match PERF_PROFILE.load(Ordering::Acquire) {
        1 => PerformanceProfile::Game,
        2 => PerformanceProfile::Work,
        _ => PerformanceProfile::Balanced,
    }
}

/// Purges clean VFS standby caches and returns the number of freed 4 KiB blocks.
#[allow(dead_code)]
pub fn purge_standby_caches() -> usize {
    let freed = crate::fs::vfs::page_cache_purge_clean();
    crate::subsystems::audit::record("PERF", current_pid(), &format!("Standby cache limpo ({} blocos)", freed));
    freed
}

/// "What is slow" diagnostic report listing unresponsive windows, CPU/heap pressure, and profile.
#[allow(dead_code)]
pub fn diagnose_slowdowns() -> String {
    let now = idt::ticks();
    let hung: Vec<(u64, String)> = interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        sched.tasks[1..MAX_TASKS]
            .iter()
            .filter(|t| {
                t.win_slot.is_some()
                    && matches!(t.state, ProcState::Ready | ProcState::Running)
                    && t.last_event_tick != 0
                    && now.saturating_sub(t.last_event_tick) > 500
            })
            .map(|t| (t.pid, t.name.clone()))
            .collect()
    });
    let mut out = format!(
        "=== DIAGNÓSTICO DE DESEMPENHO ({:?}) ===\n{}\nJanelas sem resposta: {}\n",
        performance_profile(),
        system_health_summary(),
        hung.len()
    );
    for (pid, name) in hung {
        out.push_str(&format!("  - PID {} ({}) travada (>5s sem consumir eventos)\n", pid, name));
    }
    out
}

/// Builds a consolidated kernel health report (SMP, heap/slab, huge pages, VFS cache, runnable).
#[allow(dead_code)]
pub fn system_health_summary() -> String {
    let cpus = crate::arch::smp::online_cpus();
    let (slab_hits, slab_misses, slab_cached) = crate::memory::heap::slab_stats();
    let huge = crate::memory::vmm::huge_pages_mapped();
    let (pc_entries, pc_hits, pc_misses, pc_dirty) = crate::fs::vfs::page_cache_stats();
    format!(
        "CPUs online: {} | Tarefas ativas: {} | Prontas: {}\nHeap: {} KB / {} KB | Slab hits/misses: {}/{} ({} KB cache)\nHugePages 2MiB: {} | PageCache: {} blocos ({} dirty, hits/misses {}/{})",
        cpus,
        active_user_count(),
        runnable_task_count(),
        crate::memory::heap::used_bytes() / 1024,
        crate::memory::heap::total_bytes() / 1024,
        slab_hits,
        slab_misses,
        slab_cached / 1024,
        huge,
        pc_entries,
        pc_dirty,
        pc_hits,
        pc_misses
    )
}

/// Zeroizes a Ring 3 task's 64 KiB kernel stack page range before returning frames to PMM.
#[allow(dead_code)]
pub fn zeroize_kstack_memory(kstack_phys: u64) {
    if kstack_phys == 0 {
        return;
    }
    if let Some(ref pmm) = *PMM.lock() {
        let virt = pmm.phys_to_virt(kstack_phys) as *mut u8;
        let len = KSTACK_PAGES * (PAGE_SIZE as usize);
        unsafe {
            core::ptr::write_bytes(virt, 0, len);
        }
    }
}

static LAST_CRASH: Mutex<Option<CrashRecord>> = Mutex::new(None);
static PENDING_CRASH_DUMP: Mutex<Option<String>> = Mutex::new(None);

pub fn enqueue_crash_dump(report: String) {
    if let Some(mut slot) = PENDING_CRASH_DUMP.try_lock() {
        *slot = Some(report);
    }
}

/// Persists any queued Ring 3 crash dump to `C:\YASMIN\CRASHES\LAST.TXT` safely from Ring 0.
pub fn flush_pending_crash_dump() {
    let report = PENDING_CRASH_DUMP.try_lock().and_then(|mut s| s.take());
    let Some(text) = report else { return; };
    if crate::drivers::ahci::is_busy() {
        return;
    }
    if let Ok(dir) = crate::fs::fat32::directory("C:/YASMIN/CRASHES") {
        let _ = crate::fs::fat32::save_file_exact(dir, "LAST.TXT", text.as_bytes());
    } else if let Ok(dir) = crate::fs::fat32::directory("C:/YASMIN") {
        let _ = crate::fs::fat32::save_file_exact(dir, "CRASH.LOG", text.as_bytes());
    }
}

pub fn last_crash() -> Option<CrashRecord> {
    LAST_CRASH.lock().clone()
}

pub fn record_crash(name: &str, pid: u64, fault: &str, rip: u64, sig: i64) {
    if let Some(mut slot) = LAST_CRASH.try_lock() {
        *slot = Some(CrashRecord {
            name: String::from(name),
            pid,
            fault: String::from(fault),
            rip,
            sig,
        });
    }
}

pub fn fault_exit_current(fault_name: &str, rip: u64, sig: i64) -> ! {
    interrupts::disable();
    {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        if cur != 0 {
            let pid = sched.tasks[cur].pid;
            let name = sched.tasks[cur].name.clone();
            let msg = format!("\n[FALHA ISOLADA PELO KERNEL] {} em RIP={:#x} (PID={} encerrado sem afetar o sistema)\n", fault_name, rip, pid);
            sched.tasks[cur].stdout.extend_from_slice(msg.as_bytes());
            if let Some(mut slot) = LAST_CRASH.try_lock() {
                *slot = Some(CrashRecord {
                    name,
                    pid,
                    fault: String::from(fault_name),
                    rip,
                    sig,
                });
            }
        }
    }
    exit_group(sig)
}

/// Anexa bytes ao buffer `stdout` do lider do grupo de threads (`tgid`) para exibir no Terminal
/// mesmo quando uma thread trabalhadora (ex.: runtime Go do Ollama) escreve em `fd 1/2`.
pub fn append_group_stdout(bytes: &[u8]) -> u64 {
    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        if cur == 0 || cur >= MAX_TASKS {
            return 0;
        }
        let pid = sched.tasks[cur].pid;
        let tgid = sched.tasks[cur].tgid;
        let target = if tgid != 0 && tgid != pid {
            (1..MAX_TASKS)
                .find(|&i| {
                    sched.tasks[i].pid == tgid
                        && !matches!(sched.tasks[i].state, ProcState::Unused | ProcState::Zombie)
                })
                .unwrap_or(cur)
        } else {
            cur
        };
        let proc = &mut sched.tasks[target];
        if proc.stdout.len() + bytes.len() <= 32768 {
            proc.stdout.extend_from_slice(bytes);
        }
        pid
    })
}

pub fn exit_group(code: i64) -> ! {
    interrupts::disable();
    let siblings = {
        let sched = SCHED.lock();
        let current = &sched.tasks[sched.current];
        assert!(current.tgid != 0);
        sched.tasks.iter()
            .filter(|task| task.tgid == current.tgid && task.pid != current.pid)
            .map(|task| task.pid)
            .collect::<Vec<_>>()
    };
    for pid in siblings {
        kill_pid_with_code(pid, code);
    }
    exit_current(code)
}

/// Mata um processo externo pelo PID (comando `kill <pid>` ou fechar janela travada).
pub fn kill_pid(target_pid: u64) -> bool {
    kill_pid_with_code(target_pid, -9)
}

fn kill_pid_with_code(target_pid: u64, exit_code: i64) -> bool {
    if target_pid == 0 {
        return false;
    }
    let mut dropped_fds: Option<DescriptorTable> = None;
    let killed = interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        let mut found = false;
        for i in 1..MAX_TASKS {
            if sched.tasks[i].pid == target_pid
                && !matches!(sched.tasks[i].state, ProcState::Unused | ProcState::Zombie)
                && i != sched.current
            {
                sched.tasks[i].exit_code = exit_code;
                sched.tasks[i].state = ProcState::Zombie;
                ZOMBIE_COUNT.fetch_add(1, Ordering::Release);
                dropped_fds = sched.tasks[i].fds.take();
                found = true;
                break;
            }
        }
        found
    });
    drop(dropped_fds);
    if killed {
        app_host::close_windows_for_pid(target_pid);
    }
    killed
}

/// Colhe processos `Zombie` a partir do Task 0, liberando 100% da tabela CR3 e da pilha de kernel!
pub fn reap_zombies() -> Vec<ReapedProc> {
    let mut out = Vec::new();
    loop {
        let Some(zombie_data) = interrupts::without_interrupts(|| {
            let mut sched = SCHED.lock();
            let idx = (1..MAX_TASKS).find(|&i| sched.tasks[i].state == ProcState::Zombie)?;
            let t = &mut sched.tasks[idx];
            let cr3 = t.cr3_phys;
            let suppress_report = t.shared_cr3 || t.helper_process;
            let kstack_phys = t.kstack_phys;
            let item = (
                cr3,
                suppress_report,
                kstack_phys,
                t.pid,
                core::mem::take(&mut t.name),
                t.kind,
                t.exit_code,
                t.resolved_imports,
                String::from_utf8_lossy(&t.stdout).to_string(),
                t.message_box.take(),
                t.win_slot.is_some(),
                t.launched_from_shell,
            );
            *t = TaskSlot::empty();
            let cr3_still_used = (1..MAX_TASKS).any(|j| sched.tasks[j].state != ProcState::Unused && sched.tasks[j].cr3_phys == cr3);
            ACTIVE_USER_PROCS.fetch_sub(1, Ordering::Relaxed);
            ZOMBIE_COUNT.fetch_sub(1, Ordering::AcqRel);
            Some((item, cr3_still_used))
        }) else {
            break;
        };

        let ((cr3, suppress_report, kstack_phys, pid, name, kind, exit_code, resolved_imports, output, message_box, had_gui_window, launched_from_shell), cr3_still_used) = zombie_data;
        crate::subsystems::pledge::clear_pid(pid);
        let pages_freed = if !cr3_still_used { vmm::destroy_user_cr3(cr3) } else { 0 };
        if kstack_phys != 0 {
            if let Some(ref mut pmm) = *PMM.lock() {
                for p in 0..KSTACK_PAGES {
                    pmm.free_frame(kstack_phys + (p as u64) * PAGE_SIZE);
                }
            }
        }

        if !name.contains("#t") {
            serial_println!(
                "[SCHED] Processo '{}' (PID={}, CR3={:#x}) recolhido: exit={} | {} paginas liberadas.",
                name, pid, cr3, exit_code, pages_freed
            );
        }

        if !suppress_report {
            out.push(ReapedProc {
                pid,
                name,
                kind,
                exit_code,
                pages_freed,
                resolved_imports,
                output,
                message_box,
                had_gui_window,
                launched_from_shell,
            });
        }
    }
    out
}

pub fn list_processes() -> Vec<ProcSnapshot> {
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        let mut list = Vec::new();
        for i in 0..MAX_TASKS {
            let t = &sched.tasks[i];
            if t.state != ProcState::Unused {
                list.push(ProcSnapshot {
                    tgid: t.tgid,
                    pid: t.pid,
                    name: t.name.clone(),
                    kind: t.kind,
                    state: t.state,
                    cr3_phys: t.cr3_phys,
                    pages_mapped: t.pages_mapped,
                    cpu_ticks: t.cpu_ticks,
                    has_window: i == 0 || t.win_slot.is_some(),
                });
            }
        }
        list
    })
}

// ---- Helpers rapidos para Syscalls Linux e Win32 acessarem o processo atual ----

pub fn with_current_mut<R>(f: impl FnOnce(&mut TaskSlot) -> R) -> Option<R> {
    let mut sched = SCHED.lock();
    let cur = sched.current;
    if cur == 0 || sched.tasks[cur].state == ProcState::Unused {
        None
    } else {
        Some(f(&mut sched.tasks[cur]))
    }
}

pub fn current_pid() -> u64 {
    let sched = SCHED.lock();
    sched.tasks[sched.current].pid
}

pub fn current_uid_gid() -> (u32, u32) {
    let sched = SCHED.lock();
    let task = &sched.tasks[sched.current];
    (task.uid, task.gid)
}

pub fn current_umask() -> u16 {
    let sched = SCHED.lock();
    sched.tasks[sched.current].umask
}

pub fn set_current_umask(mask: u16) -> u16 {
    let mut sched = SCHED.lock();
    let cur = sched.current;
    let old = sched.tasks[cur].umask;
    sched.tasks[cur].umask = mask & 0o777;
    old
}

pub fn current_name() -> String {
    let sched = SCHED.lock();
    sched.tasks[sched.current].name.clone()
}

pub fn current_win_slot() -> Option<usize> {
    let sched = SCHED.lock();
    sched.tasks[sched.current].win_slot
}

pub fn current_cwd() -> String {
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        let c = &sched.tasks[sched.current].cwd;
        if c.is_empty() { String::from("/") } else { c.clone() }
    })
}

pub fn set_current_cwd(new_cwd: String) {
    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        if cur != 0 {
            sched.tasks[cur].cwd = new_cwd;
        }
    });
}

pub fn publish_linux_brk(end: u64) {
    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        let cr3 = sched.tasks[sched.current].cr3_phys;
        for task in &mut sched.tasks {
            if task.cr3_phys == cr3 { task.linux_brk = end; }
        }
    })
}

pub fn publish_heap_end(end:u64){
    interrupts::without_interrupts(||{
        let mut sched=SCHED.lock();
        let cr3=sched.tasks[sched.current].cr3_phys;
        for t in &mut sched.tasks{
            if t.cr3_phys==cr3{t.brk_or_heap=t.brk_or_heap.max(end);}
        }
    })
}

pub fn get_fd(fd: usize) -> Option<FileHandle> {
    if fd >= MAX_FDS {
        return None;
    }
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        let handle = sched.tasks[sched.current].fds.as_ref()?.lock()[fd].clone();
        handle
    })
}

pub fn alloc_fd(handle: FileHandle) -> Option<usize> {
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        let cur = sched.current;
        if cur == 0 {
            return None;
        }
        let mut table = sched.tasks[cur].fds.as_ref()?.lock();
        let slot = table.iter().position(Option::is_none)?;
        table[slot] = Some(handle);
        Some(slot)
    })
}

pub fn set_fd(fd: usize, handle: Option<FileHandle>) -> Option<FileHandle> {
    if fd >= MAX_FDS {
        return None;
    }
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        let cur = sched.current;
        if cur == 0 {
            None
        } else {
            core::mem::replace(&mut sched.tasks[cur].fds.as_ref()?.lock()[fd], handle)
        }
    })
}

/// Cria uma nova thread POSIX (`clone(CLONE_THREAD)`) compartilhando o mesmo CR3 e FDs do processo atual!
pub fn spawn_thread_for_current(tid: u64, entry_rip: u64, child_rsp: u64, fs_base:u64, clear_tid:u64, vfork:bool) -> Result<u64, &'static str> {
    let (kstack_phys, kstack_virt) = {
        let mut pmm_guard = PMM.lock();
        let pmm = pmm_guard.as_mut().ok_or("PMM INDISPONIVEL")?;
        let phys = pmm.alloc_contiguous(KSTACK_PAGES).ok_or("SEM RAM PARA PILHA DE KERNEL")?;
        let virt = pmm.phys_to_virt(phys);
        unsafe {
            core::ptr::write_bytes(virt as *mut u8, 0, KSTACK_PAGES * (PAGE_SIZE as usize));
        }
        (phys, virt)
    };
    let kstack_top = kstack_virt + (KSTACK_PAGES as u64) * PAGE_SIZE;
    let init_krsp = kstack_top - 56;
    unsafe {
        let sp = init_krsp as *mut u64;
        sp.add(0).write(0);
        sp.add(1).write(0);
        sp.add(2).write(child_rsp); // r13 = user_rsp da thread
        sp.add(3).write(entry_rip); // r12 = entry_rip da thread
        sp.add(4).write(0);
        sp.add(5).write(0);
        sp.add(6).write(yasmin_task_usermode_entry as *const () as u64);
    }

    interrupts::without_interrupts(|| {
        let mut sched = SCHED.lock();
        let cur = sched.current;
        if cur == 0 { return Err("THREAD NO KERNEL"); }
        let Some(slot_idx) = (1..MAX_TASKS).find(|&i| sched.tasks[i].state == ProcState::Unused) else {
            if let Some(ref mut pmm) = *PMM.lock() {
                for p in 0..KSTACK_PAGES {
                    pmm.free_frame(kstack_phys + (p as u64) * PAGE_SIZE);
                }
            }
            return Err("LIMITE DE THREADS/PROCESSOS ATINGIDO");
        };
        let parent_cr3 = sched.tasks[cur].cr3_phys;
        let linux_brk = sched.tasks[cur].linux_brk;
        let parent_brk = sched.tasks[cur].brk_or_heap;
        let parent_cwd = sched.tasks[cur].cwd.clone();
        let parent_name = format!("{}#t{}", sched.tasks[cur].name, tid);
        let parent_fds = if vfork {
            sched.tasks[cur].fds.as_ref().map(|fds| Arc::new(Mutex::new(fds.lock().clone())))
        } else {
            sched.tasks[cur].fds.clone()
        };
        let cmdline=sched.tasks[cur].cmdline.clone();
        let tgid=sched.tasks[cur].tgid;
        let parent_sigmask = sched.tasks[cur].sigmask;

        let parent_kind = sched.tasks[cur].kind;
        let t = &mut sched.tasks[slot_idx];
        t.state = ProcState::Ready;
        t.kind = parent_kind;
        t.pid = tid;
        t.name = parent_name;
        t.cr3_phys = parent_cr3;
        t.shared_cr3 = true;
        t.helper_process = vfork;
        t.cmdline=cmdline;
        t.tgid = if vfork { tid } else { tgid };
        t.fs_base=fs_base;
        t.gs_base=x86_64::registers::model_specific::GsBase::read().as_u64();
        t.clear_tid=clear_tid;
        t.last_error = 0;
        t.wake_pending = false;
        t.sigmask = parent_sigmask;
        t.kstack_phys = kstack_phys;
        t.kstack_top = kstack_top;
        t.saved_krsp = init_krsp;
        t.fx_area = FxArea::clean_sse();
        t.brk_or_heap = parent_brk;
        t.linux_brk = linux_brk;
        t.pages_mapped = 0;
        t.cwd = parent_cwd;
        t.fds = parent_fds;
        t.slice_left = QUANTUM_TICKS;
        t.launched_from_shell = false;
        ACTIVE_USER_PROCS.fetch_add(1, Ordering::Relaxed);
        Ok(tid)
    })
}

pub fn is_pid_alive(pid: u64) -> bool {
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        sched.tasks.iter().any(|t| {
            t.pid == pid && !matches!(t.state, ProcState::Unused | ProcState::Zombie)
        })
    })
}

pub fn has_running_name(name: &str) -> bool {
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        sched.tasks.iter().any(|t| {
            !matches!(t.state, ProcState::Unused | ProcState::Zombie)
                && (t.name == name || t.name.starts_with(name))
        })
    })
}

pub fn running_window_slot_by_name(name: &str) -> Option<usize> {
    interrupts::without_interrupts(|| {
        let sched = SCHED.lock();
        sched.tasks.iter().find_map(|t| {
            (!matches!(t.state, ProcState::Unused | ProcState::Zombie)
                && (t.name == name || t.name.starts_with(name)))
                .then_some(t.win_slot)
                .flatten()
        })
    })
}

pub fn wait_for_exec_or_exit(pid: u64) {
    loop {
        let pending = interrupts::without_interrupts(|| {
            let sched = SCHED.lock();
            sched.tasks.iter().any(|t| t.pid == pid && t.shared_cr3
                && !matches!(t.state, ProcState::Unused | ProcState::Zombie))
        });
        if !pending { return; }
        yield_current();
    }
}

pub fn fork_current(pid: u64, regs: &syscall::SyscallRegs, child_tid: u64, clear_tid: u64) -> Result<u64, i64> {
    unsafe extern "C" { fn yasmin_fork_return(); }
    interrupts::without_interrupts(|| {
        let (child, pages) = vmm::fork_address_space().ok_or(-12i64)?;
        let fs = x86_64::registers::model_specific::FsBase::read().as_u64();
        if spawn_thread_for_current(pid, regs.rcx, regs.user_rsp, fs, clear_tid, true).is_err() {
            vmm::destroy_user_cr3(child);
            return Err(-11);
        }
        let mut sched = SCHED.lock();
        let task = sched.tasks.iter_mut().find(|t| t.pid == pid).unwrap();
        task.cr3_phys = child;
        task.shared_cr3 = false;
        task.pages_mapped = pages;
        let frame = task.kstack_top - core::mem::size_of::<syscall::SyscallRegs>() as u64;
        task.saved_krsp = frame - 56;
        unsafe {
            core::ptr::copy_nonoverlapping(regs, frame as *mut syscall::SyscallRegs, 1);
            let sp = task.saved_krsp as *mut u64;
            core::ptr::write_bytes(sp, 0, 6);
            sp.add(6).write(yasmin_fork_return as *const () as u64);
            core::arch::asm!("fxsave64 [{}]", in(reg) task.fx_area.0.as_mut_ptr(), options(nostack));
            if child_tid != 0 {
                let parent = vmm::current_cr3();
                vmm::switch_cr3(child);
                let _ = crate::memory::uaccess::write_i32(child_tid, pid as i32);
                vmm::switch_cr3(parent);
            }
        }
        Ok(pid)
    })
}
