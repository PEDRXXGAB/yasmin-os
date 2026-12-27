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

/// #44: Format notification age relative to system uptime.
fn format_relative_age(secs: u64) -> alloc::string::String {
    if secs < 60 {
        alloc::string::String::from("agora")
    } else if secs < 3600 {
        format!("há {}m", secs / 60)
    } else {
        format!("há {}h", secs / 3600)
    }
}

/// #41: Group notifications visually by source category.
fn notif_group(title: &str) -> (&'static str, (u8, u8, u8)) {
    let t = title.to_ascii_lowercase();
    if t.contains("rede") || t.contains("wi-fi") || t.contains("dhcp") || t.contains("ip") || t.contains("bluetooth") {
        ("Rede", (68, 178, 198))
    } else if t.contains("store") || t.contains("loja") || t.contains("ypkg") || t.contains("pacote") {
        ("Store", (142, 102, 224))
    } else if t.contains("dock") || t.contains("atalho") {
        ("Dock", (98, 138, 226))
    } else if t.contains("energia") || t.contains("bateria") {
        ("Energia", (224, 168, 68))
    } else if t.contains("cofre") || t.contains("vault") || t.contains("segur") || t.contains("firewall") {
        ("Segur.", (224, 108, 118))
    } else {
        ("Sistema", (88, 182, 136))
    }
}

/// #45: Portuguese month name for the mini monthly calendar.
fn month_name_pt(m: u8) -> &'static str {
    match m {
        1 => "Janeiro",
        2 => "Fevereiro",
        3 => "Março",
        4 => "Abril",
        5 => "Maio",
        6 => "Junho",
        7 => "Julho",
        8 => "Agosto",
        9 => "Setembro",
        10 => "Outubro",
        11 => "Novembro",
        _ => "Dezembro",
    }
}

/// #45: Days in Gregorian month (handles leap years).
fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let y = year as u32;
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// #45: Sakamoto's algorithm returning weekday (0 = Sunday .. 6 = Saturday).
fn weekday_sun0(year: u16, month: u8, day: u8) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = year as i32;
    let m = (month as usize).clamp(1, 12);
    if m < 3 {
        y -= 1;
    }
    ((y + y / 4 - y / 100 + y / 400 + T[m - 1] + day as i32).rem_euclid(7)) as usize
}

impl Desktop {
    /// Bounding rectangle of the floating capsule dock centered at the bottom (responsive across 800x600 .. 1920x1080).
    pub(super) fn hyper_dock_rect(&self) -> WindowRect {
        let open_count = self.taskbar_order.len().min(6);
        let pin_count = self.hyper_dock_apps.iter().take_while(|&&id| id != u8::MAX).count();
        let has_trash = self.width >= 640;
        let items = 1 /* launcher */ + pin_count + open_count + usize::from(has_trash) + 1 /* quick settings */;
        let step = if self.width < 800 { 38 } else if self.width >= 1600 { 48 } else { 44 };
        let divider_pad = if open_count > 0 { 10 } else { 0 };
        // #20: Dock size adapts cleanly to ui_scale_pct (Compacto / Padrão / Confortável)
        let size_bonus = if self.ui_scale_pct >= 125 { 6 } else if self.ui_scale_pct < 100 { 0 } else { 2 };
        let w = (items * step + 28 + divider_pad).min(self.width.saturating_sub(20));
        let h = (if self.width >= 1600 { HYPER_DOCK_H + 4 } else { HYPER_DOCK_H }) + size_bonus;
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
        let w = 324usize.min(self.width.saturating_sub(24));
        let h = 442usize.min(self.height.saturating_sub(HYPER_TOP_H + HYPER_DOCK_H + 24)).max(340);
        let x = self.width.saturating_sub(w + 12);
        let y = HYPER_TOP_H + 8;
        WindowRect { x, y, w, h }
    }

    /// Bounding rectangle of the top-left Notification & Calendar Center popup.
    pub(super) fn hyper_notif_rect(&self) -> WindowRect {
        let w = 328usize.min(self.width.saturating_sub(24));
        let h = 502usize.min(self.height.saturating_sub(HYPER_TOP_H + HYPER_DOCK_H + 24)).max(340);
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
        let has_max = self.z_order.iter().any(|&id| {
            !self.minimized[id.index()]
                && self.maximized[id.index()]
                && self.win_workspace[id.index()] == self.active_workspace
        });

        // #10: Auto-hide top bar in fullscreen tablet focus mode (reveal on top-edge hover or popup open)
        if self.tablet_mode
            && has_max
            && self.cursor_y > HYPER_TOP_H + 8
            && !self.hyper_quick_open
            && !self.hyper_notif_open
            && !self.menu_open
        {
            self.fill_rect_alpha(0, 0, w, 2, pal.accent, 110);
            let hx = (w.saturating_sub(48)) / 2;
            self.fill_aurora_round_rect(hx, 1, 48, 3, (226, 232, 248), 160, 1);
            return;
        }

        // #9: Dynamic bar opacity & bottom hairline when a maximized window touches the top bar
        let bar_alpha = if has_max { 238 } else { 182 };
        let line_alpha = if has_max { 72 } else { 24 };
        self.fill_rect_alpha(0, 0, w, HYPER_TOP_H, (10, 12, 22), bar_alpha);
        self.fill_rect_alpha(0, HYPER_TOP_H.saturating_sub(1), w, 1, (255, 255, 255), line_alpha);
        if has_max {
            self.fill_rect_alpha(0, HYPER_TOP_H.saturating_sub(1), w, 1, pal.accent, 52);
        }

        let dt = rtc::read_datetime();
        let clock = format!("{:02}:{:02}  {:02}/{:02}", dt.hour, dt.minute, dt.day, dt.month);
        let clk_hot = self.hyper_notif_open
            || (self.cursor_x < 138 && self.cursor_y < HYPER_TOP_H);
        if clk_hot {
            self.fill_aurora_round_rect(8, 4, 126, HYPER_TOP_H - 8, if self.hyper_notif_open { pal.accent_soft } else { (46, 52, 76) }, 228, 10);
        }
        self.draw_text_bold(16, 7, &clock, 12, (238, 240, 248), 98);

        // #6: Discreet DND indicator dot next to clock
        if self.dnd_mode {
            self.fill_aurora_round_rect(114, 9, 10, 10, (238, 162, 92), 240, 5);
            self.fill_aurora_round_rect(117, 11, 5, 5, (14, 16, 26), 255, 2);
        } else {
            // #7: Numeric unread notification micro-badge
            let unread = self.notifications.unread_count();
            if unread > 0 {
                let badge_txt = if unread > 9 {
                    alloc::string::String::from("9+")
                } else {
                    format!("{}", unread)
                };
                let bw = if badge_txt.len() > 1 { 18 } else { 14 };
                let bx = 132usize.saturating_sub(bw);
                self.fill_aurora_round_rect(bx, 7, bw, 14, pal.accent, 255, 7);
                self.draw_text_bold(bx + if badge_txt.len() > 1 { 3 } else { 4 }, 8, &badge_txt, 9, (18, 20, 30), bw);
            }
        }

        // #1: Active app indicator pill next to the clock when a window is visible
        if w >= 760 {
            if let Some(active_id) = self.top_visible_window() {
                let title = match active_id {
                    WindowId::Explorer => "Arquivos",
                    WindowId::Console => "Terminal",
                    WindowId::ControlPanel => "Configurações",
                    WindowId::Personalize => "Personalização",
                    WindowId::Notepad => "Notas",
                    WindowId::WordPad => "Editor",
                    WindowId::CodeEditor => "Código",
                    WindowId::SysMonitor => "Sistema",
                    WindowId::TaskManager => "Tarefas",
                    WindowId::Store => "Loja",
                    WindowId::MailApp => "E-mail",
                    WindowId::VaultApp => "Cofre",
                    WindowId::CalendarApp => "Agenda",
                    WindowId::ClockApp => "Relógio",
                    WindowId::NewsApp => "Notícias",
                    WindowId::MediaPlayer => "Mídia",
                    WindowId::CalcSheet => "Planilha",
                    WindowId::PhotoViewer => "Fotos",
                    _ => "Yasmin OS",
                };
                let ax = 140usize;
                let max_aw = w.saturating_sub(360).min(240).saturating_div(2).max(116);
                self.fill_aurora_round_rect(ax, 5, max_aw, HYPER_TOP_H - 10, (32, 36, 54), 178, 9);
                self.fill_aurora_round_rect(ax + 7, 11, 6, 6, pal.accent, 255, 3);
                self.draw_text_aa(ax + 18, 7, title, 11, (226, 232, 248), max_aw.saturating_sub(24));
            }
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
            // #118: Subtle live CPU/RAM pill next to center overview when Overview is open
            if self.visual.overview && w >= 920 {
                let cpu = crate::arch::cpu_meter::current_percent();
                let mem_mb = crate::memory::pmm::current_stats()
                    .map(|m| m.total_usable_bytes.saturating_sub(m.free_bytes) / (1024 * 1024))
                    .unwrap_or(0);
                let stat = format!("CPU {}% • {} MB", cpu, mem_mb);
                let sx = ov_x + ov_w + 10;
                self.fill_aurora_round_rect(sx, 5, 108, HYPER_TOP_H - 10, (32, 36, 54), 215, 9);
                self.draw_text_aa(sx + 9, 7, &stat, 9, pal.accent, 92);
            }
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

        // #8: Individual hover highlights for each segment (Wi-Fi, Volume, Battery)
        if self.cursor_y < HYPER_TOP_H && self.cursor_x >= pill_x && self.cursor_x < pill_x + pill_w && !self.hyper_quick_open {
            if self.cursor_x < pill_x + 31 {
                self.fill_aurora_round_rect(pill_x + 2, 6, 27, HYPER_TOP_H - 12, (68, 76, 108), 220, 8);
            } else if self.cursor_x < pill_x + 79 {
                self.fill_aurora_round_rect(pill_x + 34, 6, 43, HYPER_TOP_H - 12, (68, 76, 108), 220, 8);
            } else {
                self.fill_aurora_round_rect(pill_x + 82, 6, pill_w.saturating_sub(84), HYPER_TOP_H - 12, (68, 76, 108), 220, 8);
            }
        }

        // #3: Vector Wi-Fi icon (3 signal bars/arcs + base dot)
        let wifi_row = self.network.radio.rows.iter().find(|row| row.connected);
        let ethernet = crate::net::status().is_some_and(|status| status.link_up);
        let net_off = matches!(self.network.radio.state, crate::drivers::wifi::State::Unavailable | crate::drivers::wifi::State::Failed) && !ethernet;
        let net_bars: u8 = if let Some(row) = wifi_row {
            if row.signal >= 70 { 3 } else if row.signal >= 35 { 2 } else { 1 }
        } else if ethernet {
            3
        } else if self.network.radio.state == crate::drivers::wifi::State::Loading {
            1
        } else {
            2
        };
        let net_col = if wifi_row.is_some() || ethernet {
            (126, 224, 170)
        } else if net_off {
            (238, 132, 136)
        } else {
            (204, 212, 234)
        };
        let net_dim = (88, 96, 122);
        let wx = pill_x + 12;
        let wy = 18;
        // Base dot
        self.fill_rect(wx + 5, wy - 1, 2, 2, net_col);
        // Arc 1 (inner)
        let c1 = if net_bars >= 1 && !net_off { net_col } else { net_dim };
        self.fill_rect(wx + 3, wy - 4, 6, 1, c1);
        self.fill_rect(wx + 2, wy - 3, 1, 1, c1);
        self.fill_rect(wx + 9, wy - 3, 1, 1, c1);
        // Arc 2 (middle)
        let c2 = if net_bars >= 2 && !net_off { net_col } else { net_dim };
        self.fill_rect(wx + 1, wy - 7, 10, 1, c2);
        self.fill_rect(wx, wy - 6, 1, 1, c2);
        self.fill_rect(wx + 11, wy - 6, 1, 1, c2);
        // Arc 3 (outer)
        let c3 = if net_bars >= 3 && !net_off { net_col } else { net_dim };
        self.fill_rect(wx - 1, wy - 10, 14, 1, c3);
        self.fill_rect(wx - 2, wy - 9, 1, 1, c3);
        self.fill_rect(wx + 13, wy - 9, 1, 1, c3);
        if net_off {
            for k in 0..9usize {
                self.fill_rect(wx + 1 + k, wy - 9 + k, 1, 1, (242, 112, 122));
            }
        }

        // #2: Subtle dot separator between Wi-Fi and Volume
        self.fill_rect_alpha(pill_x + 31, 13, 2, 2, (206, 214, 238), 110);

        // #4: Vector Volume icon (speaker + dynamic sound waves / mute cross)
        let vol = audio::volume();
        let muted = audio::is_muted() || vol == 0;
        let v_col = if muted { (238, 138, 142) } else { (214, 222, 244) };
        let vx = pill_x + 40;
        let vy = 10;
        // Speaker body
        self.fill_rect(vx, vy + 2, 3, 5, v_col);
        self.fill_rect(vx + 3, vy + 1, 1, 7, v_col);
        self.fill_rect(vx + 4, vy, 1, 9, v_col);
        if muted {
            for k in 0..5usize {
                self.fill_rect(vx + 7 + k, vy + 2 + k, 1, 1, (242, 112, 122));
                self.fill_rect(vx + 11 - k, vy + 2 + k, 1, 1, (242, 112, 122));
            }
        } else {
            // Wave 1 (low)
            self.fill_rect(vx + 7, vy + 3, 1, 3, v_col);
            // Wave 2 (mid)
            if vol >= 35 {
                self.fill_rect(vx + 9, vy + 2, 1, 5, v_col);
            }
            // Wave 3 (high)
            if vol >= 70 {
                self.fill_rect(vx + 11, vy + 1, 1, 7, v_col);
            }
        }
        self.draw_text_aa(vx + 15, 7, &format!("{}%", vol), 9, (198, 206, 232), 26);

        // #2: Subtle dot separator between Volume and Battery
        self.fill_rect_alpha(pill_x + 79, 13, 2, 2, (206, 214, 238), 110);

        // #5: Battery outline with positive terminal cap + charging lightning bolt
        let (bat_pct, charging) = match self.network.radio.battery {
            Battery::Reading { percent, source } => (Some(percent as usize), source != 0),
            Battery::Absent | Battery::Unknown => (None, true),
        };
        let bat_x = pill_x + 86;
        self.fill_aurora_round_rect(bat_x, 9, 20, 10, (132, 142, 170), 220, 3);
        self.fill_aurora_round_rect(bat_x + 1, 10, 18, 8, (22, 26, 40), 255, 2);
        // Positive terminal cap
        self.fill_aurora_round_rect(bat_x + 20, 11, 2, 6, (158, 168, 196), 230, 1);
        if let Some(pct) = bat_pct {
            let bat_fill = (pct * 16 / 100).max(2);
            let bat_col = if charging {
                (116, 224, 158)
            } else if pct >= 50 {
                (116, 220, 154)
            } else if pct >= 20 {
                (238, 188, 106)
            } else {
                (238, 108, 112)
            };
            self.fill_aurora_round_rect(bat_x + 2, 11, bat_fill, 6, bat_col, 255, 1);
            if charging {
                // Crisp mini lightning bolt centered inside the battery glyph
                let bx = bat_x + 9;
                self.fill_rect(bx + 1, 10, 2, 2, (255, 248, 200));
                self.fill_rect(bx, 12, 4, 2, (255, 248, 200));
                self.fill_rect(bx + 1, 14, 2, 3, (255, 248, 200));
            }
            self.draw_text_bold(bat_x + 24, 7, &format!("{}%", pct), 9, (226, 230, 246), 22);
        } else {
            self.fill_aurora_round_rect(bat_x + 2, 11, 16, 6, (124, 198, 174), 220, 1);
            let bx = bat_x + 9;
            self.fill_rect(bx + 1, 10, 2, 2, (255, 248, 200));
            self.fill_rect(bx, 12, 4, 2, (255, 248, 200));
            self.fill_rect(bx + 1, 14, 2, 3, (255, 248, 200));
            self.draw_text_bold(bat_x + 25, 7, "AC", 9, (198, 210, 234), 20);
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
            // Card 1: Clock, Analog Mini Dial & Extended Date Pill (#51, #52, #56, #58, #59)
            let c1_hot = self.cursor_x >= x && self.cursor_x < x + cw && self.cursor_y >= y && self.cursor_y < y + c1_h;
            self.fill_aurora_round_rect(x, y, cw, c1_h, if c1_hot { pal.accent } else { (66, 74, 108) }, if c1_hot { 195 } else { 145 }, 18);
            self.fill_aurora_round_rect(x + 1, y + 1, cw - 2, c1_h - 2, (24, 28, 44), 232, 17);
            if c1_hot {
                // #59: Subtle snap-grid grip dots on hover
                for gr in 0..3usize {
                    self.fill_rect_alpha(x + 9, y + 14 + gr * 4, 2, 2, (190, 200, 232), 130);
                    self.fill_rect_alpha(x + 13, y + 14 + gr * 4, 2, 2, (190, 200, 232), 130);
                }
            }
            let time_str = format!("{:02}:{:02}", dt.hour, dt.minute);
            let date_str = format!("{:02} {} {:04}", dt.day, month_name_pt(dt.month), dt.year);
            self.draw_text_bold(x + 20, y + 14, "AGORA", 10, pal.accent, 80);
            // #58: Sleek obsidian collapse button
            let m1_hot = self.cursor_x >= x + cw - 30 && self.cursor_x < x + cw - 12 && self.cursor_y >= y + 8 && self.cursor_y < y + 26;
            self.fill_aurora_round_rect(x + cw - 30, y + 8, 18, 18, if m1_hot { pal.accent } else { (48, 54, 78) }, 240, 9);
            self.draw_text_bold(x + cw - 24, y + 11, "−", 11, if m1_hot { (18, 20, 32) } else { (226, 232, 250) }, 10);
            // #51: Larger, crisper clock typography
            self.draw_text_bold(x + 20, y + 32, &time_str, 32, (244, 246, 255), 124);
            // #52: Minimalist live analog mini clock dial next to digital time
            let acx = x + cw - 42;
            let acy = y + 54;
            for u in 0usize..39 {
                for v in 0usize..39 {
                    let d2 = u.abs_diff(19).pow(2) + v.abs_diff(19).pow(2);
                    if (300..=365).contains(&d2) {
                        self.put_px(acx - 19 + u, acy - 19 + v, 118, 128, 162);
                    }
                }
            }
            self.fill_rect(acx, acy - 16, 2, 3, pal.accent);
            self.fill_rect(acx, acy + 14, 2, 3, (156, 166, 198));
            self.fill_rect(acx - 16, acy, 3, 2, (156, 166, 198));
            self.fill_rect(acx + 14, acy, 3, 2, (156, 166, 198));
            // Simple quadrant-mapped hour & minute hands
            const DIR12: [(i32, i32); 12] = [
                (0, -10), (5, -9), (9, -5), (10, 0), (9, 5), (5, 9),
                (0, 10), (-5, 9), (-9, 5), (-10, 0), (-9, -5), (-5, -9),
            ];
            let (hx, hy) = DIR12[(dt.hour as usize) % 12];
            let (mx_d, my_d) = DIR12[((dt.minute as usize) / 5) % 12];
            for s in 0..=8i32 {
                let px = (acx as i32 + hx * s / 10) as usize;
                let py = (acy as i32 + hy * s / 10) as usize;
                self.fill_rect(px, py, 2, 2, (240, 244, 255));
            }
            for s in 0..=12i32 {
                let px = (acx as i32 + mx_d * s / 10) as usize;
                let py = (acy as i32 + my_d * s / 10) as usize;
                self.fill_rect(px, py, 1, 1, pal.accent);
            }
            self.fill_aurora_round_rect(acx - 2, acy - 2, 4, 4, pal.accent, 255, 2);
            // #56: Extended date & Material You theme pill
            self.draw_text_aa(x + 20, y + 72, &date_str, 11, (186, 196, 224), 156);
            let theme_name = super::aurora::HYPER_THEMES[self.aurora_accent % super::aurora::HYPER_THEMES.len()].0;
            self.fill_aurora_round_rect(x + 18, y + 92, 134, 19, (48, 60, 104), 245, 9);
            self.fill_aurora_round_rect(x + 25, y + 98, 7, 7, pal.accent, 255, 3);
            self.draw_text_bold(x + 36, y + 96, &format!("Hyper • {}", theme_name), 9, (238, 242, 255), 110);
        }

        if self.hyper_widget_mask & 2 != 0 {
            // Card 2: System, Live Sparkline & Disk C:\ bar (#53, #54, #58, #59)
            let c2_hot = self.cursor_x >= x && self.cursor_x < x + cw && self.cursor_y >= y2 && self.cursor_y < y2 + c2_h;
            self.fill_aurora_round_rect(x, y2, cw, c2_h, if c2_hot { pal.accent } else { (66, 74, 108) }, if c2_hot { 195 } else { 145 }, 18);
            self.fill_aurora_round_rect(x + 1, y2 + 1, cw - 2, c2_h - 2, (24, 28, 44), 232, 17);
            if c2_hot {
                for gr in 0..3usize {
                    self.fill_rect_alpha(x + 9, y2 + 14 + gr * 4, 2, 2, (190, 200, 232), 130);
                    self.fill_rect_alpha(x + 13, y2 + 14 + gr * 4, 2, 2, (190, 200, 232), 130);
                }
            }
            self.draw_text_bold(x + 20, y2 + 13, "SISTEMA", 10, pal.accent, 80);
            let m2_hot = self.cursor_x >= x + cw - 30 && self.cursor_x < x + cw - 12 && self.cursor_y >= y2 + 8 && self.cursor_y < y2 + 26;
            self.fill_aurora_round_rect(x + cw - 30, y2 + 8, 18, 18, if m2_hot { pal.accent } else { (48, 54, 78) }, 240, 9);
            self.draw_text_bold(x + cw - 24, y2 + 11, "−", 11, if m2_hot { (18, 20, 32) } else { (226, 232, 250) }, 10);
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
            self.draw_text_aa(x + 18, y2 + 30, &format!("CPU {}%   RAM {}/{} MB", cpu, used_mb, total_mb), 10, (234, 238, 250), 184);
            // #53: Compact live sparkline bars for CPU / RAM trend
            let sp_x = x + 18;
            let sp_y = y2 + 46;
            let sp_w = cw - 36;
            self.fill_aurora_round_rect(sp_x, sp_y, sp_w, 16, (34, 38, 56), 240, 6);
            let tick_seed = (dt.second as usize) + (cpu as usize);
            for b in 0..16usize {
                let wave = ((tick_seed + b * 7) % 11) as usize;
                let h = (4 + ((cpu as usize / 10) + wave) % 10).min(12);
                let bx = sp_x + 4 + b * ((sp_w - 8) / 16);
                let col = if b >= 12 { pal.accent } else { (78, 128, 188) };
                self.fill_rect(bx, sp_y + 14 - h, 5, h, col);
            }
            // #54: RAM + Disk C:\ thin bars
            self.fill_aurora_round_rect(x + 18, y2 + 67, cw - 36, 5, (44, 50, 72), 255, 2);
            self.fill_aurora_round_rect(x + 18, y2 + 67, ((cw - 36) * mem_pct as usize / 100).max(6), 5, pal.accent, 255, 2);
            let disk_ok = crate::drivers::has_storage();
            self.fill_aurora_round_rect(x + 18, y2 + 76, cw - 36, 5, (44, 50, 72), 255, 2);
            self.fill_aurora_round_rect(x + 18, y2 + 76, if disk_ok { (cw - 36) * 38 / 100 } else { 8 }, 5, (92, 206, 152), 255, 2);
            let status = format!("Bat {}%  •  C:\\ {}", bat, if disk_ok { "Pronto" } else { "Off" });
            self.draw_text_aa(x + 18, y2 + 85, &status, 9, (168, 176, 204), 184);
        }

        if self.hyper_widget_mask & 4 != 0 {
            // Card 3: Quick action pills with colored category dots (#55, #58, #59)
            let c3_hot = self.cursor_x >= x && self.cursor_x < x + cw && self.cursor_y >= y3 && self.cursor_y < y3 + c3_h;
            self.fill_aurora_round_rect(x, y3, cw, c3_h, if c3_hot { pal.accent } else { (66, 74, 108) }, if c3_hot { 195 } else { 145 }, 18);
            self.fill_aurora_round_rect(x + 1, y3 + 1, cw - 2, c3_h - 2, (24, 28, 44), 232, 17);
            if c3_hot {
                for gr in 0..3usize {
                    self.fill_rect_alpha(x + 9, y3 + 14 + gr * 4, 2, 2, (190, 200, 232), 130);
                    self.fill_rect_alpha(x + 13, y3 + 14 + gr * 4, 2, 2, (190, 200, 232), 130);
                }
            }
            self.draw_text_bold(x + 20, y3 + 14, "ATALHOS", 10, pal.accent, 80);
            let m3_hot = self.cursor_x >= x + cw - 30 && self.cursor_x < x + cw - 12 && self.cursor_y >= y3 + 8 && self.cursor_y < y3 + 26;
            self.fill_aurora_round_rect(x + cw - 30, y3 + 8, 18, 18, if m3_hot { pal.accent } else { (48, 54, 78) }, 240, 9);
            self.draw_text_bold(x + cw - 24, y3 + 11, "−", 11, if m3_hot { (18, 20, 32) } else { (226, 232, 250) }, 10);
            let pills = [
                ("Arquivos", (82, 148, 242)),
                ("Terminal", (102, 198, 152)),
                ("Loja", (166, 118, 238)),
                ("Config.", (238, 182, 92)),
            ];
            for (i, (label, dot_col)) in pills.iter().enumerate() {
                let px = x + 14 + (i % 2) * 96;
                let py = y3 + 36 + (i / 2) * 34;
                let hot = self.cursor_x >= px && self.cursor_x < px + 88 && self.cursor_y >= py && self.cursor_y < py + 26;
                self.fill_aurora_round_rect(
                    px,
                    py,
                    88,
                    26,
                    if hot { pal.accent_soft } else { (42, 48, 70) },
                    245,
                    13,
                );
                self.fill_aurora_round_rect(px + 9, py + 10, 6, 6, *dot_col, 255, 3);
                self.draw_text_aa(px + 20, py + 6, label, 10, (238, 240, 250), 62);
            }
        }

        if self.hyper_widget_mask & 8 != 0 {
            // Card 4: Interactive Media / Volume control pill bar (#57, #59)
            let c4_h = 56usize;
            if y4 + c4_h + HYPER_DOCK_H + 18 <= self.height {
                let c4_hot = self.cursor_x >= x && self.cursor_x < x + cw && self.cursor_y >= y4 && self.cursor_y < y4 + c4_h;
                self.fill_aurora_round_rect(x, y4, cw, c4_h, if c4_hot { pal.accent } else { (66, 74, 108) }, if c4_hot { 195 } else { 145 }, 18);
                self.fill_aurora_round_rect(x + 1, y4 + 1, cw - 2, c4_h - 2, (24, 28, 44), 232, 17);
                let vol = audio::volume();
                self.fill_aurora_round_rect(x + 12, y4 + 14, 28, 28, (46, 52, 78), 255, 14);
                self.draw_text_bold(x + 22, y4 + 20, "-", 13, (238, 240, 252), 16);
                self.draw_text_bold(x + 50, y4 + 21, &format!("Vol {}%", vol), 11, (234, 238, 252), 62);
                self.fill_aurora_round_rect(x + 114, y4 + 14, 28, 28, (46, 52, 78), 255, 14);
                self.draw_text_bold(x + 123, y4 + 20, "+", 13, (238, 240, 252), 16);
                self.fill_aurora_round_rect(x + 150, y4 + 14, 54, 28, pal.accent, 255, 14);
                self.draw_text_bold(x + 160, y4 + 21, "Mídia", 11, (20, 22, 36), 40);
            }
            // #57: Mini "Notas Rápidas" capsule card below Card 4 when height permits
            let y5 = y4 + c4_h + 14;
            let c5_h = 46usize;
            if y5 + c5_h + HYPER_DOCK_H + 18 <= self.height {
                let c5_hot = self.cursor_x >= x && self.cursor_x < x + cw && self.cursor_y >= y5 && self.cursor_y < y5 + c5_h;
                self.fill_aurora_round_rect(x, y5, cw, c5_h, if c5_hot { pal.accent } else { (66, 74, 108) }, if c5_hot { 195 } else { 145 }, 16);
                self.fill_aurora_round_rect(x + 1, y5 + 1, cw - 2, c5_h - 2, (24, 28, 44), 232, 15);
                self.fill_aurora_round_rect(x + 12, y5 + 11, 24, 24, (218, 164, 56), 235, 12);
                self.draw_text_bold(x + 20, y5 + 17, "✎", 10, (24, 22, 16), 12);
                self.draw_text_bold(x + 44, y5 + 10, "Notas Rápidas", 10, (238, 240, 252), cw - 60);
                self.draw_text_aa(x + 44, y5 + 24, "Salvo em C:\\YASMIN", 9, (166, 174, 202), cw - 60);
            }
        }
    }

    /// Draw the sleek centered Googlebook OS-inspired floating capsule dock.
    pub(super) fn draw_hyper_dock(&mut self) {
        self.sync_taskbar_order();
        let d = self.hyper_dock_rect();
        let pal = self.ui_palette();

        // #18: Auto-hide dock in fullscreen tablet focus mode (reveal on bottom-edge hover or popup open)
        let has_max = self.z_order.iter().any(|&id| {
            !self.minimized[id.index()]
                && self.maximized[id.index()]
                && self.win_workspace[id.index()] == self.active_workspace
        });
        if self.tablet_mode
            && has_max
            && self.cursor_y < d.y.saturating_sub(14)
            && !self.menu_open
            && !self.hyper_quick_open
            && !self.hyper_notif_open
            && !self.hyper_dock_edit
        {
            let hx = (self.width.saturating_sub(64)) / 2;
            let hy = self.height.saturating_sub(7);
            self.fill_aurora_round_rect(hx, hy, 64, 4, (226, 232, 248), 165, 2);
            return;
        }

        // #17: Short elastic bounce on drawer toggle (zero extra state needed)
        let (slide_raw, _) = self.start_animation();
        let bounce = if self.menu_open && !self.hyper_reduced_fx { (slide_raw / 4).min(3) } else { 0 };
        let dy = d.y.saturating_sub(bounce);

        self.hyper_shadow(WindowRect { x: d.x, y: dy, w: d.w, h: d.h }, 4, 110, 24);
        self.fill_aurora_round_rect(d.x, dy, d.w, d.h, (72, 78, 106), 118, 24);
        self.fill_aurora_round_rect(d.x + 1, dy + 1, d.w - 2, d.h - 2, (20, 22, 32), 234, 23);

        let mut cx = d.x + 12;
        let iy = dy + 8;
        let mut tooltip: Option<(usize, &str, bool)> = None;
        let mut peek: Option<(usize, WindowId, bool, bool)> = None;

        // 0. Launcher pill (Yasmin OS logo)
        let l_hot = self.menu_open || (self.cursor_x >= cx && self.cursor_x < cx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h);
        let l_lift = if l_hot && !self.hyper_reduced_fx { 2usize } else { 0 };
        self.fill_aurora_round_rect(
            cx,
            (dy + 6).saturating_sub(l_lift),
            36,
            36,
            if self.menu_open { pal.accent } else if l_hot { (56, 62, 92) } else { (42, 46, 66) },
            255,
            18,
        );
        qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_orb, cx + 6, (dy + 12).saturating_sub(l_lift), 24, 24);
        if l_hot && !self.menu_open {
            tooltip = Some((cx + 18, "Apps", false));
        }
        cx += 44;

        // Pinned applications. Edit mode marks each icon and lets clicks rotate the order (#15).
        let pinned_copy = self.hyper_dock_apps;
        for &kind in pinned_copy.iter().take_while(|&&id| id != u8::MAX) {
            let hot = self.cursor_x >= cx && self.cursor_x < cx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h;
            let lift = if hot && !self.hyper_reduced_fx { 3usize } else { 0 };
            if hot || self.hyper_dock_edit {
                self.fill_aurora_round_rect(cx, (dy + 6).saturating_sub(lift), 36, 36, if self.hyper_dock_edit { (92, 76, 132) } else { (56, 62, 92) }, 225, 12);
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
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 4, iy.saturating_sub(lift), 28, 28);
            if self.hyper_dock_edit {
                self.fill_aurora_round_rect(cx + 12, dy + d.h - 6, 12, 3, pal.accent, 230, 1);
            }
            if hot {
                let lbl = DRAWER_APPS.iter().find(|&&(_, _, k)| k == kind).map(|&(l, _, _)| l).unwrap_or("App");
                tooltip = Some((cx + 18, lbl, self.hyper_dock_edit));
            }
            cx += 44;
        }

        // #16: Clear balanced translucent pill divider between pinned apps and open windows
        if !self.taskbar_order.is_empty() {
            self.fill_aurora_round_rect(cx - 1, dy + 11, 2, d.h - 22, (206, 214, 238), 82, 1);
            cx += 8;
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
            let lift = if hot && !self.hyper_reduced_fx { 3usize } else { 0 };
            if is_act || hot {
                self.fill_aurora_round_rect(
                    cx,
                    (dy + 6).saturating_sub(lift),
                    36,
                    36,
                    if is_act { (74, 88, 138) } else { (54, 60, 88) },
                    225,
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
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 6, (iy + 2).saturating_sub(lift), 24, 24);
            // #14: Multi-dot indicator under icon (count of open windows in same group, up to 3)
            let same_ws_count = self.taskbar_order.iter().filter(|&&oid| {
                self.win_workspace[oid.index()] == self.win_workspace[id.index()] && oid == *id
            }).count().max(1);
            let dot_col = if is_act { pal.accent } else if is_min { (120, 128, 152) } else { (220, 224, 240) };
            if is_act {
                self.fill_aurora_round_rect(cx + 11, dy + d.h - 5, 14, 3, dot_col, 255, 1);
            } else {
                let dots = same_ws_count.min(3);
                let total_w = dots * 4 + (dots - 1) * 2;
                let mut dx = cx + (36 - total_w) / 2;
                for _ in 0..dots {
                    self.fill_aurora_round_rect(dx, dy + d.h - 5, 4, 3, dot_col, 255, 1);
                    dx += 6;
                }
            }
            if hot {
                peek = Some((cx + 18, *id, is_act, is_min));
            }
            cx += 44;
        }

        // #19: Optional Trash shortcut on right side of dock (immediately left of Quick Settings)
        let qx = d.x + d.w - 46;
        if self.width >= 640 {
            let tx = qx.saturating_sub(42);
            let t_hot = self.cursor_x >= tx && self.cursor_x < tx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h;
            let t_lift = if t_hot && !self.hyper_reduced_fx { 3usize } else { 0 };
            if t_hot {
                self.fill_aurora_round_rect(tx, (dy + 6).saturating_sub(t_lift), 36, 36, (56, 62, 92), 220, 12);
                tooltip = Some((tx + 18, "Lixeira", false));
            }
            // Minimalist vector Trash bin icon (shows filled dot indicator when non-empty)
            let bx = tx + 11;
            let by = (iy + 5).saturating_sub(t_lift);
            let tc = if t_hot { (242, 246, 255) } else { (198, 206, 232) };
            self.fill_rect(bx + 3, by, 8, 2, tc);          // lid handle
            self.fill_rect(bx, by + 2, 14, 2, tc);         // lid rim
            self.fill_aurora_round_rect(bx + 1, by + 4, 12, 12, tc, 220, 2);
            self.fill_rect(bx + 3, by + 6, 8, 8, (24, 27, 40)); // hollow interior
            self.fill_rect(bx + 5, by + 7, 1, 6, tc);
            self.fill_rect(bx + 8, by + 7, 1, 6, tc);
        }

        // Right Quick Settings pill button on dock
        let q_hot = self.hyper_quick_open || (self.cursor_x >= qx && self.cursor_x < qx + 36 && self.cursor_y >= d.y && self.cursor_y < d.y + d.h);
        let q_lift = if q_hot && !self.hyper_reduced_fx && !self.hyper_quick_open { 2usize } else { 0 };
        self.fill_aurora_round_rect(
            qx,
            (dy + 6).saturating_sub(q_lift),
            36,
            36,
            if self.hyper_quick_open { pal.accent } else if q_hot { (56, 62, 92) } else { (42, 46, 66) },
            255,
            18,
        );
        self.draw_text_bold(qx + 10, (dy + 16).saturating_sub(q_lift), "::", 13, if self.hyper_quick_open { (20, 22, 34) } else { (232, 236, 248) }, 20);
        if q_hot && !self.hyper_quick_open {
            tooltip = Some((qx + 18, "Painel Rápido", false));
        }

        // #13: Window peek mini preview card above hovered open window icon
        if let Some((center_x, pid, is_act, is_min)) = peek {
            if !self.menu_open && !self.hyper_quick_open {
                let pw = 148usize;
                let ph = 64usize;
                let px = center_x.saturating_sub(pw / 2).clamp(8, self.width.saturating_sub(pw + 8));
                let py = dy.saturating_sub(ph + 10);
                self.fill_aurora_round_rect(px, py, pw, ph, (76, 84, 114), 190, 12);
                self.fill_aurora_round_rect(px + 1, py + 1, pw - 2, ph - 2, (24, 27, 40), 240, 11);
                let title = match pid {
                    WindowId::Explorer => "Arquivos",
                    WindowId::Console => "Terminal",
                    WindowId::ControlPanel => "Configurações",
                    WindowId::Personalize => "Personalização",
                    WindowId::Notepad => "Notas",
                    WindowId::WordPad => "Editor",
                    WindowId::CodeEditor => "Código",
                    WindowId::SysMonitor => "Sistema",
                    WindowId::TaskManager => "Tarefas",
                    WindowId::Store => "Loja",
                    WindowId::MailApp => "E-mail",
                    WindowId::VaultApp => "Cofre",
                    WindowId::CalendarApp => "Agenda",
                    WindowId::ClockApp => "Relógio",
                    WindowId::NewsApp => "Notícias",
                    WindowId::MediaPlayer => "Mídia",
                    WindowId::CalcSheet => "Planilha",
                    WindowId::PhotoViewer => "Fotos",
                    _ => "Yasmin OS",
                };
                self.draw_text_bold(px + 10, py + 8, title, 11, (238, 240, 248), pw - 20);
                let st_lbl = if is_act { "Ativa" } else if is_min { "Minimizada" } else { "Aberta" };
                let st_col = if is_act { pal.accent } else { (166, 174, 200) };
                self.draw_text_aa(px + 10, py + 24, st_lbl, 9, st_col, pw - 20);
                // Minimalist window wireframe preview strip
                self.fill_aurora_round_rect(px + 10, py + 40, pw - 20, 16, (40, 44, 62), 255, 5);
                self.fill_aurora_round_rect(px + 10, py + 40, pw - 20, 5, if is_act { pal.accent } else { (78, 86, 116) }, 220, 3);
            }
        } else if let Some((center_x, lbl, reorder_hint)) = tooltip {
            // #12: Floating capsule tooltip above hovered dock icon
            let text = if reorder_hint { format!("⇄ {}", lbl) } else { alloc::string::String::from(lbl) };
            let tw = self.font.measure_width(&text, 10) + 18;
            let th = 22usize;
            let tx = center_x.saturating_sub(tw / 2).clamp(8, self.width.saturating_sub(tw + 8));
            let ty = dy.saturating_sub(th + 8);
            self.fill_aurora_round_rect(tx, ty, tw, th, (76, 84, 114), 190, 11);
            self.fill_aurora_round_rect(tx + 1, ty + 1, tw - 2, th - 2, (24, 27, 40), 240, 10);
            self.draw_text_bold(tx + 9, ty + 5, &text, 10, (238, 240, 248), tw - 14);
        }
    }

    /// #29: Crisp Material You vector icons replacing plain letter badges in the Hyper drawer.
    fn draw_hyper_vector_icon(&mut self, kind: u8, cx: usize, cy: usize) {
        let w = (255, 255, 255);
        match kind {
            7 => {
                // Mídia: rounded play triangle
                for i in 0..10usize {
                    let h = (18usize).saturating_sub(i * 2).max(2);
                    self.fill_rect(cx + 19 + i, cy + 15 + i, 1, h, w);
                }
            }
            8 => {
                // Planilha: 3x3 spreadsheet table with header bar
                self.fill_rect(cx + 13, cy + 14, 22, 4, w);
                self.fill_rect(cx + 13, cy + 20, 22, 2, w);
                self.fill_rect(cx + 13, cy + 26, 22, 2, w);
                self.fill_rect(cx + 13, cy + 32, 22, 2, w);
                self.fill_rect(cx + 13, cy + 14, 2, 20, w);
                self.fill_rect(cx + 20, cy + 18, 2, 16, w);
                self.fill_rect(cx + 27, cy + 18, 2, 16, w);
                self.fill_rect(cx + 33, cy + 14, 2, 20, w);
            }
            9 => {
                // Código: crisp < / > chevrons + slash
                for k in 0..6usize {
                    self.fill_rect(cx + 17 - k, cy + 23 - k, 2, 2, w);
                    self.fill_rect(cx + 17 - k, cy + 24 + k, 2, 2, w);
                    self.fill_rect(cx + 29 + k, cy + 23 - k, 2, 2, w);
                    self.fill_rect(cx + 29 + k, cy + 24 + k, 2, 2, w);
                }
                for k in 0..12usize {
                    self.fill_rect(cx + 26 - k / 2, cy + 18 + k, 2, 2, (218, 226, 255));
                }
            }
            10 => {
                // E-mail: envelope outline + V-flap
                self.fill_rect(cx + 12, cy + 16, 24, 2, w);
                self.fill_rect(cx + 12, cy + 31, 24, 2, w);
                self.fill_rect(cx + 12, cy + 16, 2, 17, w);
                self.fill_rect(cx + 34, cy + 16, 2, 17, w);
                for k in 0..11usize {
                    self.fill_rect(cx + 13 + k, cy + 17 + (k * 7 / 10), 2, 2, w);
                    self.fill_rect(cx + 33 - k, cy + 17 + (k * 7 / 10), 2, 2, w);
                }
            }
            11 => {
                // Cofre: padlock shackle + body + keyhole
                self.fill_rect(cx + 19, cy + 12, 10, 2, w);
                self.fill_rect(cx + 18, cy + 14, 2, 8, w);
                self.fill_rect(cx + 28, cy + 14, 2, 8, w);
                self.fill_aurora_round_rect(cx + 14, cy + 21, 20, 14, w, 250, 3);
                self.fill_rect(cx + 23, cy + 25, 2, 6, (150, 102, 24));
            }
            12 => {
                // Agenda: calendar header rings + date grid
                self.fill_rect(cx + 17, cy + 12, 2, 4, w);
                self.fill_rect(cx + 29, cy + 12, 2, 4, w);
                self.fill_rect(cx + 13, cy + 15, 22, 4, w);
                self.fill_rect(cx + 13, cy + 19, 2, 15, w);
                self.fill_rect(cx + 33, cy + 19, 2, 15, w);
                self.fill_rect(cx + 13, cy + 33, 22, 2, w);
                for row in 0..2usize {
                    for col in 0..3usize {
                        self.fill_rect(cx + 17 + col * 5, cy + 22 + row * 5, 3, 3, w);
                    }
                }
            }
            13 => {
                // Relógio: circular face + hands
                for i in 0usize..21 {
                    for j in 0usize..21 {
                        let d2 = i.abs_diff(10).pow(2) + j.abs_diff(10).pow(2);
                        if (72..=104).contains(&d2) {
                            self.put_px(cx + 14 + i, cy + 14 + j, 255, 255, 255);
                        }
                    }
                }
                self.fill_rect(cx + 23, cy + 18, 2, 7, w);
                self.fill_rect(cx + 23, cy + 23, 6, 2, w);
            }
            14 => {
                // Tarefas: pulse / activity monitor line
                self.fill_rect(cx + 12, cy + 24, 6, 2, w);
                for k in 0..5usize {
                    self.fill_rect(cx + 17 + k, cy + 24 - k * 2, 2, 2, w);
                    self.fill_rect(cx + 21 + k, cy + 16 + k * 3, 2, 2, w);
                }
                for k in 0..4usize {
                    self.fill_rect(cx + 26 + k, cy + 29 - k * 2, 2, 2, w);
                }
                self.fill_rect(cx + 29, cy + 24, 7, 2, w);
            }
            _ => {
                // Notícias: newspaper masthead + columns
                self.fill_rect(cx + 13, cy + 14, 22, 4, w);
                self.fill_rect(cx + 13, cy + 20, 9, 12, w);
                self.fill_rect(cx + 24, cy + 20, 11, 2, w);
                self.fill_rect(cx + 24, cy + 24, 11, 2, w);
                self.fill_rect(cx + 24, cy + 28, 9, 2, w);
            }
        }
    }

    /// Draw the centered rounded Googlebook OS-inspired App Drawer.
    pub(super) fn draw_hyper_drawer(&mut self) {
        let mut r = self.hyper_drawer_rect();
        let (slide, opacity) = self.start_animation();
        // #30: Smooth scale-up + fade-in anchored toward the bottom launcher
        let shrink = if !self.hyper_reduced_fx { ((255usize.saturating_sub(opacity as usize)) / 14).min(18) } else { 0 };
        r.x = r.x.saturating_add(shrink);
        r.w = r.w.saturating_sub(shrink * 2);
        r.y = r.y.saturating_add(slide + shrink);
        r.h = r.h.saturating_sub(shrink);
        self.hyper_shadow(r, 6, 130, 26);
        let pal = self.ui_palette();
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, (72, 78, 106), (130u16 * opacity as u16 / 255) as u8, 26);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, (22, 24, 34), opacity.max(236), 25);

        // Capsule search bar with vector magnifying glass (#21) and clear button when active
        let sb_x = r.x + 22;
        let sb_y = r.y + 18;
        let sb_w = r.w - 44;
        self.fill_aurora_round_rect(sb_x, sb_y, sb_w, 38, (36, 40, 56), 255, 19);
        // Vector magnifying glass icon
        let mg_col = if self.start_search.is_empty() { (152, 162, 192) } else { pal.accent };
        let (mx_i, my_i) = (sb_x + 15, sb_y + 12);
        for i in 0usize..11 {
            for j in 0usize..11 {
                let d2 = i.abs_diff(5).pow(2) + j.abs_diff(5).pow(2);
                if (12..=26).contains(&d2) {
                    self.put_px(mx_i + i, my_i + j, mg_col.0, mg_col.1, mg_col.2);
                }
            }
        }
        for k in 0..4usize {
            self.fill_rect(mx_i + 9 + k, my_i + 9 + k, 2, 2, mg_col);
        }
        let search_txt = if self.start_search.is_empty() {
            alloc::string::String::from("Pesquisar apps e mais...")
        } else {
            format!("{}|", self.start_search)
        };
        let search_col = if self.start_search.is_empty() { (166, 174, 200) } else { (244, 246, 255) };
        self.draw_text_aa(sb_x + 36, sb_y + 11, &search_txt, 13, search_col, sb_w - 82);
        if !self.start_search.is_empty() {
            let cx = sb_x + sb_w - 30;
            self.fill_aurora_round_rect(cx, sb_y + 7, 24, 24, (64, 70, 96), 255, 12);
            self.draw_text_bold(cx + 8, sb_y + 11, "x", 12, (240, 242, 252), 14);
        }

        // #24: Category folder chips with distinct color indicator dots
        let categories = [
            ("Todos", 0u8, pal.accent),
            ("Sistema", 1, (68, 178, 198)),
            ("Produtiv.", 2, (82, 198, 138)),
            ("Mídia", 3, (232, 118, 128)),
        ];
        let cat_w = (sb_w / 5).max(1);
        for (i, (label, id, dot_col)) in categories.iter().enumerate() {
            let cx = sb_x + i * cat_w;
            let selected = self.hyper_drawer_category == *id;
            let bg = if selected { pal.accent } else { (38, 42, 58) };
            let fg = if selected { (18, 20, 30) } else { (222, 228, 244) };
            self.fill_aurora_round_rect(cx, sb_y + 46, cat_w.saturating_sub(6), 24, bg, 255, 12);
            self.fill_aurora_round_rect(cx + 8, sb_y + 55, 6, 6, if selected { (24, 28, 42) } else { *dot_col }, 255, 3);
            self.draw_text_bold(cx + 18, sb_y + 52, label, 10, fg, cat_w.saturating_sub(24));
        }
        let edit_x = sb_x + cat_w * 4;
        let edit_bg = if self.hyper_dock_edit { pal.accent } else { (38, 42, 58) };
        let edit_fg = if self.hyper_dock_edit { (18, 20, 30) } else { (214, 220, 238) };
        self.fill_aurora_round_rect(edit_x, sb_y + 46, cat_w.saturating_sub(4), 24, edit_bg, 255, 12);
        self.draw_text_bold(edit_x + 12, sb_y + 52, if self.hyper_dock_edit { "Concluir" } else { "Editar" }, 10, edit_fg, cat_w.saturating_sub(18));

        // #23: Subtle "Sugeridos" band behind the first row when viewing all apps without search
        let cols = if r.w >= 380 { 4usize } else { 3 };
        let cell_w = (r.w - 40) / cols;
        let cell_h = 84usize;
        let start_y = sb_y + 84;
        if self.start_search.is_empty() && self.hyper_drawer_category == 0 {
            self.fill_aurora_round_rect(r.x + 20, start_y - 2, r.w - 40, cell_h + 2, (34, 38, 56), 115, 16);
        }
        let mut shown = 0usize;
        let searching = !self.start_search.trim().is_empty();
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
            let is_first_hit = searching && shown == 0;
            let hot = self.cursor_x >= ax && self.cursor_x < ax + cell_w && self.cursor_y >= ay && self.cursor_y < ay + cell_h;
            // #27: Highlight the first search match with pal.accent border + Enter cue
            if is_first_hit {
                self.fill_aurora_round_rect(ax + 5, ay + 1, cell_w - 10, cell_h - 4, pal.accent, 210, 17);
                self.fill_aurora_round_rect(ax + 6, ay + 2, cell_w - 12, cell_h - 6, (44, 52, 78), 235, 16);
            } else if hot {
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
            if kind <= 6 {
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
            } else {
                // #29: Custom minimalist vector glyphs instead of letter badges
                self.draw_hyper_vector_icon(kind, cx, ay + 8);
            }
            let lw = self.font.measure_width(label, 11);
            let lx = ax + cell_w.saturating_sub(lw) / 2;
            self.draw_text_aa(lx.max(ax + 6), ay + 61, label, 11, (232, 236, 248), cell_w - 12);
            if is_first_hit {
                self.fill_aurora_round_rect(ax + cell_w - 32, ay + 4, 24, 14, pal.accent, 240, 7);
                self.draw_text_bold(ax + cell_w - 29, ay + 5, "↵", 10, (18, 20, 30), 18);
            }
            if self.hyper_dock_edit {
                let pinned = self.hyper_dock_apps.contains(&kind);
                let pin_x = cx + 32;
                self.fill_aurora_round_rect(pin_x, ay + 4, 20, 20, if pinned { pal.accent } else { (48, 52, 74) }, 255, 10);
                self.draw_text_bold(pin_x + 6, ay + 8, if pinned { "✓" } else { "+" }, 10, if pinned { (18, 20, 30) } else { (246, 248, 255) }, 12);
            }
            shown += 1;
        }

        // #26: Unified search results (recent files, settings, and system commands) below app matches
        let mut unified_shown = 0usize;
        if searching {
            let app_rows = (shown + cols - 1) / cols;
            let mut uy = start_y + app_rows * cell_h + if shown > 0 { 8 } else { 0 };
            let matches = self.search_start_matches();
            let max_y = r.y + r.h - 76;
            if !matches.is_empty() && uy + 48 <= max_y {
                self.draw_text_bold(r.x + 24, uy, "ARQUIVOS, COMANDOS E CONFIGURAÇÕES", 9, pal.accent, r.w - 48);
                uy += 16;
                for (idx, (name, target)) in matches.iter().take(4).enumerate() {
                    if uy + 28 > max_y {
                        break;
                    }
                    let u_hot = self.cursor_x >= r.x + 22 && self.cursor_x < r.x + r.w - 22 && self.cursor_y >= uy && self.cursor_y < uy + 26;
                    let is_primary = shown == 0 && idx == 0;
                    if is_primary {
                        self.fill_aurora_round_rect(r.x + 22, uy, r.w - 44, 26, pal.accent, 210, 10);
                        self.fill_aurora_round_rect(r.x + 23, uy + 1, r.w - 46, 24, (44, 52, 78), 240, 9);
                    } else {
                        self.fill_aurora_round_rect(r.x + 22, uy, r.w - 44, 26, if u_hot { (56, 62, 86) } else { (34, 38, 54) }, 225, 10);
                    }
                    let tag = if target.starts_with("C:/") {
                        "Arquivo"
                    } else if target.starts_with('@') {
                        "Sistema"
                    } else {
                        "Atalho"
                    };
                    self.draw_text_bold(r.x + 32, uy + 6, name, 11, (236, 240, 252), r.w - 140);
                    self.fill_aurora_round_rect(r.x + r.w - 86, uy + 5, 56, 16, (48, 54, 78), 240, 8);
                    self.draw_text_aa(r.x + r.w - 78, uy + 7, tag, 9, (186, 196, 224), 44);
                    uy += 30;
                    unified_shown += 1;
                }
            }
        }
        if shown == 0 && unified_shown == 0 {
            self.draw_text_aa(r.x + 36, start_y + 24, "Nenhum app ou arquivo encontrado.", 12, (168, 176, 204), r.w - 72);
        }

        // #22 & #25: Subtle live app counter, A-Z indicator & pagination dots above power pills
        let count_lbl = if self.hyper_dock_edit {
            format!("Modo edição  •  clique + / ✓ para fixar no dock")
        } else if self.start_search.trim().is_empty() {
            format!("{} apps  •  A–Z", shown)
        } else {
            format!("{} resultado(s)  •  Enter abre", shown)
        };
        self.draw_text_aa(r.x + 24, r.y + r.h - 68, &count_lbl, 10, (148, 156, 184), r.w - 110);
        let pages = (DRAWER_APPS.len() + 15) / 16;
        let dots_w = pages * 10 + 8;
        let dots_x = (r.x + r.w).saturating_sub(24 + dots_w);
        for p in 0..pages {
            let active_p = p == 0;
            let dw = if active_p { 14 } else { 6 };
            self.fill_aurora_round_rect(dots_x + p * 10, r.y + r.h - 65, dw, 6, if active_p { pal.accent } else { (76, 82, 110) }, 230, 3);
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
        self.hyper_shadow(r, 4, 118, 22);
        let pal = self.ui_palette();
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, pal.border, 245, 22);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, pal.window_bg, 252, 21);

        // Top compact header: user pill + Privac. + Compat. + Editar (#36)
        let user = self.user_name.clone();
        self.draw_text_bold(r.x + 18, r.y + 14, &user, 12, (238, 240, 250), 96);
        let prv_x = r.x + r.w - 190;
        self.fill_aurora_round_rect(prv_x, r.y + 10, 56, 24, (46, 68, 78), 255, 12);
        self.draw_text_bold(prv_x + 9, r.y + 15, "Privac.", 10, (212, 244, 238), 44);
        let cmp_x = r.x + r.w - 128;
        self.fill_aurora_round_rect(cmp_x, r.y + 10, 56, 24, (54, 62, 96), 255, 12);
        self.draw_text_bold(cmp_x + 7, r.y + 15, "Compat.", 10, (226, 232, 252), 46);
        let edit_x = r.x + r.w - 66;
        let edit_bg = if self.hyper_dock_edit { pal.accent } else { (48, 54, 78) };
        let edit_fg = if self.hyper_dock_edit { (18, 20, 32) } else { (226, 232, 252) };
        let edit_lbl = if self.hyper_dock_edit { "OK" } else { "Editar" };
        self.fill_aurora_round_rect(edit_x, r.y + 10, 50, 24, edit_bg, 255, 12);
        let elw = self.font.measure_width(edit_lbl, 10);
        self.draw_text_bold(edit_x + 50usize.saturating_sub(elw) / 2, r.y + 15, edit_lbl, 10, edit_fg, 42);

        let sx = r.x + 16;
        let sw = r.w - 32;

        // #34: Thick capsule Volume slider with integrated circular mute button
        let vol_y = r.y + 42;
        let vol_now = audio::volume() as usize;
        let muted = audio::is_muted() || vol_now == 0;
        self.fill_aurora_round_rect(sx, vol_y, sw, 28, (42, 46, 68), 255, 14);
        let vol_fill_w = if muted { 28 } else { (sw * vol_now / 100).max(28) };
        let vol_fill_col = if muted { (74, 54, 66) } else { pal.accent };
        self.fill_aurora_round_rect(sx, vol_y, vol_fill_w, 28, vol_fill_col, 255, 14);
        // Circular mute button on the left
        let mb_bg = if muted { (198, 72, 86) } else { (28, 34, 54) };
        self.fill_aurora_round_rect(sx + 2, vol_y + 2, 24, 24, mb_bg, 255, 12);
        let spk_col = if muted { (255, 232, 236) } else { pal.accent };
        let spk_x = sx + 8;
        let spk_y = vol_y + 10;
        self.fill_rect(spk_x, spk_y + 2, 3, 4, spk_col);
        self.fill_rect(spk_x + 3, spk_y + 1, 1, 6, spk_col);
        self.fill_rect(spk_x + 4, spk_y, 1, 8, spk_col);
        if muted {
            for k in 0..4usize {
                self.fill_rect(spk_x + 7 + k, spk_y + 2 + k, 1, 1, spk_col);
                self.fill_rect(spk_x + 10 - k, spk_y + 2 + k, 1, 1, spk_col);
            }
        } else {
            self.fill_rect(spk_x + 7, spk_y + 2, 1, 4, spk_col);
            if vol_now >= 40 {
                self.fill_rect(spk_x + 9, spk_y + 1, 1, 6, spk_col);
            }
            if vol_now >= 75 {
                self.fill_rect(spk_x + 11, spk_y, 1, 8, spk_col);
            }
        }
        let vol_txt = if muted {
            alloc::string::String::from("Mudo")
        } else {
            format!("{}%", vol_now)
        };
        let vol_txt_col = if muted { (246, 210, 216) } else if vol_fill_w > sw.saturating_sub(48) { (18, 22, 36) } else { (232, 236, 250) };
        self.draw_text_bold(sx + sw.saturating_sub(40), vol_y + 8, &vol_txt, 10, vol_txt_col, 36);

        // #33: Thick capsule Brightness slider with integrated circular sun badge
        let bri_y = r.y + 76;
        let brightness = self.display_brightness.saturating_sub(35) as usize;
        let bright_w = (sw * brightness / 65).max(28);
        self.fill_aurora_round_rect(sx, bri_y, sw, 28, (42, 46, 68), 255, 14);
        self.fill_aurora_round_rect(sx, bri_y, bright_w, 28, pal.accent, 255, 14);
        self.fill_aurora_round_rect(sx + 2, bri_y + 2, 24, 24, (28, 34, 54), 255, 12);
        // Vector sun glyph inside circular badge
        let sun_cx = sx + 14;
        let sun_cy = bri_y + 14;
        let sun_col = pal.accent;
        self.fill_aurora_round_rect(sun_cx - 3, sun_cy - 3, 6, 6, sun_col, 255, 3);
        self.fill_rect(sun_cx, sun_cy - 6, 1, 2, sun_col);
        self.fill_rect(sun_cx, sun_cy + 5, 1, 2, sun_col);
        self.fill_rect(sun_cx - 6, sun_cy, 2, 1, sun_col);
        self.fill_rect(sun_cx + 5, sun_cy, 2, 1, sun_col);
        self.fill_rect(sun_cx - 5, sun_cy - 5, 1, 1, sun_col);
        self.fill_rect(sun_cx + 5, sun_cy - 5, 1, 1, sun_col);
        self.fill_rect(sun_cx - 5, sun_cy + 5, 1, 1, sun_col);
        self.fill_rect(sun_cx + 5, sun_cy + 5, 1, 1, sun_col);
        let bri_txt = format!("{}%", self.display_brightness);
        let bri_txt_col = if bright_w > sw.saturating_sub(48) { (18, 22, 36) } else { (232, 236, 250) };
        self.draw_text_bold(sx + sw.saturating_sub(40), bri_y + 8, &bri_txt, 10, bri_txt_col, 36);

        // #35: Embedded Mini Media Player card
        let my_y = r.y + 112;
        let m_hot = self.cursor_x >= sx && self.cursor_x < sx + sw && self.cursor_y >= my_y && self.cursor_y < my_y + 40;
        self.fill_aurora_round_rect(sx, my_y, sw, 40, if m_hot { pal.accent } else { (60, 68, 96) }, 220, 14);
        self.fill_aurora_round_rect(sx + 1, my_y + 1, sw - 2, 38, if m_hot { (38, 44, 66) } else { (32, 36, 54) }, 255, 13);
        self.fill_aurora_round_rect(sx + 8, my_y + 7, 26, 26, pal.accent_soft, 255, 13);
        for i in 0..6usize {
            let ph = 10usize.saturating_sub(i * 2).max(1);
            self.fill_rect(sx + 18 + i, my_y + 15 + i, 1, ph, (242, 246, 255));
        }
        self.draw_text_bold(sx + 42, my_y + 8, "Yasmin Mídia", 10, (238, 240, 252), sw.saturating_sub(106));
        let media_sub = if muted {
            alloc::string::String::from("Áudio silenciado")
        } else {
            format!("Saída AC'97 • Vol {}%", vol_now)
        };
        self.draw_text_aa(sx + 42, my_y + 22, &media_sub, 9, (166, 174, 202), sw.saturating_sub(106));
        let open_x = sx + sw - 54;
        self.fill_aurora_round_rect(open_x, my_y + 8, 46, 24, if m_hot { pal.accent } else { pal.accent_soft }, 255, 12);
        self.draw_text_bold(open_x + 9, my_y + 14, "Abrir", 9, if m_hot { (18, 20, 32) } else { (236, 242, 255) }, 34);

        // #31 & #32: Large Material You 2x3 capsule tiles with circular icon badge + ON/OFF indicator dot
        let wifi_on = self.network.radio.rows.iter().any(|row| row.connected);
        let lan_on = crate::net::status().is_some_and(|s| s.link_up);
        let net_on = wifi_on || lan_on;
        let net_sub = if wifi_on {
            "Ligado · Wi-Fi"
        } else if lan_on {
            "Ligado · LAN"
        } else {
            "Desligado"
        };
        let toggles: [(&str, &str, &str, bool); 6] = [
            ("Rede", net_sub, "W", net_on),
            ("Não perturbe", if self.dnd_mode { "Ativo" } else { "Desligado" }, "D", self.dnd_mode),
            ("Tema", if self.dark_theme { "Escuro" } else { "Claro" }, "T", self.dark_theme),
            ("Ultra-Leve", if self.hyper_reduced_fx { "FX Off" } else { "Suave" }, "L", self.hyper_reduced_fx),
            ("Tablet", if self.tablet_mode { "Ativo" } else { "Desktop" }, "M", self.tablet_mode),
            ("Acessib.", if self.visual.contrast { "Alto" } else { "Padrão" }, "A", self.visual.contrast),
        ];
        let tw = (r.w - 42) / 2;
        for (i, (label, sub, glyph, active)) in toggles.iter().enumerate() {
            let tx = r.x + 16 + (i % 2) * (tw + 10);
            let ty = r.y + 160 + (i / 2) * 50;
            let t_hot = self.cursor_x >= tx && self.cursor_x < tx + tw && self.cursor_y >= ty && self.cursor_y < ty + 44;
            let bg = if *active {
                pal.accent
            } else if t_hot {
                (56, 62, 88)
            } else {
                (40, 44, 64)
            };
            let fg = if *active { (18, 20, 32) } else { (236, 240, 250) };
            let sub_fg = if *active { (36, 42, 64) } else { (162, 170, 198) };
            let badge_bg = if *active { (32, 38, 62) } else { (56, 62, 90) };
            let badge_fg = if *active { pal.accent } else { (222, 228, 248) };
            let dot_col = if *active { (20, 118, 68) } else { (112, 120, 148) };
            self.fill_aurora_round_rect(tx, ty, tw, 44, bg, 255, 22);
            self.fill_aurora_round_rect(tx + 8, ty + 8, 28, 28, badge_bg, 255, 14);
            self.draw_text_bold(tx + 18, ty + 15, glyph, 11, badge_fg, 14);
            self.draw_text_bold(tx + 42, ty + 8, label, 10, fg, tw.saturating_sub(48));
            self.fill_aurora_round_rect(tx + 42, ty + 25, 5, 5, dot_col, 255, 2);
            self.draw_text_aa(tx + 50, ty + 22, sub, 9, sub_fg, tw.saturating_sub(56));
        }

        // #39: Live IP / network preview capsule when hovering the Rede tile (tile 0)
        let net_tx = r.x + 16;
        let net_ty = r.y + 160;
        if self.cursor_x >= net_tx && self.cursor_x < net_tx + tw && self.cursor_y >= net_ty && self.cursor_y < net_ty + 44 {
            let preview = if let Some(st) = crate::net::status().filter(|s| s.link_up && s.ip != [0, 0, 0, 0]) {
                format!(
                    "IP {}.{}.{}.{}  •  GW {}.{}.{}.{}",
                    st.ip[0], st.ip[1], st.ip[2], st.ip[3],
                    st.gateway[0], st.gateway[1], st.gateway[2], st.gateway[3]
                )
            } else if let Some(row) = self.network.radio.rows.iter().find(|row| row.connected) {
                format!("Wi-Fi: {} ({}%)", row.ssid, row.signal)
            } else {
                alloc::string::String::from("Sem interface IPv4 ativa")
            };
            let pw = (self.font.measure_width(&preview, 9) + 20).min(r.w.saturating_sub(16));
            let px = net_tx.min(r.x + r.w - pw - 8);
            let py = net_ty.saturating_sub(26);
            self.fill_aurora_round_rect(px, py, pw, 22, pal.accent, 235, 11);
            self.fill_aurora_round_rect(px + 1, py + 1, pw - 2, 20, (20, 24, 38), 250, 10);
            self.draw_text_bold(px + 10, py + 6, &preview, 9, (236, 242, 255), pw.saturating_sub(16));
        }

        // #38: Power profile segmented selector (Eco / Balanceado / Performance)
        let prof_y = r.y + 314;
        if prof_y + 30 <= r.y + r.h - 4 {
            let active_prof = if self.hyper_reduced_fx && self.display_brightness <= 75 {
                0usize
            } else if !self.hyper_reduced_fx && self.display_brightness >= 95 {
                2
            } else {
                1
            };
            self.fill_aurora_round_rect(sx, prof_y, sw, 30, (34, 38, 56), 255, 15);
            let seg_w = sw / 3;
            let labels = ["Eco", "Balanceado", "Performance"];
            for (i, label) in labels.iter().enumerate() {
                let seg_x = sx + i * seg_w;
                let w_this = if i == 2 { sw.saturating_sub(seg_w * 2) } else { seg_w };
                let is_sel = i == active_prof;
                let s_hot = self.cursor_x >= seg_x && self.cursor_x < seg_x + w_this && self.cursor_y >= prof_y && self.cursor_y < prof_y + 30;
                if is_sel {
                    self.fill_aurora_round_rect(seg_x + 2, prof_y + 2, w_this.saturating_sub(4), 26, pal.accent, 255, 13);
                } else if s_hot {
                    self.fill_aurora_round_rect(seg_x + 2, prof_y + 2, w_this.saturating_sub(4), 26, (52, 58, 84), 255, 13);
                }
                let lw = self.font.measure_width(label, 9);
                self.draw_text_bold(
                    seg_x + w_this.saturating_sub(lw) / 2,
                    prof_y + 9,
                    label,
                    9,
                    if is_sel { (18, 20, 32) } else { (214, 220, 240) },
                    w_this.saturating_sub(8),
                );
            }
        }

        // Theme cycler + Widgets toggle pill row
        let by = r.y + 352;
        if by + 30 <= r.y + r.h - 4 {
            let half = (r.w - 40) / 2;
            let theme_name = super::aurora::HYPER_THEMES[self.aurora_accent % super::aurora::HYPER_THEMES.len()].0;
            let b1_hot = self.cursor_x >= r.x + 16 && self.cursor_x < r.x + 16 + half && self.cursor_y >= by && self.cursor_y < by + 30;
            self.fill_aurora_round_rect(
                r.x + 16,
                by,
                half,
                30,
                if b1_hot { (84, 98, 158) } else { (62, 72, 118) },
                255,
                15,
            );
            self.draw_text_bold(r.x + 26, by + 8, theme_name, 10, (238, 240, 252), half - 18);
            let b2x = r.x + 24 + half;
            let b2_hot = self.cursor_x >= b2x && self.cursor_x < b2x + half && self.cursor_y >= by && self.cursor_y < by + 30;
            self.fill_aurora_round_rect(
                b2x,
                by,
                half,
                30,
                if !self.hyper_widgets_hidden { (158, 178, 255) } else if b2_hot { (72, 82, 118) } else { (46, 50, 72) },
                255,
                15,
            );
            let w_lbl = if self.hyper_widgets_hidden { "Widgets: Off" } else { "Widgets: On" };
            self.draw_text_bold(b2x + 20, by + 8, w_lbl, 10, if !self.hyper_widgets_hidden { (20, 22, 36) } else { (234, 238, 248) }, half - 24);
        }

        // #37: Compact circular footer (Configurações, Captura de Tela, Bloquear, Desligar)
        let fy = r.y + 392;
        if fy + 36 <= r.y + r.h - 4 {
            let gap = (r.w.saturating_sub(48 + 4 * 36)) / 3;
            for i in 0..4usize {
                let bx = r.x + 24 + i * (36 + gap);
                let f_hot = self.cursor_x >= bx && self.cursor_x < bx + 36 && self.cursor_y >= fy && self.cursor_y < fy + 36;
                let bg = if i == 3 {
                    if f_hot { (198, 66, 78) } else { (98, 42, 54) }
                } else if f_hot {
                    (72, 80, 114)
                } else {
                    (46, 50, 72)
                };
                if f_hot {
                    self.fill_aurora_round_rect(bx.saturating_sub(1), fy.saturating_sub(1), 38, 38, pal.accent, 235, 19);
                }
                self.fill_aurora_round_rect(bx, fy, 36, 36, bg, 255, 18);
                let ic = if i == 3 { (255, 224, 228) } else { (232, 238, 252) };
                match i {
                    0 => {
                        // Configurações: 3 minimalist horizontal sliders
                        self.fill_rect(bx + 10, fy + 12, 16, 2, ic);
                        self.fill_rect(bx + 14, fy + 10, 4, 6, ic);
                        self.fill_rect(bx + 10, fy + 18, 16, 2, ic);
                        self.fill_rect(bx + 20, fy + 16, 4, 6, ic);
                        self.fill_rect(bx + 10, fy + 24, 16, 2, ic);
                        self.fill_rect(bx + 12, fy + 22, 4, 6, ic);
                    }
                    1 => {
                        // Captura de Tela: corner crop frame + center lens dot
                        self.fill_rect(bx + 10, fy + 11, 5, 2, ic);
                        self.fill_rect(bx + 10, fy + 11, 2, 5, ic);
                        self.fill_rect(bx + 21, fy + 11, 5, 2, ic);
                        self.fill_rect(bx + 24, fy + 11, 2, 5, ic);
                        self.fill_rect(bx + 10, fy + 23, 5, 2, ic);
                        self.fill_rect(bx + 10, fy + 20, 2, 5, ic);
                        self.fill_rect(bx + 21, fy + 23, 5, 2, ic);
                        self.fill_rect(bx + 24, fy + 20, 2, 5, ic);
                        self.fill_aurora_round_rect(bx + 15, fy + 15, 6, 6, ic, 255, 3);
                    }
                    2 => {
                        // Bloquear: compact padlock glyph
                        self.fill_rect(bx + 14, fy + 10, 8, 2, ic);
                        self.fill_rect(bx + 13, fy + 12, 2, 5, ic);
                        self.fill_rect(bx + 21, fy + 12, 2, 5, ic);
                        self.fill_aurora_round_rect(bx + 11, fy + 16, 14, 10, ic, 255, 2);
                        self.fill_rect(bx + 17, fy + 19, 2, 4, bg);
                    }
                    _ => {
                        // Desligar: power ring + vertical stem
                        for u in 0usize..15 {
                            for v in 0usize..15 {
                                let d2 = u.abs_diff(7).pow(2) + v.abs_diff(7).pow(2);
                                if (20..=36).contains(&d2) && (v >= 7 || u.abs_diff(7) > 2) {
                                    self.put_px(bx + 11 + u, fy + 11 + v, ic.0, ic.1, ic.2);
                                }
                            }
                        }
                        self.fill_rect(bx + 17, fy + 9, 2, 8, ic);
                    }
                }
            }
        }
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

        // #49 & #42: Header pills: DND toggle, Calendário & Limpar tudo
        let dnd_x = r.x + r.w - 216;
        let dnd_hot = self.cursor_x >= dnd_x && self.cursor_x < dnd_x + 36 && self.cursor_y >= r.y + 10 && self.cursor_y < r.y + 34;
        let dnd_bg = if self.dnd_mode {
            (238, 162, 92)
        } else if dnd_hot {
            (66, 72, 102)
        } else {
            (46, 50, 72)
        };
        self.fill_aurora_round_rect(dnd_x, r.y + 10, 36, 24, dnd_bg, 255, 12);
        self.draw_text_bold(dnd_x + 6, r.y + 15, "DND", 8, if self.dnd_mode { (18, 20, 32) } else { (222, 228, 246) }, 28);

        let cal_x = r.x + r.w - 174;
        let cal_hot = self.cursor_x >= cal_x && self.cursor_x < cal_x + 76 && self.cursor_y >= r.y + 10 && self.cursor_y < r.y + 34;
        self.fill_aurora_round_rect(cal_x, r.y + 10, 76, 24, if cal_hot { pal.accent } else { pal.accent_soft }, 255, 12);
        self.draw_text_bold(cal_x + 11, r.y + 15, "Calendário", 10, if cal_hot { (18, 20, 32) } else { (238, 242, 255) }, 62);
        let items = self.notifications.recent_entries(3);
        let clr_x = r.x + r.w - 92;
        let clr_hot = !items.is_empty() && self.cursor_x >= clr_x && self.cursor_x < clr_x + 78 && self.cursor_y >= r.y + 10 && self.cursor_y < r.y + 34;
        let clr_bg = if clr_hot {
            (72, 78, 112)
        } else if items.is_empty() {
            (38, 42, 60)
        } else {
            (52, 56, 80)
        };
        self.fill_aurora_round_rect(clr_x, r.y + 10, 78, 24, clr_bg, 255, 12);
        self.draw_text_bold(clr_x + 10, r.y + 15, "Limpar tudo", 10, if items.is_empty() { (140, 148, 174) } else { (226, 230, 246) }, 64);

        // #41, #43, #44, #48, #50: Grouped notifications, empty state & quick action pill
        self.draw_text_bold(r.x + 16, r.y + 46, "NOTIFICAÇÕES RECENTES", 10, pal.accent, r.w - 32);
        let list_y = r.y + 62;
        if items.is_empty() {
            // #48: Polished empty-state card with circular check glyph
            self.fill_aurora_round_rect(r.x + 14, list_y, r.w - 28, 48, (34, 38, 56), 240, 14);
            self.fill_aurora_round_rect(r.x + 24, list_y + 11, 26, 26, (44, 118, 92), 240, 13);
            self.draw_text_bold(r.x + 32, list_y + 17, "✓", 11, (226, 255, 240), 14);
            self.draw_text_bold(r.x + 58, list_y + 9, "Tudo em dia por aqui", 11, (238, 240, 250), r.w - 80);
            self.draw_text_aa(r.x + 58, list_y + 26, "Novos avisos aparecem neste painel.", 9, (168, 176, 204), r.w - 80);
        } else {
            for (i, (title, msg, age, count)) in items.iter().enumerate() {
                let ny = list_y + i * 40;
                self.fill_aurora_round_rect(r.x + 14, ny, r.w - 28, 36, (36, 40, 58), 240, 10);
                let (grp_lbl, grp_col) = notif_group(title);
                self.fill_aurora_round_rect(r.x + 20, ny + 6, 46, 14, grp_col, 230, 7);
                let glw = self.font.measure_width(grp_lbl, 8);
                self.draw_text_bold(r.x + 20 + 46usize.saturating_sub(glw) / 2, ny + 8, grp_lbl, 8, (18, 22, 32), 42);
                let head = if *count > 1 {
                    format!("{} ×{}", title, count)
                } else {
                    title.clone()
                };
                self.draw_text_bold(r.x + 71, ny + 5, &head, 10, (238, 240, 250), r.w.saturating_sub(162));
                let age_lbl = format_relative_age(*age);
                self.draw_text_aa(r.x + r.w - 84, ny + 6, &age_lbl, 8, (148, 158, 188), 44);
                // #50: Contextual quick action pill on screenshot/install/store notifications
                let tl = title.to_ascii_lowercase();
                let ml = msg.to_ascii_lowercase();
                let act_lbl = if tl.contains("captura") || ml.contains(".bmp") || ml.contains("print") {
                    Some("Abrir pasta")
                } else if tl.contains("store") || tl.contains("loja") || tl.contains("instal") {
                    Some("Abrir app")
                } else {
                    None
                };
                let msg_max = if act_lbl.is_some() { r.w.saturating_sub(148) } else { r.w - 72 };
                self.draw_text_aa(r.x + 22, ny + 21, msg, 9, (172, 180, 208), msg_max);
                if let Some(al) = act_lbl {
                    let ax = r.x + r.w - 108;
                    let a_hot = self.cursor_x >= ax && self.cursor_x < ax + 64 && self.cursor_y >= ny + 18 && self.cursor_y < ny + 33;
                    self.fill_aurora_round_rect(ax, ny + 18, 64, 15, if a_hot { pal.accent } else { pal.accent_soft }, 255, 7);
                    self.draw_text_bold(ax + 6, ny + 20, al, 8, if a_hot { (18, 20, 32) } else { (236, 242, 255) }, 54);
                }
                let x_bx = r.x + r.w - 38;
                let x_by = ny + 8;
                let x_hot = self.cursor_x >= x_bx && self.cursor_x < x_bx + 20 && self.cursor_y >= x_by && self.cursor_y < x_by + 20;
                self.fill_aurora_round_rect(x_bx, x_by, 20, 20, if x_hot { (212, 72, 86) } else { (52, 56, 80) }, 255, 10);
                self.draw_text_bold(x_bx + 7, x_by + 4, "x", 9, (242, 244, 252), 10);
            }
        }

        // Section 2: Recent FAT32 File Watcher events + Quick Share button
        let notif_h = if items.is_empty() { 52 } else { items.len() * 40 };
        let fy_hdr = r.y + 62 + notif_h + 6;
        self.draw_text_bold(r.x + 16, fy_hdr, "ATIVIDADE DE ARQUIVOS", 10, pal.accent, 180);
        let qs_x = r.x + r.w - 98;
        self.fill_aurora_round_rect(qs_x, fy_hdr - 4, 84, 20, pal.accent_soft, 255, 10);
        self.draw_text_bold(qs_x + 10, fy_hdr, "Quick Share", 10, (238, 242, 255), 70);
        let events = crate::fs::fat32::recent_fs_events();
        if events.is_empty() {
            self.draw_text_aa(r.x + 18, fy_hdr + 20, "Nenhuma alteração recente em C:\\", 10, (162, 170, 198), r.w - 36);
        } else {
            for (i, (ev_op, ev_name)) in events.iter().rev().take(2).enumerate() {
                let ey = fy_hdr + 18 + i * 21;
                self.fill_aurora_round_rect(r.x + 14, ey, r.w - 28, 18, (32, 36, 52), 235, 8);
                let line = format!("{}  {}", ev_op, ev_name);
                self.draw_text_aa(r.x + 22, ey + 3, &line, 9, (214, 222, 246), r.w - 44);
            }
        }

        // #45 & #46: Clickable Monthly Calendar Card with event indicator dots
        let cal_y = r.y + r.h - 212;
        let has_fs_events = !events.is_empty();
        if cal_y >= fy_hdr + 62 {
            let cw = r.w - 28;
            let ch = 132usize;
            let cal_card_hot = self.cursor_x >= r.x + 14 && self.cursor_x < r.x + 14 + cw && self.cursor_y >= cal_y && self.cursor_y < cal_y + ch;
            self.fill_aurora_round_rect(r.x + 14, cal_y, cw, ch, if cal_card_hot { pal.accent } else { (56, 62, 88) }, 210, 14);
            self.fill_aurora_round_rect(r.x + 15, cal_y + 1, cw - 2, ch - 2, (30, 34, 50), 255, 13);
            let m_title = format!("{} {}", month_name_pt(dt.month), dt.year);
            self.draw_text_bold(r.x + 24, cal_y + 8, &m_title, 10, (238, 242, 255), cw - 24);
            let col_w = (r.w - 44) / 7;
            let wk = ["D", "S", "T", "Q", "Q", "S", "S"];
            for (c, ch_lbl) in wk.iter().enumerate() {
                let wx = r.x + 22 + c * col_w;
                let lw = self.font.measure_width(ch_lbl, 8);
                self.draw_text_bold(wx + col_w.saturating_sub(lw) / 2, cal_y + 26, ch_lbl, 8, (148, 158, 188), col_w);
            }
            let first = weekday_sun0(dt.year, dt.month, 1);
            let total_days = days_in_month(dt.year, dt.month);
            for day in 1..=total_days {
                let slot = first + (day as usize - 1);
                let col = slot % 7;
                let row = slot / 7;
                if row >= 6 {
                    break;
                }
                let dx = r.x + 22 + col * col_w;
                let dy = cal_y + 40 + row * 14;
                let is_today = day == dt.day;
                let d_hot = self.cursor_x >= dx && self.cursor_x < dx + col_w && self.cursor_y >= dy && self.cursor_y < dy + 14;
                if is_today {
                    self.fill_aurora_round_rect(dx + col_w.saturating_sub(20) / 2, dy, 20, 13, pal.accent, 255, 6);
                } else if d_hot {
                    self.fill_aurora_round_rect(dx + col_w.saturating_sub(20) / 2, dy, 20, 13, (54, 60, 86), 220, 6);
                }
                let dlbl = format!("{}", day);
                let dw = self.font.measure_width(&dlbl, 8);
                self.draw_text_bold(
                    dx + col_w.saturating_sub(dw) / 2,
                    dy + 2,
                    &dlbl,
                    8,
                    if is_today { (18, 20, 32) } else { (214, 222, 244) },
                    col_w,
                );
                // #46: Colored event dot beneath days with saved activity / today
                if (is_today && has_fs_events) || (day == 1 || day == 15) {
                    let dot_c = if is_today { (82, 218, 152) } else if day == 1 { (124, 178, 255) } else { (238, 178, 92) };
                    self.fill_aurora_round_rect(dx + col_w / 2 - 1, dy + 11, 3, 3, dot_c, 245, 1);
                }
            }

            // #47: Quick "Novo lembrete..." capsule input bar directly beneath the calendar
            let rem_y = cal_y + ch + 8;
            let rem_hot = self.cursor_x >= r.x + 14 && self.cursor_x < r.x + 14 + cw && self.cursor_y >= rem_y && self.cursor_y < rem_y + 26;
            self.fill_aurora_round_rect(r.x + 14, rem_y, cw, 26, if rem_hot { pal.accent } else { (56, 62, 88) }, 220, 13);
            self.fill_aurora_round_rect(r.x + 15, rem_y + 1, cw - 2, 24, (32, 36, 54), 255, 12);
            self.draw_text_aa(r.x + 26, rem_y + 7, "+ Novo lembrete...", 10, if rem_hot { (236, 242, 255) } else { (166, 174, 204) }, cw - 36);
            self.draw_text_bold(r.x + 14 + cw - 24, rem_y + 6, "↵", 10, pal.accent, 14);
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
                    let dnd_x = r.x + r.w - 216;
                    let cal_x = r.x + r.w - 174;
                    let clr_x = r.x + r.w - 92;
                    // #49: Quick DND toggle directly in Notification Center header
                    if mx >= dnd_x && mx < dnd_x + 36 {
                        self.dnd_mode = !self.dnd_mode;
                        self.show_toast("Não Perturbe", if self.dnd_mode { "Ativado" } else { "Desativado" });
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                    if mx >= cal_x && mx < cal_x + 76 {
                        self.hyper_notif_open = false;
                        self.open_or_focus(WindowId::CalendarApp, sh);
                        return Some(ClickAction::None);
                    }
                    if mx >= clr_x && mx < clr_x + 78 {
                        self.notifications.clear_all();
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                }
                // #43 & #50: Dismiss notification OR trigger contextual quick action
                let items = self.notifications.recent_entries(3);
                let list_y = r.y + 62;
                for (i, (title, msg, _, _)) in items.iter().enumerate() {
                    let ny = list_y + i * 40;
                    if mx >= r.x + r.w - 44 && mx < r.x + r.w - 14 && my >= ny && my < ny + 36 {
                        self.notifications.remove(i);
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                    let ax = r.x + r.w - 108;
                    if mx >= ax && mx < ax + 64 && my >= ny + 18 && my < ny + 33 {
                        let tl = title.to_ascii_lowercase();
                        let ml = msg.to_ascii_lowercase();
                        if tl.contains("captura") || ml.contains(".bmp") || ml.contains("print") {
                            self.hyper_notif_open = false;
                            self.explorer.refresh();
                            self.open_or_focus(WindowId::Explorer, sh);
                            return Some(ClickAction::None);
                        } else if tl.contains("store") || tl.contains("loja") || tl.contains("instal") {
                            self.hyper_notif_open = false;
                            self.open_or_focus(WindowId::Store, sh);
                            return Some(ClickAction::None);
                        }
                    }
                }
                // Quick Share / Drop Zone pill
                let notif_h = if items.is_empty() { 52 } else { items.len() * 40 };
                let fy_hdr = r.y + 62 + notif_h + 6;
                let qs_x = r.x + r.w - 98;
                if my >= fy_hdr - 4 && my < fy_hdr + 18 && mx >= qs_x && mx < qs_x + 84 {
                    self.hyper_notif_open = false;
                    self.open_puter_registry(super::puter_registry::RegistryTab::ServicesDrop, sh);
                    return Some(ClickAction::None);
                }
                // #45 & #47: Clickable Monthly Calendar card & "+ Novo lembrete..." bar
                let cal_y = r.y + r.h - 212;
                if cal_y >= fy_hdr + 62 && mx >= r.x + 14 && mx < r.x + r.w - 14 && my >= cal_y && my < cal_y + 166 {
                    self.hyper_notif_open = false;
                    self.open_or_focus(WindowId::CalendarApp, sh);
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
                // Header: Privac., Compat., Editar (#36)
                if my >= r.y + 8 && my < r.y + 36 {
                    let prv_x = r.x + r.w - 190;
                    let cmp_x = r.x + r.w - 128;
                    let edit_x = r.x + r.w - 66;
                    if mx >= prv_x && mx < prv_x + 56 {
                        self.hyper_quick_open = false;
                        self.open_extra_tool(super::serenity_extra::ExtraTab::PledgeUnveil, sh);
                        return Some(ClickAction::None);
                    }
                    if mx >= cmp_x && mx < cmp_x + 56 {
                        self.hyper_quick_open = false;
                        self.open_dev_center(super::puter_pack::DevTab::SdkSyscalls, sh);
                        return Some(ClickAction::None);
                    }
                    if mx >= edit_x && mx < edit_x + 50 {
                        self.hyper_dock_edit = !self.hyper_dock_edit;
                        let msg = if self.hyper_dock_edit { "Modo edição ativado" } else { "Modo edição concluído" };
                        self.show_toast("Edição de atalhos", msg);
                        self.redraw_all(sh);
                        return Some(ClickAction::None);
                    }
                }
                let sx = r.x + 16;
                let sw = r.w - 32;
                // #34: Thick capsule Volume slider + integrated left mute toggle button
                let vol_y = r.y + 42;
                if my >= vol_y && my < vol_y + 28 && mx >= sx && mx < sx + sw {
                    if mx < sx + 30 {
                        audio::toggle_mute();
                    } else {
                        let span = sw.saturating_sub(30).max(1);
                        let pct = ((mx - (sx + 30)) * 100 / span).min(100) as u8;
                        audio::set_volume(pct);
                    }
                    // Dirty-rect fast path: only repaint Quick Settings + Top Bar!
                    self.draw_hyper_quick_settings();
                    self.present_rect(r.x, r.y, r.w, r.h);
                    self.redraw_hyper_top_bar_only();
                    return Some(ClickAction::None);
                }
                // #33: Thick capsule Brightness slider
                let bri_y = r.y + 76;
                if my >= bri_y && my < bri_y + 28 && mx >= sx && mx < sx + sw {
                    let span = sw.saturating_sub(30).max(1);
                    let pos = mx.saturating_sub(sx + 30).min(span);
                    self.display_brightness = (35 + pos * 65 / span) as u8;
                    self.save_theme_to_disk();
                    self.redraw_all(sh);
                    return Some(ClickAction::None);
                }
                // #35: Mini Media Player card click -> MediaPlayer
                let my_y = r.y + 112;
                if my >= my_y && my < my_y + 40 && mx >= sx && mx < sx + sw {
                    self.hyper_quick_open = false;
                    self.open_or_focus(WindowId::MediaPlayer, sh);
                    return Some(ClickAction::None);
                }
                // #31 & #32: 2x3 large Material You capsule grid
                let tw = (r.w - 42) / 2;
                for i in 0..6 {
                    let tx = r.x + 16 + (i % 2) * (tw + 10);
                    let ty = r.y + 160 + (i / 2) * 50;
                    if mx >= tx && mx < tx + tw && my >= ty && my < ty + 44 {
                        if i != 3 {
                            self.hyper_quick_open = false;
                        }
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
                                // #40: Keep panel open for instant visual feedback on Ultra-Leve toggle
                                self.hyper_reduced_fx = !self.hyper_reduced_fx;
                                let msg = if self.hyper_reduced_fx {
                                    "Efeitos reduzidos ativados"
                                } else {
                                    "Efeitos visuais restaurados"
                                };
                                self.show_toast("Modo Ultra-Leve", msg);
                                self.save_theme_to_disk();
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
                // #38: Power profile segmented selector (Eco / Balanceado / Performance)
                let prof_y = r.y + 314;
                if my >= prof_y && my < prof_y + 30 && mx >= sx && mx < sx + sw {
                    let seg = ((mx.saturating_sub(sx)) * 3 / sw.max(1)).min(2);
                    match seg {
                        0 => {
                            // #120: Extreme Eco mode disables shadows, animations & boosts efficiency in 1 click
                            self.hyper_reduced_fx = true;
                            self.visual.reduce_motion = true;
                            self.display_brightness = 70;
                            self.show_toast("Economia Extrema", "Sombras e animações desativadas");
                        }
                        1 => {
                            self.hyper_reduced_fx = false;
                            self.visual.reduce_motion = false;
                            self.display_brightness = 85;
                            self.show_toast("Energia", "Perfil Balanceado ativado");
                        }
                        _ => {
                            self.hyper_reduced_fx = false;
                            self.visual.reduce_motion = false;
                            self.display_brightness = 100;
                            self.show_toast("Energia", "Perfil Performance ativado");
                        }
                    }
                    self.save_theme_to_disk();
                    self.redraw_all(sh);
                    return Some(ClickAction::None);
                }
                // Theme cycler OR toggle desktop widgets
                let by = r.y + 352;
                if my >= by && my < by + 30 {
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
                // #37: Compact circular footer actions (Configurações, Captura, Bloquear, Desligar)
                let fy = r.y + 392;
                if fy + 36 <= r.y + r.h - 4 && my >= fy && my < fy + 36 {
                    let gap = (r.w.saturating_sub(48 + 4 * 36)) / 3;
                    for i in 0..4usize {
                        let bx = r.x + 24 + i * (36 + gap);
                        if mx >= bx && mx < bx + 36 {
                            self.hyper_quick_open = false;
                            match i {
                                0 => self.open_or_focus(WindowId::ControlPanel, sh),
                                1 => self.start_snip(sh),
                                2 => self.lock_session(sh),
                                _ => return Some(ClickAction::Shutdown),
                            }
                            return Some(ClickAction::None);
                        }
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
                // #26: Click on unified search result rows below apps
                if !self.start_search.trim().is_empty() {
                    let app_rows = (shown + cols - 1) / cols;
                    let mut uy = start_y + app_rows * cell_h + if shown > 0 { 8 } else { 0 } + 16;
                    let max_y = r.y + r.h - 76;
                    let matches = self.search_start_matches();
                    for (_, target) in matches.into_iter().take(4) {
                        if uy + 28 > max_y {
                            break;
                        }
                        if mx >= r.x + 22 && mx < r.x + r.w - 22 && my >= uy && my < uy + 26 {
                            self.dismiss_start();
                            return Some(self.launch_search_target(&target, sh));
                        }
                        uy += 30;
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

        // 4. Floating capsule dock (exact coordinates matching draw_hyper_dock)
        let d = self.hyper_dock_rect();
        if mx >= d.x && mx < d.x + d.w && my >= d.y && my < d.y + d.h {
            // #19: Trash shortcut (immediately left of Quick Settings)
            if self.width >= 640 && mx >= d.x + d.w - 90 && mx < d.x + d.w - 48 {
                self.hyper_quick_open = false;
                self.hyper_notif_open = false;
                self.menu_open = false;
                self.open_or_focus(WindowId::Explorer, sh);
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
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
                // #57: Mini "Notas Rápidas" card opens Notepad
                let y5 = y4 + 56 + 14;
                if self.hyper_widget_mask & 8 != 0
                    && y5 + 46 + HYPER_DOCK_H + 18 <= self.height
                    && mx >= x
                    && mx < x + cw
                    && my >= y5
                    && my < y5 + 46
                {
                    self.open_or_focus(WindowId::Notepad, sh);
                    return Some(ClickAction::None);
                }
            }
            // Right-side Googlebook OS circular desktop icons (#89: respect hide_icons)
            if !self.visual.hide_icons {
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

    /// #28: Right-click context menu for Hyper App Drawer icons (Open, Pin/Unpin, Info).
    pub(super) fn handle_hyper_drawer_right_click(&mut self, mx: usize, my: usize, sh: &Shell) -> bool {
        let mut r = self.hyper_drawer_rect();
        let (slide, _) = self.start_animation();
        r.y = r.y.saturating_add(slide);
        if mx < r.x || mx >= r.x + r.w || my < r.y || my >= r.y + r.h {
            return false;
        }
        let sb_y = r.y + 18;
        let cols = if r.w >= 380 { 4usize } else { 3 };
        let cell_w = (r.w - 40) / cols;
        let cell_h = 84usize;
        let start_y = sb_y + 84;
        let mut shown = 0usize;
        for &(label, keywords, kind) in DRAWER_APPS.iter() {
            if !matches_drawer_query(label, keywords, &self.start_search)
                || (self.hyper_drawer_category != 0 && drawer_category(kind) != self.hyper_drawer_category)
            {
                continue;
            }
            let ax = r.x + 20 + (shown % cols) * cell_w;
            let ay = start_y + (shown / cols) * cell_h;
            if ay + cell_h > r.y + r.h - 54 {
                break;
            }
            if mx >= ax && mx < ax + cell_w && my >= ay && my < ay + cell_h {
                let pinned = self.hyper_dock_apps.contains(&kind);
                let items = alloc::vec![
                    super::overlay::ContextItem {
                        label: format!("Abrir {}", label),
                        action: super::overlay::ContextAction::HyperOpenApp(kind),
                    },
                    super::overlay::ContextItem {
                        label: alloc::string::String::from(if pinned { "Desfixar do Dock" } else { "Fixar no Dock" }),
                        action: super::overlay::ContextAction::HyperTogglePin(kind),
                    },
                    super::overlay::ContextItem {
                        label: alloc::string::String::from("Informações"),
                        action: super::overlay::ContextAction::HyperAppInfo(kind),
                    },
                ];
                self.open_context_menu(mx, my, items, sh);
                return true;
            }
            shown += 1;
        }
        false
    }

    /// Toggle whether `kind` is pinned on the Hyper dock and persist it.
    pub(super) fn toggle_hyper_dock_pin(&mut self, kind: u8, sh: &Shell) {
        let label = DRAWER_APPS.iter().find(|&&(_, _, k)| k == kind).map(|&(l, _, _)| l).unwrap_or("App");
        if let Some(pos) = self.hyper_dock_apps.iter().position(|&id| id == kind) {
            for j in pos..self.hyper_dock_apps.len() - 1 {
                self.hyper_dock_apps[j] = self.hyper_dock_apps[j + 1];
            }
            self.hyper_dock_apps[4] = u8::MAX;
            self.show_toast("Dock Hyper", &format!("{} desfixado do dock", label));
        } else if let Some(slot) = self.hyper_dock_apps.iter_mut().find(|id| **id == u8::MAX) {
            *slot = kind;
            self.show_toast("Dock Hyper", &format!("{} fixado no dock", label));
        } else {
            self.hyper_dock_apps[4] = kind;
            self.show_toast("Dock Hyper", &format!("{} fixado no dock", label));
        }
        self.save_theme_to_disk();
        self.redraw_all(sh);
    }

    /// Show compact toast summary for a Hyper App Drawer item.
    pub(super) fn show_hyper_app_info(&mut self, kind: u8) {
        let label = DRAWER_APPS.iter().find(|&&(_, _, k)| k == kind).map(|&(l, _, _)| l).unwrap_or("App");
        let cat = match drawer_category(kind) {
            1 => "Sistema",
            2 => "Produtividade",
            _ => "Mídia e utilitários",
        };
        let pinned = if self.hyper_dock_apps.contains(&kind) { "Fixado no dock" } else { "Na gaveta" };
        self.show_toast(label, &format!("{}  •  {}", cat, pinned));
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
        // #89: Respect "hide desktop icons" option for an ultra-clean canvas
        if self.width < 760 || self.height < 480 || self.visual.hide_icons {
            return;
        }
        let pal = self.ui_palette();
        let rx_base = self.width.saturating_sub(186);
        let ry_base = HYPER_TOP_H + 26;
        for (i, &(label, kind)) in RIGHT_SHORTCUTS.iter().enumerate() {
            let ix = rx_base + (i % 2) * 86;
            let iy = ry_base + (i / 2) * 94;
            let hot = self.cursor_x >= ix && self.cursor_x < ix + 74 && self.cursor_y >= iy && self.cursor_y < iy + 80;
            let lift = if hot && !self.hyper_reduced_fx { 2usize } else { 0 };
            if hot {
                self.fill_aurora_round_rect(ix, iy, 74, 80, (255, 255, 255), 26, 16);
            }
            let cx = ix + 13;
            let cy = (iy + 6).saturating_sub(lift);
            // #87: Crisp accent rim highlight on hover
            let rim = if hot { pal.accent } else { (78, 86, 118) };
            let sq_bg = if hot { (42, 48, 70) } else { (22, 26, 40) };
            self.fill_aurora_round_rect(cx, cy, 48, 48, rim, if hot { 215 } else { 110 }, 16);
            self.fill_aurora_round_rect(cx + 1, cy + 1, 46, 46, sq_bg, if hot { 225 } else { 172 }, 15);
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
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, cx + 10, cy + 10, 28, 28);
            // #86: Subtle mini shortcut badge dot in bottom-left corner of the squircle
            self.fill_aurora_round_rect(cx + 2, cy + 34, 12, 12, (20, 24, 38), 220, 6);
            self.draw_text_bold(cx + 5, cy + 35, "↗", 8, pal.accent, 8);
            // #83: Smart truncation with ellipsis if a label exceeds slot width
            let mut disp = alloc::string::String::from(label);
            while disp.len() > 3 && self.font.measure_width(&disp, 11) > 68 {
                disp.pop();
            }
            if disp.len() < label.len() {
                disp.push_str("...");
            }
            let lw = self.font.measure_width(&disp, 11);
            let lx = ix + 74usize.saturating_sub(lw) / 2;
            // #79 & #88: Rounded backdrop pill on hover, light wallpapers, or high-contrast mode
            if hot || !self.dark_theme || self.visual.contrast {
                let pw = (lw + 12).min(74);
                let px = ix + 74usize.saturating_sub(pw) / 2;
                let pill_col = if hot { (34, 40, 62) } else { (10, 12, 22) };
                self.fill_aurora_round_rect(px, iy + 58, pw, 16, pill_col, if self.visual.contrast { 215 } else if hot { 210 } else { 150 }, 8);
            }
            self.draw_text_shadow(lx.max(ix + 2), iy + 60, &disp, 11, (240, 244, 255), 70);
        }
    }
}
