use spin::Mutex;
use x86_64::instructions::interrupts;

use crate::arch::{cpu_meter, idt, pic};
use crate::drivers::{keyboard::{self, KeyEvent}, mouse};
use crate::gui::desktop::{Desktop, WindowId};
use crate::memory::pmm;
use crate::shell::Shell;

#[derive(Clone, Copy)]
pub enum AppEvent {
    Quit,
    MouseDown { x: u16, y: u16 },
    MouseMove { x: u16, y: u16, left_down: bool },
    KeyChar(u8),
}

struct HostBox {
    desktop: Desktop,
    shell: Shell,
    dragging: Option<(usize, usize)>,
    last_sec: u64,
}

unsafe impl Send for HostBox {}

static APP_HOST: Mutex<Option<HostBox>> = Mutex::new(None);

pub fn mount_host(desktop: Desktop, shell: Shell) {
    *APP_HOST.lock() = Some(HostBox {
        desktop,
        shell,
        dragging: None,
        last_sec: idt::uptime_seconds(),
    });
}

pub fn unmount_host() -> (Desktop, Shell) {
    let h = APP_HOST.lock().take().expect("APP_HOST vazio!");
    (h.desktop, h.shell)
}

pub fn open_window(title: &str, w: usize, h: usize) -> bool {
    let mut guard = APP_HOST.lock();
    let Some(host) = guard.as_mut() else { return false; };
    host.desktop.open_app_window(title, w, h, &host.shell);
    true
}

pub fn fill_rect(x: i32, y: i32, w: i32, h: i32, rgb: u32) {
    if let Some(host) = APP_HOST.lock().as_mut() {
        host.desktop.app_fill_rect(x, y, w, h, rgb);
    }
}

pub fn put_pixel(x: i32, y: i32, rgb: u32) {
    if let Some(host) = APP_HOST.lock().as_mut() {
        host.desktop.app_put_pixel(x, y, rgb);
    }
}

pub fn draw_text(x: i32, y: i32, text: &str, px: u16, rgb: u32) {
    if let Some(host) = APP_HOST.lock().as_mut() {
        host.desktop.app_draw_text(x, y, text, px, rgb);
    }
}

pub fn present() {
    if let Some(host) = APP_HOST.lock().as_mut() {
        host.desktop.present_app_canvas();
    }
}

/// Loop de eventos estilo Win32 GetMessageA: mantem cursor, arraste da janela Aero e relogio vivos!
pub fn pump_event() -> AppEvent {
    interrupts::enable();

    loop {
        interrupts::without_interrupts(|| pic::drain_pending_to_drivers());

        // 1. Teclado
        if let Some(ev) = keyboard::pop_event() {
            let ch = match ev {
                KeyEvent::Char(c) if c.is_ascii() => c as u8,
                KeyEvent::Enter => b'\r',
                KeyEvent::Backspace => 8,
                _ => 0,
            };
            if ch != 0 {
                interrupts::disable();
                return AppEvent::KeyChar(ch);
            }
        }

        // 2. Mouse (Arraste da janela Aero + botao [ X ] + cliques/desenho dentro do canvas!)
        if let Some(ms) = mouse::poll_snapshot() {
            let mut result: Option<AppEvent> = None;

            if let Some(host) = APP_HOST.lock().as_mut() {
                if ms.left_released {
                    host.dragging = None;
                }

                if ms.left_pressed {
                    if host.desktop.app_hit_close(ms.x, ms.y) {
                        result = Some(AppEvent::Quit);
                    } else if let Some((ox, oy)) = host.desktop.app_hit_title(ms.x, ms.y) {
                        host.dragging = Some((ox, oy));
                    } else if let Some((cx, cy)) = host.desktop.app_hit_client(ms.x, ms.y) {
                        result = Some(AppEvent::MouseDown { x: cx, y: cy });
                    }
                } else if let Some((ox, oy)) = host.dragging {
                    if ms.left_down && ms.moved {
                        host.desktop.move_window(
                            WindowId::AppWindow,
                            ms.x.saturating_sub(ox),
                            ms.y.saturating_sub(oy),
                            &host.shell,
                        );
                    }
                } else if ms.moved && ms.left_down {
                    if let Some((cx, cy)) = host.desktop.app_hit_client(ms.x, ms.y) {
                        result = Some(AppEvent::MouseMove { x: cx, y: cy, left_down: true });
                    }
                }

                if ms.moved {
                    host.desktop.move_cursor(ms.x, ms.y);
                }
            }

            if let Some(ev) = result {
                interrupts::disable();
                return ev;
            }
        }

        // 3. Relogio real na barra e Sidebar continua rodando ao vivo!
        let now_sec = idt::uptime_seconds();
        if let Some(host) = APP_HOST.lock().as_mut() {
            if now_sec != host.last_sec {
                host.last_sec = now_sec;
                let kb = pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
                cpu_meter::sample_percent();
                cpu_meter::sample_percent();
                host.desktop.draw_taskbar_tray(now_sec, kb);
            }
        }

        interrupts::disable();
        if keyboard::has_event() || mouse::has_event() || idt::uptime_seconds() != now_sec {
            interrupts::enable();
        } else {
            let t0 = cpu_meter::rdtsc();
            let t0 = cpu_meter::rdtsc();
            interrupts::enable_and_hlt();
            cpu_meter::add_idle_cycles(cpu_meter::rdtsc().saturating_sub(t0));
            cpu_meter::add_idle_cycles(cpu_meter::rdtsc().saturating_sub(t0));
        }
    }
}
