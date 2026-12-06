#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

mod aero;
mod arch;
mod drivers;
mod memory;
mod serial;
mod shell;

use core::panic::PanicInfo;
use limine::request::{FramebufferRequest, HhdmRequest, MemmapRequest};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
use x86_64::instructions::interrupts;

#[used]
#[unsafe(link_section = ".requests_start_marker")]
static _START_MARKER: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".requests")]
static BASE_REVISION: BaseRevision = BaseRevision::new();

#[used]
#[unsafe(link_section = ".requests")]
static FRAMEBUFFER_REQUEST: FramebufferRequest = FramebufferRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
static MEMMAP_REQUEST: MemmapRequest = MemmapRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
static HHDM_REQUEST: HhdmRequest = HhdmRequest::new();

#[used]
#[unsafe(link_section = ".requests_end_marker")]
static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kmain() -> ! {
    serial_println!("\n=== Yasmin OS v0.2 Final (AMD64) ===");

    let rev_ok = BASE_REVISION.is_supported()
        || BASE_REVISION.actual_revision().is_some_and(|r| r >= 4);
    if !rev_ok {
        serial_println!("[ERRO] Revisao base do Limine nao suportada.");
        hcf();
    }

    // 1. CPU: GDT, TSS, IDT, PIC 8259 e Timer PIT 100 Hz
    arch::init();
    interrupts::int3();
    serial_println!("[OK] GDT, TSS, IDT, PIC e PIT configurados!");

    // 2. CPUID real
    let cpu = arch::cpuid::CpuBrand::detect();
    serial_println!("[CPU] {}", cpu.as_str());

    // 3. PMM + Alocador de Heap (512 KB)
    if let (Some(mm), Some(hhdm)) = (MEMMAP_REQUEST.response(), HHDM_REQUEST.response()) {
        if memory::pmm::init(mm, hhdm.offset).is_some() {
            if memory::heap::init() {
                serial_println!("[OK] PMM + Heap (512 KB) inicializados!");
            } else {
                serial_println!("[ERRO] Falha ao inicializar Heap.");
                hcf();
            }
        }
    } else {
        serial_println!("[ERRO] Limine nao forneceu Memmap/HHDM.");
        hcf();
    }

    let mem_stats = memory::pmm::current_stats();

    // 4. AeroLite + Shell Interativo
    let Some(fb_resp) = FRAMEBUFFER_REQUEST.response() else { hcf(); };
    let Some(fb) = fb_resp.framebuffers().first() else { hcf(); };
    let Some(mut screen) = aero::Screen::from_limine(fb) else { hcf(); };

    screen.draw_desktop_frame(cpu.as_str(), mem_stats);

    let max_lines = screen.max_terminal_lines();
    let mut sh = shell::Shell::new(cpu.as_str(), screen.width, screen.height, max_lines);
    screen.draw_terminal(&sh.lines, &sh.input);

    let used_kb = mem_stats.map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
    screen.draw_taskbar_tray(0, used_kb);

    // 5. Liga as interrupcoes de hardware (Timer + Teclado!)
    serial_println!("[OK] Interrupcoes ativas! Entrando no loop interativo de baixo consumo.");
    interrupts::enable();

    let mut last_sec = 0u64;

    loop {
        let mut dirty_term = false;
        while let Some(ev) = drivers::keyboard::pop_event() {
            if sh.handle_key(ev) {
                dirty_term = true;
            }
        }
        if dirty_term {
            screen.draw_terminal(&sh.lines, &sh.input);
        }

        let now_sec = arch::idt::uptime_seconds();
        if now_sec != last_sec {
            last_sec = now_sec;
            let kb = memory::pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
            screen.draw_taskbar_tray(now_sec, kb);
        }

        // Dorme com ~0% de CPU ate a proxima tecla ou tick do timer (sem perder eventos!)
        interrupts::disable();
        if drivers::keyboard::has_event() || arch::idt::uptime_seconds() != last_sec {
            interrupts::enable();
        } else {
            interrupts::enable_and_hlt();
        }
    }
}

fn hcf() -> ! {
    loop {
        interrupts::disable();
        x86_64::instructions::hlt();
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    serial_println!("[KERNEL PANIC] {}", info);
    hcf();
}
