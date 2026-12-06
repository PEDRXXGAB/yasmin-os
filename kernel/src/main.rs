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
    serial_println!("\n=== Yasmin OS v0.2 (AMD64 APIC + IOAPIC) ===");

    let rev_ok = BASE_REVISION.is_supported()
        || BASE_REVISION.actual_revision().is_some_and(|r| r >= 4);
    if !rev_ok {
        serial_println!("[ERRO] Revisao base do Limine nao suportada.");
        hcf();
    }

    // 1. Tabelas da CPU (GDT, TSS, IDT)
    arch::init_cpu_tables();
    interrupts::int3();
    serial_println!("[OK] GDT, TSS e IDT carregadas!");

    // 2. CPUID real
    let cpu = arch::cpuid::CpuBrand::detect();
    serial_println!("[CPU] {}", cpu.as_str());

    // 3. PMM + VMM (MMIO) + Heap (512 KB)
    if let (Some(mm), Some(hhdm)) = (MEMMAP_REQUEST.response(), HHDM_REQUEST.response()) {
        if memory::pmm::init(mm, hhdm.offset).is_some() {
            memory::vmm::init(hhdm.offset);
            if memory::heap::init() {
                serial_println!("[OK] PMM + VMM + Heap (512 KB) prontos!");
            } else {
                serial_println!("[ERRO] Falha ao inicializar Heap.");
                hcf();
            }
        }
    } else {
        serial_println!("[ERRO] Limine nao forneceu Memmap/HHDM.");
        hcf();
    }

    // 4. Desliga PIC legado, inicializa PS/2 e sobe Local APIC + I/O APIC modernos!
    arch::pic::disable_legacy_pic_and_init_ps2();
    arch::apic::init();

    let mem_stats = memory::pmm::current_stats();

    // 5. Interface AeroLite + Console C:\>
    let Some(fb_resp) = FRAMEBUFFER_REQUEST.response() else { hcf(); };
    let Some(fb) = fb_resp.framebuffers().first() else { hcf(); };
    let Some(mut screen) = aero::Screen::from_limine(fb) else { hcf(); };

    screen.draw_desktop_frame(cpu.as_str(), mem_stats);

    let max_lines = screen.max_terminal_lines();
    let mut sh = shell::Shell::new(cpu.as_str(), screen.width, screen.height, max_lines);
    screen.draw_terminal(&sh.lines, &sh.input);

    let used_kb = mem_stats.map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
    screen.draw_taskbar_tray(0, used_kb);

    // 6. Liga interrupcoes!
    serial_println!("[OK] Interrupcoes APIC/IOAPIC ativas!");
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
