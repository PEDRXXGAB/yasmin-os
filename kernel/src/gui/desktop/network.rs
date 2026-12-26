use super::{ClickAction, Desktop, KeyEvent, ScreenMode, TrayPopup};
use crate::{
    arch::idt,
    drivers::wifi::{Query, State, Wifi},
    gui::{gfx, qoi},
    net,
    shell::Shell,
};
use alloc::{format, string::String};

#[derive(Default)]
pub(super) struct Panel {
    pub(super) radio: Wifi,
    popup: Option<TrayPopup>,
    details: bool,
    folded: bool,
    offset: usize,
    selected: Option<String>,
    last_draw: u64,
}

const FIRST: usize = 130;
const ROW: usize = 32;
fn capacity(h: usize) -> usize {
    h.saturating_sub(FIRST + 76) / ROW
}

impl Desktop {
    // COM2 serializes Wi-Fi, power and Bluetooth queries.
    pub fn poll_tray(&mut self, sh: &Shell) {
        let now = idt::ticks();
        let visible = (self.screen_mode == ScreenMode::Desktop).then_some(self.tray_popup).flatten();
        let tray = visible.filter(|p| matches!(p, TrayPopup::Battery | TrayPopup::Network | TrayPopup::Bluetooth));
        let p = &mut self.network;
        let first = p.popup != tray;
        p.popup = tray;
        let changed = p.radio.poll(now);
        let elapsed = now.saturating_sub(p.radio.started);
        let wanted = match tray {
            Some(TrayPopup::Battery) => Some((Query::Power, 1500)),
            Some(TrayPopup::Network) => Some((Query::Wifi, 1500)),
            Some(TrayPopup::Bluetooth) => Some((Query::Bluetooth, u64::MAX)),
            _ => None,
        };
        if first && tray == Some(TrayPopup::Network) {
            p.details = false;
            p.folded = false;
            p.offset = 0;
            p.selected = None;
        }
        if let Some((query, interval)) = wanted {
            if p.radio.state != State::Loading && (first || p.radio.query != query || elapsed >= interval) {
                p.radio.request(now, query);
                self.redraw_all(sh);
                return;
            }
            if changed || first || (query == Query::Wifi && now.saturating_sub(p.last_draw) >= 100) {
                p.last_draw = now;
                self.redraw_all(sh);
            }
        } else if p.radio.state != State::Loading && self.screen_mode == ScreenMode::Desktop
            && (p.radio.state == State::Idle || elapsed >= 6000)
        {
            p.radio.request(now, Query::Power);
        }
    }

    pub(super) fn scroll_network(&mut self, delta: i8, sh: &Shell) {
        let h = self.tray_popup_rect(TrayPopup::Network).3;
        let p = &mut self.network;
        if p.details || p.folded {
            return;
        }
        p.offset = p
            .offset
            .saturating_add_signed(delta.signum() as isize)
            .min(p.radio.rows.len().saturating_sub(capacity(h)));
        self.redraw_all(sh);
    }
    pub fn handle_tray_popup_key(&mut self, key: KeyEvent, sh: &Shell) -> bool {
        if matches!(self.tray_popup, Some(TrayPopup::QuickSettings | TrayPopup::Clock)) {
            if matches!(key, KeyEvent::Escape) {
                self.tray_popup = None;
                self.redraw_all(sh);
            }
            return true;
        }
        if self.av_key(key, sh) {
            return true;
        }
        if matches!(self.tray_popup, Some(TrayPopup::Bluetooth | TrayPopup::Notifications)) {
            match key {
                KeyEvent::Escape => { self.tray_popup=None; self.redraw_all(sh); return true; }
                KeyEvent::Up => { self.scroll_messages(-1,sh); return true; }
                KeyEvent::Down => { self.scroll_messages(1,sh); return true; }
                _ => {}
            }
        }
        if self.tray_popup != Some(TrayPopup::Network) {
            return false;
        }
        match key {
            KeyEvent::Escape if self.network.details => self.network.details = false,
            KeyEvent::Escape => self.tray_popup = None,
            KeyEvent::Up => {
                self.scroll_network(-1, sh);
                return true;
            }
            KeyEvent::Down => {
                self.scroll_network(1, sh);
                return true;
            }
            KeyEvent::Char(_) | KeyEvent::Backspace | KeyEvent::Enter => return true,
            _ => {
                self.tray_popup = None;
                self.redraw_all(sh);
                return false;
            }
        }
        self.redraw_all(sh);
        true
    }
    pub(super) fn click_network(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        sh: &Shell,
    ) -> Option<ClickAction> {
        let p = &mut self.network;
        if y >= h - 45 {
            p.details = !p.details;
        } else if x >= w - 48 && y < 52 {
            p.radio.refresh(idt::ticks());
        } else if p.details {
            if (h - 97..h - 60).contains(&y) {
                if x < w / 2 {
                    let _ = net::dhcp_discover();
                } else {
                    self.tray_popup = None;
                    self.redraw_all(sh);
                    return Some(self.launch_internet(sh));
                }
            }
        } else if (94..FIRST).contains(&y) {
            p.folded = !p.folded;
        } else if !p.folded && y >= FIRST && y < FIRST + capacity(h) * ROW {
            let n = p.radio.rows.len();
            if x >= w - 24 && n > capacity(h) {
                p.offset = ((y - FIRST) * (n - capacity(h) + 1) / (capacity(h) * ROW))
                    .min(n - capacity(h));
            } else {
                p.selected = p
                    .radio
                    .rows
                    .get(p.offset + (y - FIRST) / ROW)
                    .map(|r| r.ssid.clone());
            }
        }
        self.redraw_all(sh);
        Some(ClickAction::None)
    }

    fn bars(&mut self, x: usize, y: usize, signal: u8, small: bool) {
        let step = if small { 3 } else { 5 };
        let on = (signal as usize).div_ceil(20);
        for i in 0..5 {
            let a = 4 + i * if small { 2 } else { 3 };
            let top = y + 16 - a;
            let (edge, bright, base) = if i < on {
                if small {
                    ((21, 62, 66), (255, 255, 255), (175, 223, 239))
                } else {
                    ((55, 128, 80), (167, 239, 171), (37, 160, 74))
                }
            } else {
                ((162, 169, 174), (233, 236, 237), (188, 196, 198))
            };
            self.fill_rect(x + i * step, top, step - 1, a, edge);
            self.fill_vgrad(x + i * step + 1, top + 1, step - 2, a - 2, bright, base);
        }
    }
    pub(super) fn tray_network_icon(&mut self, x: usize, y: usize) {
        if self.tray_popup == Some(TrayPopup::Network) {
            self.fill_rect_alpha(
                x - 1,
                self.bar_y + 2,
                19,
                self.bar_h - 4,
                (218, 243, 255),
                85,
            );
        }
        if let Some(r) = self.network.radio.rows.iter().find(|r| r.connected) {
            self.bars(x + 1, y - 1, r.signal, true);
        } else {
            let up = net::status().is_some_and(|s| s.link_up);
            qoi::blit_fit(self.back_buf,self.width,self.height,&self.theme.tray_network,x,y,17,17);
            if !up {
                for i in 0..7 {
                    self.fill_rect(x + 9 + i, y + 9 + i, 2, 1, (252, 45, 22));
                    self.fill_rect(x + 15 - i, y + 9 + i, 2, 1, (252, 45, 22));
                }
            }
        }
    }
    pub(super) fn draw_network(&mut self, x: usize, y: usize, w: usize, h: usize) {
        if w < 265 || h < 300 {
            return;
        }
        let (ink, blue, gray, line) = if self.dark_theme {
            ((238, 240, 250), (168, 130, 255), (164, 168, 192), (62, 64, 88))
        } else {
            ((24, 26, 38), (104, 56, 212), (84, 86, 108), (204, 206, 222))
        };
        self.tray_glass(x, y, w, h);
        let status = net::status();
        let link = status.as_ref().is_some_and(|s| s.link_up);
        let connected = self
            .network
            .radio
            .rows
            .iter()
            .find(|r| r.connected)
            .cloned();
        let name = connected
            .as_ref()
            .map(|r| r.ssid.as_str())
            .unwrap_or(if link { "Ethernet" } else { "Sem conexão" });
        let nic_name = if crate::drivers::virtio_net::is_active() && crate::drivers::e1000::mac_address().is_none() {
            "VirtIO-Net"
        } else {
            "Ethernet"
        };
        let summary = match status.as_ref() {
            Some(s) if s.link_up && s.dhcp_ok => format!("{}  •  {}", nic_name, net::format_ip(s.ip)),
            Some(s) if s.link_up => format!("{} aguardando endereço IP", nic_name),
            Some(_) => format!("Cabo {} desconectado", nic_name),
            None => format!("{} indisponível", nic_name),
        };
        let details = self.network.details;
        self.draw_text_aa(
            x + 20,
            y + 18,
            if details {
                "Central de Rede e Compartilhamento"
            } else if connected.is_some() {
                "Wi-Fi conectado no computador"
            } else {
                "Conexão atual"
            },
            13,
            ink,
            w - 64,
        );
        let loading = self.network.radio.state == State::Loading;
        let rx = x + w - 34;
        for i in 0..2 {
            let color = if loading {
                (96, 161, 197)
            } else {
                (34, 116, 183)
            };
            let cx = rx + i * 8;
            self.fill_vgrad(cx, y + 21, 3, 11, (127, 198, 232), color);
            for k in 0..5 {
                self.fill_rect(
                    cx + 1 - k,
                    y + if i == 0 { 19 + k } else { 33 - k },
                    2 * k + 1,
                    1,
                    color,
                );
            }
        }
        qoi::blit_fit(
            self.back_buf,
            self.width,
            self.height,
            &self.theme.computer,
            x + 19,
            y + 42,
            41,
            41,
        );
        if connected.is_some() {
            self.bars(x + 43, y + 67, connected.as_ref().unwrap().signal, true);
        }
        self.draw_text_bold(
            x + 72,
            y + 43,
            if details {
                "Ethernet do Yasmin OS"
            } else {
                name
            },
            14,
            ink,
            w - 87,
        );
        self.draw_text_aa(x + 72, y + 65, &summary, 12, gray, w - 85);
        self.fill_rect(x + 8, y + 93, w - 16, 1, line);
        if details {
            if let Some(s) = status {
                let info = [
                    ("Endereço IPv4", net::format_ip(s.ip)),
                    ("Máscara de rede", net::format_ip(s.mask)),
                    ("Gateway", net::format_ip(s.gateway)),
                    ("Servidor DNS", net::format_ip(s.dns)),
                    ("IPv6 (SLAAC)", if s.ipv6_ok { net::format_ipv6(s.ipv6) } else { "Aguardando anúncio do roteador".into() }),
                    ("Rota IPv6", net::format_ipv6(s.ipv6_gateway)),
                    ("DNS IPv6", net::format_ipv6(s.ipv6_dns)),
                    (
                        "DHCP",
                        if s.dhcp_ok {
                            "Configurado".into()
                        } else {
                            "Sem concessão".into()
                        },
                    ),
                    (
                        "Pacotes RX / TX",
                        format!("{} / {}", s.rx_packets, s.tx_packets),
                    ),
                ];
                for (i, (k, v)) in info.iter().enumerate() {
                    let sy = y + 110 + i * 27;
                    if sy + 17 >= y + h - 104 {
                        break;
                    }
                    self.draw_text_aa(x + 21, sy, k, 12, gray, 123);
                    self.draw_text_aa(x + 146, sy, v, 12, ink, w - 160);
                }
            } else {
                self.draw_text_aa(
                    x + 20,
                    y + 126,
                    "Nenhum adaptador Ethernet ativo.",
                    12,
                    gray,
                    w - 40,
                );
            }
            for (i, t) in ["Renovar DHCP", "Abrir navegador"].iter().enumerate() {
                let bx = x + 18 + i * (w / 2 - 12);
                let by = y + h - 96;
                let bw = w / 2 - 24;
                let hov = self.cursor_x >= bx && self.cursor_x < bx + bw && self.cursor_y >= by && self.cursor_y < by + 30;
                gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, bx, by, bw, 30, i == 1, hov, self.dark_theme);
                self.draw_text_bold(bx + 15, by + 7, t, 12, ink, bw.saturating_sub(20));
            }
        } else {
            self.draw_text_aa(x + 20, y + 105, "Conexão de rede sem fio", 13, gray, w - 74);
            for k in 0usize..9 {
                let d = k.abs_diff(4);
                self.fill_rect(
                    x + w - 34 + k,
                    y + 110 + if self.network.folded { 4 - d } else { d },
                    1,
                    2,
                    blue,
                );
            }
            if !self.network.folded {
                let n = self.network.radio.rows.len();
                let cap = capacity(h);
                let max = n.saturating_sub(cap);
                let offset = self.network.offset.min(max);
                self.network.offset = offset;
                let end = x + w - if max > 0 { 32 } else { 19 };
                if n == 0 {
                    let (text, sub) = match self.network.radio.state {
                        State::Idle | State::Loading => ("Procurando redes…", "Aguarde a resposta do adaptador."),
                        State::Unavailable => ("Sem acesso ao Wi-Fi do computador.", "Use a conexão Ethernet ou verifique a ponte."),
                        State::Failed => ("Não foi possível consultar o Wi-Fi.", "Tente atualizar a lista de redes."),
                        State::Ready => ("Nenhuma rede Wi-Fi visível.", "Aproxime-se do roteador ou atualize."),
                    };
                    self.draw_text_bold(x + 20, y + FIRST + 8, text, 12, ink, w - 42);
                    self.draw_text_aa(x + 20, y + FIRST + 26, sub, 11, gray, w - 42);
                }
                for i in 0..cap.min(n - offset) {
                    let row = self.network.radio.rows[offset + i].clone();
                    let ry = y + FIRST + i * ROW;
                    let selected = self.network.selected.as_ref() == Some(&row.ssid);
                    if selected {
                        gfx::draw_vista_selection_pill(
                            self.back_buf,
                            self.width,
                            self.height,
                            x + 12,
                            ry,
                            end - x - 7,
                            ROW - 1,
                            true,
                        );
                    }
                    let right = if selected {
                        format!("{}%", row.signal)
                    } else if row.connected {
                        "Conectado".into()
                    } else {
                        String::new()
                    };
                    let tw = self.font.measure_width_ex(&right, 12, true);
                    let avail = (end - x).saturating_sub(60 + tw);
                    let mut label = row.ssid;
                    if self.font.measure_width(&label, 13) > avail {
                        while !label.is_empty() && self.font.measure_width(&label, 13) + 14 > avail
                        {
                            label.pop();
                        }
                        label.push_str("...");
                    }
                    self.draw_text_aa(x + 21, ry + 8, &label, 13, blue, avail);
                    self.draw_text_bold(end - tw - 32, ry + 9, &right, 12, ink, tw + 3);
                    self.bars(end - 24, ry + 7, row.signal, false);
                }
                if max > 0 {
                    let track = cap * ROW;
                    let th = (track * cap / n).max(19);
                    self.fill_rect(x + w - 22, y + FIRST, 12, track, (234, 240, 245));
                    self.fill_vgrad(
                        x + w - 21,
                        y + FIRST + (track - th) * offset / max,
                        10,
                        th,
                        (183, 211, 234),
                        (103, 155, 192),
                    );
                }
            }
            let note = match self.network.radio.state {
                State::Unavailable => "Inicie pelo scripts/run.sh para usar a ponte.",
                State::Failed => "Verifique o Wi-Fi e as permissões no host.",
                State::Loading | State::Idle => "Atualizando a lista de redes...",
                _ => "Para trocar de rede, use o Wi-Fi do computador.",
            };
            self.draw_text_aa(x + 19, y + h - 67, note, 11, gray, w - 36);
        }
        self.fill_rect(x + 7, y + h - 45, w - 14, 1, line);
        self.fill_vgrad(
            x + 7,
            y + h - 44,
            w - 14,
            37,
            (249, 252, 255),
            (229, 240, 250),
        );
        let link = if details {
            "Voltar às redes disponíveis"
        } else {
            "Abrir a Central de Rede e Compartilhamento"
        };
        let tw = self.font.measure_width(link, 12);
        self.draw_text_aa(
            x + (w.saturating_sub(tw)) / 2,
            y + h - 33,
            link,
            12,
            blue,
            w - 16,
        );
    }
}
