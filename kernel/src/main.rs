#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

mod aero;
mod arch;
mod drivers;
mod fs;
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
    serial_println!("\n=== Yasmin OS v0.3B (AeroLite + AHCI SATA + FAT32 C:\\) ===");

    let rev_ok = BASE_REVISION.is_supported()
        || BASE_REVISION.actual_revision().is_some_and(|r| r >= 4);
    if !rev_ok {
        hcf();
    }

    arch::init_cpu_tables();
    interrupts::int3();

    let cpu = arch::cpuid::CpuBrand::detect();
    serial_println!("[CPU] {}", cpu.as_str());

    if let (Some(mm), Some(hhdm)) = (MEMMAP_REQUEST.response(), HHDM_REQUEST.response()) {
        if memory::pmm::init(mm, hhdm.offset).is_some() {
            memory::vmm::init(hhdm.offset);
            if !memory::heap::init() {
                hcf();
            }
        }
    } else {
        hcf();
    }

    // 1. Escaneia PCI, inicializa driver SATA AHCI e monta particao FAT32 em C:\
    let pci_count = drivers::pci::scan_all();
    serial_println!("[PCI] {} dispositivos encontrados.", pci_count);
    if drivers::ahci::init().is_some() {
        let _ = fs::fat32::init_drive_c();
    }

    // 2. Teclado/Mouse PS/2 + Local APIC / I/O APIC
    arch::pic::disable_legacy_pic_and_init_ps2();
    arch::apic::init();

    let mem_stats = memory::pmm::current_stats();
    let Some(fb_resp) = FRAMEBUFFER_REQUEST.response() else { hcf(); };
    let Some(fb) = fb_resp.framebuffers().first() else { hcf(); };
    let Some(mut screen) = aero::Screen::from_limine(fb) else { hcf(); };

    drivers::mouse::set_bounds(screen.width, screen.height);

    let max_lines = screen.max_terminal_lines();
    let mut sh = shell::Shell::new(cpu.as_str(), screen.width, screen.height, max_lines);

    let pfx = sh.prompt_prefix();
    screen.draw_desktop_frame(cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
    let used_kb = mem_stats.map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
    screen.draw_taskbar_tray(0, used_kb);

    arch::pic::flush_ps2();
    interrupts::enable();

    let mut last_sec = 0u64;
    let mut dragging = false;
    let mut drag_off_x = 0usize;
    let mut drag_off_y = 0usize;

    loop {
        interrupts::without_interrupts(|| arch::pic::drain_pending_to_drivers());

        // 1. Teclado
        let mut dirty_term = false;
        while let Some(ev) = drivers::keyboard::pop_event() {
            if !screen.win_visible {
                let pfx = sh.prompt_prefix();
                screen.set_window_visible(true, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
            }
            if sh.handle_key(ev) {
                dirty_term = true;
            }
        }
        if dirty_term {
            let pfx = sh.prompt_prefix();
            screen.draw_terminal(&sh.lines, &pfx, &sh.input);
        }

        // 2. Mouse
        if let Some(ms) = drivers::mouse::poll_snapshot() {
            if ms.left_released {
                dragging = false;
            }

            if ms.left_pressed {
                let pfx = sh.prompt_prefix();
                if screen.hit_orb(ms.x, ms.y) {
                    let next_open = !screen.menu_open;
                    screen.set_start_menu(next_open, None, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
                } else if let Some(item) = screen.hit_start_menu_item(ms.x, ms.y) {
                    screen.set_start_menu(false, None, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
                    match item {
                        0 => {
                            let pfx = sh.prompt_prefix();
                            screen.set_window_visible(true, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
                        }
                        1 => {
                            sh.run_command("PCI");
                            let pfx = sh.prompt_prefix();
                            screen.set_window_visible(true, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
                            screen.draw_terminal(&sh.lines, &pfx, &sh.input);
                        }
                        2 => {
                            sh.run_command("MEM");
                            let pfx = sh.prompt_prefix();
                            screen.set_window_visible(true, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
                            screen.draw_terminal(&sh.lines, &pfx, &sh.input);
                        }
                        3 => arch::pic::reboot(),
                        _ => {}
                    }
                } else {
                    if screen.menu_open && !screen.in_start_menu(ms.x, ms.y) {
                        screen.set_start_menu(false, None, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
                    }
                    if screen.hit_close_button(ms.x, ms.y) {
                        screen.set_window_visible(false, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
                    } else if screen.hit_title_bar(ms.x, ms.y) {
                        dragging = true;
                        drag_off_x = ms.x.saturating_sub(screen.win_x);
                        drag_off_y = ms.y.saturating_sub(screen.win_y);
                    }
                }
            }

            if dragging && ms.left_down && ms.moved {
                let pfx = sh.prompt_prefix();
                let nx = ms.x.saturating_sub(drag_off_x);
                let ny = ms.y.saturating_sub(drag_off_y);
                screen.move_window(nx, ny, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
            } else if screen.menu_open && ms.moved {
                let pfx = sh.prompt_prefix();
                let hover = screen.hit_start_menu_item(ms.x, ms.y);
                screen.set_start_menu(true, hover, cpu.as_str(), mem_stats, &sh.lines, &pfx, &sh.input);
            }

            if ms.moved {
                screen.move_cursor(ms.x, ms.y);
            }
        }

        // 3. Relogio + RAM na barra de tarefas
        let now_sec = arch::idt::uptime_seconds();
        if now_sec != last_sec {
            last_sec = now_sec;
            let kb = memory::pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
            screen.draw_taskbar_tray(now_sec, kb);
        }

        interrupts::disable();
        if drivers::keyboard::has_event()
            || drivers::mouse::has_event()
            || arch::idt::uptime_seconds() != last_sec
        {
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
