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

/// Entries shown in the centered Hyper App Drawer (label, keywords, id).
const DRAWER_APPS: [(&str, &str, u8); 16] = [
    ("Arquivos", "arquivos explorer pasta files", 0),
    ("Internet", "internet firefox browser web net", 1),
    ("Terminal", "terminal console cmd shell", 2),
    ("Config.", "configuracoes settings painel", 3),
    ("Notas", "notas notepad editor texto", 4),
    ("Loja", "loja store apps jogos", 5),
    ("Sistema", "sistema monitor cpu ram", 6),
    ("Mídia", "midia media player video som", 7),
    ("Planilha", "planilha calc csv excel", 8),
    ("Código", "codigo code ide rust", 9),
    ("E-mail", "email mail correio", 10),
    ("Cofre", "cofre vault senhas", 11),
    ("Agenda", "agenda calendar calendario", 12),
    ("Relógio", "relogio clock alarme", 13),
    ("Tarefas", "tarefas task manager processos", 14),
    ("Notícias", "noticias news rss", 15),
];

/// Right-side circular desktop shortcuts (Googlebook OS style: 2 columns x 3 rows).
const RIGHT_SHORTCUTS: [(&str, u8); 6] = [
    ("Arquivos", 0),
    ("Internet", 1),
    ("Terminal", 2),
    ("Notas", 4),
    ("Loja", 5),
    ("Config.", 3),
];

fn drawer_category(kind: u8) -> u8 {
    match kind {
        0 | 1 | 2 | 3 | 5 | 6 => 1, // Sistema
        4 | 8 | 9 | 10 | 14 => 2, // Produtividade
        _ => 3, // Mídia e utilitários
    }
}

fn matches_drawer_query(label: &str, keywords: &str, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let ql = q.to_ascii_lowercase();
    label.to_ascii_lowercase().contains(&ql) || keywords.contains(&ql)
}

impl Desktop {
    /// Bounding rectangle of the floating capsule dock centered at the bottom (responsive across 800x600 .. 1920x1080).
    pub(super) fn hyper_dock_rect(&self) -> WindowRect {
        let open_count = self.taskbar_order.len().min(6);
        let pin_count = self.hyper_dock_apps.iter().take_while(|&&id| id != u8::MAX).count();
        let items = 1 /* launcher */ + pin_count + open_count + 1 /* quick settings */;
        let step = if self.width < 800 { 38 } else if self.width >= 1600 { 48 } else { 44 };
        let divider_pad = if open_count > 0 { 10 } else { 0 };
        let w = (items * step + 28 + divider_pad).min(self.width.saturating_sub(20));
        let h = if self.width >= 1600 { HYPER_DOCK_H + 4 } else { HYPER_DOCK_H };
        let x = (self.width.saturating_sub(w)) / 2;
        let y = self.height.saturating_sub(h + HYPER_DOCK_MARGIN_B);
        WindowRect { x, y, w, h }
    }

    /// Bounding rectangle of the centered Hyper App Drawer card (adapts gracefully to Full HD and compact screens).
    pub(super) fn hyper_drawer_rect(&self) -> WindowRect {
        let target_w = if self.width >= 1600 { 600 } else { 540 };
        let target_h = if self.height >= 960 { 620 } else { 560 };
        let w = target_w.min(self.width.saturating_sub(32));
        let h = target_h.min(self.height.saturating_sub(HYPER_TOP_H + HYPER_DOCK_H + 34));
        let x = (self.width.saturating_sub(w)) / 2;
        let dock = self.hyper_dock_rect();
        let y = dock.y.saturating_sub(h + 14).max(HYPER_TOP_H + 10);
        WindowRect { x, y, w, h }
    }

    /// Bounding rectangle of the top-right Quick Settings pill popup.
    pub(super) fn hyper_quick_rect(&self) -> WindowRect {
        let w = 296usize.min(self.width.saturating_sub(24));
        let h = 368usize.min(self.height.saturating_sub(HYPER_TOP_H + HYPER_DOCK_H + 24)).max(280);
        let x = self.width.saturating_sub(w + 12);
        let y = HYPER_TOP_H + 8;
        WindowRect { x, y, w, h }
    }

    /// Bounding rectangle of the top-left Notification & Calendar Center popup.
    pub(super) fn hyper_notif_rect(&self) -> WindowRect {
        let w = 316usize.min(self.width.saturating_sub(24));
        let h = 324usize.min(self.height.saturating_sub(HYPER_TOP_H + HYPER_DOCK_H + 24)).max(250);
        WindowRect { x: 12, y: HYPER_TOP_H + 8, w, h }
    }

    /// Redraw and flush only the Hyper top status bar (dirty-rect fast path).
    pub(super) fn redraw_hyper_top_bar_only(&mut self) {
        self.restore_wallpaper_rect(0, 0, self.width, HYPER_TOP_H);
        self.draw_hyper_top_bar();
        self.present_rect(0, 0, self.width, HYPER_TOP_H);
    }

    /// Redraw and flush only the Hyper dock area (dirty-rect fast path).
    pub(super) fn redraw_hyper_dock_only(&mut self) {
        let d = self.hyper_dock_rect();
        let pad_y = d.y.saturating_sub(2);
        let pad_h = (d.h + 10).min(self.height.saturating_sub(pad_y));
        self.restore_wallpaper_rect(d.x, pad_y, d.w, pad_h);
        self.draw_hyper_dock();
        self.present_rect(d.x, pad_y, d.w, pad_h);
    }

    /// Helper: draw a lightweight drop shadow only when `hyper_reduced_fx` is off.
    #[inline]
    fn hyper_shadow(&mut self, r: WindowRect, offset_y: usize, alpha: u8, radius: i32) {
        if !self.hyper_reduced_fx {
            self.fill_aurora_round_rect(r.x, r.y + offset_y, r.w, r.h, (0, 0, 0), alpha, radius);
        }
    }

    /// Draw the minimal Googlebook OS-style top status bar (no blur, fast solid/translucent strip).
    pub(super) fn draw_hyper_top_bar(&mut self) {
        let w = self.width;
        let pal = self.ui_palette();
        self.fill_rect_alpha(0, 0, w, HYPER_TOP_H, (10, 12, 22), 182);
        self.fill_rect_alpha(0, HYPER_TOP_H.saturating_sub(1), w, 1, (255, 255, 255), 24);

        let dt = rtc::read_datetime();
        let clock = format!("{:02}:{:02}  {:02}/{:02}", dt.hour, dt.minute, dt.day, dt.month);
        let clk_hot = self.hyper_notif_open
            || (self.cursor_x < 138 && self.cursor_y < HYPER_TOP_H);
        if clk_hot {
            self.fill_aurora_round_rect(8, 4, 124, HYPER_TOP_H - 8, if self.hyper_notif_open { pal.accent_soft } else { (46, 52, 76) }, 228, 10);
        }
        self.draw_text_bold(16, 7, &clock, 12, (238, 240, 248), 110);
        if self.notifications.unread_count() > 0 && !self.dnd_mode {
            self.fill_aurora_round_rect(118, 10, 8, 8, pal.accent, 255, 4);
        }

        // Center Workspace Overview pill ("Área X") — hidden only on ultra-narrow screens
        if w >= 560 {
            let ov_w = 72usize;
            let ov_x = (w.saturating_sub(ov_w)) / 2;
            let ov_hot = self.visual.overview || (self.cursor_x >= ov_x && self.cursor_x < ov_x + ov_w && self.cursor_y < HYPER_TOP_H);
            if ov_hot {
                self.fill_aurora_round_rect(ov_x, 4, ov_w, HYPER_TOP_H - 8, if self.visual.overview { pal.accent_soft } else { (46, 52, 76) }, 228, 10);
            }
            let ov_lbl = format!("Área {}", self.active_workspace + 1);
            self.draw_text_bold(ov_x + 16, 7, &ov_lbl, 11, (226, 232, 248), 52);
        }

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
        let wifi_connected = self.network.radio.rows.iter().any(|row| row.connected);
        let ethernet = crate::net::status().is_some_and(|status| status.link_up);
        let (net_label, net_color) = if wifi_connected { ("Wi-Fi", (126, 224, 170)) }
            else if ethernet { ("LAN", (126, 224, 170)) }
            else if self.network.radio.state == crate::drivers::wifi::State::Loading { ("…", (216, 220, 236)) }
            else if matches!(self.network.radio.state, crate::drivers::wifi::State::Unavailable | crate::drivers::wifi::State::Failed) { ("Off", (238, 164, 164)) }
            else { ("Wi-Fi", (216, 220, 236)) };
        self.draw_text_bold(pill_x + 9, 7, net_label, 10, net_color, 34);
        let vol_lbl = format!("{}%", audio::volume());
        self.draw_text_aa(pill_x + 48, 7, &vol_lbl, 10, (198, 206, 232), 30);
        let bat_pct = match self.network.radio.battery {
            Battery::Reading { percent, .. } => Some(percent as usize),
            _ => None,
        };
        let bat_x = pill_x + 84;
        self.fill_aurora_round_rect(bat_x, 9, 20, 10, (120, 130, 158), 210, 3);
        self.fill_aurora_round_rect(bat_x + 1, 10, 18, 8, (22, 26, 40), 255, 2);
        self.fill_rect_alpha(bat_x + 20, 12, 2, 4, (148, 158, 186), 210);
        if let Some(pct) = bat_pct {
            let bat_fill = (pct * 16 / 100).max(2);
            let bat_col = if pct >= 50 { (116, 220, 154) } else if pct >= 20 { (238, 188, 106) } else { (238, 108, 112) };
            self.fill_aurora_round_rect(bat_x + 2, 11, bat_fill, 6, bat_col, 255, 1);
            self.draw_text_bold(bat_x + 25, 7, &format!("{}%", pct), 9, (226, 230, 246), 24);
        } else {
            self.fill_aurora_round_rect(bat_x + 2, 11, 16, 6, (124, 198, 174), 220, 1);
            self.draw_text_bold(bat_x + 26, 7, "AC", 9, (198, 210, 234), 22);
        }
    }

    /// Draw Material You desktop widget cards on the left side when no window is maximized.
    pub(super) fn draw_hyper_widgets(&mut self) {
        if self.width < 760 || self.height < 480 {
            return;
        }
        let pal = self.ui_palette();
        let x = 22usize;
        let y = HYPER_TOP_H + 22;
        let cw = 216usize;
        let dt = rtc::read_datetime();
        let c1_h = 122usize;
        let y2 = y + c1_h + 14;
        let c2_h = 104usize;
        let y3 = y2 + c2_h + 14;
        let c3_h = 112usize;
        let y4 = y3 + c3_h + 14;

        if self.hyper_widget_mask & 1 != 0 {
            // Card 1: Clock & Date / Next (click opens ClockApp)
            self.fill_aurora_round_rect(x, y, cw, c1_h, (66, 74, 108), 160, 18);
            self.fill_aurora_round_rect(x + 1, y + 1, cw - 2, c1_h - 2, (26, 30, 48), 228, 17);
            let time_str = format!("{:02}:{:02}", dt.hour, dt.minute);
            let date_str = format!("{:02}/{:02}/{:04}", dt.day, dt.month, dt.year);
            self.draw_text_bold(x + 18, y + 16, "AGORA", 10, pal.accent, 80);
        self.fill_aurora_round_rect(x + cw - 30, y + 8, 18, 18, (64, 48, 102), 255, 9);
        self.draw_text_bold(x + cw - 24, y + 11, "−", 11, (240, 232, 255), 10);
            self.draw_text_bold(x + 18, y + 34, &time_str, 26, (242, 244, 252), 140);
            self.draw_text_aa(x + 18, y + 72, &date_str, 12, (176, 184, 212), 160);
            // Dynamic Material You theme badge (always high contrast!)
            let theme_name = super::aurora::HYPER_THEMES[self.aurora_accent % super::aurora::HYPER_THEMES.len()].0;
            self.fill_aurora_round_rect(x + 18, y + 92, 134, 18, (54, 68, 122), 255, 9);
            self.draw_text_bold(x + 28, y + 95, &format!("Hyper • {}", theme_name), 10, (240, 244, 255), 118);

        }

        if self.hyper_widget_mask & 2 != 0 {
            // Card 2: System & Battery status (click opens TaskManager)
            self.fill_aurora_round_rect(x, y2, cw, c2_h, (66, 74, 108), 160, 18);
            self.fill_aurora_round_rect(x + 1, y2 + 1, cw - 2, c2_h - 2, (26, 30, 48), 228, 17);
            self.draw_text_bold(x + 18, y2 + 14, "SISTEMA", 10, pal.accent, 80);
        self.fill_aurora_round_rect(x + cw - 30, y2 + 8, 18, 18, (64, 48, 102), 255, 9);
        self.draw_text_bold(x + cw - 24, y2 + 11, "−", 11, (240, 232, 255), 10);
            let bat = match self.network.radio.battery {
                Battery::Reading { percent, .. } => percent as usize,
                _ => 100,
            };
            let cpu = crate::arch::cpu_meter::current_percent();
            let mem = crate::memory::pmm::current_stats();
            let (used_mb, total_mb, mem_pct) = mem.map_or((0, 0, 0), |m| {
                let total = m.total_usable_bytes / (1024 * 1024);
                let used = m.total_usable_bytes.saturating_sub(m.free_bytes) / (1024 * 1024);
                (used, total, if total == 0 { 0 } else { (used * 100 / total).min(100) })
            });
            self.draw_text_aa(x + 18, y2 + 34, &format!("CPU {}%   RAM {}/{} MB", cpu, used_mb, total_mb), 11, (234, 238, 250), 184);
            self.fill_aurora_round_rect(x + 18, y2 + 52, cw - 36, 8, (44, 50, 72), 255, 4);
            self.fill_aurora_round_rect(x + 18, y2 + 52, ((cw - 36) * mem_pct as usize / 100).max(6), 8, pal.accent, 255, 4);
            let status = format!("Bateria {}%  •  Disco {}", bat, if crate::drivers::has_storage() { "conectado" } else { "indisponível" });
            self.draw_text_aa(x + 18, y2 + 70, &status, 10, (168, 176, 204), 184);

        }

        if self.hyper_widget_mask & 4 != 0 {
            // Card 3: Quick action pills
            self.fill_aurora_round_rect(x, y3, cw, c3_h, (66, 74, 108), 160, 18);
            self.fill_aurora_round_rect(x + 1, y3 + 1, cw - 2, c3_h - 2, (26, 30, 48), 228, 17);
            self.draw_text_bold(x + 18, y3 + 14, "ATALHOS", 10, pal.accent, 80);
        self.fill_aurora_round_rect(x + cw - 30, y3 + 8, 18, 18, (64, 48, 102), 255, 9);
        self.draw_text_bold(x + cw - 24, y3 + 11, "−", 11, (240, 232, 255), 10);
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
                    if hot { pal.accent_soft } else { (44, 50, 74) },
                    240,
                    13,
                );
                self.draw_text_aa(px + 14, py + 6, label, 11, (238, 240, 250), 68);
            }

        }

        if self.hyper_widget_mask & 8 != 0 {
            // Card 4: Interactive Media / Volume control pill bar (if height permits)
            let c4_h = 56usize;
            if y4 + c4_h + HYPER_DOCK_H + 18 <= self.height {
                self.fill_aurora_round_rect(x, y4, cw, c4_h, (66, 74, 108), 160, 18);
                self.fill_aurora_round_rect(x + 1, y4 + 1, cw - 2, c4_h - 2, (26, 30, 48), 228, 17);
                let vol = audio::volume();
                self.fill_aurora_round_rect(x + 12, y4 + 14, 28, 28, (46, 52, 78), 255, 14);
                self.draw_text_bold(x + 22, y4 + 20, "-", 13, (238, 240, 252), 16);
                self.draw_text_bold(x + 50, y4 + 21, &format!("Vol {}%", vol), 11, (234, 238, 252), 62);
                self.fill_aurora_round_rect(x + 114, y4 + 14, 28, 28, (46, 52, 78), 255, 14);
                self.draw_text_bold(x + 123, y4 + 20, "+", 13, (238, 240, 252), 16);
                self.fill_aurora_round_rect(x + 150, y4 + 14, 54, 28, pal.accent, 255, 14);
                self.draw_text_bold(x + 160, y4 + 21, "Mídia", 11, (20, 22, 36), 40);
            }        }
    }

    /// Draw the sleek centered Googlebook OS-inspired floating capsule dock.
    pub(super) fn draw_hyper_dock(&mut self) {
        self.sync_taskbar_order();
        let d = self.hyper_dock_rect();
        self.hyper_shadow(d, 4, 110, 24);
        self.fill_aurora_round_rect(d.x, d.y, d.w, d.h, (72, 78, 106), 110, 24);
        self.fill_aurora_round_rect(d.x + 1, d.y + 1, d.w - 2, d.h - 2, (20, 22, 32), 232, 23);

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

        // Pinned applications. Edit mode marks each icon and lets clicks rotate the order.
        let pinned_copy = self.hyper_dock_apps;
        for &kind in pinned_copy.iter().take_while(|&&id| id != u8::MAX) {
            let hot = self.cursor_x >= cx && self.cursor_x < cx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h;
            if hot || self.hyper_dock_edit {
                self.fill_aurora_round_rect(cx, d.y + 6, 36, 36, if self.hyper_dock_edit { (92, 76, 132) } else { (56, 62, 92) }, 220, 12);
            }
            let icon = match kind {
                0 => &self.theme.folder,
                1 => &self.theme.browser,
                2 => &self.theme.console,
                3 => &self.theme.control,
                4 | 8 | 9 => &self.theme.file,
                5 => &self.theme.logo_orb,
                _ => &self.theme.computer,
            };
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 4, iy, 28, 28);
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
            let is_min = self.minimized[id.index()];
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
        let mut r = self.hyper_drawer_rect();
        let (slide, opacity) = self.start_animation();
        r.y = r.y.saturating_add(slide);
        self.hyper_shadow(r, 6, 130, 26);
        let pal = self.ui_palette();
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, (72, 78, 106), (130u16 * opacity as u16 / 255) as u8, 26);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, (22, 24, 34), opacity.max(236), 25);

        // Capsule search bar with clear button when active
        let sb_x = r.x + 22;
        let sb_y = r.y + 18;
        let sb_w = r.w - 44;
        self.fill_aurora_round_rect(sb_x, sb_y, sb_w, 38, (36, 40, 56), 255, 19);
        let search_txt = if self.start_search.is_empty() {
            alloc::string::String::from("Pesquisar apps e mais...")
        } else {
            format!("{}|", self.start_search)
        };
        let search_col = if self.start_search.is_empty() { (166, 174, 200) } else { (244, 246, 255) };
        self.draw_text_aa(sb_x + 18, sb_y + 11, &search_txt, 13, search_col, sb_w - 64);
        if !self.start_search.is_empty() {
            let cx = sb_x + sb_w - 30;
            self.fill_aurora_round_rect(cx, sb_y + 7, 24, 24, (64, 70, 96), 255, 12);
            self.draw_text_bold(cx + 8, sb_y + 11, "x", 12, (240, 242, 252), 14);
        }

        // Category filters sit directly below search with crisp high-contrast labels.
        let categories = [("Todos", 0u8), ("Sistema", 1), ("Produtiv.", 2), ("Mídia", 3)];
        let cat_w = (sb_w / 5).max(1);
        for (i, (label, id)) in categories.iter().enumerate() {
            let cx = sb_x + i * cat_w;
            let selected = self.hyper_drawer_category == *id;
            let bg = if selected { pal.accent } else { (38, 42, 58) };
            let fg = if selected { (18, 20, 30) } else { (222, 228, 244) };
            self.fill_aurora_round_rect(cx, sb_y + 46, cat_w.saturating_sub(6), 24, bg, 255, 12);
            self.draw_text_bold(cx + 12, sb_y + 52, label, 10, fg, cat_w.saturating_sub(18));
        }
        let edit_x = sb_x + cat_w * 4;
        let edit_bg = if self.hyper_dock_edit { pal.accent } else { (38, 42, 58) };
        let edit_fg = if self.hyper_dock_edit { (18, 20, 30) } else { (214, 220, 238) };
        self.fill_aurora_round_rect(edit_x, sb_y + 46, cat_w.saturating_sub(4), 24, edit_bg, 255, 12);
        self.draw_text_bold(edit_x + 12, sb_y + 52, if self.hyper_dock_edit { "Concluir" } else { "Editar" }, 10, edit_fg, cat_w.saturating_sub(18));

        // Balanced 4-column Googlebook OS app grid (4x4 = 16 apps fills the drawer cleanly).
        let cols = if r.w >= 380 { 4usize } else { 3 };
        let cell_w = (r.w - 40) / cols;
        let cell_h = 84usize;
        let start_y = sb_y + 84;
        let mut shown = 0usize;
        for &(label, keywords, kind) in DRAWER_APPS.iter() {
            if !matches_drawer_query(label, keywords, &self.start_search)
                || (self.hyper_drawer_category != 0 && drawer_category(kind) != self.hyper_drawer_category) {
                continue;
            }
            let col = shown % cols;
            let row = shown / cols;
            let ax = r.x + 20 + col * cell_w;
            let ay = start_y + row * cell_h;
            if ay + cell_h > r.y + r.h - 54 {
                break;
            }
            let hot = self.cursor_x >= ax && self.cursor_x < ax + cell_w && self.cursor_y >= ay && self.cursor_y < ay + cell_h;
            if hot {
                self.fill_aurora_round_rect(ax + 6, ay + 2, cell_w - 12, cell_h - 6, (56, 62, 86), 190, 16);
            }
            let cx = ax + (cell_w - 48) / 2;
            let badge_col = match kind {
                0 => (58, 118, 224),   // Arquivos (blue)
                1 => (48, 158, 198),   // Internet (cyan)
                2 => (54, 68, 92),     // Terminal (slate)
                3 => (82, 98, 172),    // Config (indigo)
                4 => (218, 158, 48),   // Notas (amber)
                5 => (116, 74, 206),   // Loja (violet)
                6 => (42, 148, 132),   // Sistema (teal)
                7 => (218, 78, 92),    // Mídia (coral)
                8 => (42, 156, 92),    // Planilha (emerald)
                9 => (96, 84, 212),    // Código (purple)
                10 => (56, 132, 222),  // E-mail (sky)
                11 => (196, 142, 38),  // Cofre (gold)
                12 => (62, 138, 218),  // Agenda (blue)
                13 => (212, 102, 68),  // Relógio (orange)
                14 => (48, 148, 126),  // Tarefas (teal)
                _ => (188, 72, 128),   // Notícias (rose)
            };
            self.fill_aurora_round_rect(cx, ay + 8, 48, 48, badge_col, 248, 24);
            let short = match kind {
                0..=6 => None,
                7 => Some("M"),
                8 => Some("X"),
                9 => Some("<>"),
                10 => Some("@"),
                11 => Some("#"),
                12 => Some("31"),
                13 => Some("12"),
                14 => Some("OK"),
                _ => Some("N"),
            };
            if let Some(txt) = short {
                let tx = cx + if txt.len() > 1 { 15 } else { 19 };
                self.draw_text_bold(tx, ay + 24, txt, 13, (255, 255, 255), 28);
            } else {
                let icon = match kind {
                    0 => &self.theme.folder,
                    1 => &self.theme.browser,
                    2 => &self.theme.console,
                    3 => &self.theme.control,
                    4 => &self.theme.file,
                    5 => &self.theme.logo_orb,
                    _ => &self.theme.computer,
                };
                qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 10, ay + 18, 28, 28);
            }
            let lw = self.font.measure_width(label, 11);
            let lx = ax + cell_w.saturating_sub(lw) / 2;
            self.draw_text_aa(lx.max(ax + 6), ay + 61, label, 11, (232, 236, 248), cell_w - 12);
            if self.hyper_dock_edit {
                let pinned = self.hyper_dock_apps.contains(&kind);
                let pin_x = cx + 32;
                self.fill_aurora_round_rect(pin_x, ay + 4, 20, 20, if pinned { pal.accent } else { (48, 52, 74) }, 255, 10);
                self.draw_text_bold(pin_x + 6, ay + 8, if pinned { "✓" } else { "+" }, 10, if pinned { (18, 20, 30) } else { (246, 248, 255) }, 12);
            }
            shown += 1;
        }
        if shown == 0 {
            self.draw_text_aa(r.x + 36, start_y + 24, "Nenhum app encontrado.", 12, (168, 176, 204), r.w - 72);
        }

        // Subtle live app/result counter above power pills
        let count_lbl = if self.hyper_dock_edit {
            format!("Modo edição  •  clique + / ✓ para fixar no dock")
        } else if self.start_search.trim().is_empty() {
            format!("{} apps", shown)
        } else {
            format!("{} resultado(s)  •  Enter abre", shown)
        };
        self.draw_text_aa(r.x + 24, r.y + r.h - 68, &count_lbl, 10, (148, 156, 184), r.w - 48);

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
        self.hyper_shadow(r, 4, 118, 22);
        let pal = self.ui_palette();
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, pal.border, 245, 22);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, pal.window_bg, 252, 21);

        // Top compact header: user pill + Privac. + Compat/Dev pill + settings gear + lock button
        let user = self.user_name.clone();
        self.draw_text_bold(r.x + 18, r.y + 14, &user, 12, (238, 240, 250), 62);
        let prv_x = r.x + r.w - 206;
        self.fill_aurora_round_rect(prv_x, r.y + 10, 56, 24, (46, 68, 78), 255, 12);
        self.draw_text_bold(prv_x + 9, r.y + 15, "Privac.", 10, (212, 244, 238), 44);
        let cmp_x = r.x + r.w - 144;
        self.fill_aurora_round_rect(cmp_x, r.y + 10, 58, 24, (54, 62, 96), 255, 12);
        self.draw_text_bold(cmp_x + 8, r.y + 15, "Compat.", 10, (226, 232, 252), 46);
        let cfg_x = r.x + r.w - 78;
        self.fill_aurora_round_rect(cfg_x, r.y + 10, 28, 24, (48, 52, 76), 255, 12);
        self.draw_text_bold(cfg_x + 8, r.y + 14, "*", 12, (226, 232, 252), 14);
        let pwr_x = r.x + r.w - 44;
        self.fill_aurora_round_rect(pwr_x, r.y + 10, 28, 24, (92, 42, 54), 255, 12);
        self.draw_text_bold(pwr_x + 9, r.y + 14, "!", 12, (255, 210, 218), 14);

        // Volume and brightness sliders use the same live settings as the system panels.
        let sx = r.x + 16;
        let sw = r.w - 32;
        let vol_y = r.y + 44;
        self.draw_text_bold(sx, vol_y, "Volume", 10, (198, 206, 232), 72);
        let bar_x = sx + 70;
        let bar_w = sw.saturating_sub(70);
        self.fill_aurora_round_rect(bar_x, vol_y + 2, bar_w, 20, (48, 52, 76), 255, 10);
        let vol_now = audio::volume() as usize;
        self.fill_aurora_round_rect(bar_x, vol_y + 2, (bar_w * vol_now / 100).max(12), 20, (176, 192, 255), 255, 10);
        let vol_txt = format!("{}%", vol_now);
        self.draw_text_bold(bar_x + 8, vol_y + 6, &vol_txt, 10, (22, 24, 38), bar_w.saturating_sub(14));

        let bri_y = r.y + 72;
        self.draw_text_bold(sx, bri_y, "Brilho", 10, (198, 206, 232), 72);
        self.fill_aurora_round_rect(bar_x, bri_y + 2, bar_w, 20, (48, 52, 76), 255, 10);
        let brightness = self.display_brightness.saturating_sub(35) as usize;
        let bright_w = bar_w * brightness / 65;
        self.fill_aurora_round_rect(bar_x, bri_y + 2, bright_w.max(12), 20, (176, 192, 255), 255, 10);
        let bri_txt = format!("{}%", self.display_brightness);
        self.draw_text_bold(bar_x + 8, bri_y + 6, &bri_txt, 10, (22, 24, 38), bar_w.saturating_sub(14));

        // Tiles open the real network panel and toggle notification, theme, effects and tablet state.
        let toggles = [
            ("Rede", false),
            ("Não perturbe", self.dnd_mode),
            (if self.dark_theme { "Tema escuro" } else { "Tema claro" }, self.dark_theme),
            ("Reduzir efeitos", self.hyper_reduced_fx),
            ("Modo tablet", self.tablet_mode),
            ("Acessibilidade", false),
        ];
        let tw = (r.w - 42) / 2;
        for (i, (label, active)) in toggles.iter().enumerate() {
            let tx = r.x + 16 + (i % 2) * (tw + 10);
            let ty = r.y + 102 + (i / 2) * 43;
            let bg = if *active { (176, 192, 255) } else { (46, 50, 72) };
            let fg = if *active { (20, 22, 36) } else { (234, 238, 248) };
            self.fill_aurora_round_rect(tx, ty, tw, 36, bg, 255, 18);
            self.draw_text_bold(tx + 12, ty + 12, label, 10, fg, tw - 22);
        }

        // Bottom row: dynamic Material You Theme cycler + Widgets toggle pill
        let by = r.y + r.h - 46;
        let half = (r.w - 40) / 2;
        let theme_name = super::aurora::HYPER_THEMES[self.aurora_accent % super::aurora::HYPER_THEMES.len()].0;
        let b1_hot = self.cursor_x >= r.x + 16 && self.cursor_x < r.x + 16 + half && self.cursor_y >= by && self.cursor_y < by + 32;
        self.fill_aurora_round_rect(
            r.x + 16,
            by,
            half,
            32,
            if b1_hot { (84, 98, 158) } else { (62, 72, 118) },
            255,
            16,
        );
        self.draw_text_bold(r.x + 26, by + 9, theme_name, 11, (238, 240, 252), half - 18);
        let b2x = r.x + 24 + half;
        let b2_hot = self.cursor_x >= b2x && self.cursor_x < b2x + half && self.cursor_y >= by && self.cursor_y < by + 32;
        self.fill_aurora_round_rect(
            b2x,
            by,
            half,
            32,
            if !self.hyper_widgets_hidden { (158, 178, 255) } else if b2_hot { (72, 82, 118) } else { (46, 50, 72) },
            255,
            16,
        );
        let w_lbl = if self.hyper_widgets_hidden { "Widgets: Off" } else { "Widgets: On" };
        self.draw_text_bold(b2x + 20, by + 9, w_lbl, 11, if !self.hyper_widgets_hidden { (20, 22, 36) } else { (234, 238, 248) }, half - 24);
    }

    /// Draw the Hyper Notification & Live Calendar Center (top-left dropdown).
    pub(super) fn draw_hyper_notifications(&mut self) {
        let r = self.hyper_notif_rect();
        let pal = self.ui_palette();
        self.hyper_shadow(r, 4, 118, 22);
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, pal.border, 245, 22);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, pal.window_bg, 252, 21);

        let dt = rtc::read_datetime();
        let hdr = format!("{:02}/{:02}/{:04}", dt.day, dt.month, dt.year);
        self.draw_text_bold(r.x + 16, r.y + 14, &hdr, 14, (240, 242, 252), 120);

        // Header pills: Calendário & Limpar
        let cal_x = r.x + r.w - 154;
        self.fill_aurora_round_rect(cal_x, r.y + 10, 74, 24, pal.accent_soft, 255, 12);
        self.draw_text_bold(cal_x + 10, r.y + 15, "Calendário", 10, (238, 242, 255), 60);
        let clr_x = r.x + r.w - 72;
        self.fill_aurora_round_rect(clr_x, r.y + 10, 56, 24, (52, 56, 80), 255, 12);
        self.draw_text_bold(clr_x + 10, r.y + 15, "Limpar", 10, (226, 230, 246), 44);

        // Recent notifications stay above file activity, with a per-item dismiss control.
        self.draw_text_bold(r.x + 16, r.y + 46, "NOTIFICAÇÕES RECENTES", 10, pal.accent, r.w - 32);
        let items = self.notifications.recent_titles(3);
        let list_y = r.y + 62;
        if items.is_empty() {
            self.fill_aurora_round_rect(r.x + 14, list_y, r.w - 28, 42, (36, 40, 58), 240, 12);
            self.draw_text_bold(r.x + 26, list_y + 7, "Tudo em dia", 11, (238, 240, 250), r.w - 52);
            self.draw_text_aa(r.x + 26, list_y + 23, "Novos avisos aparecem aqui.", 10, (176, 184, 212), r.w - 52);
        } else {
            for (i, (title, msg)) in items.iter().enumerate() {
                let ny = list_y + i * 38;
                self.fill_aurora_round_rect(r.x + 14, ny, r.w - 28, 34, (36, 40, 58), 240, 10);
                self.draw_text_bold(r.x + 24, ny + 4, title, 10, (238, 240, 250), r.w - 74);
                self.draw_text_aa(r.x + 24, ny + 18, msg, 9, (172, 180, 208), r.w - 74);
                self.fill_aurora_round_rect(r.x + r.w - 42, ny + 7, 22, 20, (52, 56, 80), 255, 10);
                self.draw_text_bold(r.x + r.w - 35, ny + 11, "x", 10, (226, 230, 246), 10);
            }
        }

        // Section 2: Recent FAT32 File Watcher events + Quick Share button
        let fy_hdr = r.y + 62 + items.len().min(3) * 38 + 8;
        self.draw_text_bold(r.x + 16, fy_hdr, "ATIVIDADE DE ARQUIVOS", 10, pal.accent, 180);
        let qs_x = r.x + r.w - 98;
        self.fill_aurora_round_rect(qs_x, fy_hdr - 4, 84, 20, pal.accent_soft, 255, 10);
        self.draw_text_bold(qs_x + 10, fy_hdr, "Quick Share", 10, (238, 242, 255), 70);
        let events = crate::fs::fat32::recent_fs_events();
        if events.is_empty() {
            self.draw_text_aa(r.x + 18, fy_hdr + 20, "Nenhuma alteração recente em C:\\", 11, (162, 170, 198), r.w - 36);
        } else {
            for (i, (ev_op, ev_name)) in events.iter().rev().take(2).enumerate() {
                let ey = fy_hdr + 18 + i * 23;
                self.fill_aurora_round_rect(r.x + 14, ey, r.w - 28, 20, (32, 36, 52), 235, 8);
                let line = format!("{}  {}", ev_op, ev_name);
                self.draw_text_aa(r.x + 22, ey + 4, &line, 10, (214, 222, 246), r.w - 44);
            }
        }

        // Bottom direct switcher pills: Aero | Aurora | Backup
        let sy = r.y + r.h - 38;
        let third = (r.w - 44) / 3;
        self.fill_aurora_round_rect(r.x + 14, sy, third, 26, (44, 48, 70), 255, 13);
        self.draw_text_bold(r.x + 30, sy + 6, "Aero", 10, (230, 234, 248), third - 20);
        let ax = r.x + 22 + third;
        self.fill_aurora_round_rect(ax, sy, third, 26, (44, 48, 70), 255, 13);
        self.draw_text_bold(ax + 24, sy + 6, "Aurora", 10, (230, 234, 248), third - 20);
        let bkx = r.x + 30 + third * 2;
        self.fill_aurora_round_rect(bkx, sy, third, 26, pal.accent_soft, 255, 13);
        self.draw_text_bold(bkx + 20, sy + 6, "Backup", 10, (238, 242, 255), third - 20);
    }

    /// Handle left clicks on Hyper chrome (top bar, quick settings, drawer, dock, widgets).
    pub(super) fn handle_hyper_click(&mut self, mx: usize, my: usize, sh: &mut Shell) -> Option<ClickAction> {
        if !self.is_hyper() {
            return None;
        }

        // 1. Top status bar
        if my < HYPER_TOP_H {
            if mx >= 8 && mx < 132 {
                self.hyper_notif_open = !self.hyper_notif_open;
                if self.hyper_notif_open {
                    self.notifications.open();
                }
                self.hyper_quick_open = false;
                self.menu_open = false;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
            if mx >= self.width.saturating_sub(142) && mx < self.width.saturating_sub(10) {
                self.hyper_quick_open = !self.hyper_quick_open;
                self.hyper_notif_open = false;
                self.menu_open = false;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
        // Also make center pill click guarded by width
        if self.width >= 560 {
            let ov_w = 72usize;
            let ov_x = (self.width.saturating_sub(ov_w)) / 2;
            if mx >= ov_x && mx < ov_x + ov_w {
                self.visual.overview = !self.visual.overview;
                self.hyper_quick_open = false;
                self.hyper_notif_open = false;
                self.menu_open = false;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
        }
            return Some(ClickAction::None);
        }

        // 1b. Notification & Calendar Center popup
        if self.hyper_notif_open {
            let r = self.hyper_notif_rect();
            if mx >= r.x && mx < r.x + r.w && my >= r.y && my < r.y + r.h {
                if my >= r.y + 8 && my < r.y + 36 {
                    let cal_x = r.x + r.w - 154;
                    let clr_x = r.x + r.w - 72;
                    if mx >= cal_x && mx < cal_x + 74 {
                        self.hyper_notif_open = false;
                        self.open_or_focus(WindowId::CalendarApp, sh);
                        return Some(ClickAction::None);
                    }
                    if mx >= clr_x && mx < clr_x + 56 {
                        self.notifications.clear_all();
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                }
                // Dismiss an individual recent notification using the matching rendered row.
                let items = self.notifications.recent_titles(3);
                let list_y = r.y + 62;
                for i in 0..items.len() {
                    let ny = list_y + i * 38;
                    if mx >= r.x + r.w - 46 && mx < r.x + r.w - 14 && my >= ny && my < ny + 34 {
                        self.notifications.remove_recent(i);
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                }
                // Quick Share / Drop Zone pill
                let fy_hdr = r.y + 62 + items.len().min(3) * 38 + 8;
                let qs_x = r.x + r.w - 98;
                if my >= fy_hdr - 4 && my < fy_hdr + 18 && mx >= qs_x && mx < qs_x + 84 {
                    self.hyper_notif_open = false;
                    self.open_puter_registry(super::puter_registry::RegistryTab::ServicesDrop, sh);
                    return Some(ClickAction::None);
                }
                // Direct switcher pills: Aero | Aurora | Backup
                let sy = r.y + r.h - 38;
                if my >= sy && my < sy + 26 {
                    let third = (r.w - 44) / 3;
                    if mx >= r.x + 14 && mx < r.x + 14 + third {
                        self.hyper_notif_open = false;
                        self.set_desktop_shell(super::DesktopShell::Aero, sh);
                        return Some(ClickAction::None);
                    }
                    let ax = r.x + 22 + third;
                    if mx >= ax && mx < ax + third {
                        self.hyper_notif_open = false;
                        self.set_desktop_shell(super::DesktopShell::Aurora, sh);
                        return Some(ClickAction::None);
                    }
                    let bkx = r.x + 30 + third * 2;
                    if mx >= bkx && mx < bkx + third {
                        self.hyper_notif_open = false;
                        self.open_or_focus(WindowId::RestoreApp, sh);
                        return Some(ClickAction::None);
                    }
                }
                return Some(ClickAction::None);
            }
            self.hyper_notif_open = false;
            self.redraw_all(sh);
            return Some(ClickAction::None);
        }

        // 2. Quick Settings popup
        if self.hyper_quick_open {
            let r = self.hyper_quick_rect();
            if mx >= r.x && mx < r.x + r.w && my >= r.y && my < r.y + r.h {
                // Header Privac. (Pledge/Unveil), Compat/Dev Center, settings & lock buttons
                if my >= r.y + 8 && my < r.y + 36 {
                    let prv_x = r.x + r.w - 206;
                    let cmp_x = r.x + r.w - 144;
                    let cfg_x = r.x + r.w - 78;
                    let pwr_x = r.x + r.w - 44;
                    if mx >= prv_x && mx < prv_x + 56 {
                        self.hyper_quick_open = false;
                        self.open_extra_tool(super::serenity_extra::ExtraTab::PledgeUnveil, sh);
                        return Some(ClickAction::None);
                    }
                    if mx >= cmp_x && mx < cmp_x + 58 {
                        self.hyper_quick_open = false;
                        self.open_dev_center(super::puter_pack::DevTab::SdkSyscalls, sh);
                        return Some(ClickAction::None);
                    }
                    if mx >= cfg_x && mx < cfg_x + 28 {
                        self.hyper_quick_open = false;
                        self.open_or_focus(WindowId::ControlPanel, sh);
                        return Some(ClickAction::None);
                    }
                    if mx >= pwr_x && mx < pwr_x + 28 {
                        self.hyper_quick_open = false;
                        self.lock_session(sh);
                        return Some(ClickAction::None);
                    }
                }
                // Volume slider
                let sx = r.x + 16;
                let sy = r.y + 44;
                let bar_x = sx + 70;
                let bar_w = (r.w - 32).saturating_sub(70);
                if my >= sy && my < sy + 24 && mx >= bar_x && mx < bar_x + bar_w {
                    let pct = ((mx - bar_x) * 100 / bar_w.max(1)).min(100) as u8;
                    audio::set_volume(pct);
                    // Dirty-rect fast path: only repaint Quick Settings + Top Bar!
                    self.draw_hyper_quick_settings();
                    self.present_rect(r.x, r.y, r.w, r.h);
                    self.redraw_hyper_top_bar_only();
                    return Some(ClickAction::None);
                }
                // Brightness slider, kept in sync with the global display setting.
                let bri_y = r.y + 72;
                let sx = r.x + 16;
                let bar_x = sx + 70;
                let bar_w = (r.w - 32).saturating_sub(70);
                if my >= bri_y && my < bri_y + 24 && mx >= bar_x && mx < bar_x + bar_w {
                    let span = bar_w.max(1);
                    self.display_brightness = (35 + (mx - bar_x).min(span) * 65 / span) as u8;
                    self.save_theme_to_disk();
                    self.redraw_all(sh);
                    return Some(ClickAction::None);
                }
                // 2x3 pill grid
                let tw = (r.w - 42) / 2;
                for i in 0..6 {
                    let tx = r.x + 16 + (i % 2) * (tw + 10);
                    let ty = r.y + 102 + (i / 2) * 43;
                    if mx >= tx && mx < tx + tw && my >= ty && my < ty + 36 {
                        self.hyper_quick_open = false;
                        match i {
                            0 => {
                                self.tray_popup = Some(super::TrayPopup::Network);
                                self.redraw_all(sh);
                            },
                            1 => {
                                self.dnd_mode = !self.dnd_mode;
                                self.redraw_all(sh);
                            }
                            2 => {
                                self.dark_theme = !self.dark_theme;
                                self.save_theme_to_disk();
                                self.redraw_all(sh);
                            }
                            3 => {
                                self.hyper_reduced_fx = !self.hyper_reduced_fx;
                                self.redraw_all(sh);
                            }
                            4 => self.set_tablet_mode(!self.tablet_mode, sh),
                            _ => {
                                self.visual.page = super::visual::AppearancePage::Options;
                                self.open_or_focus(WindowId::Personalize, sh);
                            },
                        }
                        return Some(ClickAction::None);
                    }
                }
                // Bottom row: cycle Material You theme OR toggle desktop widgets
                let by = r.y + r.h - 46;
                if my >= by && my < by + 32 {
                    let half = (r.w - 40) / 2;
                    if mx >= r.x + 16 && mx < r.x + 16 + half {
                        self.aurora_accent = (self.aurora_accent + 1) % super::aurora::HYPER_THEMES.len();
                        if self.custom_wallpaper.is_none() && self.active_wallpaper == 0 {
                            self.apply_shell_default_wallpaper();
                        }
                        self.save_theme_to_disk();
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                    let b2x = r.x + 24 + half;
                    if mx >= b2x && mx < b2x + half {
                        self.hyper_widgets_hidden = !self.hyper_widgets_hidden;
                        if !self.hyper_widgets_hidden { self.hyper_widget_mask = 0x0F; self.save_theme_to_disk(); }
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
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
            let mut r = self.hyper_drawer_rect();
            let (slide, _) = self.start_animation();
            r.y = r.y.saturating_add(slide);
            if mx >= r.x && mx < r.x + r.w && my >= r.y && my < r.y + r.h {
                // Clear search [x] button
                if !self.start_search.is_empty() {
                    let sb_x = r.x + 20;
                    let sb_y = r.y + 18;
                    let sb_w = r.w - 40;
                    let cx = sb_x + sb_w - 30;
                    if mx >= cx && mx < cx + 24 && my >= sb_y + 7 && my < sb_y + 31 {
                        self.start_search.clear();
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                }
                let sb_x = r.x + 22;
                let sb_y = r.y + 18;
                let sb_w = r.w - 44;
                let cat_w = (sb_w / 5).max(1);
                if my >= sb_y + 46 && my < sb_y + 70 {
                    let tab = mx.saturating_sub(sb_x) / cat_w;
                    if tab >= 4 {
                        self.hyper_dock_edit = !self.hyper_dock_edit;
                    } else {
                        self.hyper_drawer_category = tab as u8;
                    }
                    self.redraw_all(sh);
                    return Some(ClickAction::None);
                }
                let cols = if r.w >= 380 { 4usize } else { 3 };
                let cell_w = (r.w - 40) / cols;
                let cell_h = 84usize;
                let start_y = sb_y + 84;
                let mut shown = 0usize;
                for &(label, keywords, kind) in DRAWER_APPS.iter() {
                    if !matches_drawer_query(label, keywords, &self.start_search)
                        || (self.hyper_drawer_category != 0 && drawer_category(kind) != self.hyper_drawer_category) {
                        continue;
                    }
                    let ax = r.x + 20 + (shown % cols) * cell_w;
                    let ay = start_y + (shown / cols) * cell_h;
                    if ay + cell_h > r.y + r.h - 54 {
                        break;
                    }
                    if mx >= ax && mx < ax + cell_w && my >= ay && my < ay + cell_h {
                        if self.hyper_dock_edit {
                            if let Some(pos) = self.hyper_dock_apps.iter().position(|&id| id == kind) {
                                for j in pos..self.hyper_dock_apps.len() - 1 { self.hyper_dock_apps[j] = self.hyper_dock_apps[j + 1]; }
                                self.hyper_dock_apps[4] = u8::MAX;
                            } else if let Some(slot) = self.hyper_dock_apps.iter_mut().find(|id| **id == u8::MAX) {
                                *slot = kind;
                            } else {
                                self.hyper_dock_apps[4] = kind;
                            }
                            self.save_theme_to_disk();
                            self.redraw_all(sh);
                            return Some(ClickAction::None);
                        }
                        self.menu_open = false;
                        self.start_search.clear();
                        return Some(self.launch_hyper_app(kind, sh));
                    }
                    shown += 1;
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

        // 4. Floating capsule dock (exact coordinates matching draw_hyper_dock)
        let d = self.hyper_dock_rect();
        if mx >= d.x && mx < d.x + d.w && my >= d.y && my < d.y + d.h {
            // Right Quick Settings pill
            if mx >= d.x + d.w - 48 {
                self.hyper_quick_open = !self.hyper_quick_open;
                self.hyper_notif_open = false;
                self.menu_open = false;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
            let mut cx = d.x + 12;
            // Launcher pill
            if mx >= cx && mx < cx + 38 {
                self.menu_open = !self.menu_open;
                self.start_open_tick = if self.menu_open && !self.visual.reduce_motion { Some(crate::arch::idt::ticks()) } else { None };
                self.hyper_quick_open = false;
                self.hyper_notif_open = false;
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
            cx += 44;
            // User-pinned apps. In edit mode, clicking rotates an app to the end of the order.
            for p_idx in 0..self.hyper_dock_apps.iter().take_while(|&&id| id != u8::MAX).count() {
                if mx >= cx && mx < cx + 38 {
                    let kind = self.hyper_dock_apps[p_idx];
                    if self.hyper_dock_edit {
                        let count = self.hyper_dock_apps.iter().take_while(|&&id| id != u8::MAX).count();
                        for j in p_idx..count.saturating_sub(1) { self.hyper_dock_apps[j] = self.hyper_dock_apps[j + 1]; }
                        self.hyper_dock_apps[count - 1] = kind;
                        self.save_theme_to_disk();
                        self.redraw_all(sh);
                    } else {
                        return Some(self.launch_hyper_app(kind, sh));
                    }
                    return Some(ClickAction::None);
                }
                cx += 44;
            }
            // Divider before open windows
            if !self.taskbar_order.is_empty() {
                cx += 6;
            }
            // Open window icons (click active window minimizes it; otherwise focus/restore)
            let open_count = self.taskbar_order.len().min(6);
            for o_idx in 0..open_count {
                if mx >= cx && mx < cx + 38 {
                    if let Some(&id) = self.taskbar_order.get(o_idx) {
                        if !self.is_tablet_start_visible()
                            && self.top_visible_window() == Some(id)
                            && self.win_workspace[id.index()] == self.active_workspace
                        {
                            self.minimize_window(id, sh);
                        } else {
                            self.open_or_focus(id, sh);
                        }
                    }
                    return Some(ClickAction::None);
                }
                cx += 44;
            }
            return Some(ClickAction::None);
        }

        // 5. Desktop widgets & right-side circular icons (only when NOT covered by an open window!)
        if !self.has_maximized_window()
            && !self.point_covered_by_visible_window(mx, my)
            && self.width >= 760
            && self.height >= 480
        {
            if !self.hyper_widgets_hidden {
                let x = 22usize;
                let y = HYPER_TOP_H + 22;
                let cw = 216usize;
                // Card 1: Clock -> ClockApp
                if mx >= x && mx < x + cw && my >= y && my < y + 122 && self.hyper_widget_mask & 1 != 0 {
                    if mx >= x + cw - 34 && my < y + 30 { self.hyper_widget_mask &= !1; self.save_theme_to_disk(); self.redraw_all(sh); return Some(ClickAction::None); }
                    self.open_or_focus(WindowId::ClockApp, sh);
                    return Some(ClickAction::None);
                }
                // Card 2: System -> TaskManager
                let y2 = y + 122 + 14;
                if mx >= x && mx < x + cw && my >= y2 && my < y2 + 104 && self.hyper_widget_mask & 2 != 0 {
                    if mx >= x + cw - 34 && my < y2 + 30 { self.hyper_widget_mask &= !2; self.save_theme_to_disk(); self.redraw_all(sh); return Some(ClickAction::None); }
                    self.open_or_focus(WindowId::TaskManager, sh);
                    return Some(ClickAction::None);
                }
                // Card 3: Quick action pills
                let y3 = y2 + 104 + 14;
                if self.hyper_widget_mask & 4 != 0 && mx >= x + cw - 34 && my >= y3 && my < y3 + 30 { self.hyper_widget_mask &= !4; self.save_theme_to_disk(); self.redraw_all(sh); return Some(ClickAction::None); }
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
                // Card 4: Media / Volume bar (-, +, Mídia)
                let y4 = y3 + 112 + 14;
                if self.hyper_widget_mask & 8 != 0 && y4 + 56 + HYPER_DOCK_H + 18 <= self.height && my >= y4 && my < y4 + 56 {
                    if mx >= x + cw - 30 && my < y4 + 24 { self.hyper_widget_mask &= !8; self.save_theme_to_disk(); self.redraw_all(sh); return Some(ClickAction::None); }
                    if my < y4 + 14 || my >= y4 + 42 { return Some(ClickAction::None); }
                    if mx >= x + 12 && mx < x + 40 {
                        let v = audio::volume().saturating_sub(10);
                        audio::set_volume(v);
                        self.redraw_hyper_top_bar_only();
                        self.draw_hyper_widgets();
                        self.present_rect(x, y4, cw, 56);
                        return Some(ClickAction::None);
                    }
                    if mx >= x + 114 && mx < x + 142 {
                        let v = (audio::volume() + 10).min(100);
                        audio::set_volume(v);
                        self.redraw_hyper_top_bar_only();
                        self.draw_hyper_widgets();
                        self.present_rect(x, y4, cw, 56);
                        return Some(ClickAction::None);
                    }
                    if mx >= x + 150 && mx < x + 204 {
                        self.open_or_focus(WindowId::MediaPlayer, sh);
                        return Some(ClickAction::None);
                    }
                }
            }
            // Right-side Googlebook OS circular desktop icons
            let rx_base = self.width.saturating_sub(186);
            let ry_base = HYPER_TOP_H + 26;
            for (i, &(_, kind)) in RIGHT_SHORTCUTS.iter().enumerate() {
                let ix = rx_base + (i % 2) * 86;
                let iy = ry_base + (i / 2) * 94;
                if mx >= ix && mx < ix + 74 && my >= iy && my < iy + 80 {
                    return Some(self.launch_hyper_app(kind, sh));
                }
            }
        }

        None
    }

    /// Dismiss open Hyper popups (Quick Settings / Notification Center) on Escape.
    pub fn dismiss_hyper_popups(&mut self, sh: &Shell) -> bool {
        if self.hyper_quick_open || self.hyper_notif_open {
            self.hyper_quick_open = false;
            self.hyper_notif_open = false;
            self.redraw_all(sh);
            return true;
        }
        false
    }

    /// True if `(mx, my)` falls inside any non-minimized window on the active workspace.
    fn point_covered_by_visible_window(&self, mx: usize, my: usize) -> bool {
        self.z_order.iter().any(|&id| {
            !self.minimized[id.index()]
                && self.win_workspace[id.index()] == self.active_workspace
                && self.rects[id.index()].contains(mx, my)
        })
    }

    /// Return the first Hyper App Drawer entry matching `self.start_search`.
    pub(super) fn hyper_first_match(&self) -> Option<u8> {
        DRAWER_APPS
            .iter()
            .find(|&&(label, keywords, kind)| matches_drawer_query(label, keywords, &self.start_search)
                && (self.hyper_drawer_category == 0 || drawer_category(kind) == self.hyper_drawer_category))
            .map(|&(_, _, kind)| kind)
    }

    /// Launch a Hyper drawer/desktop app by kind id.
    pub(super) fn launch_hyper_app(&mut self, kind: u8, sh: &Shell) -> ClickAction {
        match kind {
            0 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
            1 => return self.launch_internet(sh),
            2 => self.open_or_focus(WindowId::Console, sh),
            3 => self.open_or_focus(WindowId::ControlPanel, sh),
            4 => self.open_or_focus(WindowId::Notepad, sh),
            5 => self.open_or_focus(WindowId::Store, sh),
            6 => self.open_or_focus(WindowId::SysMonitor, sh),
            7 => self.open_or_focus(WindowId::MediaPlayer, sh),
            8 => self.open_or_focus(WindowId::CalcSheet, sh),
            9 => self.open_or_focus(WindowId::CodeEditor, sh),
            10 => self.open_or_focus(WindowId::MailApp, sh),
            11 => self.open_or_focus(WindowId::VaultApp, sh),
            12 => self.open_or_focus(WindowId::CalendarApp, sh),
            13 => self.open_or_focus(WindowId::ClockApp, sh),
            14 => self.open_or_focus(WindowId::TaskManager, sh),
            _ => self.open_or_focus(WindowId::NewsApp, sh),
        }
        self.redraw_all(sh);
        ClickAction::None
    }

    /// Draw Googlebook OS-style translucent squircle shortcuts along the right edge.
    pub(super) fn draw_hyper_right_icons(&mut self) {
        if self.width < 760 || self.height < 480 {
            return;
        }
        let rx_base = self.width.saturating_sub(186);
        let ry_base = HYPER_TOP_H + 26;
        for (i, &(label, kind)) in RIGHT_SHORTCUTS.iter().enumerate() {
            let ix = rx_base + (i % 2) * 86;
            let iy = ry_base + (i / 2) * 94;
            let hot = self.cursor_x >= ix && self.cursor_x < ix + 74 && self.cursor_y >= iy && self.cursor_y < iy + 80;
            if hot {
                self.fill_aurora_round_rect(ix, iy, 74, 80, (255, 255, 255), 26, 16);
            }
            let cx = ix + 13;
            let rim = if hot { (148, 162, 208) } else { (78, 86, 118) };
            let sq_bg = if hot { (42, 48, 70) } else { (22, 26, 40) };
            self.fill_aurora_round_rect(cx, iy + 6, 48, 48, rim, if hot { 180 } else { 110 }, 16);
            self.fill_aurora_round_rect(cx + 1, iy + 7, 46, 46, sq_bg, if hot { 215 } else { 172 }, 15);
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
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 10, iy + 16, 28, 28);
            let lw = self.font.measure_width(label, 11);
            let lx = ix + 74usize.saturating_sub(lw) / 2;
            self.draw_text_shadow(lx.max(ix + 2), iy + 60, label, 11, (240, 244, 255), 70);
        }
    }
}
