//! Aero flyouts for Bluetooth inventory and notification history.
use super::{Desktop, ScreenMode, TrayPopup};
use crate::{
    arch::idt,
    drivers::{
        audio::{self, SystemSound},
        rtc,
        wifi::{BluetoothAction, BluetoothState, Query},
    },
    fs::fat32,
    gui::{gfx,qoi},
    shell::Shell,
};
use alloc::{format, string::String, vec::Vec};

const BLUE: (u8, u8, u8) = (8, 78, 146);
const MUTED: (u8, u8, u8) = (78, 96, 113);
const EDGE: (u8, u8, u8) = (179, 197, 214);
const WHITE: (u8, u8, u8) = (255, 255, 255);
const NOTIF_ROWS: usize = 4;
const BT_ROWS: usize = 5;

#[derive(Clone)]
struct Notice {
    title: String,
    message: String,
    time: rtc::DateTime,
    second: u64,
    count: usize,
}

#[derive(Default)]
pub(super) struct Messages {
    history: Vec<Notice>,
    unread: usize,
    offset: usize,
    pub(super) bt_offset: usize,
    pub(super) bt_selected: Option<[u8; 12]>,
    dirty: bool,
    next_sound: u64,
}

impl Messages {
    pub(super) fn open(&mut self) {
        self.unread = 0;
        self.offset = 0;
    }

    pub(super) fn clear_all(&mut self) {
        self.history.clear();
        self.unread = 0;
        self.offset = 0;
    }

    pub(super) fn remove(&mut self, index: usize) {
        if index < self.history.len() {
            self.history.remove(index);
            self.offset = self.offset.min(self.history.len().saturating_sub(NOTIF_ROWS));
            self.unread = self.unread.min(self.history.len());
        }
    }

    #[allow(dead_code)]
    pub(super) fn remove_recent(&mut self, recent_index: usize) {
        let index = self.history.len().checked_sub(recent_index + 1);
        if let Some(index) = index {
            self.remove(index);
        }
    }

    #[allow(dead_code)]
    pub(super) fn recent_titles(&self, max: usize) -> Vec<(String, String)> {
        self.history
            .iter()
            .rev()
            .take(max)
            .map(|n| (n.title.clone(), n.message.clone()))
            .collect()
    }

    pub(super) fn recent_entries(&self, max: usize) -> Vec<(String, String, u64, usize)> {
        let now = idt::uptime_seconds();
        self.history
            .iter()
            .take(max)
            .map(|n| (n.title.clone(), n.message.clone(), now.saturating_sub(n.second), n.count))
            .collect()
    }

    pub(super) fn unread_count(&self) -> usize {
        self.unread
    }

    pub(super) fn is_dirty(&self) -> bool {
        self.dirty
    }
}

impl Desktop {
    pub fn play_login_sound(&self) {
        if !self.dnd_mode && self.visual.sounds == 0 {
            audio::play_login_sound();
        }
    }

    pub fn system_sound(&mut self, sound: SystemSound) -> u64 {
        if self.dnd_mode || self.visual.sounds==2 || audio::is_muted() || audio::volume()==0
            || self.visual.sounds==1 && !matches!(sound,SystemSound::Warning|SystemSound::Alarm|SystemSound::Notice) {
            return 0;
        }
        let custom = fat32::directory("C:/YASMIN/SOUNDS")
            .ok()
            .and_then(|dir| fat32::find_entry(dir, sound.file()))
            .and_then(|entry| fat32::read_complete(&entry, 512 * 1024).ok());
        audio::play_system_sound(sound, custom.as_deref())
    }

    pub fn play_exit_sound(&mut self) {
        let ticks = self.system_sound(SystemSound::Exit);
        let until = idt::ticks() + ticks;
        while idt::ticks() < until {
            x86_64::instructions::hlt();
        }
    }

    pub(super) fn toggle_quiet(&mut self, sh: &Shell) {
        self.dnd_mode = !self.dnd_mode;
        if self.dnd_mode {
            self.toast = None;
            audio::stop_system_sound();
        }
        self.save_theme_to_disk();
        self.redraw_all(sh);
    }

    pub fn show_toast(&mut self, title: &str, msg: &str) {
        self.notify(title, msg, SystemSound::Notice);
    }

    pub(super) fn notify(&mut self, title: &str, msg: &str, sound: SystemSound) {
        let panel_open = self.tray_popup == Some(TrayPopup::Notifications);
        let panel = &mut self.notifications;
        let now = idt::uptime_seconds();
        let datetime = rtc::read_datetime();
        if let Some(last) = panel.history.first_mut().filter(|n| n.title == title && n.message == msg && now.saturating_sub(n.second) <= 60) {
            last.count = last.count.saturating_add(1);
            last.time = datetime;
            last.second = now;
            if !panel_open { panel.unread = panel.unread.max(1); }
        } else {
            panel.history.insert(0, Notice { title: title.into(), message: msg.into(), time: datetime, second: now, count: 1 });
            if !panel_open { panel.unread = (panel.unread + 1).min(32); }
        }
        panel.history.truncate(32);

        panel.dirty = true;
        if self.dnd_mode
            || self.screen_mode != ScreenMode::Desktop
            || panel_open && sound != SystemSound::Alarm
        {
            return;
        }
        self.toast = Some((title.into(), msg.into(), idt::uptime_seconds() + 5));
        let now = idt::ticks();
        if now >= panel.next_sound {
            panel.next_sound = now + 60;
            self.system_sound(sound);
        }
    }

    pub fn tick_notifications(&mut self, sh: &Shell) {
        let expired = self
            .toast
            .as_ref()
            .is_some_and(|item| idt::uptime_seconds() >= item.2);
        if expired {
            self.toast = None;
        }
        if (core::mem::take(&mut self.notifications.dirty) || expired)
            && self.screen_mode == ScreenMode::Desktop
        {
            self.redraw_all(sh);
        }
    }

    fn bt_rune(&mut self, cx: usize, cy: usize, n: i32, color: (u8, u8, u8)) {
        let (x, y) = (cx as i32, cy as i32);
        for (a, b, c, d) in [
            (0, -n, 0, n),
            (0, -n, n / 2, -n / 2),
            (0, n, n / 2, n / 2),
            (-n / 2, -n / 2, n / 2, n / 2),
            (-n / 2, n / 2, n / 2, -n / 2),
        ] {
            gfx::draw_line_buf(
                self.back_buf,
                self.width,
                self.height,
                x + a,
                y + b,
                x + c,
                y + d,
                color,
                255,
            );
        }
    }

    fn bell(&mut self, x: usize, y: usize, color: (u8, u8, u8)) {
        self.fill_rect(x + 4, y, 4, 1, color);
        self.fill_rect(x + 3, y + 1, 6, 2, color);
        self.fill_rect(x + 2, y + 3, 8, 5, color);
        self.fill_rect(x + 1, y + 8, 10, 1, color);
        self.fill_rect(x + 5, y + 10, 2, 2, color);
    }

    pub(super) fn tray_bluetooth_icon(&mut self, x: usize, y: usize) {
        let state = self.network.radio.bluetooth;
        let ready = matches!(state, BluetoothState::Linux | BluetoothState::Windows);
        if self.tray_popup == Some(TrayPopup::Bluetooth) {
            self.fill_rect_alpha(
                x - 7,
                self.bar_y + 2,
                16,
                self.bar_h - 4,
                (219, 240, 255),
                86,
            );
        }
        let icon=if ready { &self.theme.tray_bluetooth } else { &self.theme.tray_bluetooth_idle };
        qoi::blit_fit(self.back_buf,self.width,self.height,icon,x-8,y-8,16,16);
    }

    pub(super) fn tray_notif_icon(&mut self, x: usize, y: usize) {
        if self.tray_popup == Some(TrayPopup::Notifications) {
            self.fill_rect_alpha(
                x - 9,
                self.bar_y + 2,
                19,
                self.bar_h - 4,
                (219, 240, 255),
                86,
            );
        }
        qoi::blit_fit(self.back_buf,self.width,self.height,&self.theme.tray_notice,x-8,y-8,16,16);
        if self.dnd_mode {
            for i in 0..10 {
                self.fill_rect(x - 5 + i, y - 5 + i, 2, 2, (254, 185, 80));
            }
        } else if self.notifications.unread > 0 {
            self.fill_vgrad(x + 4, y - 7, 5, 5, (205, 250, 255), (51, 153, 238));
        }
    }

    fn messages_header(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        kind: TrayPopup,
        subtitle: &str,
    ) {
        self.tray_glass(x, y, w, h);
        if self.is_aurora() {
            let pal = self.ui_palette();
            self.fill_aurora_round_rect(x + 7, y + 7, w - 14, 52, pal.header, 248, super::aurora::metrics::SURFACE_RADIUS);
            self.fill_aurora_round_rect(x + 7, y + 7, 3, 52, pal.accent, 255, 1);
            if kind == TrayPopup::Bluetooth { self.bt_rune(x + 34, y + 33, 11, pal.accent); }
            else { self.bell(x + 28, y + 27, pal.accent); }
            let title = if kind == TrayPopup::Bluetooth { "Dispositivos Bluetooth" } else { "Central de Notificações" };
            self.draw_text_bold(x + 58, y + 15, title, super::aurora::metrics::FONT_TITLE, pal.text, w - 70);
            self.draw_text_aa(x + 59, y + 37, subtitle, super::aurora::metrics::FONT_CAPTION, pal.text_muted, w - 70);
            return;
        }
        self.fill_vgrad(x + 7, y + 7, w - 14, 26, (118, 86, 198), (74, 44, 148));
        self.fill_vgrad(x + 7, y + 33, w - 14, 26, (54, 32, 112), (82, 48, 156));
        self.fill_rect_alpha(x + 7, y + 7, w - 14, 1, (226, 212, 255), 185);
        self.fill_rect(x + 7, y + 59, w - 14, 1, (54, 32, 108));
        gfx::draw_vista_round_orb(
            self.back_buf,
            self.width,
            self.height,
            (x + 34) as i32,
            (y + 33) as i32,
            16,
            true,
        );
        if kind == TrayPopup::Bluetooth {
            self.bt_rune(x + 34, y + 33, 11, WHITE);
        } else {
            self.bell(x + 28, y + 27, WHITE);
        }
        let title = if kind == TrayPopup::Bluetooth {
            "Dispositivos Bluetooth"
        } else {
            "Central de Notificações"
        };
        self.draw_text_shadow_bold(x + 58, y + 15, title, 15, WHITE, w - 70);
        self.draw_text_aa(x + 59, y + 37, subtitle, 11, (225, 242, 255), w - 70);
    }

    fn messages_button(&mut self, x: usize, y: usize, w: usize, label: &str, enabled: bool) {
        let hovered = enabled && self.cursor_x >= x && self.cursor_x < x + w && self.cursor_y >= y && self.cursor_y < y + 24;
        if self.is_aurora() {
            let pal = self.ui_palette();
            let fill = if !enabled { pal.surface_alt } else if hovered { pal.surface_hover() } else { pal.surface };
            self.fill_aurora_round_rect(x, y, w, 24, fill, 250, super::aurora::metrics::CONTROL_RADIUS);
            let fg = if enabled { pal.text } else { pal.text_muted };
            let len = self.font.measure_width_ex(label, self.scale_px(super::aurora::metrics::FONT_CAPTION as usize) as u16, true).min(w.saturating_sub(8));
            self.draw_text_bold(x + (w - len) / 2, y + 6, label, super::aurora::metrics::FONT_CAPTION, fg, len + 1);
            return;
        }
        gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, x, y, w, 24, false, hovered, self.dark_theme);
        let fg = if !enabled {
            if self.dark_theme { (124, 126, 152) } else { (132, 134, 156) }
        } else if self.dark_theme {
            (226, 216, 255)
        } else {
            (88, 46, 182)
        };
        let len = self.font.measure_width(label, 11).min(w - 8);
        self.draw_text_bold(x + (w - len) / 2, y + 5, label, 11, fg, len + 1);
    }

    fn messages_footer(&mut self, x: usize, y: usize, w: usize, h: usize, rows: usize) {
        let band = y + h - 7 - rows * 32;
        let (sep, top, bot) = if self.is_aurora() {
            let pal = self.ui_palette();
            (pal.border, pal.header, pal.header)
        } else if self.dark_theme {
            ((58, 74, 94), (28, 36, 48), (20, 26, 36))
        } else {
            (EDGE, (250, 253, 255), (224, 238, 250))
        };
        self.fill_rect(x + 7, band, w - 14, 1, sep);
        self.fill_vgrad(x + 7, band + 1, w - 14, rows * 32 - 1, top, bot);
    }

    pub(super) fn draw_bluetooth(&mut self, x: usize, y: usize, w: usize, h: usize) {
        use BluetoothState::*;
        let state = self.network.radio.bluetooth;
        let host = match state {
            Windows => "Dispositivos reconhecidos pelo Windows",
            Linux => "Adaptador Bluetooth do host Linux",
            _ => "Inventário do adaptador do computador",
        };
        self.messages_header(x, y, w, h, TrayPopup::Bluetooth, host);
        let title = match state {
            Windows | Linux => "Dispositivos encontrados",
            Idle | Loading => "Consultando dispositivos…",
            NoAdapter => "Nenhum adaptador Bluetooth encontrado",
            PoweredOff => "Bluetooth desligado no host",
            NoBridge => "Integração Bluetooth indisponível",
            Failed => "Falha ao consultar o adaptador",
        };
        let (hdr_t, hdr_b, txt_fg, mut_fg, sel_bg, row_a, row_b) = if self.dark_theme {
            ((40, 36, 62), (28, 26, 44), (238, 240, 250), (164, 168, 192), (72, 50, 126), (30, 32, 46), (24, 26, 36))
        } else {
            ((246, 242, 255), (232, 224, 252), (24, 26, 38), (84, 86, 108), (228, 216, 255), (248, 246, 252), WHITE)
        };
        self.fill_vgrad(x + 7, y + 60, w - 14, 37, hdr_t, hdr_b);
        self.draw_text_bold(x + 16, y + 70, title, 12, txt_fg, w - 32);
        let rows = &self.network.radio.bluetooth_rows;
        let total = rows.len();
        let selected = self.notifications.bt_selected;
        let live_output = self.network.radio.bluetooth_output;
        let pending = self.network.radio.bluetooth_pending;
        let result = self.network.radio.bluetooth_result;
        let picked = rows.iter().find(|row| Some(row.id) == selected).cloned();
        if matches!(state, Linux | Windows) || state == Loading && total > 0 {
            let offset = self
                .notifications
                .bt_offset
                .min(total.saturating_sub(BT_ROWS));
            let shown: Vec<_> = rows.iter().skip(offset).take(BT_ROWS).cloned().collect();
            if total == 0 {
                self.draw_text_bold(
                    x + 17,
                    y + 124,
                    "Nenhum dispositivo Bluetooth encontrado.",
                    12,
                    txt_fg,
                    w - 34,
                );
                self.draw_text_aa(
                    x + 17,
                    y + 144,
                    "Ative o Bluetooth no host e clique em Atualizar.",
                    11,
                    mut_fg,
                    w - 34,
                );
            }
            for (i, device) in shown.iter().enumerate() {
                let row = y + 100 + i * 34;
                self.fill_rect(
                    x + 8,
                    row,
                    w - 16,
                    33,
                    if Some(device.id) == selected {
                        sel_bg
                    } else if i % 2 == 0 {
                        row_a
                    } else {
                        row_b
                    },
                );
                self.bt_rune(x + 25, row + 16, 7, if self.dark_theme { (132, 194, 255) } else { BLUE });
                self.draw_text_bold(x + 42, row + 3, &device.name, 12, txt_fg, w - 57);
                let status = if Some(device.id) == live_output {
                    "Saída de áudio do Yasmin OS"
                } else if device.connected {
                    "Conectado"
                } else if device.paired {
                    "Pareado"
                } else {
                    "Disponível para parear"
                };
                self.draw_text_aa(x + 42, row + 18, status, 10, mut_fg, w - 57);
            }
            self.panel_pages(x, y, w, 274, offset, total, BT_ROWS);
        } else {
            let detail = match state {
                NoAdapter => "Verifique se o host tem um adaptador Bluetooth.",
                PoweredOff => "Ative o Bluetooth no host e atualize a lista.",
                NoBridge => "Use a integração do QEMU para consultar o host.",
                Failed => "Verifique o Bluetooth no host e tente novamente.",
                _ => "Aguarde a resposta do adaptador do host.",
            };
            self.draw_text_aa(x + 16, y + 115, detail, 12, mut_fg, w - 32);
        }
        let ready = matches!(state, Linux | Windows);
        let feedback = pending.map(|action| action.label()).unwrap_or(result);
        let hint = if feedback.is_empty() && picked.is_none() && ready {
            "Selecione um dispositivo para ver as ações."
        } else {
            feedback
        };
        self.draw_text_aa(x + 16, y + 306, hint, 11, txt_fg, w - 32);
        let output = if let Some(route) = live_output {
            self.network
                .radio
                .bluetooth_rows
                .iter()
                .find(|row| row.id == route)
                .map(|row| format!("Saída do Yasmin OS · {}", row.name))
                .unwrap_or_else(|| String::from("Saída do Yasmin OS · Bluetooth"))
        } else {
            String::from("Saída do Yasmin OS · padrão do host")
        };
        self.draw_text_bold(x + 16, y + 328, &output, 11, BLUE, w - 32);
        self.messages_footer(x, y, w, h, 2);
        let third = (w - 42) / 3;
        let controls = [
            (
                "Parear",
                ready && picked.as_ref().is_some_and(|d| !d.paired),
            ),
            (
                "Conectar",
                ready && picked.as_ref().is_some_and(|d| d.paired && !d.connected),
            ),
            (
                "Usar como saída",
                ready
                    && picked
                        .as_ref()
                        .is_some_and(|d| d.paired && Some(d.id) != live_output),
            ),
            ("Atualizar", state != Loading),
            (
                "Saída padrão",
                ready && (live_output.is_some() || result.starts_with("Saída perdida")),
            ),
            ("Avisos", true),
        ];
        for (i, (name, enabled)) in controls.iter().enumerate() {
            self.messages_button(
                x + 13 + (i % 3) * (third + 8),
                y + h - 67 + (i / 3) * 32,
                third,
                name,
                *enabled,
            );
        }
    }

    fn panel_pages(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        row: usize,
        offset: usize,
        total: usize,
        visible: usize,
    ) {
        if total == 0 {
            return;
        }
        let label = format!(
            "{}–{} de {}",
            offset + 1,
            (offset + visible).min(total),
            total
        );
        let ink = if self.is_aurora() { self.ui_palette().text_muted } else { MUTED };
        self.draw_text_aa(x + 16, y + row + 5, &label, 11, ink, w - 100);
        if total > visible {
            self.messages_button(x + w - 77, y + row, 29, "‹", offset > 0);
            self.messages_button(x + w - 43, y + row, 29, "›", offset + visible < total);
        }
    }

    pub(super) fn draw_notifications(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let count = self.notifications.history.len();
        self.messages_header(
            x,
            y,
            w,
            h,
            TrayPopup::Notifications,
            "Histórico de avisos do sistema",
        );
        let (hdr_t, hdr_b, txt_fg, mut_fg, sep_col, row_a, row_b) = if self.is_aurora() {
            let pal = self.ui_palette();
            (pal.header, pal.surface_alt, pal.text, pal.text_muted, pal.divider(), pal.surface, pal.surface_alt)
        } else if self.dark_theme {
            ((40, 36, 62), (28, 26, 44), (238, 240, 250), (164, 168, 192), (62, 64, 88), (30, 32, 46), (24, 26, 36))
        } else {
            ((248, 244, 255), (232, 224, 252), (24, 26, 38), (84, 86, 108), (204, 206, 222), (248, 246, 252), WHITE)
        };
        self.fill_vgrad(x + 7, y + 60, w - 14, 51, hdr_t, hdr_b);
        let quiet = self.dnd_mode;
        self.draw_text_bold(x + 16, y + 67, "Modo silencioso", 13, txt_fg, w - 102);
        self.draw_text_aa(
            x + 16,
            y + 88,
            "Pausa balões e sons do sistema",
            11,
            mut_fg,
            w - 115,
        );
        self.messages_button(
            x + w - 94,
            y + 73,
            77,
            if quiet { "Ligado" } else { "Desligado" },
            true,
        );
        if quiet {
            self.fill_rect(x + w - 91, y + 76, 3, 18, (70, 169, 72));
        }
        self.fill_rect(x + 7, y + 111, w - 14, 1, sep_col);
        let offset = self
            .notifications
            .offset
            .min(count.saturating_sub(NOTIF_ROWS));
        let records: Vec<_> = self
            .notifications
            .history
            .iter()
            .skip(offset)
            .take(NOTIF_ROWS)
            .cloned()
            .collect();
        if records.is_empty() {
            self.draw_text_bold(
                x + 16,
                y + 142,
                "Nenhuma notificação nesta sessão.",
                12,
                txt_fg,
                w - 32,
            );
            self.draw_text_aa(
                x + 16,
                y + 162,
                "Use 'Testar aviso' abaixo para conferir som e histórico.",
                11,
                mut_fg,
                w - 32,
            );
        }
        for (i, entry) in records.iter().enumerate() {
            let row = y + 118 + i * 43;
            self.fill_rect(
                x + 8,
                row,
                w - 16,
                42,
                if i % 2 == 0 { row_a } else { row_b },
            );
            self.bell(x + 16, row + 9, (71, 128, 181));
            let title = if entry.count > 1 { format!("{}  x{}", entry.title, entry.count) } else { entry.title.clone() };
            self.draw_text_bold(x + 36, row + 4, &title, 12, txt_fg, w - 118);
            let ts = format!("{:02}:{:02}", entry.time.hour, entry.time.minute);
            self.draw_text_aa(x + w - 78, row + 5, &ts, 11, mut_fg, 45);
            self.draw_text_aa(x + 36, row + 23, &entry.message, 11, mut_fg, w - 72);
            let close_x = x + w - 29;
            let close_y = row + 12;
            let hov = self.cursor_x >= close_x && self.cursor_x < close_x + 18 && self.cursor_y >= close_y && self.cursor_y < close_y + 18;
            let close_bg = if self.is_aurora() { self.ui_palette().border } else if self.dark_theme { (62, 64, 88) } else { (204, 206, 222) };
            self.fill_aurora_round_rect(close_x, close_y, 18, 18, if hov { (218, 68, 83) } else { close_bg }, 220, 5);
            self.draw_text_bold(close_x + 5, close_y + 3, "x", 11, if hov { WHITE } else { txt_fg }, 10);
        }
        self.panel_pages(x, y, w, 295, offset, count, NOTIF_ROWS);
        self.messages_footer(x, y, w, h, 2);
        let half = (w - 38) / 2;
        self.messages_button(x + 13, y + h - 67, half, "Limpar histórico", count > 0);
        self.messages_button(x + 25 + half, y + h - 67, half, "Testar aviso", true);
        let third = (w - 42) / 3;
        for (i, name) in ["Bateria", "Bluetooth", "Bloquear"].iter().enumerate() {
            self.messages_button(x + 13 + i * (third + 8), y + h - 35, third, name, true);
        }
    }

    pub(super) fn scroll_messages(&mut self, delta: i8, sh: &Shell) {
        let (offset, count, cap) = if self.tray_popup == Some(TrayPopup::Bluetooth) {
            (
                &mut self.notifications.bt_offset,
                self.network.radio.bluetooth_rows.len(),
                BT_ROWS,
            )
        } else {
            (
                &mut self.notifications.offset,
                self.notifications.history.len(),
                NOTIF_ROWS,
            )
        };
        *offset = offset
            .saturating_add_signed(delta.signum() as isize)
            .min(count.saturating_sub(cap));
        self.redraw_all(sh);
    }

    fn click_bluetooth(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let radio = &mut self.network.radio;
        let ready = matches!(
            radio.bluetooth,
            BluetoothState::Windows | BluetoothState::Linux
        );
        let rows = &radio.bluetooth_rows;
        if (8..w - 8).contains(&x) && (100..100 + BT_ROWS * 34).contains(&y) {
            let offset = self
                .notifications
                .bt_offset
                .min(rows.len().saturating_sub(BT_ROWS));
            self.notifications.bt_selected = rows.get(offset + (y - 100) / 34).map(|row| row.id);
            return;
        }
        let third = (w - 42) / 3;
        let Some(col) = (0..3).find(|i| {
            let start = 13 + i * (third + 8);
            (start..start + third).contains(&x)
        }) else {
            return;
        };
        if (h - 67..h - 43).contains(&y) && ready {
            let picked = rows
                .iter()
                .find(|r| Some(r.id) == self.notifications.bt_selected);
            let Some(device) = picked else {
                return;
            };
            let action = match col {
                0 if !device.paired => BluetoothAction::Pair,
                1 if device.paired && !device.connected => BluetoothAction::Connect,
                2 if device.paired && radio.bluetooth_output != Some(device.id) => {
                    BluetoothAction::Output
                }
                _ => return,
            };
            radio.bluetooth_action(idt::ticks(), action, Some(device.id));
        } else if (h - 35..h - 11).contains(&y) {
            match col {
                0 if radio.bluetooth != BluetoothState::Loading => {
                    radio.request(idt::ticks(), Query::Bluetooth);
                    self.notifications.bt_offset = 0;
                }
                1 if ready => {
                    radio.bluetooth_action(idt::ticks(), BluetoothAction::DefaultOutput, None)
                }
                2 => {
                    self.notifications.open();
                    self.tray_popup = Some(TrayPopup::Notifications);
                }
                _ => {}
            }
        }
    }

    pub(super) fn click_messages(
        &mut self,
        kind: TrayPopup,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        sh: &Shell,
    ) {
        let pages = if kind == TrayPopup::Bluetooth {
            274
        } else {
            295
        };
        if (pages..pages + 24).contains(&y) {
            if (w - 77..w - 48).contains(&x) {
                self.scroll_messages(-1, sh);
                return;
            }
            if (w - 43..w - 14).contains(&x) {
                self.scroll_messages(1, sh);
                return;
            }
        }
        if kind == TrayPopup::Bluetooth {
            self.click_bluetooth(x, y, w, h);
        } else if (60..111).contains(&y) && (7..w - 7).contains(&x) {
            self.toggle_quiet(sh);
            return;
        } else if (118..118 + NOTIF_ROWS * 43).contains(&y) && (w - 29..w - 11).contains(&x)
            && (12..30).contains(&((y - 118) % 43))
        {
            let row_idx = (y - 118) / 43;
            let offset = self.notifications.offset.min(self.notifications.history.len().saturating_sub(NOTIF_ROWS));
            if offset + row_idx == 0 { self.toast = None; }
            self.notifications.remove(offset + row_idx);
            self.redraw_all(sh);
            return;
        } else if (h - 67..h - 43).contains(&y) {
            let half = (w - 38) / 2;
            if (13..13 + half).contains(&x) {
                self.notifications.clear_all();
                self.notifications.open();
                self.toast = None;
            }
            if (25 + half..w - 13).contains(&x) {
                self.show_toast(
                    "Aviso de teste",
                    "O histórico recebe avisos mesmo em modo silencioso.",
                );
                self.system_sound(SystemSound::Notice);
            }
        } else if (h - 35..h - 11).contains(&y) {
            let third = (w - 42) / 3;
            for i in 0..3 {
                let start = 13 + i * (third + 8);
                if !(start..start + third).contains(&x) {
                    continue;
                }
                match i {
                    0 => {
                        self.controls.expanded = false;
                        self.tray_popup = Some(TrayPopup::Battery);
                    }
                    1 => {
                        self.notifications.bt_offset = 0;
                        self.tray_popup = Some(TrayPopup::Bluetooth);
                    }
                    _ => {
                        self.tray_popup = None;
                        self.lock_session(sh);
                        return;
                    }
                }
            }
        }
        self.redraw_all(sh);
    }
}
