use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use super::{Desktop, WindowId, WindowRect};
use crate::arch::idt;
use crate::drivers::{keyboard::KeyEvent, rtc};
use crate::fs::fat32;
use crate::gui::{gfx, qoi};
use crate::serial::StackStr;
use crate::shell::Shell;
use crate::subsystems::windows::WinMessageBox;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScreenMode {
    Desktop,
    LockScreen,
    Oobe,
}

const COVER_SLIDE_TICKS: u64 = 28;
const WELCOME_TICKS: u64 = 500;
const CARD_WIDTH: usize = 490;
const CARD_HEIGHT: usize = 218;
const FORM_X: usize = 156;
const FORM_Y: usize = 91;
const PASSWORD_WIDTH: usize = 214;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LockStage {
    Cover,
    Sliding(u64),
    Credentials,
    Welcome(u64),
}

impl LockStage {
    pub(super) fn is_animated(self) -> bool {
        matches!(self, Self::Sliding(_) | Self::Welcome(_))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SnapZone {
    Left,
    Right,
    Top,
}

#[derive(Clone)]
pub struct InstalledApp {
    pub name: String,
    pub exe_name: String,
}

impl Desktop {
    // ---- AERO SNAP (ARRASTAR PARA ESQUERDA, DIREITA OU TOPO) ----

    pub fn update_drag_snap(&mut self, mx: usize, my: usize) {
        let work_w = self.width.saturating_sub(self.sidebar_w);
        let new_zone = if my <= 6 {
            Some(SnapZone::Top)
        } else if mx <= 8 {
            Some(SnapZone::Left)
        } else if mx >= work_w.saturating_sub(8) {
            Some(SnapZone::Right)
        } else {
            None
        };
        if new_zone != self.snap_preview {
            self.snap_preview = new_zone;
        }
    }

    pub fn finish_drag_snap(&mut self, id: WindowId, sh: &Shell) {
        let Some(zone) = self.snap_preview.take() else { return; };
        let idx = id.index();
        if !self.maximized[idx] {
            self.saved_rects[idx] = self.rects[idx];
        }
        let work_w = self.width.saturating_sub(self.sidebar_w);
        match zone {
            SnapZone::Top => {
                self.rects[idx] = WindowRect {
                    x: 0,
                    y: 0,
                    w: self.width,
                    h: self.bar_y,
                };
                self.maximized[idx] = true;
            }
            SnapZone::Left => {
                self.maximized[idx] = false;
                self.rects[idx] = WindowRect {
                    x: 4,
                    y: 4,
                    w: (work_w / 2).saturating_sub(6),
                    h: self.bar_y.saturating_sub(8),
                };
            }
            SnapZone::Right => {
                self.maximized[idx] = false;
                let half = work_w / 2;
                self.rects[idx] = WindowRect {
                    x: half + 2,
                    y: 4,
                    w: work_w.saturating_sub(half + 6),
                    h: self.bar_y.saturating_sub(8),
                };
            }
        }
        self.redraw_all(sh);
    }

    pub(super) fn draw_snap_preview(&mut self) {
        let Some(zone) = self.snap_preview else { return; };
        let work_w = self.width.saturating_sub(self.sidebar_w);
        let (x, y, w, h): (usize, usize, usize, usize) = match zone {
            SnapZone::Top => (4, 4, work_w.saturating_sub(8), self.bar_y.saturating_sub(8)),
            SnapZone::Left => (4, 4, (work_w / 2).saturating_sub(6), self.bar_y.saturating_sub(8)),
            SnapZone::Right => {
                let half = work_w / 2;
                (half + 2, 4, work_w.saturating_sub(half + 6), self.bar_y.saturating_sub(8))
            }
        };
        // Brilho externo ciano + preenchimento translúcido estilo Aero Snap
        self.fill_rect_alpha(x.saturating_sub(2), y.saturating_sub(2), w + 4, h + 4, (96, 206, 255), 55);
        self.fill_rect_alpha(x, y, w, h, (164, 218, 255), 74);
        self.fill_rect_alpha(x, y, w, 2, (245, 252, 255), 224);
        self.fill_rect_alpha(x, y + h.saturating_sub(2), w, 2, (245, 252, 255), 224);
        self.fill_rect_alpha(x, y, 2, h, (245, 252, 255), 224);
        self.fill_rect_alpha(x + w.saturating_sub(2), y, 2, h, (245, 252, 255), 224);
    }

    // ---- TELA DE LOGIN E BLOQUEIO (WIN+L) ----

    pub(super) fn menu_apps(&self) -> Vec<InstalledApp> {
        let mut apps = self.installed_apps.clone();
        if let Ok(mask) = crate::packages::installed() {
            for (i, (id, file, _)) in crate::packages::CATALOG.iter().enumerate() {
                if mask & (1 << i) != 0
                    && !apps.iter().any(|a| a.exe_name.eq_ignore_ascii_case(file))
                {
                    apps.push(InstalledApp {
                        name: String::from(*id),
                        exe_name: String::from(*file),
                    });
                }
            }
        }
        apps
    }
    pub fn lock_session(&mut self, sh: &Shell) {
        self.save_theme_to_disk();
        self.aero=super::aero::Aero::default();
        self.cancel_picker();
        self.flush_draft();
        self.draft_checked = false;
        self.snipping = false;
        crate::gui::clipboard::clear();
        self.menu_open = false;
        self.all_programs_open = false;
        self.context_menu = None;
        self.alt_tab = None;
        self.flip3d = None;
        self.login_input.clear();
        self.login_error = false;
        self.login_show_pw = false;
        self.vault_unlocked = false;
        self.screen_mode = ScreenMode::LockScreen;
        self.lock_stage = LockStage::Cover;
        self.lock_backdrop.clear();
        self.redraw_all(sh);
    }

    fn lock_card_origin(&self) -> (usize, usize) {
        (
            self.width.saturating_sub(CARD_WIDTH) / 2,
            self.height.saturating_sub(CARD_HEIGHT) / 2,
        )
    }

    fn lock_account_buttons(&self) -> [WindowRect; 2] {
        let (x, y) = self.lock_card_origin();
        [
            WindowRect { x: x + FORM_X, y: y + 169, w: 146, h: 27 },
            WindowRect { x: x + FORM_X + 154, y: y + 169, w: 154, h: 27 },
        ]
    }

    fn select_lock_account(&mut self, guest: bool, sh: &Shell) {
        if self.local_user.eq_ignore_ascii_case("Convidado") {
            return;
        }
        self.user_name = if guest {
            String::from("Convidado")
        } else {
            self.local_user.clone()
        };
        self.login_input.clear();
        self.login_show_pw = false;
        self.login_error = false;
        self.redraw_all(sh);
    }

    fn reveal_lock_form(&mut self, sh: &Shell) {
        self.lock_stage = if self.visual.reduce_motion {
            crate::serial_println!("[SESSION] Tela de credenciais pronta");
            LockStage::Credentials
        } else {
            LockStage::Sliding(idt::ticks())
        };
        self.redraw_all(sh);
    }

    pub(super) fn tick_lock_animation(&mut self, sh: &Shell) -> bool {
        let now = idt::ticks();
        match self.lock_stage {
            LockStage::Sliding(start) => {
                if now.saturating_sub(start) >= COVER_SLIDE_TICKS {
                    self.lock_stage = LockStage::Credentials;
                    crate::serial_println!("[SESSION] Tela de credenciais pronta");
                }
                self.redraw_all(sh);
                true
            }
            LockStage::Welcome(until) if now >= until => {
                self.finish_unlock(sh);
                true
            }
            _ => false,
        }
    }

    pub fn tick_lock_clock(&mut self, sh: &Shell) {
        if self.screen_mode != ScreenMode::LockScreen {
            return;
        }
        let refresh = match self.lock_stage {
            LockStage::Cover => {
                rtc::read_datetime().minute != self.lock_minute
                    || crate::net::status().is_some_and(|status| status.link_up) != self.lock_online
            }
            LockStage::Credentials if self.login_lockout_until != 0 => {
                if idt::ticks() >= self.login_lockout_until {
                    self.login_lockout_until = 0;
                }
                true
            }
            _ => false,
        };
        if refresh {
            self.redraw_all(sh);
        }
    }

    fn draw_lock_cover(&mut self, offset: usize) {
        let (width, height) = (self.width, self.height);
        let visible = height.saturating_sub(offset);
        if visible == 0 {
            return;
        }
        self.back_buf[..visible * width].copy_from_slice(&self.bg_buf[offset * width..height * width]);

        let dt = rtc::read_datetime();
        self.lock_minute = dt.minute;
        self.lock_online = crate::net::status().is_some_and(|status| status.link_up);
        if width < 320 || height < 200 {
            return;
        }
        let x = (width / 16).clamp(28, 90);
        let anchor = height - 184;
        let Some(y) = anchor.checked_sub(offset) else { return; };
        let max_width = width - x - 20;

        let mut clock = StackStr::<16>::new();
        let _ = write!(clock, "{:02}:{:02}", dt.hour, dt.minute);
        self.draw_text_shadow(x, y, clock.as_str(), 68, (255, 255, 255), max_width);
        let mut date = StackStr::<64>::new();
        let _ = write!(date, "{}, {:02} de {}", rtc::weekday_pt(dt.year, dt.month, dt.day), dt.day, rtc::month_short(dt.month));
        self.draw_text_shadow(x + 2, y + 80, date.as_str(), 22, (250, 242, 255), max_width - 2);
        gfx::draw_yasmin_pill(self.back_buf, width, height, x, y + 116, 142, 29, false, false, true);

        // Use an Ethernet glyph because the active interface may be wired or virtual.
        let icon_x = x + 12;
        let icon_y = y + 125;
        let accent = if self.lock_online { (204, 166, 255) } else { (176, 168, 190) };
        self.fill_rect(icon_x, icon_y, 14, 9, accent);
        self.fill_rect(icon_x + 1, icon_y + 1, 12, 7, (32, 22, 48));
        self.fill_rect(icon_x + 6, icon_y + 9, 2, 2, accent);
        self.fill_rect(icon_x + 3, icon_y + 11, 8, 1, accent);
        let status = if self.lock_online { "Rede conectada" } else { "Sem conexão" };
        self.draw_text_shadow(x + 33, y + 123, status, 12, (250, 242, 255), 103);
    }

    pub(super) fn draw_lock_screen(&mut self) {
        if self.lock_stage == LockStage::Cover {
            self.draw_lock_cover(0);
            return;
        }
        self.draw_lock_credentials();
        if let LockStage::Sliding(start) = self.lock_stage {
            let elapsed = idt::ticks().saturating_sub(start).min(COVER_SLIDE_TICKS);
            let remaining = (COVER_SLIDE_TICKS - elapsed) as usize;
            let duration = COVER_SLIDE_TICKS as usize;
            let offset = self.height - self.height * remaining * remaining / (duration * duration);
            self.draw_lock_cover(offset);
        }
    }

    fn draw_lock_credentials(&mut self) {
        let (width, height) = (self.width, self.height);
        if self.lock_backdrop.len() == width * height {
            self.back_buf.copy_from_slice(&self.lock_backdrop);
        } else {
            self.restore_wallpaper_rect(0, 0, width, height);
            self.blur_rect(0, 0, width, height, 7);
            let (tint, _) = self.glass_tint_colors();
            let shade = gfx::lerp_rgb((8, 15, 30), tint, 30);
            for y in 0..height {
                self.fill_rect_alpha(0, y, width, 1, shade, (58 + 44 * y / height) as u8);
            }
            if self.lock_backdrop.try_reserve_exact(width * height).is_ok() {
                self.lock_backdrop.extend_from_slice(self.back_buf);
            }
        }

        if width < CARD_WIDTH || height < CARD_HEIGHT {
            let message = if matches!(self.lock_stage, LockStage::Welcome(_)) {
                "Bem-vindo(a)"
            } else if self.login_error {
                "Senha incorreta ou temporariamente bloqueada"
            } else {
                "Digite a senha e pressione Enter"
            };
            self.draw_text_shadow(8, 8, message, 14, (255, 255, 255), width.saturating_sub(16));
            return;
        }

        let (cw_box, ch_box) = (CARD_WIDTH, CARD_HEIGHT);
        let (cx, cy) = self.lock_card_origin();
        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, cx as i32, cy as i32, cw_box as i32, ch_box as i32, self.height, true);
        let (tint, light) = self.glass_tint_colors();
        for y in 0..ch_box {
            let shade = gfx::lerp_rgb((52, 36, 86), (20, 18, 34), (y * 255 / ch_box) as u32);
            for x in 0..cw_box {
                let coverage = gfx::rrect_coverage(x as i32, y as i32, cw_box as i32, ch_box as i32, 19, 19);
                if coverage == 0 { continue; }
                let edge = x.min(cw_box - 1 - x).min(y.min(ch_box - 1 - y));
                let (rgb, a) = match edge {
                    0 => ((24, 18, 42), 232u16),
                    1 => (gfx::lerp_rgb(light, (226, 212, 255), 160), 205),
                    _ => (gfx::lerp_rgb(shade, tint, 28), if y < 84 { 172 } else { 208 }),
                };
                self.blend_px(cx + x, cy + y, rgb.0, rgb.1, rgb.2, (a * u16::from(coverage) / 255) as u8);
            }
        }

        let av_x = cx + 25;
        let av_y = cy + 32;
        self.fill_vgrad(av_x, av_y, 106, 106, (223, 199, 255), (108, 62, 191));
        self.fill_vgrad(av_x + 3, av_y + 3, 100, 100, (77, 54, 125), (25, 20, 47));
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_big, (av_x + 19) as i32, (av_y + 19) as i32);

        let inp_x = cx + FORM_X;
        let inp_y = cy + FORM_Y;
        let inp_w = PASSWORD_WIDTH;
        let text_width = cw_box - FORM_X - 24;
        let uname = self.user_name.clone();
        self.draw_text_shadow_bold(inp_x, cy + 27, &uname, 24, (255, 255, 255), text_width);

        if matches!(self.lock_stage, LockStage::Welcome(_)) {
            self.draw_text_shadow(inp_x, cy + 66, "Bem-vindo(a)", 18, (235, 215, 255), text_width);
            return;
        }

        let sub = if !self.password_required() {
            "Sessão bloqueada"
        } else {
            "Digite sua senha para desbloquear"
        };
        self.draw_text_aa(inp_x, cy + 62, sub, 13, (233, 221, 255), text_width);

        let (mx, my) = (self.cursor_x, self.cursor_y);
        if !self.password_required() {
            let bx = inp_x;
            let hov = mx >= bx && mx < bx + 180 && my >= inp_y && my < inp_y + 32;
            gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, bx, inp_y, 180, 32, true, hov, true);
            self.draw_text_shadow_bold(bx + 46, inp_y + 8, "Desbloquear", 13, (255, 255, 255), 140);
        } else {
            self.fill_rect(inp_x, inp_y, inp_w, 28, (158, 118, 248));
            self.fill_vgrad(inp_x + 1, inp_y + 1, inp_w - 2, 26, (254, 250, 255), (230, 218, 249));
            let shown = if self.login_show_pw {
                format!("{}|", self.login_input)
            } else if self.login_input.is_empty() {
                String::new()
            } else {
                format!("{}|", "*".repeat(self.login_input.chars().count().min(20)))
            };
            if shown.is_empty() {
                self.draw_text_aa(inp_x + 10, inp_y + 7, "Senha... |", 12, (124, 118, 148), inp_w - 42);
            } else if self.login_show_pw {
                self.draw_text_aa(inp_x + 10, inp_y + 7, &shown, 12, (28, 22, 48), inp_w - 42);
            } else {
                self.draw_text_bold(inp_x + 10, inp_y + 7, &shown, 14, (28, 22, 48), inp_w - 42);
            }
            let eye_x = inp_x + inp_w - 28;
            let eye_hov = mx >= eye_x && mx < eye_x + 24 && my >= inp_y + 3 && my < inp_y + 25;
            gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, eye_x, inp_y + 3, 24, 22, self.login_show_pw, eye_hov, false);
            self.draw_text_bold(eye_x + 6, inp_y + 6, if self.login_show_pw { "O" } else { "*" }, 11, (72, 34, 158), 16);

            let btn_x = inp_x + inp_w + 8;
            let btn_hov = mx >= btn_x && mx < btn_x + 70 && my >= inp_y && my < inp_y + 28;
            gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, btn_x, inp_y, 70, 28, true, btn_hov, true);
            self.draw_text_shadow_bold(btn_x + 15, inp_y + 7, "Entrar", 12, (255, 255, 255), 60);
        }

        let now = crate::arch::idt::ticks();
        if now < self.login_lockout_until {
            let secs = (self.login_lockout_until - now + 99) / 100;
            let err = format!("Muitas tentativas. Aguarde {}s.", secs);
            let ew = self.font.measure_width(&err, 11);
            let ex = inp_x + 10;
            self.fill_rect_alpha(ex.saturating_sub(10), inp_y + 38, ew + 20, 22, (64, 42, 16), 215);
            self.draw_text_bold(ex, inp_y + 42, &err, 11, (255, 212, 134), cw_box - 16);
        } else if self.login_error {
            let err = "Senha incorreta.";
            let ew = self.font.measure_width(err, 11);
            let ex = inp_x + 10;
            self.fill_rect_alpha(ex.saturating_sub(10), inp_y + 38, ew + 20, 22, (74, 20, 24), 215);
            self.draw_text_bold(ex, inp_y + 42, err, 11, (255, 174, 168), cw_box - 16);
        }

        if !self.local_user.eq_ignore_ascii_case("Convidado") {
            let local = format!("Conta: {}", self.local_user);
            let guest_selected = self.user_name.eq_ignore_ascii_case("Convidado");
            for (index, (button, label)) in self.lock_account_buttons().into_iter().zip([local.as_str(), "Sessão de convidado"]).enumerate() {
                let selected = (index == 1) == guest_selected;
                let hover = button.contains(mx, my);
                gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, button.x, button.y, button.w, button.h, selected, hover, true);
                self.draw_text_shadow(button.x + 10, button.y + 6, label, 12, (245, 238, 255), button.w - 20);
            }
        }
    }

    pub fn handle_lock_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        if self.screen_mode != ScreenMode::LockScreen { return false; }
        match self.lock_stage {
            LockStage::Cover => {
                if !matches!(ev, KeyEvent::WinReleased) {
                    self.reveal_lock_form(sh);
                }
                return true;
            }
            LockStage::Sliding(_) | LockStage::Welcome(_) => return true,
            LockStage::Credentials => {}
        }
        match ev {
            KeyEvent::Escape => {
                self.login_input.clear();
                self.login_show_pw = false;
                self.login_error = false;
                self.lock_stage = LockStage::Cover;
                self.redraw_all(sh);
            }
            KeyEvent::Tab => {
                self.select_lock_account(!self.user_name.eq_ignore_ascii_case("Convidado"), sh);
            }
            KeyEvent::Char(c) if !c.is_control() => {
                if self.login_input.len() + c.len_utf8() <= 64 {
                    self.login_input.push(c);
                    self.login_error = false;
                    self.redraw_all(sh);
                }
            }
            KeyEvent::Backspace => {
                self.login_input.pop();
                self.login_error = false;
                self.redraw_all(sh);
            }
            KeyEvent::Enter => {
                self.try_unlock(sh);
            }
            _ => {}
        }
        true
    }

    fn try_unlock(&mut self, sh: &Shell) {
        let now = crate::arch::idt::ticks();
        if self.password_required() && now < self.login_lockout_until {
            self.login_input.clear();
            self.system_sound(crate::drivers::audio::SystemSound::Warning);
            self.redraw_all(sh);
            return;
        }
        if !self.password_required() || super::setup::verify_password(&self.password_hash, &self.login_input) {
            self.login_input.clear();
            self.login_error = false;
            self.login_show_pw = false;
            if self.password_required() {
                self.login_failures = 0;
                self.login_lockout_until = 0;
                self.lock_stage = LockStage::Welcome(idt::ticks() + WELCOME_TICKS);
                self.redraw_all(sh);
            } else {
                self.finish_unlock(sh);
            }
        } else {
            self.login_input.clear();
            self.login_error = true;
            self.login_failures = self.login_failures.saturating_add(1);
            if self.login_failures >= 5 {
                self.login_lockout_until = now + 1500;
                self.login_failures = 0;
            }
            self.system_sound(crate::drivers::audio::SystemSound::Warning);
            self.redraw_all(sh);
        }
    }

    fn finish_unlock(&mut self, sh: &Shell) {
        if fat32::is_mounted() {
            let root = fat32::root_cluster();
            let udir = match fat32::find_entry(root, "USERS") {
                Some(d) if d.is_dir => d.first_cluster,
                _ => {
                    let _ = fat32::create_dir(root, "USERS");
                    fat32::find_entry(root, "USERS").map(|d| d.first_cluster).unwrap_or(root)
                }
            };
            let up_name: String = self.user_name.chars().take(8).collect::<String>().to_ascii_uppercase();
            if !up_name.is_empty() && fat32::find_entry(udir, &up_name).is_none() {
                let _ = fat32::create_dir(udir, &up_name);
            }
        }
        self.load_saved_theme_from_disk();self.load_shortcuts();
        self.screen_mode = ScreenMode::Desktop;
        self.lock_backdrop = Vec::new();
        crate::serial_println!("[SESSION] Desbloqueado como '{}'", self.user_name);
        self.system_sound(crate::drivers::audio::SystemSound::Confirm);
        self.open_startup_apps(sh);
        self.redraw_all(sh);
    }

    pub fn handle_lock_click(&mut self, mx: usize, my: usize, sh: &Shell) {
        match self.lock_stage {
            LockStage::Cover => {
                self.reveal_lock_form(sh);
                return;
            }
            LockStage::Sliding(_) | LockStage::Welcome(_) => return,
            LockStage::Credentials => {}
        }
        if self.width < CARD_WIDTH || self.height < CARD_HEIGHT {
            return;
        }
        let (cx, cy) = self.lock_card_origin();
        let inp_x = cx + FORM_X;
        let inp_y = cy + FORM_Y;
        if !self.password_required() {
            let bx = inp_x;
            if mx >= bx && mx < bx + 180 && my >= inp_y && my < inp_y + 32 {
                self.try_unlock(sh);
                return;
            }
        } else {
            let eye_x = inp_x + PASSWORD_WIDTH - 28;
            if mx >= eye_x && mx < eye_x + 24 && my >= inp_y + 3 && my < inp_y + 25 {
                self.login_show_pw = !self.login_show_pw;
                self.redraw_all(sh);
                return;
            }
            let btn_x = inp_x + PASSWORD_WIDTH + 8;
            if mx >= btn_x && mx < btn_x + 70 && my >= inp_y && my < inp_y + 28 {
                self.try_unlock(sh);
                return;
            }
        }
        if let Some(choice) = self.lock_account_buttons().iter().position(|button| button.contains(mx, my)) {
            self.select_lock_account(choice == 1, sh);
        }
    }

    pub(super) fn profile_dir(&self)->Result<u32,&'static str>{
        let user:String=self.user_name.chars().take(8).collect();
        fat32::directory(&format!("C:/USERS/{}",user))
    }
    pub(super) fn load_shortcuts(&mut self){
        self.installed_apps.clear();
        let entry=self.profile_dir().ok().and_then(|d|fat32::find_entry(d,"APPS.INI")).or_else(||{
            if self.user_name.eq_ignore_ascii_case("Convidado"){None}else{fat32::directory("C:/YASMIN").ok().and_then(|d|fat32::find_entry(d,"APPS.INI"))}
        });
        if let Some(apps) = entry {
            if let Ok(bytes) = fat32::read_file(&apps, 4096) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    self.installed_apps.clear();
                    for line in txt.lines() {
                        let l = line.trim();
                        if let Some((disp, exe)) = l.split_once('=') {
                            if !disp.is_empty() && !exe.is_empty() {
                                self.installed_apps.push(InstalledApp {
                                    name: String::from(disp.trim()),
                                    exe_name: String::from(exe.trim()),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    // ---- INSTALADOR DE PROGRAMAS WINDOWS (.EXE) NO SISTEMA ----

    pub(super) fn install_windows_exe(&mut self, name: &str, bytes: &[u8], sh: &Shell) {
        if !fat32::is_mounted() { return; }
        let root = fat32::root_cluster();
        let wdir = match fat32::find_entry(root, "WINDOWS") {
            Some(d) if d.is_dir => d.first_cluster,
            _ => {
                let _ = fat32::create_dir(root, "WINDOWS");
                fat32::find_entry(root, "WINDOWS").map(|d| d.first_cluster).unwrap_or(root)
            }
        };
        let upper = name.to_uppercase();
        let saved_name = fat32::save_file_exact(wdir, &upper, bytes).unwrap_or_else(|_| upper.clone());
        let display = saved_name.strip_suffix(".EXE").unwrap_or(&saved_name).to_string();

        if !self.installed_apps.iter().any(|a| a.exe_name.eq_ignore_ascii_case(&saved_name)) {
            self.installed_apps.push(InstalledApp {
                name: display.clone(),
                exe_name: saved_name.clone(),
            });
        }

        let Ok(ydir)=self.profile_dir() else {self.show_toast("Atalhos","Perfil indisponivel");return;};
        let mut ini = String::new();
        for app in &self.installed_apps {
            let _ = writeln!(ini, "{}={}", app.name, app.exe_name);
        }
        let _ = fat32::save_file_exact(ydir, "APPS.INI", ini.as_bytes());

        self.dialog = Some(WinMessageBox {
            title: String::from("Instalador de Programas - Yasmin OS"),
            text: format!(
                "O programa '{}' ({}) foi instalado em C:\\WINDOWS\\!\nAgora você pode executá-lo pelo Menu Iniciar -> Todos os Programas.",
                display, saved_name
            ),
            flags: 0,
        });
        self.redraw_all(sh);
    }
}
