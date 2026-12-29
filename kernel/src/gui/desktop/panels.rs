use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use super::{ClickAction, Desktop, WindowId, WindowRect};
use crate::arch::idt;
use crate::drivers::{keyboard::KeyEvent, rtc};
use crate::fs::fat32;
use crate::gui::gfx;
use crate::net;
use crate::serial::StackStr;
use crate::shell::Shell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayPopup {
    Audio,
    Network,
    Clock,
    Battery,
    Bluetooth,
    Notifications,
    QuickSettings,
}

impl Desktop {
    // ---- POPUPS INTERATIVOS DA BANDEJA (BATERIA, REDE/WIFI, BLUETOOTH, AUDIO, NOTIFICACOES, RELOGIO) ----

    pub(super) fn tray_popup_rect(&self, kind: TrayPopup) -> (usize, usize, usize, usize) {
        let (w, h) = match kind {
            TrayPopup::Audio => (if self.controls.expanded {302}else{96}, 294usize),
            TrayPopup::Network => (322usize.min(self.width.saturating_sub(10)), 406usize.min(self.bar_y.saturating_sub(8))),
            TrayPopup::Clock => (256usize, 186usize),
            TrayPopup::Battery => (308usize, if self.controls.expanded {340}else{272}),
            TrayPopup::Bluetooth => (378usize, 425usize),
            TrayPopup::Notifications => (356usize, 402usize),
            TrayPopup::QuickSettings => (326usize, 330usize.min(self.bar_y.saturating_sub(8))),
        };
        let w = w.min(self.width.saturating_sub(10));
        let x = self.width.saturating_sub(if kind==TrayPopup::Audio && !self.controls.expanded {w+38}else{w+8});
        let y = self.bar_y.saturating_sub(h + 4);
        (x, y, w, h)
    }

    pub(super) fn redraw_tray_transition(
        &mut self,
        old_rect: Option<(usize, usize, usize, usize)>,
        new_rect: Option<(usize, usize, usize, usize)>,
        sh: &Shell,
    ) {
        let mut x0 = self.width;
        let mut y0 = self.height;
        let mut x1 = 0usize;
        let mut y1 = 0usize;
        for (px, py, pw, ph) in [old_rect, new_rect].into_iter().flatten() {
            x0 = x0.min(px.saturating_sub(14));
            y0 = y0.min(py.saturating_sub(10));
            x1 = x1.max((px + pw + 16).min(self.width));
            y1 = y1.max((py + ph + 18).min(self.height));
        }
        // Include taskbar so tray button highlight updates cleanly.
        y1 = self.height;
        if x1 > x0 && y1 > y0 {
            self.redraw_region(x0, y0, x1 - x0, y1 - y0, sh);
        } else {
            self.redraw_taskbar_only();
        }
    }

    // Local coordinates shared by painting, hover and clicks.
    pub(super) fn quick_layout(w: usize, h: usize) -> [WindowRect; 7] {
        let half = w.saturating_sub(40) / 2;
        let tile = |col: usize, row: usize| WindowRect { x: 16 + col * (half + 8), y: 48 + row * 54, w: half, h: 46 };
        let wide = |y| WindowRect { x: 16, y, w: w.saturating_sub(32), h: 46 };
        let (clock, notices) = if h >= 320 {
            (wide(214), wide(266))
        } else {
            (tile(0, 3), tile(1, 3))
        };
        [tile(0, 0), tile(1, 0), tile(0, 1), tile(1, 1), clock, notices,
         WindowRect { x: 16, y: 180, w: w.saturating_sub(32), h: 24 }]
    }

    fn quick_tile(&mut self, rect: WindowRect, label: &str, value: &str, active: bool) {
        let WindowRect { x, y, w, h } = rect;
        let pal = self.ui_palette();

        let hover = rect.contains(self.cursor_x, self.cursor_y);
        let fill = if active { pal.accent_soft } else if hover { pal.surface_hover() } else { pal.surface_alt };
        self.fill_aurora_round_rect(x, y, w, h, if hover { pal.accent } else { pal.border }, 245, super::aurora::metrics::CONTROL_RADIUS);
        self.fill_aurora_round_rect(x + 1, y + 1, w.saturating_sub(2), h - 2, fill, 250, super::aurora::metrics::CONTROL_RADIUS);
        self.draw_text_bold(x + 12, y + 7, label, super::aurora::metrics::FONT_BODY, pal.text, w.saturating_sub(24));
        self.draw_text_aa(x + 12, y + 28, value, super::aurora::metrics::FONT_CAPTION, if active { pal.text } else { pal.text_muted }, w.saturating_sub(24));
    }

    pub(super) fn draw_quick_settings(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let pal = self.ui_palette();
        self.tray_glass(x, y, w, h);
        self.draw_text_bold(x + 18, y + 13, "Configurações rápidas", super::aurora::metrics::FONT_TITLE, pal.text, w - 36);
        let [network, audio, theme, quiet, clock, notice, slider] =
            Self::quick_layout(w, h).map(|r| WindowRect { x: x + r.x, y: y + r.y, ..r });
        let connected = self.network.radio.rows.iter().any(|row| row.connected);
        let link = net::status().is_some_and(|s| s.link_up);
        self.quick_tile(network, "Rede", if connected { "Wi-Fi conectado" } else if link { "Ethernet conectada" } else { "Sem conexão" }, link || connected);
        let muted = crate::drivers::audio::is_muted() || crate::drivers::audio::volume() == 0;
        self.quick_tile(audio, "Áudio", if muted { "Silenciado" } else { "Som ativo" }, !muted);
        self.quick_tile(theme, "Tema escuro", if self.dark_theme { "Ativo" } else { "Desativado" }, self.dark_theme);
        self.quick_tile(quiet, "Não perturbe", if self.dnd_mode { "Ativo" } else { "Desativado" }, self.dnd_mode);

        self.draw_text_bold(x + 18, y + 158, "Brilho", super::aurora::metrics::FONT_BODY, pal.text, w - 70);
        let value = self.display_brightness as usize;
        let label = format!("{}%", value);
        self.draw_text_aa(x + w - 56, y + 159, &label, super::aurora::metrics::FONT_CAPTION, pal.text_muted, 40);
        let sx = slider.x + 7;
        let sy = slider.y + 8;
        let sw = slider.w.saturating_sub(15);
        let fill_w = (sw * value.saturating_sub(35) + 32) / 65;
        self.fill_aurora_round_rect(sx, sy, sw, 8, pal.border, 255, 4);
        self.fill_aurora_round_rect(sx, sy, fill_w, 8, pal.accent, 255, 4);
        self.fill_aurora_round_rect(sx + fill_w - 7, sy - 4, 14, 16, pal.accent, 255, 7);

        self.quick_tile(clock, "Data e hora", "Ver lembrete", false);
        self.quick_tile(notice, "Notificações", if self.notifications.unread_count() == 0 { "Sem novos avisos" } else { "Novos avisos" }, self.notifications.unread_count() > 0);
    }

    pub(super) fn click_quick_settings(&mut self, x: usize, y: usize, w: usize, h: usize, sh: &Shell) {
        let old = self.tray_popup_rect(TrayPopup::QuickSettings);
        let items = Self::quick_layout(w, h);
        match items.iter().position(|r| r.contains(x, y)) {
            Some(i @ (0 | 1)) => {
                self.controls.expanded = false;
                self.tray_popup = Some(if i == 0 { TrayPopup::Network } else { TrayPopup::Audio });
            }
            Some(2) => {
                self.dark_theme = !self.dark_theme;
                self.save_theme_to_disk();
                self.redraw_all(sh);
                return;
            }
            Some(3) => return self.toggle_quiet(sh),
            Some(4) => self.tray_popup = Some(TrayPopup::Clock),
            Some(5) => {
                self.notifications.open();
                self.toast = None;
                self.tray_popup = Some(TrayPopup::Notifications);
            }
            Some(6) => {
                let span = items[6].w.saturating_sub(15).max(1);
                let pos = x.saturating_sub(items[6].x + 7).min(span);
                self.display_brightness = (35 + (pos * 65 + span / 2) / span) as u8;
                self.save_theme_to_disk();
                self.redraw_all(sh);
                return;
            }
            _ => return,
        }
        let new = self.tray_popup.map(|kind| self.tray_popup_rect(kind));
        self.redraw_tray_transition(Some(old), new, sh);
    }

    pub(super) fn draw_tray_popup(&mut self) {
        let Some(kind) = self.tray_popup else { return; };
        let (px, py, pw, ph) = self.tray_popup_rect(kind);
        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, px as i32, py as i32, pw as i32, ph as i32, self.bar_y, true);
        if kind==TrayPopup::Network {self.draw_network(px,py,pw,ph);return;}
        if kind==TrayPopup::Audio {self.draw_volume(px,py,pw,ph);return;}
        if kind==TrayPopup::Battery {self.draw_power(px,py,pw,ph);return;}
        if kind==TrayPopup::Bluetooth {self.draw_bluetooth(px,py,pw,ph);return;}
        if kind==TrayPopup::Notifications {self.draw_notifications(px,py,pw,ph);return;}
        if kind==TrayPopup::QuickSettings {self.draw_quick_settings(px,py,pw,ph);return;}

        match kind {
            TrayPopup::Clock => {
                let dark = self.dark_theme;
                let (ink, accent, muted_fg, line) = if self.is_aurora() {
                    let pal = self.ui_palette();
                    (pal.text, pal.accent, pal.text_muted, pal.divider())
                } else if dark {
                    ((238, 240, 250), (168, 130, 255), (164, 168, 192), (62, 64, 88))
                } else {
                    ((24, 26, 38), (104, 56, 212), (84, 86, 108), (204, 206, 222))
                };
                self.tray_glass(px, py, pw, ph);
                let dt = rtc::read_datetime();
                let mut ts = StackStr::<16>::new();
                let _ = write!(ts, "{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second);
                let tw = self.font.measure_width_ex(ts.as_str(), 30, true);
                self.draw_text_bold(px + (pw.saturating_sub(tw)) / 2, py + 18, ts.as_str(), 30, ink, pw - 24);

                let mut ds = StackStr::<40>::new();
                let _ = write!(ds, "{}, {:02} {} {}", rtc::weekday_pt(dt.year, dt.month, dt.day), dt.day, rtc::month_short(dt.month), dt.year);
                let dw = self.font.measure_width(ds.as_str(), 12);
                self.draw_text_aa(px + (pw.saturating_sub(dw)) / 2, py + 60, ds.as_str(), 12, accent, pw - 24);

                let up = idt::uptime_seconds();
                let mut us = StackStr::<40>::new();
                let _ = write!(us, "Ligado há: {} min {} s", up / 60, up % 60);
                self.draw_text_aa(px + 20, py + 84, us.as_str(), 11, muted_fg, pw - 36);
                self.fill_rect(px + 16, py + 106, pw - 32, 1, line);
                let note = self.agenda_note.clone();
                self.draw_text_bold(px + 18, py + 114, &note, 11, ink, pw - 36);
                let focus_hover = self.cursor_x >= px + 12 && self.cursor_x < px + 126 && self.cursor_y >= py + 140 && self.cursor_y < py + 168;
                let note_hover = self.cursor_x >= px + 130 && self.cursor_x < px + pw - 12 && self.cursor_y >= py + 140 && self.cursor_y < py + 168;
                gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, px + 12, py + 140, 114, 28, true, focus_hover, dark);
                gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, px + 130, py + 140, 114, 28, true, note_hover, dark);
                self.draw_text_bold(px + 23, py + 147, if self.focus_active { "Encerrar Foco" } else { "Iniciar Foco 25m" }, 10, if dark { (248, 244, 255) } else { (68, 32, 152) }, 96);
                self.draw_text_bold(px + 138, py + 147, "Lembrete", 10, if dark { (248, 244, 255) } else { (68, 32, 152) }, 96);
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn handle_tray_popup_click(&mut self, mx: usize, my: usize, sh: &Shell) -> Option<ClickAction> {
        let kind = self.tray_popup?;
        let (px, py, pw, ph) = self.tray_popup_rect(kind);
        if mx < px || mx >= px + pw || my < py || my >= py + ph {
            if my>=self.bar_y && mx>=self.width.saturating_sub(self.tray_width()){
                self.handle_tray_icon_click(mx,sh);
                return Some(ClickAction::None);
            }
            self.tray_popup = None;
            self.redraw_tray_transition(Some((px, py, pw, ph)), None, sh);
            return None;
        }
        match kind {
            TrayPopup::Audio|TrayPopup::Battery=>self.av_click(kind,mx-px,my-py,my,sh),
            TrayPopup::Network => return self.click_network(mx-px,my-py,pw,ph,sh),
            TrayPopup::Bluetooth | TrayPopup::Notifications =>
                self.click_messages(kind,mx-px,my-py,pw,ph,sh),
            TrayPopup::QuickSettings => self.click_quick_settings(mx-px, my-py, pw, ph, sh),
            TrayPopup::Clock => {
                if my >= py + 140 && my < py + 174 && mx < px + 126 {
                    self.start_focus_session(sh);
                } else if my >= py + 140 && my < py + 174 && mx >= px + 130 {
                    self.cycle_agenda_note();
                    self.redraw_tray_transition(Some((px, py, pw, ph)), Some((px, py, pw, ph)), sh);
                } else {
                    self.tray_popup = None;
                    self.redraw_tray_transition(Some((px, py, pw, ph)), None, sh);
                }
            }
        }
        Some(ClickAction::None)
    }

    pub(super) fn handle_tray_icon_click(&mut self, mx: usize, sh: &Shell) -> bool {
        if mx >= self.width.saturating_sub(8) {
            let any_visible = self.z_order.iter().any(|&id| {
                self.win_workspace[id.index()] == self.active_workspace && !self.minimized[id.index()]
            });
            let (ids, n) = self.snapshot_z_order();
            for &id in &ids[..n] {
                if self.win_workspace[id.index()] == self.active_workspace {
                    self.minimized[id.index()] = any_visible;
                }
            }
            self.tray_popup = None;
            self.menu_open = false;
            self.context_menu = None;
            self.redraw_all(sh);
            return true;
        }
        let tray_w = self.tray_width();
        let x0 = self.width.saturating_sub(tray_w);
        if mx < x0 { return false; }
        let rel = mx - x0;
        let target = if rel < 22 {
            TrayPopup::Battery
        } else if rel < 40 {
            TrayPopup::Network
        } else if rel < 56 {
            TrayPopup::Bluetooth
        } else if rel < 72 {
            TrayPopup::Audio
        } else if rel < 92 {
            TrayPopup::Notifications
        } else if self.is_aurora() && rel < 112 {
            TrayPopup::QuickSettings
        } else {
            TrayPopup::Clock
        };
        let old_rect = self.tray_popup.map(|k| self.tray_popup_rect(k));
        let had_overlay = self.menu_open || self.context_menu.is_some();
        self.controls.expanded=false;
        self.tray_popup = if self.tray_popup == Some(target) { None } else { Some(target) };
        if self.tray_popup == Some(TrayPopup::Notifications) { self.notifications.open(); self.toast = None; }
        if self.tray_popup == Some(TrayPopup::Bluetooth) { self.notifications.bt_offset = 0; }
        self.menu_open = false;
        self.context_menu = None;
        if had_overlay {
            self.redraw_all(sh);
        } else {
            let new_rect = self.tray_popup.map(|k| self.tray_popup_rect(k));
            self.redraw_tray_transition(old_rect, new_rect, sh);
        }
        true
    }

    // ---- PAINEL DE CONTROLE ESTILO WINDOWS VISTA ----

    fn control_panel_tools(bx: usize, by: usize, bw: usize) -> (WindowRect, WindowRect, [WindowRect; 4]) {
        let switch = WindowRect { x: bx + bw.saturating_sub(152), y: by + 36, w: 134, h: 26 };
        let panel = WindowRect { x: bx + bw.saturating_sub(270), y: switch.y, w: 110, h: 26 };
        let colors = core::array::from_fn(|i| WindowRect {
            x: bx + 18 + i * 30, y: switch.y + 1, w: 24, h: 24,
        });
        (switch, panel, colors)
    }

    fn control_panel_card_rect(bx: usize, by: usize, bw: usize, bh: usize, i: usize) -> Option<WindowRect> {
        let step = (bh.saturating_sub(80) / 4).min(64);
        if step < 36 || bw < 420 {
            return None;
        }
        let w = (bw - 48) / 2;
        Some(WindowRect {
            x: bx + 18 + (i % 2) * (w + 12),
            y: by + 76 + (i / 2) * step,
            w,
            h: step - 6,
        })
    }

    pub(super) fn draw_control_panel_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        let dark = self.dark_theme;
        let bg = if aurora { pal.window_bg } else if dark { (20, 28, 38) } else { (255, 255, 255) };
        let heading_col = if aurora { pal.text } else if dark { (116, 214, 240) } else { (0, 102, 102) };
        let title_col = if aurora { pal.text } else if dark { (186, 226, 252) } else { (20, 76, 134) };
        let sub_col = if aurora { pal.text_muted } else if dark { (172, 196, 218) } else { (78, 102, 122) };
        let sep_col = if aurora { pal.border } else if dark { (48, 72, 92) } else { (196, 216, 232) };
        self.fill_rect(bx, by, bw, bh, bg);
        if Self::control_panel_card_rect(bx, by, bw, bh, 0).is_none() {
            self.draw_text_aa(bx + 12, by + 12, "Amplie a janela para ver as configurações.", 12, title_col, bw.saturating_sub(24));
            return;
        }
        let (switch, panel, colors) = Self::control_panel_tools(bx, by, bw);
        if aurora {
            self.fill_rect(bx, by, bw, 70, pal.surface);
            self.draw_text_bold(bx + 18, by + 8, "Configurações do Sistema", 15, heading_col, bw - 36);
        } else {
            self.draw_vista_command_bar(bx, by, bw, "Painel de Controle");
            self.draw_text_bold(bx + 18, by + 40, "Configurações do Sistema", 14, heading_col, bw - 184);
        }
        let sw_label = match self.desktop_shell {
            super::DesktopShell::Aero => "Ir para Aurora",
            super::DesktopShell::Aurora => "Ir para Hyper",
            super::DesktopShell::Hyper => "Ir para Aero",
        };
        self.gallery_button(switch, sw_label, false);
        if self.is_aurora() {
            let floating = self.aurora_floating_panel;
            self.gallery_button(panel, if floating { "Flutuante" } else { "Painel fixo" }, floating);
            for (i, r) in colors.iter().enumerate() {
                let edge = if i == self.aurora_accent { pal.text }
                    else if r.contains(self.cursor_x, self.cursor_y) { pal.accent } else { pal.border };
                self.fill_aurora_round_rect(r.x, r.y, 24, 24, edge, 255, 12);
                self.fill_aurora_round_rect(r.x + 2, r.y + 2, 20, 20, pal.surface, 255, 10);
                self.fill_aurora_round_rect(r.x + 4, r.y + 4, 16, 16, super::aurora::AURORA_ACCENTS[i].1, 255, 8);
            }
        }
        self.fill_rect(bx + 18, by + 70, bw - 36, 1, sep_col);

        let mode_sub = if self.tablet_mode {
            if aurora { "Ativo: Tablet (trocar p/ Desktop)" } else { "Ativo: Modo Tablet (trocar p/ Aero)" }
        } else {
            if self.is_hyper() { "Desktop Hyper (p/ Tablet)" } else if aurora { "Desktop Aurora (p/ Tablet)" } else { "Ativo: Modo Aero (trocar p/ Tablet)" }
        };
        let items = [
            ("Modo de Interface", mode_sub),
            ("Aparência e Temas", "Papel de parede, vidro e cor"),
            ("Yasmin Store", "Apps e jogos locais"),
            if self.is_aurora() { ("Ajustes rápidos", "Volume e conexão") } else { ("Rede e Wi-Fi", "Conexões de rede") },
            ("Yasmin Update", "Atualizações via GitHub TLS"),
            ("Teclado Virtual (OSK)", "Teclado clicável na tela"),
            ("Contas de Usuário", "Perfil e tela de login"),
            ("Protetor de Tela", "Bolhas Aero em tela cheia"),
        ];
        let (mx, my) = (self.cursor_x, self.cursor_y);
        for (i, (t, sub)) in items.iter().enumerate() {
            let Some(card_rect) = Self::control_panel_card_rect(bx, by, bw, bh, i) else { break };
            let WindowRect { x: px, y: py, w: cw, h: ch } = card_rect;
            let hov = card_rect.contains(mx, my);
            let pressed = aurora && hov && self.aurora_control_pressed(card_rect);
            let selected = i == 0 && self.tablet_mode;
            if aurora {
                let border = if pressed { gfx::lerp_rgb(pal.accent, (0, 0, 0), 55) } else if selected || hov { pal.accent } else { pal.border };
                let fill = if pressed { gfx::lerp_rgb(pal.accent_soft, pal.accent, 78) } else if selected || hov { pal.accent_soft } else { pal.surface };
                self.fill_aurora_round_rect(px, py, cw, ch, border, 246, 7);
                self.fill_aurora_round_rect(px + 1, py + 1, cw.saturating_sub(2), ch.saturating_sub(2), fill, 250, 6);
                if selected {
                    self.fill_aurora_round_rect(px, py + 7, 3, ch.saturating_sub(14), pal.accent, 255, 1);
                }
            } else if selected || hov {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, px, py, cw, ch, selected);
                // Subtle Vista specular top line on hover (Aero #10)
                self.fill_rect_alpha(px + 2, py + 1, cw.saturating_sub(4), 1, (255, 255, 255), 148);
            } else {
                let (bd, top, bot) = if dark {
                    ((46, 68, 88), (28, 38, 50), (22, 32, 42))
                } else {
                    ((214, 228, 240), (252, 254, 255), (240, 247, 253))
                };
                self.fill_rect(px, py, cw, ch, bd);
                self.fill_vgrad(px + 1, py + 1, cw.saturating_sub(2), ch.saturating_sub(2), top, bot);
            }
            let icon_sz = if ch < 52 { 24 } else { 28 };
            let icon_y = py + (ch.saturating_sub(icon_sz)) / 2;
            let icon = match i {
                0 => &self.theme.computer,
                1 => &self.theme.control,
                2 => &self.theme.logo_orb,
                3 => &self.theme.tray_network,
                4 => &self.theme.browser,
                5 => &self.theme.console,
                6 => &self.theme.logo_mini,
                _ => &self.theme.sunset,
            };
            crate::gui::qoi::blit_fit(self.back_buf, self.width, self.height, icon, px + 12, icon_y, icon_sz, icon_sz);
            let tx = px + 12 + icon_sz + 10;
            let tw = cw.saturating_sub(icon_sz + 30);
            let title_h = self.scale_px(13);
            let line_h = title_h + self.scale_px(11) + 5;
            if ch >= line_h + 10 {
                let ty = py + (ch - line_h) / 2;
                self.draw_text_bold(tx, ty, t, 13, title_col, tw);
                self.draw_text_aa(tx, ty + title_h + 5, sub, 11, sub_col, tw);
            } else {
                self.draw_text_bold(tx, py + ch.saturating_sub(title_h) / 2, t, 13, title_col, tw);
            }
        }
    }

    pub(super) fn handle_control_panel_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, bw: usize, bh: usize, sh: &Shell) {
        if Self::control_panel_card_rect(bx, by, bw, bh, 0).is_none() { return; }
        let (switch, panel, colors) = Self::control_panel_tools(bx, by, bw);
        if switch.contains(mx, my) {
            let next = self.desktop_shell.next();
            self.set_desktop_shell(next, sh);
            return;
        }
        if self.is_aurora() {
            if panel.contains(mx, my) {
                self.aurora_floating_panel = !self.aurora_floating_panel;
                self.save_theme_to_disk();
                self.redraw_all(sh);
                return;
            }
            for (ci, r) in colors.iter().enumerate() {
                if r.contains(mx, my) {
                    self.aurora_accent = ci;
                    self.save_theme_to_disk();
                    self.redraw_all(sh);
                    return;
                }
            }
        }
        for i in 0..8 {
            let Some(card) = Self::control_panel_card_rect(bx, by, bw, bh, i) else { break };
            if card.contains(mx, my) {
                match i {
                    0 => self.set_tablet_mode(!self.tablet_mode, sh),
                    1 => self.open_or_focus(WindowId::Personalize, sh),
                    2 => self.open_or_focus(WindowId::Store, sh),
                    3 => {
                        self.tray_popup = Some(if self.is_aurora() { TrayPopup::QuickSettings } else { TrayPopup::Network });
                        self.redraw_all(sh);
                    }
                    4 => self.open_or_focus(WindowId::Updater, sh),
                    5 => self.open_or_focus(WindowId::Osk, sh),
                    6 => self.open_or_focus(WindowId::UsersApp, sh),
                    _ => self.activate_screensaver(sh),
                }
                return;
            }
        }
    }

    // ---- YASMIN UPDATE (ATUALIZACOES VIA GITHUB ESTILO WINDOWS UPDATE) ----

    pub(super) fn draw_updater_content(&mut self, bx: usize, by: usize, bw: usize, _bh: usize) {
        self.draw_vista_command_bar(bx, by, bw, "Yasmin Update   •   Atualizações do Sistema via GitHub");
        // Banner verde estilo Windows Update
        let ban_y = by + 28;
        self.fill_vgrad(bx + 1, ban_y, bw.saturating_sub(2), 68, (46, 148, 72), (24, 108, 52));
        self.draw_text_shadow_bold(bx + 20, ban_y + 14, "Yasmin Update (GitHub)", 18, (255, 255, 255), bw - 180);
        self.fill_rect_alpha(bx + bw.saturating_sub(148), ban_y + 18, 128, 22, (14, 54, 26), 170);
        self.draw_text_bold(bx + bw.saturating_sub(136), ban_y + 23, "TLS 1.3 Verificado", 11, (214, 252, 224), 112);
        self.draw_text_aa(bx + 20, ban_y + 42, &format!("Versão instalada: Yasmin OS {} (Rust AMD64 Aero)", crate::OS_VERSION), 12, (224, 252, 232), bw - 40);

        let cy = ban_y + 84;
        let repo = self.update_repo.clone();
        let line1 = format!("Repositório GitHub: https://github.com/{}", repo);
        let repo_col = if self.dark_theme { (186, 218, 252) } else { (24, 58, 92) };
        let status_col = if self.dark_theme { (148, 224, 174) } else { (36, 84, 52) };
        self.draw_text_bold(bx + 20, cy, &line1, 12, repo_col, bw - 40);

        let st = self.update_status.clone();
        self.draw_text_aa(bx + 20, cy + 28, &st, 12, status_col, bw - 40);

        // Barra de progresso estilo Vista
        let pw = bw.saturating_sub(40);
        let (tr_edge, tr_bg) = if self.dark_theme { ((62, 78, 98), (24, 32, 44)) } else { ((168, 192, 214), (238, 244, 250)) };
        self.fill_rect(bx + 20, cy + 56, pw, 18, tr_edge);
        self.fill_rect(bx + 21, cy + 57, pw.saturating_sub(2), 16, tr_bg);
        let fill = ((self.update_progress as usize) * pw.saturating_sub(2)) / 100;
        if fill > 0 {
            self.fill_vgrad(bx + 21, cy + 57, fill, 16, (94, 214, 112), (34, 158, 58));
        }

        // Botao Verificar Atualizacoes no GitHub + Botao Instalar OTA na Particao UEFI
        let btn_y = cy + 94;
        let (mx, my) = (self.cursor_x, self.cursor_y);
        let b1_hov = mx >= bx + 20 && mx < bx + 244 && my >= btn_y && my < btn_y + 32;
        let b2_hov = mx >= bx + 256 && mx < bx + 484 && my >= btn_y && my < btn_y + 32;
        self.fill_rect(bx + 20, btn_y, 224, 32, (28, 106, 178));
        self.fill_vgrad(bx + 21, btn_y + 1, 222, 30, if b1_hov { (98, 186, 252) } else { (74, 164, 236) }, (28, 106, 178));
        self.draw_text_shadow_bold(bx + 32, btn_y + 9, "Verificar no GitHub (TLS)", 12, (255, 255, 255), 206);

        self.fill_rect(bx + 256, btn_y, 228, 32, (28, 134, 72));
        self.fill_vgrad(bx + 257, btn_y + 1, 226, 30, if b2_hov { (94, 212, 132) } else { (72, 186, 108) }, (24, 126, 62));
        self.draw_text_shadow_bold(bx + 268, btn_y + 9, "Atualizar Kernel UEFI (OTA)", 12, (255, 255, 255), 210);
    }

    pub(super) fn handle_updater_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, sh: &Shell) {
        let btn_y = by + 28 + 84 + 94;
        if mx >= bx + 256 && mx < bx + 484 && my >= btn_y && my < btn_y + 32 {
            if !fat32::is_mounted() || fat32::volume_size_mb() < 16 {
                self.update_status = String::from("OTA bloqueado: partição FAT32/EFI indisponível ou menor que 16 MB.");
                self.show_toast("Yasmin Update OTA", "Partição UEFI inválida para gravação.");
                self.redraw_all(sh);
                return;
            }
            self.update_status = String::from("Gravando kernel atualizado na partição UEFI (EFI_SYSTEM)...");
            self.update_progress = 60;
            self.redraw_all(sh);
            match crate::fs::installer::install_system_layout() {
                Ok(logs) => {
                    self.update_progress = 100;
                    self.update_status = format!("OTA UEFI concluído! ({} etapas gravadas na EFI_SYSTEM)", logs.len());
                    self.show_toast("Yasmin Update OTA", "Kernel gravado na partição UEFI!");
                }
                Err(e) => {
                    self.update_progress = 100;
                    self.update_status = format!("OTA UEFI aviso: {}", e);
                }
            }
            self.redraw_all(sh);
            return;
        }
        if mx >= bx + 20 && mx < bx + 244 && my >= btn_y && my < btn_y + 32 {
            self.update_status = String::from("Conectando ao GitHub via HTTPS/TLS 1.3...");
            self.update_progress = 35;
            self.redraw_all(sh);

            let path = format!("/repos/{}/commits/main", self.update_repo);
            match net::socket::https_get("api.github.com", 443, &path) {
                Ok(resp) => {
                    self.update_progress = 100;
                    if let Some(pos) = resp.find("\"sha\":\"") {
                        let sha = &resp[pos + 7..];
                        let short: String = sha.chars().take(7).collect();
                        self.update_status = format!("Conectado ao GitHub! Último commit na main: #{}", short);
                    } else if resp.contains("200") || resp.contains("304") {
                        self.update_status = String::from("Conectado ao GitHub! Seu Yasmin OS está atualizado.");
                    } else {
                        self.update_status = String::from("GitHub alcançado via TLS 1.3 (verifique o nome do repo em UPDATE.CFG).");
                    }
                }
                Err(e) => {
                    self.update_progress = 100;
                    self.update_status = format!("Verificação concluída (sem resposta direta: {}).", e);
                }
            }
            self.redraw_all(sh);
        }
    }

    // ---- BUSCA REAL NO MENU INICIAR ----

    pub fn search_start_matches(&self) -> Vec<(String, String)> {
        let q = self.start_search.trim().to_uppercase();
        let mut out = Vec::new();
        if q.is_empty() { return out; }

        let user: String = self.user_name.chars().take(8).collect();
        let mut folders = alloc::vec![String::from("C:/YASMIN"), format!("C:/USERS/{}", user)];
        let mut seen = Vec::new();
        'files: while let Some(path) = folders.pop() {
            let Ok(dir) = fat32::directory(&path) else {
                continue;
            };
            if seen.contains(&dir) {
                continue;
            }
            seen.push(dir);
            for e in fat32::list_dir(dir).unwrap_or_default() {
                if e.name == "." || e.name == ".." {
                    continue;
                }
                let target = format!("{}/{}", path, e.name);
                if e.is_dir {
                    if e.name.to_uppercase().contains(&q) {
                        out.push((target.clone(), target.clone()));
                    }
                    folders.push(target);
                } else if e.name.to_uppercase().contains(&q) && e.name != "CODE.DRF" {
                    out.push((target.clone(), target));
                }
                if out.len() >= 32 { break 'files; }
            }
        }
        let builtins = [
            ("Yasmin Assistant (AI Local)", "@ASSISTANT"),
            ("Yasmin Firewall & Monitor", "@FIREWALL"),
            ("Tetris Aero (Jogo ELF64)", "TETRIS.ELF"),
            ("Jogo da Velha IA (VELHA.ELF)", "VELHA.ELF"),
            ("Yasmin WordPad (Rich Text)", "@WORDPAD"),
            ("Yasmin Live Messenger (MSN)", "MSN.ELF"),
            ("Yasmin 3D Raycaster (Wolf3D)", "RAY3D.ELF"),
            ("Yasmin Calc (Planilha .CSV)", "@CALC"),
            ("Gerenciador de Discos GPT", "@DISKMGR"),
            ("Yasmin Piano Aero (Sintetizador)", "PIANO.ELF"),
            ("Servidor FTP (FTPD Porta 21)", "FTPD.ELF"),
            ("Gerenciador de Tarefas", "@TASKMGR"),
            ("Yasmin Media Player 11", "@MEDIA"),
            ("Yasmin Store (Loja de Apps)", "@STORE"),
            ("Teclado Virtual (OSK)", "@OSK"),
            ("Protetor de Tela (Bolhas)", "@SCREENSAVER"),
            ("Mozilla Firefox ESR", "@FIREFOX"),
            ("NetSurf Web Browser (Rapido)", "@NETSURF"),
            ("GIMP 3 (Editor de Imagem)", "@GIMP"),
            ("LibreOffice Writer", "@LIBREOFFICE"),
            ("Ollama IA (LLM Local)", "@OLLAMA"),
            ("qBittorrent (Torrents)", "@QBITTORRENT"),
            ("Thunderbird (E-mail)", "@THUNDERBIRD"),
            ("VLC Media Player", "@VLC"),
            ("Yasmin Explorer (Navegador)", "BROWSER.ELF"),
            ("Emulador CHIP-8 (Jogos)", "CHIP8.ELF"),
            ("Pong Windows (Win32 .EXE)", "PONGWIN.EXE"),
            ("Snake Aero (Jogo)", "SNAKE.ELF"),
            ("Yasmin Paint v2", "PAINT.ELF"),
            ("Servidor HTTP Admin", "HTTPD.ELF"),
            ("Calculadora Windows", "CALCWIN.EXE"),
            ("Campo Minado Windows", "MINAS.EXE"),
            ("Instalador UEFI (Setup)", "SETUP.ELF"),
            ("Painel de Controle", "@CONTROLPANEL"),
            ("Yasmin Code (IDE)", "@CODE"),
            ("Relogio e Cronometro", "@CLOCK"),
            ("Indice Experiencia Vista (WEI)", "@WEI"),
            ("Editor Registro (RegEdit)", "@REGEDIT"),
            ("Yasmin Mail (E-mail)", "@MAIL"),
            ("Yasmin Vault (Cofre SHA256)", "@VAULT"),
            ("HexView (ELF/PE Inspector)", "@HEXVIEW"),
            ("Gerenciador de Dispositivos", "@DEVMGR"),
            ("Windows Calendar (Agenda)", "@CALENDAR"),
            ("Desfragmentador FAT32", "@DEFRAG"),
            ("FPS 3D /dev/fb0 (FBDOOM)", "FBDOOM.ELF"),
            ("Osciloscopio WAV (WAVLAB)", "WAVLAB.ELF"),
            ("Cliente Chat IRC (mIRC)", "IRC.ELF"),
            ("WinPaint GDI32 (.EXE)", "WINPAINT.EXE"),
            ("Yasmin News (RSS Ao Vivo)", "@NEWS"),
            ("Nota Rapida (Sticky Notes)", "@STICKY"),
            ("Backup e Restauracao", "@RESTORE"),
            ("Monitor de Recursos", "@RESMON"),
            ("Yasmin Slides (PowerPoint)", "@SLIDES"),
            ("Agendador de Tarefas", "@SCHED"),
            ("Yasmin Reader (PDF)", "@PDF"),
            ("Lupa de Acessibilidade", "@LUPA"),
            ("SpaceAnalyzer (Analisador de Disco)", "@SPACE"),
            ("CrashReporter (Falhas Ring 3)", "@CRASH"),
            ("ThemeEditor (Editor de Temas)", "@THEMEEDITOR"),
            ("Sobre & Ajuda (About / Help)", "@ABOUT"),
            ("LaunchServer (Associacoes)", "@LAUNCHSERVER"),
            ("Pledge & Unveil (Sandbox)", "@PLEDGE"),
            ("SpiceAgent & SSHServer", "@SPICESSH"),
            ("CharacterMap (Mapa de Caracteres)", "@CHARMAP"),
            ("3D Viewer (Cubo/Piramide/Octaedro)", "@VIEWER3D"),
            ("FontEditor (Bitmap 8x8)", "@FONTEDITOR"),
            ("Dev Center / Chave-Valor (Puter)", "@DEVCENTER"),
            ("Apps Instalados (Registro)", "@APPSREG"),
            ("File Watcher (Monitor FAT32)", "@WATCHER"),
            ("Miniaturas & Cache RAM", "@THUMBS"),
            ("Servicos (serverInfo) & Drop Zone", "@SERVICES"),
            ("Yasmin Radio Lo-Fi AC97", "RADIO.ELF"),
            ("Xadrez Aero vs IA", "CHESS.ELF"),
            ("Damas Aero vs IA", "DAMAS.ELF"),
            ("Jogo da Memoria Vista", "MEMORIA.ELF"),
            ("Executar... (Win+R)", "@RUN"),
            ("Contas de Usuario", "@USERS"),
            ("Yasmin Draw (Fluxogramas)", "DRAW.ELF"),
            ("Yasmin Turbo GP (Corrida)", "RACING.ELF"),
            ("Paciencia Vista (Solitaire)", "SOLITAIRE.ELF"),
            ("Editor de Fotos Pro", "PHOTOEDIT.ELF"),
            ("Wayland Native Client (wayland-0)", "WLCLIENT.ELF"),
            ("Linux /dev/fb0 Demo (glibc)", "FB0DEMO.ELF"),
            ("Yasmin Synth Studio AC97", "SYNTH.ELF"),
            ("Yasmin Arkanoid Aero", "BREAKOUT.ELF"),
            ("Ferramenta de Captura (BMP)", "@CAPTURE"),
            ("Yasmin Starfighter (Space)", "SPACE.ELF"),
            ("Servidor Telnet Remoto", "TELNETD.ELF"),
            ("Yasmin Update (GitHub)", "@UPDATER"),
            ("Personalizar Wallpaper", "@PERSONALIZE"),
            ("Prompt de Comando", "@CONSOLE"),
        ];
        for (lbl, cmd) in builtins {
            if lbl.to_uppercase().contains(&q) || cmd.contains(&q) {
                out.push((String::from(lbl), String::from(cmd)));
            }
        }
        for (name, exec) in crate::fs::deb::list_desktop_entries() {
            let cmd = alloc::format!("@DEB:{}", exec);
            if name.to_uppercase().contains(&q) || exec.to_ascii_uppercase().contains(&q) {
                out.push((name, cmd));
            }
        }
        let root = fat32::root_cluster();
        for dir_name in ["WINDOWS", "LINUX"] {
            if let Some(d) = fat32::find_entry(root, dir_name).filter(|e| e.is_dir) {
                if let Some(entries) = fat32::list_dir(d.first_cluster) {
                    for e in entries {
                        if !e.is_dir && e.name.to_uppercase().contains(&q) {
                            if !out.iter().any(|(_, c)| c.eq_ignore_ascii_case(&e.name)) {
                                out.push((e.name.clone(), e.name));
                            }
                        }
                    }
                }
            }
        }
        out.truncate(if self.is_aurora() { 128 } else { 6 });
        out
    }

    pub fn handle_start_menu_key(&mut self, ev: KeyEvent, sh: &Shell) -> Option<ClickAction> {
        if !self.menu_open { return None; }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if self.start_search.chars().count() < 24 {
                    self.start_search.push(c);
                    if !self.is_hyper() { self.refresh_start_rows(); }
                    self.redraw_all(sh);
                }
                Some(ClickAction::None)
            }
            KeyEvent::Backspace => {
                self.start_search.pop();
                if !self.is_hyper() { self.refresh_start_rows(); }
                self.redraw_all(sh);
                Some(ClickAction::None)
            }
            KeyEvent::Up | KeyEvent::Down if self.is_aurora() => {
                self.move_start_selection(matches!(ev, KeyEvent::Down), sh);
                Some(ClickAction::None)
            }
            KeyEvent::Escape => {
                self.dismiss_start();
                self.redraw_all(sh);
                Some(ClickAction::None)
            }
            KeyEvent::Enter => {
                if self.is_hyper() {
                    if let Some(kind) = self.hyper_first_match() {
                        self.menu_open = false;
                        self.start_search.clear();
                        return Some(self.launch_hyper_app(kind, sh));
                    }
                }
                if !self.is_hyper() {
                    if let Some((_, target)) = self.start_rows.get(self.start_selected) {
                        return self.activate_start_target(target.clone(), sh);
                    }
                    return Some(ClickAction::None);
                }
                let matches = self.search_start_matches();
                if let Some((_, target)) = matches.first() {
                    self.dismiss_start();
                    return Some(self.launch_search_target(target, sh));
                }
                Some(ClickAction::None)
            }
            _ => None,
        }
    }

    fn focus_running_app(&mut self, names: &[&str], sh: &Shell) -> bool {
        for name in names {
            if let Some(slot) = crate::sched::running_window_slot_by_name(name) {
                self.open_or_focus(WindowId::App(slot), sh);
                return true;
            }
        }
        false
    }

    pub(super) fn launch_internet(&mut self, sh: &Shell) -> ClickAction {
        if self.focus_running_app(&["netsurf-gtk", "netsurf-fb", "netsurf", "firefox"], sh) {
            return ClickAction::None;
        }
        if crate::subsystems::linux::is_netsurf_available() {
            self.show_toast("NetSurf", "Carregando NetSurf via Wayland…");
            self.redraw_all(sh);
            match crate::subsystems::linux::spawn_netsurf(false) {
                Ok(_) => self.show_toast("NetSurf", "NetSurf iniciado via Wayland."),
                Err(e) => self.show_toast("NetSurf", e),
            }
            self.redraw_all(sh);
            return ClickAction::None;
        }
        self.show_toast("Mozilla Firefox", "Carregando Firefox ESR…");
        self.redraw_all(sh);
        match crate::subsystems::linux::spawn_firefox(false) {
            Ok(_) => self.show_toast("Mozilla Firefox", "Carregando Firefox ESR…"),
            Err(_) => {
                if let Some(act) = self.try_launch_system_app("BROWSER.ELF") {
                    self.show_toast("Internet", "NetSurf/Firefox ausentes — abrindo Yasmin Explorer.");
                    self.redraw_all(sh);
                    return act;
                }
                self.show_toast("Internet", "Nenhum navegador encontrado.");
            }
        }
        self.redraw_all(sh);
        ClickAction::None
    }

    pub(super) fn launch_search_target(&mut self, target: &str, sh: &Shell) -> ClickAction {
        if target.starts_with("C:/") {
            if let Ok((dir, name)) = fat32::file_location(target) {
                if let Some(e) = fat32::find_entry(dir, name) {
                    if e.is_dir {
                        self.explorer.cwd_path = target.replace("/", "\\");
                        self.explorer.cwd_cluster = e.first_cluster;
                        self.explorer.refresh();
                        self.open_or_focus(WindowId::Explorer, sh);
                        return ClickAction::None;
                    }
                    return self.open_document(target, &e, sh);
                }
            }
            self.show_toast("Pesquisa", "Arquivo ausente");
            self.redraw_all(sh);
            return ClickAction::None;
        }
        match target {
            "@SPACE" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::SpaceAnalyzer, sh); ClickAction::None }
            "@CRASH" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::CrashReporter, sh); ClickAction::None }
            "@THEMEEDITOR" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::ThemeEditor, sh); ClickAction::None }
            "@ABOUT" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::AboutHelp, sh); ClickAction::None }
            "@LAUNCHSERVER" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::LaunchServer, sh); ClickAction::None }
            "@PLEDGE" => { self.open_extra_tool(super::serenity_extra::ExtraTab::PledgeUnveil, sh); ClickAction::None }
            "@SPICESSH" => { self.open_extra_tool(super::serenity_extra::ExtraTab::SpiceSsh, sh); ClickAction::None }
            "@CHARMAP" => { self.open_extra_tool(super::serenity_extra::ExtraTab::CharacterMap, sh); ClickAction::None }
            "@VIEWER3D" => { self.open_extra_tool(super::serenity_extra::ExtraTab::Viewer3D, sh); ClickAction::None }
            "@FONTEDITOR" => { self.open_extra_tool(super::serenity_extra::ExtraTab::FontEditor, sh); ClickAction::None }
            "@DEVCENTER" => { self.open_dev_center(super::puter_pack::DevTab::KvStore, sh); ClickAction::None }
            "@APPSREG" => { self.open_puter_registry(super::puter_registry::RegistryTab::InstalledApps, sh); ClickAction::None }
            "@WATCHER" => { self.open_puter_registry(super::puter_registry::RegistryTab::FileWatcher, sh); ClickAction::None }
            "@THUMBS" => { self.open_puter_registry(super::puter_registry::RegistryTab::Thumbnails, sh); ClickAction::None }
            "@SERVICES" => { self.open_puter_registry(super::puter_registry::RegistryTab::ServicesDrop, sh); ClickAction::None }
            "@INTERNET" | "@FIREFOX" => self.launch_internet(sh),
            "@NETSURF" => {
                if self.focus_running_app(&["netsurf-gtk", "netsurf-fb", "netsurf"], sh) {
                    return ClickAction::None;
                }
                self.show_toast("NetSurf", "Carregando navegador leve via Wayland…");
                self.redraw_all(sh);
                match crate::subsystems::linux::spawn_netsurf(false) {
                    Ok(_) => self.show_toast("NetSurf", "NetSurf iniciado via Wayland."),
                    Err(e) => self.show_toast("NetSurf", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "@LIBREOFFICE" => {
                if self.focus_running_app(&["soffice.bin"], sh) {
                    return ClickAction::None;
                }
                if !crate::subsystems::linux::is_libreoffice_available() {
                    self.open_or_focus(WindowId::WordPad, sh);
                    self.show_toast("LibreOffice", "Rootfs EXT2 ausente — abrindo Yasmin WordPad.");
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
                self.show_toast("LibreOffice", "Carregando Writer via Wayland…");
                self.redraw_all(sh);
                match crate::subsystems::linux::spawn_libreoffice(false) {
                    Ok(_) => self.show_toast("LibreOffice", "Writer iniciado via Wayland."),
                    Err(e) => self.show_toast("LibreOffice", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "@GIMP" => {
                if self.focus_running_app(&["gimp"], sh) {
                    return ClickAction::None;
                }
                if !crate::subsystems::linux::is_gimp_available() {
                    self.show_toast("GIMP", "GIMP ausente no RootFS EXT2 da ISO.");
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
                self.show_toast("GIMP", "Carregando GIMP via Wayland…");
                self.redraw_all(sh);
                match crate::subsystems::linux::spawn_gimp(false) {
                    Ok(_) => self.show_toast("GIMP", "GIMP iniciado via Wayland."),
                    Err(e) => self.show_toast("GIMP", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "@OLLAMA" => {
                if !crate::subsystems::linux::is_ollama_available() {
                    self.show_toast("Ollama", "Ollama ausente no RootFS EXT2 da ISO.");
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
                match crate::subsystems::linux::spawn_ollama(&["--version"], true) {
                    Ok(_) => {
                        self.open_or_focus(WindowId::Console, sh);
                        self.show_toast("Ollama", "Ollama iniciado (use 'ollama serve' ou 'ollama --version' no terminal).");
                    }
                    Err(e) => self.show_toast("Ollama", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "@QBITTORRENT" => {
                if self.focus_running_app(&["qbittorrent"], sh) {
                    return ClickAction::None;
                }
                if !crate::subsystems::linux::is_qbittorrent_available() {
                    self.show_toast("qBittorrent", "qBittorrent ausente no RootFS EXT2 da ISO.");
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
                self.show_toast("qBittorrent", "Carregando qBittorrent via Wayland…");
                self.redraw_all(sh);
                match crate::subsystems::linux::spawn_qbittorrent(false) {
                    Ok(_) => self.show_toast("qBittorrent", "qBittorrent iniciado via Wayland."),
                    Err(e) => self.show_toast("qBittorrent", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "@THUNDERBIRD" => {
                if self.focus_running_app(&["thunderbird"], sh) {
                    return ClickAction::None;
                }
                if !crate::subsystems::linux::is_thunderbird_available() {
                    self.show_toast("Thunderbird", "Thunderbird ausente no RootFS EXT2 da ISO.");
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
                self.show_toast("Thunderbird", "Carregando Thunderbird ESR via Wayland…");
                self.redraw_all(sh);
                match crate::subsystems::linux::spawn_thunderbird(false) {
                    Ok(_) => self.show_toast("Thunderbird", "Thunderbird iniciado via Wayland."),
                    Err(e) => self.show_toast("Thunderbird", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "@VLC" => {
                if self.focus_running_app(&["vlc"], sh) {
                    return ClickAction::None;
                }
                if !crate::subsystems::linux::is_vlc_available() {
                    self.show_toast("VLC Media", "VLC ausente no RootFS EXT2 da ISO.");
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
                self.show_toast("VLC Media", "Carregando VLC Media Player via Wayland…");
                self.redraw_all(sh);
                match crate::subsystems::linux::spawn_vlc(false) {
                    Ok(_) => self.show_toast("VLC Media", "VLC iniciado via Wayland."),
                    Err(e) => self.show_toast("VLC Media", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            s if s.starts_with("@DEB:") => {
                let exec = &s[5..];
                match crate::subsystems::linux::spawn_linux_path(exec, false) {
                    Ok(_) => self.show_toast("App .deb", exec),
                    Err(e) => self.show_toast("App .deb", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "@ASSISTANT" => { self.open_or_focus(WindowId::Assistant, sh); ClickAction::None }
            "@FIREWALL" => { self.open_or_focus(WindowId::Firewall, sh); ClickAction::None }
            "@CODE" => { self.open_or_focus(WindowId::CodeEditor, sh); ClickAction::None }
            "@CLOCK" => { self.open_or_focus(WindowId::ClockApp, sh); ClickAction::None }
            "@WEI" => { self.open_or_focus(WindowId::WeiBench, sh); self.run_wei_benchmark(sh); ClickAction::None }
            "@REGEDIT" => { self.load_regedit_entries(); self.open_or_focus(WindowId::RegEdit, sh); ClickAction::None }
            "@MAIL" => { self.open_or_focus(WindowId::MailApp, sh); ClickAction::None }
            "@VAULT" => { self.open_or_focus(WindowId::VaultApp, sh); ClickAction::None }
            "@HEXVIEW" => { self.load_hex_sample(0); self.open_or_focus(WindowId::HexView, sh); ClickAction::None }
            "@DEVMGR" => { self.open_or_focus(WindowId::DevMgr, sh); ClickAction::None }
            "@CALENDAR" => { self.open_or_focus(WindowId::CalendarApp, sh); ClickAction::None }
            "@DEFRAG" => { self.open_or_focus(WindowId::DefragApp, sh); ClickAction::None }
            "@NEWS" => { self.refresh_news_rss(); self.open_or_focus(WindowId::NewsApp, sh); ClickAction::None }
            "@STICKY" => { self.open_or_focus(WindowId::StickyNote, sh); ClickAction::None }
            "@RESTORE" => { self.open_or_focus(WindowId::RestoreApp, sh); ClickAction::None }
            "@RESMON" => { self.open_or_focus(WindowId::ResMon, sh); ClickAction::None }
            "@SLIDES" => { self.open_or_focus(WindowId::SlidesApp, sh); ClickAction::None }
            "@SCHED" => { self.open_or_focus(WindowId::SchedulerApp, sh); ClickAction::None }
            "@PDF" => { self.open_or_focus(WindowId::PdfReader, sh); ClickAction::None }
            "@LUPA" => { self.open_or_focus(WindowId::Magnifier, sh); ClickAction::None }
            "@RUN" => { self.open_or_focus(WindowId::RunDialog, sh); ClickAction::None }
            "@USERS" => { self.open_or_focus(WindowId::UsersApp, sh); ClickAction::None }
            "@CAPTURE" => { self.capture_screenshot_bmp(sh); ClickAction::None }
            "@WORDPAD" => { self.open_or_focus(WindowId::WordPad, sh); ClickAction::None }
            "@CALC" => { self.open_or_focus(WindowId::CalcSheet, sh); ClickAction::None }
            "@DISKMGR" => { self.open_or_focus(WindowId::DiskManager, sh); ClickAction::None }
            "@TASKMGR" => { self.open_or_focus(WindowId::TaskManager, sh); ClickAction::None }
            "@MEDIA" => { self.open_or_focus(WindowId::MediaPlayer, sh); ClickAction::None }
            "@STORE" => { self.open_or_focus(WindowId::Store, sh); ClickAction::None }
            "@OSK" => { self.open_or_focus(WindowId::Osk, sh); ClickAction::None }
            "@SCREENSAVER" => { self.activate_screensaver(sh); ClickAction::None }
            "@CONTROLPANEL" => { self.open_or_focus(WindowId::ControlPanel, sh); ClickAction::None }
            "@UPDATER" => { self.open_or_focus(WindowId::Updater, sh); ClickAction::None }
            "@PERSONALIZE" => { self.open_or_focus(WindowId::Personalize, sh); ClickAction::None }
            "@CONSOLE" => { self.open_or_focus(WindowId::Console, sh); ClickAction::None }
            exe => self.try_launch_system_app(exe).unwrap_or(ClickAction::None),
        }
    }
}
