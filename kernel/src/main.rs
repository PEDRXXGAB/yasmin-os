#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

mod arch;
mod drivers;
mod fs;
mod gui;
mod memory;
mod serial;
mod shell;

use core::panic::PanicInfo;
use limine::request::{FramebufferRequest, HhdmRequest, MemmapRequest};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
use x86_64::instructions::interrupts;

use crate::gui::desktop::{ClickAction, Desktop, WindowId};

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
    serial_println!("\n=== Yasmin OS v0.4 (Desktop Grafico AeroLite Vista) ===");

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

    // Hardware PCI + SATA AHCI + FAT32 C:\
    let pci_count = drivers::pci::scan_all();
    serial_println!("[PCI] {} dispositivos encontrados.", pci_count);
    if drivers::ahci::init().is_some() {
        let _ = fs::fat32::init_drive_c();
    }

    // Teclado/Mouse PS/2 + Local APIC / I/O APIC
    arch::pic::disable_legacy_pic_and_init_ps2();
    arch::apic::init();

    // Desktop Grafico AeroLite (Window Manager)
    let Some(fb_resp) = FRAMEBUFFER_REQUEST.response() else { hcf(); };
    let Some(fb) = fb_resp.framebuffers().first() else { hcf(); };
    let Some(mut desktop) = Desktop::from_limine(fb, cpu.as_str()) else { hcf(); };

    drivers::mouse::set_bounds(desktop.width, desktop.height);

    let max_lines = desktop.console_max_lines();
    let mut sh = shell::Shell::new(cpu.as_str(), desktop.width, desktop.height, max_lines);

    desktop.redraw_all(&sh);
    serial_println!("[OK] Desktop Grafico Yasmin OS v0.4 iniciado!");

    arch::pic::flush_ps2();
    interrupts::enable();

    let mut last_sec = 0u64;
    let mut dragging: Option<(WindowId, usize, usize)> = None;

    loop {
        interrupts::without_interrupts(|| arch::pic::drain_pending_to_drivers());

        // 1. Teclado (quando o Console esta ativo na frente)
        let mut dirty_console = false;
        while let Some(ev) = drivers::keyboard::pop_event() {
            if desktop.is_console_active() {
                if sh.handle_key(ev) {
                    dirty_console = true;
                }
            }
        }
        if dirty_console {
            desktop.redraw_console_only(&sh);
        }

        // 2. Mouse (Desktop, Icones, Explorador C:\, Multiplas Janelas, Barra de Tarefas, Menu Orb)
        if let Some(ms) = drivers::mouse::poll_snapshot() {
            if ms.left_released {
                dragging = None;
            }

            if ms.left_pressed {
                match desktop.handle_left_click(ms.x, ms.y, &mut sh) {
                    ClickAction::StartDrag(id, ox, oy) => {
                        dragging = Some((id, ox, oy));
                    }
                    ClickAction::Reboot => arch::pic::reboot(),
                    ClickAction::None => {}
                }
            }

            if let Some((id, ox, oy)) = dragging {
                if ms.left_down && ms.moved {
                    desktop.move_window(id, ms.x.saturating_sub(ox), ms.y.saturating_sub(oy), &sh);
                }
            } else if ms.moved {
                desktop.handle_hover(ms.x, ms.y);
            }

            if ms.moved {
                desktop.move_cursor(ms.x, ms.y);
            }
        }

        // 3. Relogio e monitor de RAM (1x/s via Dirty Rectangle)
        let now_sec = arch::idt::uptime_seconds();
        if now_sec != last_sec {
            last_sec = now_sec;
            let kb = memory::pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
            desktop.draw_taskbar_tray(now_sec, kb);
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
