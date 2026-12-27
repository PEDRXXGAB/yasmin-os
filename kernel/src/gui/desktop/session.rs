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
const CARD_WIDTH: usize = 510;
const CARD_HEIGHT: usize = 248;
const FORM_X: usize = 156;
const FORM_Y: usize = 88;
const PASSWORD_WIDTH: usize = 218;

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
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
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
        let edge_x = if mx <= 8 { Some(false) } else if mx >= work_w.saturating_sub(8) { Some(true) } else { None };
        let edge_y = if my <= 6 { Some(false) } else if my >= self.height.saturating_sub(8) { Some(true) } else { None };
        let new_zone = match (edge_x, edge_y) {
            (_, Some(false)) if edge_x.is_none() => Some(SnapZone::Top),
            (Some(false), Some(false)) => Some(SnapZone::TopLeft),
            (Some(true), Some(false)) => Some(SnapZone::TopRight),
            (Some(false), Some(true)) => Some(SnapZone::BottomLeft),
            (Some(true), Some(true)) => Some(SnapZone::BottomRight),
            (Some(false), None) => Some(SnapZone::Left),
            (Some(true), None) => Some(SnapZone::Right),
            _ => None,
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
        let top_y = if self.is_hyper() { super::hyper::HYPER_TOP_H } else { 0 };
        let bot_y = if self.is_hyper() {
            self.height.saturating_sub(super::hyper::HYPER_DOCK_H + super::hyper::HYPER_DOCK_MARGIN_B + 4)
        } else {
            self.bar_y
        };
        let avail_h = bot_y.saturating_sub(top_y);
        match zone {
            SnapZone::Top => {
                self.rects[idx] = WindowRect {
                    x: 0,
                    y: top_y,
                    w: self.width,
                    h: avail_h,
                };
                self.maximized[idx] = true;
            }
            SnapZone::Left => {
                self.maximized[idx] = false;
                self.rects[idx] = WindowRect {
                    x: 4,
                    y: top_y + 4,
                    w: (work_w / 2).saturating_sub(6),
                    h: avail_h.saturating_sub(8),
                };
            }
            SnapZone::Right => {
                self.maximized[idx] = false;
                let half = work_w / 2;
                self.rects[idx] = WindowRect {
                    x: half + 2,
                    y: top_y + 4,
                    w: work_w.saturating_sub(half + 6),
                    h: avail_h.saturating_sub(8),
                };
            }
            SnapZone::TopLeft | SnapZone::TopRight | SnapZone::BottomLeft | SnapZone::BottomRight => {
                self.maximized[idx] = false;
                let half_w = work_w / 2;
                let half_h = avail_h / 2;
                let right = matches!(zone, SnapZone::TopRight | SnapZone::BottomRight);
                let bottom = matches!(zone, SnapZone::BottomLeft | SnapZone::BottomRight);
                self.rects[idx] = WindowRect {
                    x: if right { half_w + 2 } else { 4 },
                    y: top_y + if bottom { half_h + 2 } else { 4 },
                    w: if right { work_w.saturating_sub(half_w + 6) } else { half_w.saturating_sub(6) },
                    h: if bottom { avail_h.saturating_sub(half_h + 6) } else { half_h.saturating_sub(6) },
                };
            }
        }
        self.redraw_all(sh);
    }

    pub(super) fn draw_snap_preview(&mut self) {
        let Some(zone) = self.snap_preview else { return; };
        let work_w = self.width.saturating_sub(self.sidebar_w);
        let top_y = if self.is_hyper() { super::hyper::HYPER_TOP_H + 6 } else { 4 };
        let bot_y = if self.is_hyper() {
            self.height.saturating_sub(super::hyper::HYPER_DOCK_H + super::hyper::HYPER_DOCK_MARGIN_B + 8)
        } else {
            self.bar_y.saturating_sub(4)
        };
        let avail_h = bot_y.saturating_sub(top_y);
        let (x, y, w, h): (usize, usize, usize, usize) = match zone {
            SnapZone::Top => (6, top_y, work_w.saturating_sub(12), avail_h),
            SnapZone::Left => (6, top_y, (work_w / 2).saturating_sub(9), avail_h),
            SnapZone::Right => {
                let half = work_w / 2;
                (half + 3, top_y, work_w.saturating_sub(half + 9), avail_h)
            }
            SnapZone::TopLeft | SnapZone::TopRight | SnapZone::BottomLeft | SnapZone::BottomRight => {
                let half_w = work_w / 2;
                let half_h = avail_h / 2;
                let right = matches!(zone, SnapZone::TopRight | SnapZone::BottomRight);
                let bottom = matches!(zone, SnapZone::BottomLeft | SnapZone::BottomRight);
                (if right { half_w + 3 } else { 6 },
                 top_y + if bottom { half_h + 3 } else { 2 },
                 if right { work_w.saturating_sub(half_w + 9) } else { half_w.saturating_sub(9) },
                 if bottom { avail_h.saturating_sub(half_h + 9) } else { half_h.saturating_sub(9) })
            }
        };
        if self.is_hyper() || self.is_aurora() {
            let pal = self.ui_palette();
            let rad = if self.is_hyper() { 16 } else { 8 };
            // #67: Crisp translucent accent snap border + soft inner fill
            self.fill_aurora_round_rect(x.saturating_sub(1), y.saturating_sub(1), w + 2, h + 2, pal.accent, 138, rad + 1);
            self.fill_aurora_round_rect(x + 2, y + 2, w.saturating_sub(4), h.saturating_sub(4), pal.accent_soft, 68, rad.saturating_sub(2));
            return;
        }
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
            for (i, (id, file, _, _)) in crate::packages::CATALOG.iter().enumerate() {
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
        self.lock_focus = 0;
        self.lock_guest_confirm = false;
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
            WindowRect { x: x + FORM_X, y: y + 170, w: 162, h: 52 },
            WindowRect { x: x + FORM_X + 170, y: y + 170, w: 162, h: 52 },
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
        self.lock_guest_confirm = false;
        self.lock_focus = if guest { 4 } else { 0 };
        self.redraw_all(sh);
    }

    fn draw_lock_focus_ring(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let c = if self.is_aurora() || self.is_hyper() {
            self.ui_palette().accent
        } else {
            (196, 158, 255)
        };
        self.fill_rect_alpha(x.saturating_sub(2), y.saturating_sub(2), w + 4, 2, c, 235);
        self.fill_rect_alpha(x.saturating_sub(2), y + h, w + 4, 2, c, 235);
        self.fill_rect_alpha(x.saturating_sub(2), y, 2, h, c, 235);
        self.fill_rect_alpha(x + w, y, 2, h, c, 235);
    }

    fn next_lock_focus(&self, cur: u8) -> u8 {
        let has_guest = !self.local_user.eq_ignore_ascii_case("Convidado");
        if self.lock_guest_confirm {
            return if cur == 5 { 6 } else { 5 };
        }
        if self.password_required() {
            match cur {
                0 => 1,
                1 => 2,
                2 if has_guest => 3,
                3 if has_guest => 4,
                _ => 0,
            }
        } else {
            match cur {
                0 if has_guest => 3,
                3 if has_guest => 4,
                _ => 0,
            }
        }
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
        if self.is_aurora() || self.is_hyper() {
            let pal = self.ui_palette();
            // Centered SDDM / Googlebook OS lock cover
            let mut clock = StackStr::<16>::new();
            let _ = write!(clock, "{:02}:{:02}", dt.hour, dt.minute);
            let cw = self.font.measure_width(clock.as_str(), 68);
            let cx = width.saturating_sub(cw) / 2;
            let cy = (height / 3).saturating_sub(offset);
            self.draw_text_shadow(cx, cy, clock.as_str(), 68, (255, 255, 255), width);
            let mut date = StackStr::<64>::new();
            let _ = write!(date, "{}, {:02} de {}", rtc::weekday_pt(dt.year, dt.month, dt.day), dt.day, rtc::month_short(dt.month));
            let dw = self.font.measure_width(date.as_str(), 20);
            self.draw_text_shadow(width.saturating_sub(dw) / 2, cy + 78, date.as_str(), 20, (230, 242, 255), width);
            self.fill_rect(width.saturating_sub(96) / 2, cy + 110, 96, 3, pal.accent);
            let hint = "Pressione Espaco ou clique para entrar";
            let hw = self.font.measure_width(hint, 12);
            self.draw_text_shadow(width.saturating_sub(hw) / 2, cy + 124, hint, 12, (206, 224, 242), width);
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
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        let (tint, light) = self.glass_tint_colors();
        for y in 0..ch_box {
            let shade = if self.is_hyper() {
                gfx::lerp_rgb((28, 30, 46), (16, 18, 30), (y * 255 / ch_box) as u32)
            } else if aurora {
                gfx::lerp_rgb((28, 42, 62), (18, 24, 34), (y * 255 / ch_box) as u32)
            } else {
                gfx::lerp_rgb((52, 36, 86), (20, 18, 34), (y * 255 / ch_box) as u32)
            };
            if aurora && y >= 10 && y + 10 < ch_box && cw_box > 2 {
                self.blend_px(cx, cy + y, pal.accent.0, pal.accent.1, pal.accent.2, 230);
                self.fill_rect_alpha(cx + 1, cy + y, cw_box - 2, 1, shade, 232);
                self.blend_px(cx + cw_box - 1, cy + y, pal.accent.0, pal.accent.1, pal.accent.2, 230);
                continue;
            }
            for x in 0..cw_box {
                let coverage = gfx::rrect_coverage(x as i32, y as i32, cw_box as i32, ch_box as i32, if aurora { 10 } else { 19 }, if aurora { 10 } else { 19 });
                if coverage == 0 { continue; }
                let edge = x.min(cw_box - 1 - x).min(y.min(ch_box - 1 - y));
                let (rgb, a) = if aurora {
                    match edge {
                        0 => ((61, 174, 233), 230u16),
                        _ if y <= 2 => ((61, 174, 233), 220u16),
                        _ => (shade, 226u16),
                    }
                } else {
                    match edge {
                        0 => ((24, 18, 42), 232u16),
                        1 => (gfx::lerp_rgb(light, (226, 212, 255), 160), 205),
                        _ => (gfx::lerp_rgb(shade, tint, 28), if y < 84 { 172 } else { 208 }),
                    }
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
        if self.lock_guest_confirm {
            self.draw_text_aa(inp_x, inp_y - 2, "Entrar como Convidado (sessão temporária)?", 12, (238, 224, 255), text_width);
            let ok_hov = mx >= inp_x && mx < inp_x + 126 && my >= inp_y + 22 && my < inp_y + 52;
            let no_hov = mx >= inp_x + 136 && mx < inp_x + 250 && my >= inp_y + 22 && my < inp_y + 52;
            gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, inp_x, inp_y + 22, 126, 30, true, ok_hov, true);
            self.draw_text_shadow_bold(inp_x + 28, inp_y + 30, "Confirmar", 12, (255, 255, 255), 100);
            gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, inp_x + 136, inp_y + 22, 114, 30, false, no_hov, true);
            self.draw_text_shadow(inp_x + 165, inp_y + 30, "Cancelar", 12, (240, 232, 255), 90);
            if self.lock_focus == 5 {
                self.draw_lock_focus_ring(inp_x, inp_y + 22, 126, 30);
            } else if self.lock_focus == 6 {
                self.draw_lock_focus_ring(inp_x + 136, inp_y + 22, 114, 30);
            }
        } else if !self.password_required() {
            let bx = inp_x;
            let hov = mx >= bx && mx < bx + 180 && my >= inp_y && my < inp_y + 32;
            gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, bx, inp_y, 180, 32, true, hov, true);
            self.draw_text_shadow_bold(bx + 46, inp_y + 8, "Desbloquear", 13, (255, 255, 255), 140);
            if self.lock_focus == 0 {
                self.draw_lock_focus_ring(bx, inp_y, 180, 32);
            }
        } else {
            self.fill_rect(inp_x, inp_y, inp_w, 28, if self.lock_focus == 0 { (196, 158, 255) } else { (158, 118, 248) });
            self.fill_vgrad(inp_x + 1, inp_y + 1, inp_w - 2, 26, (254, 250, 255), (230, 218, 249));
            if self.lock_focus == 0 {
                self.draw_lock_focus_ring(inp_x, inp_y, inp_w, 28);
            }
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
            if self.lock_focus == 1 {
                self.draw_lock_focus_ring(eye_x, inp_y + 3, 24, 22);
            }

            let btn_x = inp_x + inp_w + 8;
            let btn_hov = mx >= btn_x && mx < btn_x + 74 && my >= inp_y && my < inp_y + 28;
            gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, btn_x, inp_y, 74, 28, true, btn_hov, true);
            self.draw_text_shadow_bold(btn_x + 17, inp_y + 7, "Entrar", 12, (255, 255, 255), 60);
            if self.lock_focus == 2 {
                self.draw_lock_focus_ring(btn_x, inp_y, 74, 28);
            }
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
            let local_name = self.local_user.clone();
            let guest_selected = self.user_name.eq_ignore_ascii_case("Convidado");
            let cards = [
                (local_name.as_str(), "Conta local", false, 3u8),
                ("Convidado", "Sessão temp.", true, 4u8),
            ];
            for (button, (name, role, is_guest, focus_id)) in self.lock_account_buttons().into_iter().zip(cards) {
                let selected = is_guest == guest_selected;
                let hover = button.contains(mx, my);
                let focused = self.lock_focus == focus_id;
                let bg = if selected {
                    (92, 56, 168)
                } else if hover {
                    (66, 48, 108)
                } else {
                    (36, 28, 56)
                };
                let border = if selected {
                    (196, 162, 255)
                } else if hover {
                    (148, 118, 214)
                } else {
                    (86, 70, 122)
                };
                self.fill_rect_alpha(button.x, button.y, button.w, button.h, border, if selected { 240 } else { 190 });
                self.fill_rect_alpha(button.x + 1, button.y + 1, button.w - 2, button.h - 2, bg, if selected { 225 } else { 195 });
                if selected {
                    self.fill_rect_alpha(button.x + 1, button.y + button.h - 3, button.w - 2, 2, (214, 188, 255), 230);
                }
                let av_bx = button.x + 8;
                let av_by = button.y + 9;
                let av_top = if is_guest { (118, 146, 198) } else { (194, 152, 255) };
                let av_bot = if is_guest { (56, 72, 122) } else { (98, 52, 178) };
                self.fill_vgrad(av_bx, av_by, 34, 34, av_top, av_bot);
                self.fill_vgrad(av_bx + 2, av_by + 2, 30, 30, (44, 32, 74), (24, 18, 42));
                qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_big, av_bx + 5, av_by + 5, 24, 24);

                self.draw_text_shadow_bold(button.x + 48, button.y + 10, name, 12, (255, 255, 255), button.w - 64);
                self.draw_text_aa(button.x + 48, button.y + 28, if selected { "Ativa" } else { role }, 10, if selected { (232, 212, 255) } else { (192, 182, 214) }, button.w - 64);
                if selected {
                    self.draw_text_bold(button.x + button.w - 16, button.y + 8, "*", 12, (238, 218, 255), 12);
                }
                if focused {
                    self.draw_lock_focus_ring(button.x, button.y, button.w, button.h);
                }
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
                if self.lock_guest_confirm {
                    self.lock_guest_confirm = false;
                    self.lock_focus = 0;
                    self.redraw_all(sh);
                } else {
                    self.login_input.clear();
                    self.login_show_pw = false;
                    self.login_error = false;
                    self.lock_focus = 0;
                    self.lock_stage = LockStage::Cover;
                    self.redraw_all(sh);
                }
            }
            KeyEvent::Tab => {
                self.lock_focus = self.next_lock_focus(self.lock_focus);
                self.redraw_all(sh);
            }
            KeyEvent::Char(c) if !c.is_control() => {
                if !self.lock_guest_confirm && self.password_required() && self.login_input.len() + c.len_utf8() <= 64 {
                    self.lock_focus = 0;
                    self.login_input.push(c);
                    self.login_error = false;
                    self.redraw_all(sh);
                }
            }
            KeyEvent::Backspace => {
                if !self.lock_guest_confirm && self.password_required() {
                    self.lock_focus = 0;
                    self.login_input.pop();
                    self.login_error = false;
                    self.redraw_all(sh);
                }
            }
            KeyEvent::Enter => {
                if self.lock_guest_confirm {
                    if self.lock_focus == 6 {
                        self.lock_guest_confirm = false;
                        self.lock_focus = 0;
                        self.redraw_all(sh);
                    } else {
                        self.lock_guest_confirm = false;
                        self.finish_unlock(sh);
                    }
                } else {
                    match self.lock_focus {
                        1 if self.password_required() => {
                            self.login_show_pw = !self.login_show_pw;
                            self.redraw_all(sh);
                        }
                        3 => self.select_lock_account(false, sh),
                        4 => self.select_lock_account(true, sh),
                        _ => {
                            if self.user_name.eq_ignore_ascii_case("Convidado") && !self.local_user.eq_ignore_ascii_case("Convidado") {
                                self.lock_guest_confirm = true;
                                self.lock_focus = 5;
                                self.redraw_all(sh);
                            } else {
                                self.try_unlock(sh);
                            }
                        }
                    }
                }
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
        if self.lock_guest_confirm {
            if mx >= inp_x && mx < inp_x + 126 && my >= inp_y + 22 && my < inp_y + 52 {
                self.lock_guest_confirm = false;
                self.finish_unlock(sh);
                return;
            }
            if mx >= inp_x + 136 && mx < inp_x + 250 && my >= inp_y + 22 && my < inp_y + 52 {
                self.lock_guest_confirm = false;
                self.lock_focus = 0;
                self.redraw_all(sh);
                return;
            }
        } else if !self.password_required() {
            let bx = inp_x;
            if mx >= bx && mx < bx + 180 && my >= inp_y && my < inp_y + 32 {
                if self.user_name.eq_ignore_ascii_case("Convidado") && !self.local_user.eq_ignore_ascii_case("Convidado") {
                    self.lock_guest_confirm = true;
                    self.lock_focus = 5;
                    self.redraw_all(sh);
                } else {
                    self.try_unlock(sh);
                }
                return;
            }
        } else {
            let eye_x = inp_x + PASSWORD_WIDTH - 28;
            if mx >= eye_x && mx < eye_x + 24 && my >= inp_y + 3 && my < inp_y + 25 {
                self.lock_focus = 1;
                self.login_show_pw = !self.login_show_pw;
                self.redraw_all(sh);
                return;
            }
            let btn_x = inp_x + PASSWORD_WIDTH + 8;
            if mx >= btn_x && mx < btn_x + 74 && my >= inp_y && my < inp_y + 28 {
                self.lock_focus = 2;
                self.try_unlock(sh);
                return;
            }
            if mx >= inp_x && mx < eye_x && my >= inp_y && my < inp_y + 28 {
                self.lock_focus = 0;
                self.redraw_all(sh);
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
