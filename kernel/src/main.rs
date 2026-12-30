#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]

extern crate alloc;

mod arch;
mod drivers;
mod fs;
mod gui;
mod memory;
mod net;
mod packages;
mod perf;
mod rng;
mod sched;
mod serial;
mod shell;
mod subsystems;

use alloc::{format, string::String};

pub const OS_VERSION: &str = env!("CARGO_PKG_VERSION");

static HOST_NAME: spin::Mutex<Option<String>> = spin::Mutex::new(None);

fn set_host_name(name: &str) {
    *HOST_NAME.lock() = Some(String::from(name));
}

static ENGLISH: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn set_language(english: bool) { ENGLISH.store(english, Ordering::Relaxed); }

fn locale() -> &'static str {
    if ENGLISH.load(Ordering::Relaxed) { "LANG=en_US.UTF-8" } else { "LANG=pt_BR.UTF-8" }
}

fn host_name() -> String {
    HOST_NAME.lock().clone().unwrap_or_else(|| String::from("yasmin-os"))
}
use core::panic::PanicInfo;
use limine::request::{FramebufferRequest, HhdmRequest, MemmapRequest, ModulesRequest};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
use x86_64::instructions::interrupts;

use crate::arch::smp::{RawMpRequest, RawRsdpRequest};
use crate::drivers::keyboard::KeyEvent;
use crate::gui::app_host::{self, AppEvent};
use crate::gui::desktop::{ClickAction, Desktop, ResizeEdge, WindowId, WindowRect};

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
static MODULE_REQUEST: ModulesRequest = ModulesRequest::new();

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

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

static PANIC_FB: AtomicU64 = AtomicU64::new(0);
static PANIC_W: AtomicUsize = AtomicUsize::new(0);
static PANIC_H: AtomicUsize = AtomicUsize::new(0);
static PANIC_PITCH: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kmain() -> ! {
    serial_println!("\n=== Yasmin OS {} (AMD64 Rust Kernel + Aero + Wayland + Win32) ===", OS_VERSION);

    let rev_ok = BASE_REVISION.is_supported()
        || BASE_REVISION.actual_revision().is_some_and(|r| r >= 4);
    if !rev_ok {
        hcf();
    }

    arch::init_cpu_tables();
    interrupts::int3();
    rng::init();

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

    sched::init();

    // 1. Le ACPI RSDP/XSDT/MADT e acorda todos os nucleos secundarios (SMP)!
    let rsdp_ptr = RSDP_REQUEST.response.load(core::sync::atomic::Ordering::Acquire);
    let rsdp_addr = if !rsdp_ptr.is_null() { unsafe { (*rsdp_ptr).address } } else { 0 };
    let acpi_info = arch::acpi::init(rsdp_addr, hhdm_offset);
    arch::smp::init(MP_REQUEST.response.load(core::sync::atomic::Ordering::Acquire));

    // 2. Hardware PCI + SATA AHCI + FAT32 C:\ + Modulos de Boot UEFI (para Instalador + RootFS ISO)
    let mut iso_rootfs_ext2: Option<&'static [u8]> = None;
    if let Some(mresp) = MODULE_REQUEST.response() {
        let mut boot_efi: Option<&'static [u8]> = None;
        let mut kern_bin: Option<&'static [u8]> = None;
        let mut lim_cfg: Option<&'static [u8]> = None;
        for f in mresp.modules() {
            let path = f.path();
            let slice: &'static [u8] = unsafe {
                let d = f.data();
                core::slice::from_raw_parts(d.as_ptr(), d.len())
            };
            if path.ends_with("/YASROOT.CFG") {
                fs::installer::register_boot_target(slice);
            } else if path.ends_with("BOOTX64.EFI") {
                boot_efi = Some(slice);
            } else if path.ends_with("YASMINA.ELF") {
                fs::installer::register_boot_slot(1);
                kern_bin = Some(slice);
            } else if path.ends_with("YASMINB.ELF") {
                fs::installer::register_boot_slot(2);
                kern_bin = Some(slice);
            } else if path.ends_with("yasmin-kernel") || path.ends_with("YASMIN.ELF") {
                kern_bin = Some(slice);
            } else if path.ends_with("limine.conf") {
                lim_cfg = Some(slice);
            } else if path.ends_with("rootfs.ext2") {
                iso_rootfs_ext2 = Some(slice);
            }
        }
        fs::installer::register_boot_modules(boot_efi, kern_bin, lim_cfg, iso_rootfs_ext2);
    }
    let pci_count = drivers::pci::scan_all();
    serial_println!("[PCI] {} dispositivos encontrados.", pci_count);
    let ahci_ok = drivers::ahci::init().is_some();
    let nvme_ok = drivers::nvme::init().is_some();
    if ahci_ok || nvme_ok {
        let _ = fs::fat32::init_drive_c();
        fs::acl::load();
        // Sonda particoes secundarias ext2 / exFAT e monta RootFS Linux em /rootfs!
        let parts = fs::partition::scan_disk();
        // Em Live Boot pela ISO com rootfs.ext2 embutido, prioriza o RootFS da ISO;
        // em boot instalado no disco (YASROOT.CFG presente), prioriza a particao EXT2 do disco!
        let mounted_ext2 = if fs::installer::boot_target().is_none() {
            iso_rootfs_ext2.is_some_and(fs::ext2::mount_from_memory)
                || fs::ext2::mount_from_partitions(&parts)
        } else {
            fs::ext2::mount_from_partitions(&parts)
                || iso_rootfs_ext2.is_some_and(fs::ext2::mount_from_memory)
        };
        let _ = mounted_ext2;
        for p in parts.iter().skip(2) {
            if let Some(vol) = fs::extra_fs::probe_exfat(p.first_lba) {
                fs::extra_fs::register_drive_d(vol);
                break;
            }
            if let Some(vol) = fs::extra_fs::probe_ext2(p.first_lba) {
                fs::extra_fs::register_drive_d(vol);
                break;
            }
        }
    } else if let Some(img) = iso_rootfs_ext2 {
        let _ = fs::ext2::mount_from_memory(img);
    }
    let _xhci_hids = drivers::xhci::init();
    let _ = drivers::audio::init();

    // 3. PS/2 + Local APIC + I/O APIC (usando endereco real lido da ACPI MADT!)
    arch::pic::disable_legacy_pic_and_init_ps2();
    arch::apic::init(acpi_info.ioapic_phys);

    let Some(fb_resp) = FRAMEBUFFER_REQUEST.response() else { hcf(); };
    let Some(fb) = fb_resp.framebuffers().first() else { hcf(); };
    PANIC_FB.store(fb.address() as u64, Ordering::Relaxed);
    PANIC_W.store(fb.width as usize, Ordering::Relaxed);
    PANIC_H.store(fb.height as usize, Ordering::Relaxed);
    PANIC_PITCH.store(fb.pitch as usize, Ordering::Relaxed);
    let Some(mut desktop) = Desktop::from_limine(fb, cpu.as_str()) else { hcf(); };

    drivers::mouse::set_bounds(desktop.width, desktop.height);

    let max_lines = desktop.console_max_lines();
    let mut sh = shell::Shell::new(cpu.as_str(), desktop.width, desktop.height, max_lines);

    desktop.show_boot();
    let boot_start = arch::idt::ticks();
    serial_println!("[BOOT] Yasmin OS");

    arch::pic::flush_ps2();
    arch::cpu_meter::init();
    interrupts::enable();

    // 4. Placa de Rede Intel e1000/e1000e ou VirtIO-Net + Pilha TCP/IP + DHCP automatico
    net::init();
    sh.run_autoexec();
    // A inicialização conta para o tempo mínimo. Aguarde apenas o restante.
    desktop.animate_boot(boot_start);
    if let Some(st) = net::status() {
        if st.dhcp_ok {
            desktop.show_toast(
                &format!("Yasmin OS {} Conectado", OS_VERSION),
                &format!("Rede IPv4: {}.{}.{}.{}", st.ip[0], st.ip[1], st.ip[2], st.ip[3]),
            );
        }
    }
    desktop.open_startup_apps(&sh);
    desktop.redraw_all(&sh);
    if desktop.screen_mode == gui::desktop::ScreenMode::LockScreen {
        desktop.play_login_sound();
    }
    perf::init();
    serial_println!("[OK] Desktop Multitarefa Yasmin OS {} pronto!", OS_VERSION);
    fs::installer::confirm_boot_slot();

    let mut writer_restart = None;
    let mut last_sec = 0u64;
    let mut last_anim_tick = 0u64;
    let mut last_tray_poll_tick = 0u64;
    let mut last_net_poll_tick = 0u64;
    let mut dragging: Option<(WindowId, usize, usize)> = None;
    let mut resizing: Option<(WindowId, ResizeEdge, usize, usize, WindowRect)> = None;

    loop {
        perf::inc_loop_iter();
        interrupts::without_interrupts(|| arch::pic::drain_pending_to_drivers());
        drivers::xhci::poll();

        // 1. Roteamento de Teclado (Atalhos Globais Aero + Console, Bloco de Notas ou Janela Ring 3)
        let mut dirty_console = false;
        let mut dirty_notepad = false;
        while let Some((ev,scan,mods)) = drivers::keyboard::pop_event() {
            if matches!(ev, KeyEvent::PerfDump) {
                perf::dump_and_reset(desktop.preview_cache_bytes(), desktop.width, desktop.height);
                continue;
            }
            if desktop.screensaver_active {
                desktop.dismiss_screensaver(&sh);
                continue;
            }
            if desktop.screen_mode != gui::desktop::ScreenMode::Desktop {
                let _ = desktop.handle_lock_key(ev,&sh) || desktop.handle_oobe_key(ev,&sh);
                continue;
            }
            if desktop.handle_app_picker_key(ev, &sh) {
                continue;
            }
            if desktop.handle_shell_switcher_key(ev, &sh) {
                continue;
            }
            if matches!(ev, KeyEvent::ShellSwitcher) {
                desktop.open_shell_switcher(&sh);
                continue;
            }
            if matches!(ev, KeyEvent::PerfHud) {
                desktop.toggle_perf_hud(&sh);
                continue;
            }
            if desktop.flip3d.is_some() {
                match ev {
                    KeyEvent::WinTab | KeyEvent::Tab | KeyEvent::Down => desktop.rotate_flip(false,&sh),
                    KeyEvent::Up => desktop.rotate_flip(true,&sh),
                    KeyEvent::Enter | KeyEvent::WinReleased => desktop.commit_flip3d(&sh),
                    KeyEvent::Escape | KeyEvent::WinKey => desktop.cancel_flip3d(&sh),
                    KeyEvent::WinL => desktop.lock_session(&sh),
                    _ => {}
                }
                continue;
            }
            if matches!(ev, KeyEvent::Escape) && desktop.dismiss_workspace_overview(&sh) {
                continue;
            }
            if !desktop.menu_open && (mods & 4 != 0 || (102..=111).contains(&scan))
                && !matches!(ev, KeyEvent::CtrlShiftEsc) && scan != 0 && scan < 128
                && let Some(slot) = desktop.active_app_slot()
                && gui::wayland::owns_slot(slot) {
                if let Some(pid) = app_host::push_event(slot, AppEvent::WaylandKey {code:scan,mods}) {
                    sched::wake_pid(pid);
                }
                continue;
            }
            if matches!(ev, KeyEvent::Char('\0')) { continue; }
            if desktop.handle_serenity_key(ev, &sh) || desktop.handle_extra_key(ev, &sh) || desktop.handle_dev_center_key(ev, &sh) || desktop.handle_puter_registry_key(ev, &sh) { continue; }
            if desktop.sidebar_key(ev,&sh) || desktop.handle_tray_popup_key(ev,&sh) || desktop.files_key(ev,&mut sh){continue;}
            if desktop.screen_mode == gui::desktop::ScreenMode::Desktop {
                match ev {
                    KeyEvent::History => { desktop.show_history(&sh); continue; }
                    KeyEvent::Snip => { desktop.start_snip(&sh); continue; }
                    KeyEvent::UndoDelete if desktop.top_visible_window() == Some(WindowId::Explorer) => { desktop.undo_trash(&sh); continue; }
                    _ => {}
                }
            }
            match ev {
                KeyEvent::AltTab => {
                    desktop.step_alt_tab(&sh);
                    continue;
                }
                KeyEvent::AltReleased => {
                    desktop.commit_alt_tab(&sh);
                    continue;
                }
                KeyEvent::WinTab => {
                    desktop.step_flip3d(&sh);
                    continue;
                }
                KeyEvent::WinL => {
                    desktop.lock_session(&sh);
                    continue;
                }
                KeyEvent::WinR => {
                    desktop.open_or_focus(WindowId::RunDialog, &sh);
                    continue;
                }
                KeyEvent::WinE => {
                    desktop.open_or_focus(WindowId::Explorer, &sh);
                    continue;
                }
                KeyEvent::WinD => {
                    desktop.toggle_show_desktop(&sh);
                    continue;
                }
                KeyEvent::WinX => {
                    desktop.open_power_user_menu(&sh);
                    continue;
                }
                KeyEvent::WinZ => {
                    if let Some(id) = desktop.top_visible_window() {
                        desktop.open_snap_layouts(id, &sh);
                    }
                    continue;
                }
                KeyEvent::TaskView => {
                    desktop.show_workspace_overview(&sh);
                    continue;
                }
                KeyEvent::EmojiPanel => {
                    desktop.show_productivity_panel(&sh);
                    continue;
                }
                KeyEvent::KeyboardLayoutMenu => {
                    desktop.show_keyboard_layout_menu(&sh);
                    continue;
                }
                KeyEvent::WidgetsMenu => {
                    desktop.show_widgets_menu(&sh);
                    continue;
                }
                KeyEvent::SystemMenu => {
                    if let Some(id) = desktop.top_visible_window() {
                        let r = desktop.rects[id.index()];
                        desktop.open_window_system_menu(id, r.x + 12, r.y + 24, &sh);
                    }
                    continue;
                }
                KeyEvent::CtrlShiftEsc => {
                    desktop.open_or_focus(WindowId::TaskManager, &sh);
                    continue;
                }
                KeyEvent::PrintScreen => {
                    desktop.save_screenshot_bmp(&sh);
                    continue;
                }
                KeyEvent::CtrlC => {
                    desktop.handle_clipboard_copy(&sh);
                    continue;
                }
                KeyEvent::CtrlV => {
                    desktop.handle_clipboard_paste(&mut sh);
                    continue;
                }
                KeyEvent::WinReleased => {
                    desktop.commit_flip3d(&sh);
                    continue;
                }
                KeyEvent::WinKey => {
                    desktop.cancel_alt_tab(&sh);
                    desktop.cancel_flip3d(&sh);
                    desktop.close_context_menu(&sh);
                    desktop.toggle_start(&sh);
                    continue;
                }
                KeyEvent::Escape => {
                    if desktop.cancel_snip(&sh) {continue;}
                    if desktop.dismiss_hyper_popups(&sh) {continue;}
                    if desktop.flip3d.is_some() {
                        desktop.cancel_flip3d(&sh);
                        continue;
                    }
                    if desktop.alt_tab.is_some() {
                        desktop.cancel_alt_tab(&sh);
                        continue;
                    }
                    if desktop.context_menu.is_some() {
                        desktop.close_context_menu(&sh);
                        continue;
                    }
                    if desktop.menu_open {
                        desktop.toggle_start(&sh);
                        continue;
                    }
                    if desktop.dismiss_tablet_power_menu(&sh) {
                        continue;
                    }
                }
                _ => {}
            }

            if desktop.menu_choice_key(ev,&mut sh) {continue;}
            if desktop.menu_open && desktop.screen_mode==gui::desktop::ScreenMode::Desktop {
                if let Some(act)=desktop.handle_start_menu_key(ev,&sh) {
                    if let ClickAction::RunApp{name,bytes,is_windows}=act {
                        let _=if is_windows{subsystems::windows::spawn_pe(&name,&bytes,false)}else{subsystems::linux::spawn_elf(&name,&bytes,false)};
                    }
                    continue;
                }
            }
            if let Some(act) = desktop.store_key(ev,&sh).or_else(||desktop.handle_assistant_key(ev, &sh)) {
                if let ClickAction::RunApp { name, bytes, is_windows } = act {
                    let _ = if is_windows {
                        subsystems::windows::spawn_pe(&name, &bytes, false)
                    } else {
                        subsystems::linux::spawn_elf(&name, &bytes, false)
                    };
                }
                continue;
            }
            if let Some(act) = desktop.handle_run_dialog_key(ev, &sh) {
                if let ClickAction::RunApp { name, bytes, is_windows } = act {
                    let _ = if is_windows {
                        subsystems::windows::spawn_pe(&name, &bytes, false)
                    } else {
                        subsystems::linux::spawn_elf(&name, &bytes, false)
                    };
                }
                continue;
            }
            if desktop.handle_lock_key(ev, &sh) || desktop.handle_oobe_key(ev, &sh) || desktop.handle_calc_key(ev, &sh) || desktop.handle_wordpad_key(ev, &sh) || desktop.handle_sticky_key(ev, &sh) {
                continue;
            }
            if desktop.handle_code_editor_key(ev, &mut sh).is_some() {
                continue;
            }
            if desktop.is_console_active() {
                if sh.handle_key(ev) { dirty_console = true; }
            } else if desktop.is_notepad_active() {
                if desktop.handle_notepad_key(ev) { dirty_notepad = true; }
            } else if let Some(slot) = desktop.active_app_slot() {
                // The PS/2 driver has already composed ABNT2 dead keys.
                if let KeyEvent::Char(ch) = ev
                    && !ch.is_ascii()
                    && let Some(i) = "áéíóúàãõâêôç".chars().position(|c| ch.to_lowercase().next() == Some(c))
                    && gui::wayland::owns_slot(slot) {
                    let code = [16,17,18,19,20,21,22,23,24,25,30,31][i];
                    let mods = 128 | ch.is_uppercase() as u8;
                    if let Some(pid) = app_host::push_event(slot,AppEvent::WaylandKey{code,mods}) {
                        sched::wake_pid(pid);
                    }
                    continue;
                }
                let ch = match ev {
                    KeyEvent::Char(c) if c.is_ascii() => c as u8,
                    KeyEvent::Enter => b'\r',
                    KeyEvent::Backspace => 8,
                    KeyEvent::Tab => b'\t',
                    KeyEvent::Escape => 27,
                    KeyEvent::Up => b'w',
                    KeyEvent::Down => b's',
                    _ => 0,
                };
                if ch != 0 {
                    if let Some(pid) = app_host::push_event(slot, AppEvent::KeyChar(ch)) {
                        sched::wake_pid(pid);
                    }
                }
            }
        }
        if dirty_console { desktop.redraw_console_only(&sh); }
        if dirty_notepad { desktop.redraw_notepad_only(&sh); }

        // 2. Roteamento de Mouse (Arraste, Redimensionamento Aero, Clique Direito e Cliques em Ring 3!)
        if let Some(ms) = drivers::mouse::poll_snapshot() {
            if desktop.screensaver_active && (ms.moved || ms.left_pressed || ms.right_pressed) {
                desktop.dismiss_screensaver(&sh);
            }
            if desktop.screen_mode == gui::desktop::ScreenMode::LockScreen {
                dragging = None;
                resizing = None;
                desktop.move_cursor(ms.x, ms.y, &sh);
                if ms.left_pressed {
                    desktop.handle_lock_click(ms.x, ms.y, &sh);
                }
            } else if desktop.flip3d.is_some() {
                dragging=None;
                resizing=None;
                if ms.right_pressed {desktop.cancel_flip3d(&sh);}
                else if ms.left_pressed {desktop.handle_flip3d_click(ms.x,ms.y,&sh);}
                else if ms.scroll!=0 {desktop.handle_scroll(ms.scroll,&sh);}
                desktop.move_cursor(ms.x, ms.y, &sh);
            } else if desktop.volume_drag(&ms,&sh) {
                desktop.move_cursor(ms.x, ms.y, &sh);
            } else if desktop.drag_theme_scrollbar(&ms, &sh) {
                desktop.move_cursor(ms.x, ms.y, &sh);
            } else if let Some(act) = desktop.tablet_scroll_drag(&ms, &sh) {
                match act {
                    ClickAction::RunApp { name, bytes, is_windows } => {
                        let _ = if is_windows {
                            subsystems::windows::spawn_pe(&name, &bytes, false)
                        } else {
                            subsystems::linux::spawn_elf(&name, &bytes, false)
                        };
                    }
                    ClickAction::Reboot => { desktop.play_exit_sound(); arch::acpi::reboot(); }
                    ClickAction::Shutdown => { desktop.play_exit_sound(); arch::pic::poweroff(); }
                    ClickAction::Suspend => {
                        if !arch::acpi::enter_sleep_s3() {
                            desktop.show_toast("Suspensão", "Este sistema não disponibiliza ACPI S3.");
                        }
                    }
                    _ => {}
                }
                desktop.move_cursor(ms.x, ms.y, &sh);
            } else if desktop.gallery_mouse(&ms,&sh) {
                desktop.move_cursor(ms.x, ms.y, &sh);
            } else if desktop.snip_mouse(&ms,&sh) {
                desktop.move_cursor(ms.x, ms.y, &sh);
            } else {
            if ms.left_pressed || ms.right_pressed {desktop.finish_note();}
            if ms.scroll != 0 {
                desktop.handle_scroll(ms.scroll, &sh);
            }
            if ms.left_released {
                if let Some((id, _, _)) = dragging.take() {
                    desktop.finish_drag_snap(id, &sh);
                }
                if let Some((WindowId::App(slot), ..)) = resizing.take() {
                    desktop.sync_app_size(slot);
                }
            }

            if ms.right_pressed {
                dragging = None;
                resizing = None;
                if let Some(ClickAction::RunApp { name, bytes, is_windows }) = desktop.handle_right_click(ms.x, ms.y, &mut sh) {
                    let spawn_res = if is_windows {
                        subsystems::windows::spawn_pe(&name, &bytes, false)
                    } else {
                        subsystems::linux::spawn_elf(&name, &bytes, false)
                    };
                    if let Err(e) = spawn_res {
                        desktop.notepad.load_file(&name, format!("Erro ao iniciar '{}': {}", name, e).as_bytes());
                        desktop.open_or_focus(WindowId::Notepad, &sh);
                    }
                }
            }

            if let Some((click_x,click_y))=desktop.route_aero_mouse(&ms,&sh) {
                if desktop.handle_app_picker_click(click_x, click_y, &sh) {
                    continue;
                }
                if desktop.handle_shell_switcher_click(click_x, click_y, &sh) {
                    continue;
                }
                match desktop.handle_left_click(click_x, click_y, &mut sh) {
                    ClickAction::StartDrag(id, ox, oy) => {
                        dragging = Some((id, ox, oy));
                    }
                    ClickAction::StartResize(id, edge, sx, sy, orig) => {
                        resizing = Some((id, edge, sx, sy, orig));
                    }
                    ClickAction::Reboot => { desktop.play_exit_sound(); arch::pic::reboot(); }
                    ClickAction::Shutdown => { desktop.play_exit_sound(); arch::pic::poweroff(); }
                    ClickAction::Suspend => {
                        if !arch::acpi::enter_sleep_s3() {
                            desktop.show_toast("Suspensão", "Este sistema não disponibiliza ACPI S3.");
                        }
                    }
                    ClickAction::RunApp { name, bytes, is_windows } => {
                        dragging = None;
                        resizing = None;
                        let spawn_res = if is_windows {
                            subsystems::windows::spawn_pe(&name, &bytes, false)
                        } else {
                            subsystems::linux::spawn_elf(&name, &bytes, false)
                        };
                        if let Err(e) = spawn_res {
                            desktop.notepad.load_file(&name, format!("Erro ao iniciar '{}': {}", name, e).as_bytes());
                            desktop.open_or_focus(WindowId::Notepad, &sh);
                        }
                    }
                    ClickAction::None => {}
                }
            }

            if let Some((id, ox, oy)) = dragging {
                if ms.left_down && ms.moved {
                    desktop.update_drag_snap(ms.x, ms.y);
                    desktop.move_window(id, ms.x.saturating_sub(ox), ms.y.saturating_sub(oy), &sh);
                }
            } else if let Some((id, edge, sx, sy, orig)) = resizing {
                if ms.left_down && ms.moved {
                    desktop.resize_window(id, edge, ms.x, ms.y, sx, sy, orig, &sh);
                }
            } else if ms.moved && !desktop.aero_drag_active() {
                if ms.left_down {
                    if let Some(slot) = desktop.active_app_slot() {
                        if let Some((cx, cy)) = desktop.app_client_hit(slot, ms.x, ms.y) {
                            if let Some(pid) = app_host::push_event(slot, AppEvent::MouseMove { x: cx, y: cy, left_down: true }) {
                                sched::wake_pid(pid);
                            }
                        }
                    }
                } else {
                    desktop.handle_hover(ms.x, ms.y, &sh);
                }
            }

            if ms.moved {
                desktop.move_cursor(ms.x, ms.y, &sh);
            }
            }
        }

        // 3. Executa fatias de escalonamento dos processos Ring 3 ativos!
        let mut ran_user = false;
        let has_user_procs = sched::has_active_user_procs();
        if has_user_procs {
            for _ in 0..4 {
                if sched::schedule_from_desktop() {
                    ran_user = true;
                } else {
                    break;
                }
            }
        }

        // 4. Sincroniza janelas Ring 3 (aberturas, fechamentos e frames dirty com Z-order Aero!)
        if app_host::needs_compositor_sync() {
            desktop.sync_app_windows(&sh);
        }

        // 5. Colhe processos finalizados (liberando 100% do CR3 isolado + exibindo MessageBox / stdout CLI!)
        let reaped = if sched::has_zombies() {
            sched::reap_zombies()
        } else {
            alloc::vec::Vec::new()
        };
        if !reaped.is_empty() {
            let mut console_updated = false;
            for r in reaped {
                let owner=desktop.take_job(r.pid,&mut sh);
                // soffice.bin returns 81 after setting up its extension registry.
                // Allow a single restart per launch, as the native launcher does.
                if r.name == "soffice.bin" {
                    let retried = writer_restart.take() == Some(r.pid);
                    if r.exit_code == 81 && !retried {
                        if let Ok(pid) = subsystems::linux::spawn_libreoffice(r.launched_from_shell) {
                            writer_restart = Some(pid);
                            if r.launched_from_shell { owner.jobs.push(pid); }
                            continue;
                        }
                    }
                }
                if r.exit_code != 0 {
                    if let Ok(ydir) = fs::fat32::directory("C:/YASMIN") {
                        let mut log = fs::fat32::find_entry(ydir, "APPS.LOG")
                            .and_then(|e| fs::fat32::read_complete(&e, 16 * 1024).ok())
                            .and_then(|b| String::from_utf8(b).ok())
                            .unwrap_or_default();
                        let snippet = r.output.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
                        let entry = format!("[PID {}] {} exit={} {}\n", r.pid, r.name, r.exit_code, snippet);
                        if log.len() + entry.len() > 14 * 1024 {
                            log.clear();
                        }
                        log.push_str(&entry);
                        let _ = fs::fat32::save_file_exact(ydir, "APPS.LOG", log.as_bytes());
                    }
                }
                if let Some(mb) = r.message_box {
                    desktop.dialog = Some(mb);
                    desktop.redraw_all(&sh);
                } else if r.launched_from_shell {
                    if !r.had_gui_window || !r.output.is_empty() || r.exit_code != 0 {
                        owner.push_line(&format!(
                            "[PID {}] '{}' finalizou (exit={}, {} pags livres)",
                            r.pid, r.name, r.exit_code, r.pages_freed
                        ));
                        for line in r.output.split('\n').filter(|l| !l.is_empty()).take(10) {
                            owner.push_line(line.trim_end_matches('\r'));
                        }
                        console_updated = true;
                    }
                } else if r.exit_code != 0 {
                    let mut detail = String::new();
                    for line in r.output.split('\n').filter(|l| !l.trim().is_empty()).take(4) {
                        if !detail.is_empty() {
                            detail.push('\n');
                        }
                        detail.push_str(line.trim_end_matches('\r'));
                    }
                    let text = if detail.is_empty() {
                        format!(
                            "O aplicativo '{}' (PID {}) encerrou com erro (codigo {}).",
                            r.name, r.pid, r.exit_code
                        )
                    } else {
                        format!(
                            "O aplicativo '{}' (PID {}) encerrou com codigo {}:\n{}",
                            r.name, r.pid, r.exit_code, detail
                        )
                    };
                    desktop.dialog = Some(subsystems::windows::WinMessageBox {
                        title: format!("Erro em {}", r.name),
                        text,
                        flags: 0x10,
                    });
                    desktop.redraw_all(&sh);
                } else if !r.had_gui_window {
                    let rep = match r.kind {
                        sched::ProcKind::WindowsPe => subsystems::windows::format_reaped_report(&r),
                        _ => subsystems::linux::format_reaped_report(&r),
                    };
                    desktop.notepad.load_file(&format!("{} (PID {})", r.name, r.pid), rep.as_bytes());
                    desktop.open_or_focus(WindowId::Notepad, &sh);
                }
            }
            if console_updated {
                if desktop.is_console_active() {
                    desktop.redraw_console_only(&sh);
                } else {
                    desktop.redraw_all(&sh);
                }
            }
        }

        // 6. Atualiza animacoes suaves DWM, relogio RTC, CPU (%) e rede em background agrupados por prazo!
        let now_ticks = arch::idt::ticks();
        if desktop.screensaver_active || desktop.has_active_animations() {
            let frame_ticks = match desktop.power_mode { 0 => 4, 2 => 1, _ => 2 };
            if now_ticks.saturating_sub(last_anim_tick) >= frame_ticks {
                last_anim_tick = now_ticks;
                if desktop.screensaver_active {
                    desktop.redraw_all(&sh);
                } else {
                    desktop.tick_animations(&sh);
                }
            }
        }
        let tray_interval = if desktop.tray_poll_urgent() { 5 } else { 100 };
        if now_ticks.saturating_sub(last_tray_poll_tick) >= tray_interval {
            last_tray_poll_tick = now_ticks;
            desktop.poll_tray(&sh);
        }
        if desktop.has_pending_notifications() {
            desktop.tick_notifications(&sh);
        }
        if app_host::has_picker_request() {
            desktop.poll_picker(&sh);
        }
        if desktop.copy_active() {
            desktop.copy_step(&sh);
        }
        let net_interval = if has_user_procs || desktop.tray_poll_urgent() { 1 } else { 5 };
        if now_ticks.saturating_sub(last_net_poll_tick) >= net_interval {
            last_net_poll_tick = now_ticks;
            net::poll_background();
        }
        let now_sec = arch::idt::uptime_seconds();
        if now_sec != last_sec {
            last_sec = now_sec;
            drivers::audio::reclaim_login_sound();
            desktop.tick_lock_clock(&sh);
            desktop.tick_visual_settings(now_sec,&sh);
            arch::cpu_meter::sample_percent();
            desktop.tick_floating_gadgets(&sh);
            let kb = memory::pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
            desktop.draw_taskbar_tray(now_sec, kb);
            desktop.tick_clock_app(&sh);
            desktop.flush_draft();
            desktop.sample_process_cpu(&sh);
        }

        // Persist any deferred Ring 3 crash dump safely outside exception handlers.
        sched::flush_pending_crash_dump();

        // 7. Economia real de energia (Tickless + HLT) apenas quando nao ha eventos nem tarefas Prontas!
        if !ran_user && !sched::has_runnable_tasks() && !desktop.copy_active() && !app_host::needs_compositor_sync() && !sched::has_zombies() {
            interrupts::disable();
            if drivers::keyboard::has_event()
                || drivers::mouse::has_event()
                || app_host::needs_compositor_sync()
                || sched::has_zombies()
                || sched::has_runnable_tasks()
                || arch::idt::uptime_seconds() != last_sec
            {
                interrupts::enable();
            } else {
                perf::inc_hlt_entry();
                arch::apic::enter_tickless_idle(100);
                let t0 = arch::cpu_meter::rdtsc();
                interrupts::enable_and_hlt();
                let t1 = arch::cpu_meter::rdtsc();
                arch::apic::exit_tickless_idle();
                let delta = t1.saturating_sub(t0);
                arch::cpu_meter::add_idle_cycles(delta);
                perf::add_idle_cycles(delta);
            }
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
    if !drivers::ahci::is_busy() {
        struct StackBuf {
            buf: [u8; 512],
            len: usize,
        }
        impl core::fmt::Write for StackBuf {
            fn write_str(&mut self, s: &str) -> core::fmt::Result {
                let take = s.len().min(self.buf.len().saturating_sub(self.len));
                self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
                self.len += take;
                Ok(())
            }
        }
        use core::fmt::Write;
        let mut msg = StackBuf { buf: [0; 512], len: 0 };
        let _ = writeln!(msg, "[KERNEL PANIC] {}", info);
        if let Ok(ydir) = fs::fat32::directory("C:/YASMIN") {
            let _ = fs::fat32::save_file_exact(ydir, "CRASH.LOG", &msg.buf[..msg.len]);
        }
    }
    let fb = PANIC_FB.load(Ordering::Relaxed);
    let w = PANIC_W.load(Ordering::Relaxed);
    let h = PANIC_H.load(Ordering::Relaxed);
    let pitch = PANIC_PITCH.load(Ordering::Relaxed);
    if fb != 0 && w > 0 && h > 0 && pitch >= w * 4 {
        // Tela de Diagnostico Yasmin BSOD (Roxo/Azul Profundo + Faixa de Alerta)
        for y in 0..h {
            let row = (fb as *mut u8).wrapping_add(y * pitch) as *mut u32;
            let col: u32 = if y >= 60 && y < 120 {
                0x002B_1B58
            } else if y == 120 || y == 121 {
                0x00E8_5D9E
            } else {
                0x0016_0D2E
            };
            for x in 0..w {
                unsafe { row.add(x).write_volatile(col); }
            }
        }
    }
    hcf();
}
