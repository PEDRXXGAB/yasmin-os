//! Hyper shell — ultra-lightweight, Material You / Googlebook OS-inspired desktop.
//!
//! Design goals:
//! - Mobile-meets-PC layout: minimal top status bar, floating rounded bottom dock,
//!   desktop Material You cards (widgets), centered rounded App Drawer, and pill Quick Settings.
//! - Super fast rendering: flat rounded spans via `fill_aurora_round_rect`, zero heavy blur passes.

use alloc::format;

use super::{ClickAction, Desktop, WindowId, WindowRect};
use crate::drivers::{audio, rtc, wifi::Battery};
use crate::gui::qoi;
use crate::shell::Shell;

pub const HYPER_TOP_H: usize = 28;
pub const HYPER_DOCK_H: usize = 48;
pub const HYPER_DOCK_MARGIN_B: usize = 10;

/// Pinned icons on the Hyper floating dock.
const DOCK_PINNED_COUNT: usize = 5;

/// Entries shown in the centered Hyper App Drawer (4 columns x 3 rows = 12 core apps).
const DRAWER_APPS: [(&str, u8); 12] = [
    ("Arquivos", 0),
    ("Internet", 1),
    ("Terminal", 2),
    ("Config.", 3),
    ("Notas", 4),
    ("Loja", 5),
    ("Sistema", 6),
    ("Mídia", 7),
    ("Planilha", 8),
    ("Código", 9),
    ("E-mail", 10),
    ("Cofre", 11),
];

impl Desktop {
    /// Bounding rectangle of the floating capsule dock centered at the bottom.
    pub(super) fn hyper_dock_rect(&self) -> WindowRect {
        let open_count = self.taskbar_order.len().min(6);
        let items = 1 /* launcher */ + DOCK_PINNED_COUNT + open_count + 1 /* quick settings */;
        let w = (items * 44 + 28).min(self.width.saturating_sub(24));
        let h = HYPER_DOCK_H;
        let x = (self.width.saturating_sub(w)) / 2;
        let y = self.height.saturating_sub(h + HYPER_DOCK_MARGIN_B);
        WindowRect { x, y, w, h }
    }

    /// Bounding rectangle of the centered Hyper App Drawer card.
    pub(super) fn hyper_drawer_rect(&self) -> WindowRect {
        let w = 440usize.min(self.width.saturating_sub(40));
        let h = 420usize.min(self.height.saturating_sub(HYPER_TOP_H + HYPER_DOCK_H + 40));
        let x = (self.width.saturating_sub(w)) / 2;
        let dock = self.hyper_dock_rect();
        let y = dock.y.saturating_sub(h + 14).max(HYPER_TOP_H + 10);
        WindowRect { x, y, w, h }
    }

    /// Bounding rectangle of the top-right Quick Settings pill popup.
    pub(super) fn hyper_quick_rect(&self) -> WindowRect {
        let w = 292usize.min(self.width.saturating_sub(24));
        let h = 278usize;
        let x = self.width.saturating_sub(w + 12);
        let y = HYPER_TOP_H + 8;
        WindowRect { x, y, w, h }
    }

    /// Draw the minimal Googlebook OS-style top status bar (no blur, fast solid/translucent strip).
    pub(super) fn draw_hyper_top_bar(&mut self) {
        let w = self.width;
        self.fill_rect_alpha(0, 0, w, HYPER_TOP_H, (10, 12, 22), 182);
        self.fill_rect_alpha(0, HYPER_TOP_H.saturating_sub(1), w, 1, (255, 255, 255), 24);

        let dt = rtc::now();
        let clock = format!("{:02}:{:02}  {:02}/{:02}", dt.hour, dt.minute, dt.day, dt.month);
        self.draw_text_bold(14, 7, &clock, 12, (238, 240, 248), 160);

        // Right status pill (click opens Quick Settings)
        let pill_w = 132usize;
        let pill_x = w.saturating_sub(pill_w + 10);
        let hot = self.hyper_quick_open
            || (self.cursor_x >= pill_x && self.cursor_x < pill_x + pill_w && self.cursor_y < HYPER_TOP_H);
        let pill_bg = if self.hyper_quick_open {
            (78, 96, 158)
        } else if hot {
            (46, 52, 76)
        } else {
            (28, 31, 46)
        };
        self.fill_aurora_round_rect(pill_x, 4, pill_w, HYPER_TOP_H - 8, pill_bg, 232, 10);
        self.draw_text_aa(pill_x + 12, 7, "Wi-Fi", 11, (226, 230, 246), 38);
        let vol_lbl = format!("{}%", audio::volume());
        self.draw_text_aa(pill_x + 56, 7, &vol_lbl, 11, (198, 206, 232), 34);
        let bat_pct = match self.network.radio.battery {
            Battery::Reading { percent, .. } => percent as usize,
            _ => 100,
        };
        let bat_lbl = format!("{}%", bat_pct);
        self.draw_text_bold(pill_x + 96, 7, &bat_lbl, 11, (158, 224, 178), 32);
    }

    /// Draw Material You desktop widget cards on the left side when no window is maximized.
    pub(super) fn draw_hyper_widgets(&mut self) {
        if self.width < 760 || self.height < 480 {
            return;
        }
        let x = 22usize;
        let y = HYPER_TOP_H + 22;
        let cw = 216usize;
        let dt = rtc::now();

        // Card 1: Clock & Date / Next
        let c1_h = 122usize;
        self.fill_aurora_round_rect(x, y, cw, c1_h, (24, 28, 44), 220, 18);
        self.fill_aurora_round_rect(x + 1, y + 1, cw - 2, c1_h - 2, (28, 32, 50), 224, 17);
        let time_str = format!("{:02}:{:02}", dt.hour, dt.minute);
        let date_str = format!("{:02}/{:02}/{:04}", dt.day, dt.month, dt.year);
        self.draw_text_bold(x + 18, y + 16, "AGORA", 10, (158, 178, 255), 80);
        self.draw_text_bold(x + 18, y + 34, &time_str, 26, (242, 244, 252), 140);
        self.draw_text_aa(x + 18, y + 72, &date_str, 12, (176, 184, 212), 160);
        // Subtle lavender badge
        self.fill_aurora_round_rect(x + 18, y + 92, 112, 18, (64, 82, 138), 235, 9);
        self.draw_text_aa(x + 28, y + 94, "Yasmin Hyper", 10, (232, 238, 255), 96);

        // Card 2: System & Battery status
        let y2 = y + c1_h + 14;
        let c2_h = 104usize;
        self.fill_aurora_round_rect(x, y2, cw, c2_h, (24, 28, 44), 220, 18);
        self.draw_text_bold(x + 18, y2 + 14, "SISTEMA", 10, (158, 178, 255), 80);
        let bat = match self.network.radio.battery {
            Battery::Reading { percent, .. } => percent as usize,
            _ => 100,
        };
        let bat_txt = format!("Bateria: {}%", bat);
        self.draw_text_aa(x + 18, y2 + 34, &bat_txt, 12, (234, 238, 250), 160);
        self.fill_aurora_round_rect(x + 18, y2 + 54, cw - 36, 10, (44, 50, 72), 255, 5);
        let fill_w = ((cw - 36) * bat.min(100)) / 100;
        self.fill_aurora_round_rect(x + 18, y2 + 54, fill_w.max(8), 10, (148, 182, 255), 255, 5);
        let mode_lbl = if self.dark_theme { "Tema Escuro ativo" } else { "Tema Claro ativo" };
        self.draw_text_aa(x + 18, y2 + 76, mode_lbl, 11, (168, 176, 204), 180);

        // Card 3: Quick action pills
        let y3 = y2 + c2_h + 14;
        let c3_h = 112usize;
        self.fill_aurora_round_rect(x, y3, cw, c3_h, (24, 28, 44), 220, 18);
        self.draw_text_bold(x + 18, y3 + 14, "ATALHOS", 10, (158, 178, 255), 80);
        let pills = [("Arquivos", 0usize), ("Terminal", 1), ("Loja", 2), ("Config.", 3)];
        for (i, (label, _)) in pills.iter().enumerate() {
            let px = x + 14 + (i % 2) * 96;
            let py = y3 + 36 + (i / 2) * 34;
            let hot = self.cursor_x >= px && self.cursor_x < px + 88 && self.cursor_y >= py && self.cursor_y < py + 26;
            self.fill_aurora_round_rect(
                px,
                py,
                88,
                26,
                if hot { (82, 102, 168) } else { (44, 50, 74) },
                240,
                13,
            );
            self.draw_text_aa(px + 14, py + 6, label, 11, (238, 240, 250), 68);
        }
    }

    /// Draw the sleek centered Googlebook OS-inspired floating capsule dock.
    pub(super) fn draw_hyper_dock(&mut self) {
        self.sync_taskbar_order();
        let d = self.hyper_dock_rect();
        // Soft drop shadow (2px flat offset — zero blur overhead)
        self.fill_aurora_round_rect(d.x, d.y + 3, d.w, d.h, (0, 0, 0), 92, 22);
        self.fill_aurora_round_rect(d.x, d.y, d.w, d.h, (22, 24, 36), 232, 22);
        self.fill_aurora_round_rect(d.x + 1, d.y + 1, d.w - 2, d.h - 2, (30, 33, 48), 220, 21);

        let mut cx = d.x + 12;
        let iy = d.y + 8;

        // 0. Launcher pill (Yasmin OS logo)
        let l_hot = self.menu_open || (self.cursor_x >= cx && self.cursor_x < cx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h);
        self.fill_aurora_round_rect(
            cx,
            d.y + 6,
            36,
            36,
            if self.menu_open { (122, 146, 232) } else if l_hot { (56, 62, 92) } else { (42, 46, 66) },
            255,
            18,
        );
        qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_orb, cx + 6, d.y + 12, 24, 24);
        cx += 44;

        // 1..=5. Pinned quick apps
        let pinned_icons = [
            &self.theme.folder,
            &self.theme.browser,
            &self.theme.console,
            &self.theme.file,
            &self.theme.control,
        ];
        for (i, icon) in pinned_icons.iter().enumerate() {
            let hot = self.cursor_x >= cx && self.cursor_x < cx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h;
            if hot {
                self.fill_aurora_round_rect(cx, d.y + 6, 36, 36, (56, 62, 92), 210, 12);
            }
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 4, iy, 28, 28);
            let _ = i;
            cx += 44;
        }

        // Divider before open windows
        if !self.taskbar_order.is_empty() {
            self.fill_rect_alpha(cx - 2, d.y + 12, 1, d.h - 24, (255, 255, 255), 54);
            cx += 6;
        }

        // Open windows (up to 6)
        let active = self.top_visible_window();
        let count = self.taskbar_order.len().min(6);
        let mut ids = [WindowId::Explorer; 6];
        for i in 0..count {
            ids[i] = self.taskbar_order[i];
        }
        for id in &ids[..count] {
            let is_act = active == Some(*id);
            let is_min = self.win_min[id.index()];
            let hot = self.cursor_x >= cx && self.cursor_x < cx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h;
            if is_act || hot {
                self.fill_aurora_round_rect(
                    cx,
                    d.y + 6,
                    36,
                    36,
                    if is_act { (74, 88, 138) } else { (54, 60, 88) },
                    220,
                    12,
                );
            }
            let icon = match id {
                WindowId::Explorer => &self.theme.folder,
                WindowId::Console => &self.theme.console,
                WindowId::ControlPanel | WindowId::Personalize => &self.theme.control,
                WindowId::Notepad | WindowId::WordPad | WindowId::CodeEditor => &self.theme.file,
                WindowId::SysMonitor => &self.theme.computer,
                _ => &self.theme.logo_mini,
            };
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 6, iy + 2, 24, 24);
            // Active / open indicator dot under icon
            let dot_col = if is_act { (158, 178, 255) } else if is_min { (120, 128, 152) } else { (220, 224, 240) };
            let dot_w = if is_act { 12 } else { 4 };
            self.fill_aurora_round_rect(cx + (36 - dot_w) / 2, d.y + d.h - 5, dot_w, 3, dot_col, 255, 1);
            cx += 44;
        }

        // Right Quick Settings pill button on dock
        let qx = d.x + d.w - 46;
        let q_hot = self.hyper_quick_open || (self.cursor_x >= qx && self.cursor_x < qx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h);
        self.fill_aurora_round_rect(
            qx,
            d.y + 6,
            36,
            36,
            if self.hyper_quick_open { (158, 178, 255) } else if q_hot { (56, 62, 92) } else { (42, 46, 66) },
            255,
            18,
        );
        self.draw_text_bold(qx + 10, d.y + 16, "::", 13, if self.hyper_quick_open { (20, 22, 34) } else { (232, 236, 248) }, 20);
    }

    /// Draw the centered rounded Googlebook OS-inspired App Drawer.
    pub(super) fn draw_hyper_drawer(&mut self) {
        let r = self.hyper_drawer_rect();
        self.fill_aurora_round_rect(r.x, r.y + 4, r.w, r.h, (0, 0, 0), 110, 24);
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, (26, 28, 42), 244, 24);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, (32, 35, 52), 240, 23);

        // Capsule search bar
        let sb_x = r.x + 20;
        let sb_y = r.y + 18;
        let sb_w = r.w - 40;
        self.fill_aurora_round_rect(sb_x, sb_y, sb_w, 38, (46, 50, 74), 255, 19);
        let search_txt = if self.start_search.is_empty() {
            "Pesquisar apps e mais..."
        } else {
            &self.start_search
        };
        let search_col = if self.start_search.is_empty() { (168, 176, 204) } else { (242, 244, 252) };
        self.draw_text_aa(sb_x + 18, sb_y + 11, search_txt, 13, search_col, sb_w - 36);

        // 4 x 3 circular app grid
        let cols = 4usize;
        let cell_w = (r.w - 36) / cols;
        let cell_h = 84usize;
        let start_y = sb_y + 56;
        for (idx, (label, kind)) in DRAWER_APPS.iter().enumerate() {
            let col = idx % cols;
            let row = idx / cols;
            let ax = r.x + 18 + col * cell_w;
            let ay = start_y + row * cell_h;
            let hot = self.cursor_x >= ax && self.cursor_x < ax + cell_w && self.cursor_y >= ay && self.cursor_y < ay + cell_h;
            if hot {
                self.fill_aurora_round_rect(ax + 4, ay + 2, cell_w - 8, cell_h - 8, (54, 60, 88), 220, 14);
            }
            let cx = ax + (cell_w - 46) / 2;
            self.fill_aurora_round_rect(cx, ay + 8, 46, 46, (50, 56, 84), 240, 23);
            let icon = match kind {
                0 => &self.theme.folder,
                1 => &self.theme.browser,
                2 => &self.theme.console,
                3 => &self.theme.control,
                4 => &self.theme.file,
                5 => &self.theme.logo_orb,
                6 => &self.theme.computer,
                _ => &self.theme.logo_mini,
            };
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 9, ay + 17, 28, 28);
            self.draw_text_aa(ax + 12, ay + 59, label, 11, (232, 236, 248), cell_w - 20);
        }

        // Bottom power pill bar
        let py = r.y + r.h - 46;
        let btns = [("Bloquear", 0usize), ("Reiniciar", 1), ("Desligar", 2)];
        let bw = (r.w - 56) / 3;
        for (i, (label, _)) in btns.iter().enumerate() {
            let bx = r.x + 20 + i * (bw + 8);
            let hot = self.cursor_x >= bx && self.cursor_x < bx + bw && self.cursor_y >= py && self.cursor_y < py + 30;
            let bg = if i == 2 && hot {
                (212, 72, 86)
            } else if hot {
                (76, 88, 142)
            } else {
                (44, 48, 70)
            };
            self.fill_aurora_round_rect(bx, py, bw, 30, bg, 246, 15);
            self.draw_text_bold(bx + 22, py + 7, label, 11, (238, 240, 248), bw - 28);
        }
    }

    /// Draw the Material You Quick Settings pill popup (top-right, like Googlebook OS).
    pub(super) fn draw_hyper_quick_settings(&mut self) {
        let r = self.hyper_quick_rect();
        self.fill_aurora_round_rect(r.x, r.y + 4, r.w, r.h, (0, 0, 0), 110, 22);
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, (28, 30, 44), 246, 22);

        // Thick pill Volume slider
        let sx = r.x + 16;
        let sy = r.y + 18;
        let sw = r.w - 32;
        self.fill_aurora_round_rect(sx, sy, sw, 30, (48, 52, 76), 255, 15);
        let vol_now = audio::volume();
        let fill = (sw * (vol_now as usize).min(100)) / 100;
        self.fill_aurora_round_rect(sx, sy, fill.max(24), 30, (176, 192, 255), 255, 15);
        let vol_txt = format!("Volume: {}%", vol_now);
        self.draw_text_bold(sx + 14, sy + 7, &vol_txt, 11, (22, 24, 38), sw - 28);

        // 2x3 pill toggle grid
        let toggles = [
            ("Wi-Fi", true),
            ("Bluetooth", false),
            (if self.dark_theme { "Escuro" } else { "Claro" }, self.dark_theme),
            ("Captura", false),
            ("Tablet", self.tablet_mode),
            ("Config.", false),
        ];
        let tw = (r.w - 42) / 2;
        for (i, (label, active)) in toggles.iter().enumerate() {
            let tx = r.x + 16 + (i % 2) * (tw + 10);
            let ty = r.y + 62 + (i / 2) * 52;
            let bg = if *active { (176, 192, 255) } else { (46, 50, 72) };
            let fg = if *active { (20, 22, 36) } else { (234, 238, 248) };
            self.fill_aurora_round_rect(tx, ty, tw, 42, bg, 255, 21);
            self.draw_text_bold(tx + 18, ty + 14, label, 12, fg, tw - 28);
        }

        // Bottom shell switcher pill
        let by = r.y + r.h - 46;
        self.fill_aurora_round_rect(r.x + 16, by, r.w - 32, 32, (62, 72, 118), 255, 16);
        self.draw_text_bold(r.x + 42, by + 9, "Trocar p/ Aero (via Config.)", 11, (238, 240, 252), r.w - 60);
    }

    /// Handle left clicks on Hyper chrome (top bar, quick settings, drawer, dock, widgets).
    pub(super) fn handle_hyper_click(&mut self, mx: usize, my: usize, sh: &mut Shell) -> Option<ClickAction> {
        if !self.is_hyper() {
            return None;
        }

        // 1. Top status bar
        if my < HYPER_TOP_H {
            if mx >= self.width.saturating_sub(148) {
                self.hyper_quick_open = !self.hyper_quick_open;
                self.menu_open = false;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
            return Some(ClickAction::None);
        }

        // 2. Quick Settings popup
        if self.hyper_quick_open {
            let r = self.hyper_quick_rect();
            if mx >= r.x && mx < r.x + r.w && my >= r.y && my < r.y + r.h {
                // Volume slider
                let sx = r.x + 16;
                let sy = r.y + 18;
                let sw = r.w - 32;
                if my >= sy && my < sy + 30 && mx >= sx && mx < sx + sw {
                    let pct = ((mx - sx) * 100 / sw.max(1)).min(100) as u8;
                    audio::set_volume(pct);
                    self.redraw_all(sh);
                    return Some(ClickAction::None);
                }
                // 2x3 pill grid
                let tw = (r.w - 42) / 2;
                for i in 0..6 {
                    let tx = r.x + 16 + (i % 2) * (tw + 10);
                    let ty = r.y + 62 + (i / 2) * 52;
                    if mx >= tx && mx < tx + tw && my >= ty && my < ty + 42 {
                        self.hyper_quick_open = false;
                        match i {
                            0 | 1 => self.open_or_focus(WindowId::ControlPanel, sh),
                            2 => {
                                self.dark_theme = !self.dark_theme;
                                self.save_theme_to_disk();
                                self.redraw_all(sh);
                            }
                            3 => self.start_snip(sh),
                            4 => self.set_tablet_mode(!self.tablet_mode, sh),
                            _ => self.open_or_focus(WindowId::ControlPanel, sh),
                        }
                        return Some(ClickAction::None);
                    }
                }
                // Bottom button: switch to Aero
                if my >= r.y + r.h - 46 {
                    self.hyper_quick_open = false;
                    self.set_desktop_shell(super::DesktopShell::Aero, sh);
                    return Some(ClickAction::None);
                }
                return Some(ClickAction::None);
            } else {
                self.hyper_quick_open = false;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
        }

        // 3. Centered App Drawer
        if self.menu_open {
            let r = self.hyper_drawer_rect();
            if mx >= r.x && mx < r.x + r.w && my >= r.y && my < r.y + r.h {
                let cols = 4usize;
                let cell_w = (r.w - 36) / cols;
                let cell_h = 84usize;
                let start_y = r.y + 74;
                for (idx, (_, kind)) in DRAWER_APPS.iter().enumerate() {
                    let ax = r.x + 18 + (idx % cols) * cell_w;
                    let ay = start_y + (idx / cols) * cell_h;
                    if mx >= ax && mx < ax + cell_w && my >= ay && my < ay + cell_h {
                        self.menu_open = false;
                        match kind {
                            0 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                            1 => return Some(self.launch_internet(sh)),
                            2 => self.open_or_focus(WindowId::Console, sh),
                            3 => self.open_or_focus(WindowId::ControlPanel, sh),
                            4 => self.open_or_focus(WindowId::Notepad, sh),
                            5 => self.open_or_focus(WindowId::Store, sh),
                            6 => self.open_or_focus(WindowId::SysMonitor, sh),
                            7 => self.open_or_focus(WindowId::MediaPlayer, sh),
                            8 => self.open_or_focus(WindowId::CalcSheet, sh),
                            9 => self.open_or_focus(WindowId::CodeEditor, sh),
                            10 => self.open_or_focus(WindowId::MailApp, sh),
                            _ => self.open_or_focus(WindowId::VaultApp, sh),
                        }
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                }
                // Power pills
                let py = r.y + r.h - 46;
                let bw = (r.w - 56) / 3;
                if my >= py && my < py + 30 {
                    for i in 0..3 {
                        let bx = r.x + 20 + i * (bw + 8);
                        if mx >= bx && mx < bx + bw {
                            self.menu_open = false;
                            return Some(match i {
                                0 => { self.lock_session(sh); ClickAction::None }
                                1 => ClickAction::Reboot,
                                _ => ClickAction::Shutdown,
                            });
                        }
                    }
                }
                return Some(ClickAction::None);
            }
            // Click outside drawer closes it
            self.menu_open = false;
            self.redraw_all(sh);
            return Some(ClickAction::None);
        }

        // 4. Floating capsule dock
        let d = self.hyper_dock_rect();
        if mx >= d.x && mx < d.x + d.w && my >= d.y && my < d.y + d.h {
            let rel = mx - d.x;
            // Right Quick Settings pill
            if mx >= d.x + d.w - 48 {
                self.hyper_quick_open = !self.hyper_quick_open;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
            // Launcher pill
            if rel < 52 {
                self.menu_open = !self.menu_open;
                self.hyper_quick_open = false;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
            // 5 pinned apps
            let p_idx = (rel.saturating_sub(56)) / 44;
            if p_idx < DOCK_PINNED_COUNT {
                match p_idx {
                    0 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                    1 => return Some(self.launch_internet(sh)),
                    2 => self.open_or_focus(WindowId::Console, sh),
                    3 => self.open_or_focus(WindowId::Notepad, sh),
                    _ => self.open_or_focus(WindowId::ControlPanel, sh),
                }
                return Some(ClickAction::None);
            }
            // Open window icons
            let o_idx = p_idx - DOCK_PINNED_COUNT;
            if let Some(&id) = self.taskbar_order.get(o_idx) {
                self.open_or_focus(id, sh);
                return Some(ClickAction::None);
            }
            return Some(ClickAction::None);
        }

        // 5. Desktop quick-action widget pills (when no window covers them)
        if !self.has_maximized_window() && self.width >= 760 && self.height >= 480 {
            let y3 = HYPER_TOP_H + 22 + 122 + 14 + 104 + 14;
            let x = 22usize;
            for i in 0..4 {
                let px = x + 14 + (i % 2) * 96;
                let py = y3 + 36 + (i / 2) * 34;
                if mx >= px && mx < px + 88 && my >= py && my < py + 26 {
                    match i {
                        0 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                        1 => self.open_or_focus(WindowId::Console, sh),
                        2 => self.open_or_focus(WindowId::Store, sh),
                        _ => self.open_or_focus(WindowId::ControlPanel, sh),
                    }
                    return Some(ClickAction::None);
                }
            }
        }

        None
    }
}
