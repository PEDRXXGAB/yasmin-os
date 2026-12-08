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
mod subsystems;

use alloc::format;
use core::panic::PanicInfo;
use limine::request::{FramebufferRequest, HhdmRequest, MemmapRequest};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
use x86_64::instructions::interrupts;

use crate::arch::smp::{RawMpRequest, RawRsdpRequest};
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
#[unsafe(link_section = ".requests")]
static RSDP_REQUEST: RawRsdpRequest = RawRsdpRequest {
    id: [0xc7b1dd30df4c8b88, 0x0a82e883a194f07b, 0xc5e77b6b397e7b43, 0x27637845accdcf3c],
    revision: 0,
    response: core::sync::atomic::AtomicPtr::new(core::ptr::null_mut()),
};

#[used]
#[unsafe(link_section = ".requests")]
static MP_REQUEST: RawMpRequest = RawMpRequest {
    id: [0xc7b1dd30df4c8b88, 0x0a82e883a194f07b, 0x95a67b819a1b857e, 0xa0b61b723b6a73e0],
    revision: 0,
    response: core::sync::atomic::AtomicPtr::new(core::ptr::null_mut()),
    flags: 0,
};

#[used]
#[unsafe(link_section = ".requests_end_marker")]
static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kmain() -> ! {
    serial_println!("\n=== Yasmin OS v0.9 (ACPI + SMP Multi-Core + Win32 & Linux GUI) ===");

    let rev_ok = BASE_REVISION.is_supported()
        || BASE_REVISION.actual_revision().is_some_and(|r| r >= 4);
    if !rev_ok {
        hcf();
    }

    arch::init_cpu_tables();
    interrupts::int3();

    let cpu = arch::cpuid::CpuBrand::detect();
    serial_println!("[CPU] {}", cpu.as_str());

    let hhdm_offset: u64;
    if let (Some(mm), Some(hhdm)) = (MEMMAP_REQUEST.response(), HHDM_REQUEST.response()) {
        hhdm_offset = hhdm.offset;
        if memory::pmm::init(mm, hhdm_offset).is_some() {
            memory::vmm::init(hhdm_offset);
            if !memory::heap::init() {
                hcf();
            }
        }
    } else {
        hcf();
    }

    // 1. Le ACPI RSDP/XSDT/MADT e acorda todos os nucleos secundarios (SMP)!
    let rsdp_ptr = RSDP_REQUEST.response.load(core::sync::atomic::Ordering::Acquire);
    let rsdp_addr = if !rsdp_ptr.is_null() { unsafe { (*rsdp_ptr).address } } else { 0 };
    let acpi_info = arch::acpi::init(rsdp_addr, hhdm_offset);
    arch::smp::init(MP_REQUEST.response.load(core::sync::atomic::Ordering::Acquire));

    // 2. Hardware PCI + SATA AHCI + FAT32 C:\
    let pci_count = drivers::pci::scan_all();
    serial_println!("[PCI] {} dispositivos encontrados.", pci_count);
    if drivers::ahci::init().is_some() {
        let _ = fs::fat32::init_drive_c();
    }

    // 3. PS/2 + Local APIC + I/O APIC (usando endereco real lido da ACPI MADT!)
    arch::pic::disable_legacy_pic_and_init_ps2();
    arch::apic::init(acpi_info.ioapic_phys);

    let Some(fb_resp) = FRAMEBUFFER_REQUEST.response() else { hcf(); };
    let Some(fb) = fb_resp.framebuffers().first() else { hcf(); };
    let Some(mut desktop) = Desktop::from_limine(fb, cpu.as_str()) else { hcf(); };

    drivers::mouse::set_bounds(desktop.width, desktop.height);

    let max_lines = desktop.console_max_lines();
    let mut sh = shell::Shell::new(cpu.as_str(), desktop.width, desktop.height, max_lines);

    desktop.redraw_all(&sh);
    serial_println!("[OK] Desktop Yasmin OS v0.9 pronto!");

    arch::pic::flush_ps2();
    arch::cpu_meter::init();
    interrupts::enable();

    let mut last_sec = 0u64;
    let mut dragging: Option<(WindowId, usize, usize)> = None;

    loop {
        interrupts::without_interrupts(|| arch::pic::drain_pending_to_drivers());

        let mut dirty_console = false;
        let mut dirty_notepad = false;
        while let Some(ev) = drivers::keyboard::pop_event() {
            if desktop.is_console_active() {
                if sh.handle_key(ev) { dirty_console = true; }
            } else if desktop.is_notepad_active() {
                if desktop.handle_notepad_key(ev) { dirty_notepad = true; }
            }
        }
        if dirty_console { desktop.redraw_console_only(&sh); }
        if dirty_notepad { desktop.redraw_notepad_only(); }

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
                    ClickAction::RunApp { name, bytes, is_windows } => {
                        dragging = None;
                        gui::app_host::mount_host(desktop, sh);
                        if is_windows {
                            let exec_res = subsystems::windows::run_pe(&name, &bytes);
                            let (mut d, s) = gui::app_host::unmount_host();
                            d.close_window(WindowId::AppWindow, &s);
                            match exec_res {
                                Ok(res) => {
                                    if let Some(mb) = res.message_box {
                                        d.dialog = Some(mb);
                                        d.redraw_all(&s);
                                    } else if !res.used_gui_window {
                                        let rep = subsystems::windows::format_exec_report(&name, &res);
                                        d.notepad.load_file(&format!("{} (Windows Ring 3)", name), rep.as_bytes());
                                        d.open_or_focus(WindowId::Notepad, &s);
                                    }
                                }
                                Err(e) => {
                                    d.notepad.load_file(&name, format!("Erro PE64: {}", e).as_bytes());
                                    d.open_or_focus(WindowId::Notepad, &s);
                                }
                            }
                            desktop = d;
                            sh = s;
                        } else {
                            let exec_res = subsystems::linux::run_elf(&name, &bytes);
                            let (mut d, s) = gui::app_host::unmount_host();
                            d.close_window(WindowId::AppWindow, &s);
                            match exec_res {
                                Ok(res) => {
                                    if !res.used_gui_window {
                                        let rep = subsystems::linux::format_exec_report(&name, &res);
                                        d.notepad.load_file(&format!("{} (Linux Ring 3)", name), rep.as_bytes());
                                        d.open_or_focus(WindowId::Notepad, &s);
                                    }
                                }
                                Err(e) => {
                                    d.notepad.load_file(&name, format!("Erro ELF64: {}", e).as_bytes());
                                    d.open_or_focus(WindowId::Notepad, &s);
                                }
                            }
                            desktop = d;
                            sh = s;
                        }
                        last_sec = arch::idt::uptime_seconds();
                    }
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

        // Atualiza relogio RTC + Medidor real de CPU (%) 1 vez por segundo!
        let now_sec = arch::idt::uptime_seconds();
        if now_sec != last_sec {
            last_sec = now_sec;
            arch::cpu_meter::sample_percent();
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
            let t0 = arch::cpu_meter::rdtsc();
            interrupts::enable_and_hlt();
            let t1 = arch::cpu_meter::rdtsc();
            arch::cpu_meter::add_idle_cycles(t1.saturating_sub(t0));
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
