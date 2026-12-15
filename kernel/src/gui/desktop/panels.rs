use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use super::{ClickAction, Desktop, ScreenMode, WindowId};
use crate::arch::idt;
use crate::drivers::{audio, e1000, keyboard::{self, KeyEvent}, pci, rtc};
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
}

const WIFI_LIST: [&str; 3] = ["Yasmin-WiFi-5G (WPA2)", "Rede_Casa_Fibra (WPA2)", "Celular_Hotspot (WPA2)"];
const BT_DEVICES: [&str; 3] = ["Fone Aero Bluetooth", "Mouse Sem Fio BT 5.0", "Caixa de Som Yasmin"];

impl Desktop {
    // ---- POPUPS INTERATIVOS DA BANDEJA (BATERIA, REDE/WIFI, BLUETOOTH, AUDIO, NOTIFICACOES, RELOGIO) ----

    fn tray_popup_rect(&self, kind: TrayPopup) -> (usize, usize, usize, usize) {
        let (w, h) = match kind {
            TrayPopup::Audio => (244usize, 214usize),
            TrayPopup::Network => (304usize, 326usize),
            TrayPopup::Clock => (256usize, 186usize),
            TrayPopup::Battery => (286usize, 244usize),
            TrayPopup::Bluetooth => (284usize, 256usize),
            TrayPopup::Notifications => (304usize, 330usize),
        };
        let x = self.width.saturating_sub(w + 8);
        let y = self.bar_y.saturating_sub(h + 4);
        (x, y, w, h)
    }

    pub(super) fn draw_tray_popup(&mut self) {
        let Some(kind) = self.tray_popup else { return; };
        let (px, py, pw, ph) = self.tray_popup_rect(kind);
        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, px as i32, py as i32, pw as i32, ph as i32, self.bar_y, true);
        self.blur_rect(px, py, pw, ph, 6);
        self.fill_rect_alpha(px, py, pw, ph, (18, 30, 46), 226);
        self.fill_rect_alpha(px, py, pw, 1, (214, 238, 255), 185);
        self.fill_rect_alpha(px, py + ph - 1, pw, 1, (10, 18, 28), 230);

        match kind {
            TrayPopup::Audio => {
                self.draw_text_shadow_bold(px + 14, py + 12, "Mixer de Áudio - Yasmin OS", 12, (242, 250, 255), pw - 28);
                self.draw_text_aa(px + 14, py + 30, audio::device_name(), 11, (168, 212, 242), pw - 28);

                let vol = audio::volume();
                let muted = audio::is_muted();
                let mic_m = audio::is_mic_muted();

                let mut vs = StackStr::<24>::new();
                let _ = write!(vs, "Volume: {}%{}", vol, if muted { " (Mudo)" } else { "" });
                self.draw_text_bold(px + 14, py + 54, vs.as_str(), 12, (236, 248, 255), pw - 28);

                // Slider clicavel de volume (px+14 .. px+pw-14, py+76, h=14)
                let sw = pw - 28;
                self.fill_rect(px + 14, py + 76, sw, 14, (44, 68, 92));
                self.fill_rect(px + 15, py + 77, sw - 2, 12, (14, 24, 36));
                let fill = ((vol as usize) * (sw - 2)) / 100;
                let (ct, cb) = if muted { ((136, 146, 156), (92, 100, 110)) } else { ((96, 206, 252), (32, 126, 204)) };
                if fill > 0 {
                    self.fill_vgrad(px + 15, py + 77, fill, 12, ct, cb);
                }

                // Botao Mutar Alto-Falante
                let b1_y = py + 104;
                self.fill_rect(px + 14, b1_y, sw, 26, if muted { (196, 68, 62) } else { (48, 92, 134) });
                self.draw_text_shadow_bold(px + 24, b1_y + 6, if muted { "Alto-Falante: MUTADO (Ativar)" } else { "Mutar Alto-Falante" }, 11, (255, 255, 255), sw - 16);

                // Botao Mutar Microfone / Entrada
                let b2_y = py + 136;
                self.fill_rect(px + 14, b2_y, sw, 26, if mic_m { (196, 68, 62) } else { (42, 112, 86) });
                self.draw_text_shadow_bold(px + 24, b2_y + 6, if mic_m { "Microfone (Entrada): MUTADO" } else { "Microfone (Entrada): ATIVO" }, 11, (255, 255, 255), sw - 16);

                // Botao Testar Som
                let b3_y = py + 170;
                self.fill_rect(px + 14, b3_y, sw, 28, (36, 114, 186));
                self.draw_text_shadow_bold(px + 72, b3_y + 7, "Testar Som", 12, (255, 255, 255), sw - 16);
            }
            TrayPopup::Network => {
                self.draw_text_shadow_bold(px + 14, py + 12, "Central de Rede, Wi-Fi e Hotspot", 12, (242, 250, 255), pw - 28);
                let link_up = e1000::is_link_up();
                let st = if link_up { "Cabo Ethernet: Conectado (1 Gbps)" } else { "Cabo Ethernet: Desconectado" };
                self.draw_text_bold(px + 14, py + 32, st, 11, if link_up { (138, 246, 176) } else { (255, 148, 138) }, pw - 28);

                let ip_s = if let Some(cfg) = net::status() {
                    format!("IPv4: {}.{}.{}.{}  |  GW: {}.{}.{}.{}", cfg.ip[0], cfg.ip[1], cfg.ip[2], cfg.ip[3], cfg.gateway[0], cfg.gateway[1], cfg.gateway[2], cfg.gateway[3])
                } else {
                    String::from("IPv4: Sem IP (clique em Renovar DHCP)")
                };
                self.draw_text_aa(px + 14, py + 50, &ip_s, 11, (206, 228, 246), pw - 28);

                self.fill_rect_alpha(px + 14, py + 70, pw - 28, 1, (148, 184, 212), 110);
                let has_wifi = pci::devices_snapshot().iter().any(|d| d.class_code == 0x02 && d.subclass == 0x80);
                let w_hdr = if has_wifi { "Redes Wi-Fi (Adaptador 802.11 PCI):" } else { "Redes Wi-Fi (Selecione e digite a senha):" };
                self.draw_text_bold(px + 14, py + 76, w_hdr, 11, (220, 238, 252), pw - 28);

                let sw = pw - 28;
                for (i, ssid) in WIFI_LIST.iter().enumerate() {
                    let wy = py + 96 + i * 28;
                    let sel = self.wifi_selected == i;
                    let is_conn = self.wifi_connected.as_deref() == Some(*ssid);
                    self.fill_rect(px + 14, wy, sw, 24, if sel { (42, 102, 162) } else { (28, 46, 68) });
                    let lbl = if is_conn { format!("{} [Conectado]", ssid) } else { String::from(*ssid) };
                    self.draw_text_aa(px + 22, wy + 5, &lbl, 11, (242, 250, 255), sw - 16);
                }

                // Campo de senha Wi-Fi + Botao Conectar
                let pass_y = py + 186;
                self.fill_rect(px + 14, pass_y, sw - 92, 26, (245, 250, 255));
                let mut stars = String::new();
                for _ in 0..self.wifi_pass.len().min(18) { stars.push('*'); }
                if stars.is_empty() {
                    self.draw_text_aa(px + 20, pass_y + 6, "Digite a senha Wi-Fi...", 11, (116, 134, 152), sw - 102);
                } else {
                    self.draw_text_bold(px + 20, pass_y + 6, &stars, 12, (20, 42, 68), sw - 102);
                }
                self.fill_rect(px + 14 + sw - 86, pass_y, 86, 26, (36, 124, 198));
                self.draw_text_shadow_bold(px + 24 + sw - 86, pass_y + 6, "Conectar", 11, (255, 255, 255), 74);

                // Botao Hotspot Movel
                let hs_y = py + 220;
                self.fill_rect(px + 14, hs_y, sw, 26, if self.hotspot_on { (42, 146, 86) } else { (48, 72, 98) });
                let hs_lbl = if self.hotspot_on { "Hotspot Móvel: LIGADO (Yasmin-AP)" } else { "Hotspot Móvel: Desligado (Ativar)" };
                self.draw_text_shadow_bold(px + 26, hs_y + 6, hs_lbl, 11, (255, 255, 255), sw - 16);

                // Botoes inferiores: Renovar DHCP & Abrir Navegador
                let b1_y = py + 254;
                self.fill_rect(px + 14, b1_y, sw / 2 - 4, 26, (36, 114, 186));
                self.draw_text_shadow_bold(px + 24, b1_y + 6, "Renovar DHCP", 11, (255, 255, 255), sw / 2 - 12);
                self.fill_rect(px + 18 + sw / 2, b1_y, sw / 2 - 4, 26, (42, 118, 86));
                self.draw_text_shadow_bold(px + 28 + sw / 2, b1_y + 6, "Abrir Navegador", 11, (255, 255, 255), sw / 2 - 12);
            }
            TrayPopup::Battery => {
                self.draw_text_shadow_bold(px + 14, py + 12, "Energia e Bateria (ACPI)", 12, (242, 250, 255), pw - 28);
                let pct = match self.power_mode { 0 => 98, 2 => 94, _ => 100 };
                let st = format!("Carga: {}%  •  Conectado na tomada (AC)", pct);
                self.draw_text_bold(px + 14, py + 34, &st, 11, (132, 246, 168), pw - 28);
                // Barra de carga grande
                let sw = pw - 28;
                self.fill_rect(px + 14, py + 56, sw, 16, (48, 74, 98));
                self.fill_rect(px + 15, py + 57, sw - 2, 14, (14, 24, 36));
                let fill = (pct * (sw - 2)) / 100;
                self.fill_vgrad(px + 15, py + 57, fill, 14, (92, 238, 142), (34, 166, 82));

                self.draw_text_bold(px + 14, py + 84, "Plano de Energia (Limite de Consumo):", 11, (214, 234, 252), sw);
                let modes = [
                    ("Economia de Energia", "Limita CPU e animações p/ durar mais"),
                    ("Uso Moderado (Equilibrado)", "Equilíbrio entre bateria e fluidez"),
                    ("Alto Desempenho", "Máxima velocidade CPU/Aero"),
                ];
                for (i, (m, desc)) in modes.iter().enumerate() {
                    let my_b = py + 106 + i * 42;
                    let sel = self.power_mode as usize == i;
                    self.fill_rect(px + 14, my_b, sw, 36, if sel { (38, 114, 186) } else { (28, 46, 68) });
                    self.draw_text_shadow_bold(px + 22, my_b + 4, m, 11, (255, 255, 255), sw - 16);
                    self.draw_text_aa(px + 22, my_b + 19, desc, 10, (200, 224, 246), sw - 16);
                }
            }
            TrayPopup::Bluetooth => {
                self.draw_text_shadow_bold(px + 14, py + 12, "Bluetooth e Dispositivos", 12, (242, 250, 255), pw - 28);
                let sw = pw - 28;
                self.fill_rect(px + 14, py + 36, sw, 28, if self.bt_enabled { (36, 118, 198) } else { (72, 86, 102) });
                self.draw_text_shadow_bold(px + 24, py + 43, if self.bt_enabled { "Bluetooth: LIGADO (Clique p/ Desligar)" } else { "Bluetooth: DESLIGADO (Ativar)" }, 11, (255, 255, 255), sw - 16);

                self.draw_text_bold(px + 14, py + 74, "Dispositivos Disponíveis:", 11, (210, 232, 250), sw);
                for (i, dev) in BT_DEVICES.iter().enumerate() {
                    let dy = py + 96 + i * 38;
                    let conn = self.bt_connected.as_deref() == Some(*dev);
                    self.fill_rect(px + 14, dy, sw, 32, if conn { (36, 128, 86) } else { (28, 46, 68) });
                    let lbl = if conn { format!("{}  [Conectado]", dev) } else { String::from(*dev) };
                    self.draw_text_aa(px + 22, dy + 8, &lbl, 11, (242, 250, 255), sw - 16);
                }
                self.fill_rect(px + 14, py + 214, sw, 26, (44, 84, 124));
                self.draw_text_shadow_bold(px + 48, py + 220, "Procurar Dispositivos BT", 11, (255, 255, 255), sw - 16);
            }
            TrayPopup::Notifications => {
                self.draw_text_shadow_bold(px + 14, py + 12, "Central de Notificações", 12, (242, 250, 255), pw - 28);
                let sw = pw - 28;
                if self.notif_history.is_empty() {
                    self.draw_text_aa(px + 16, py + 56, "Nenhuma notificação nova no momento.", 11, (176, 204, 228), sw);
                } else {
                    let hist = self.notif_history.clone();
                    for (i, (t, m)) in hist.iter().take(4).enumerate() {
                        let ny = py + 38 + i * 54;
                        self.fill_rect(px + 14, ny, sw, 48, (28, 46, 68));
                        self.draw_text_bold(px + 22, ny + 6, t, 11, (238, 248, 255), sw - 16);
                        self.draw_text_aa(px + 22, ny + 24, m, 10, (186, 214, 240), sw - 16);
                    }
                }
                let by_cl = py + ph - 66;
                self.fill_rect(px + 14, by_cl, sw, 24, (54, 82, 112));
                self.draw_text_shadow_bold(px + 78, by_cl + 5, "Limpar Notificações", 11, (255, 255, 255), sw - 16);

                let qy = py + ph - 34;
                let qw = (sw - 8) / 3;
                self.fill_rect(px + 14, qy, qw, 24, (36, 106, 174));
                self.draw_text_shadow(px + 22, qy + 5, "Bateria", 10, (255, 255, 255), qw);
                self.fill_rect(px + 18 + qw, qy, qw, 24, (36, 106, 174));
                self.draw_text_shadow(px + 24 + qw, qy + 5, "Bluetooth", 10, (255, 255, 255), qw);
                self.fill_rect(px + 22 + qw * 2, qy, qw, 24, (158, 56, 52));
                self.draw_text_shadow(px + 28 + qw * 2, qy + 5, "Bloquear", 10, (255, 255, 255), qw);
            }
            TrayPopup::Clock => {
                let dt = rtc::read_datetime();
                let mut ts = StackStr::<16>::new();
                let _ = write!(ts, "{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second);
                self.draw_text_shadow_bold(px + 34, py + 18, ts.as_str(), 30, (255, 255, 255), pw - 40);

                let mut ds = StackStr::<40>::new();
                let _ = write!(ds, "{}, {:02} {} {}", rtc::weekday_pt(dt.year, dt.month, dt.day), dt.day, rtc::month_short(dt.month), dt.year);
                self.draw_text_aa(px + 20, py + 62, ds.as_str(), 12, (206, 230, 248), pw - 28);

                let up = idt::uptime_seconds();
                let mut us = StackStr::<40>::new();
                let _ = write!(us, "Ligado há: {} min {} s", up / 60, up % 60);
                self.draw_text_aa(px + 20, py + 88, us.as_str(), 11, (168, 212, 242), pw - 28);
                self.fill_rect_alpha(px + 14, py + 110, pw - 28, 1, (148, 184, 212), 110);
                let note = self.agenda_note.clone();
                self.draw_text_bold(px + 16, py + 118, &note, 11, (255, 234, 156), pw - 32);
                self.fill_rect(px + 16, py + 144, pw - 32, 26, (38, 104, 168));
                self.draw_text_shadow_bold(px + 28, py + 150, "Alternar & Salvar Lembrete", 11, (255, 255, 255), pw - 44);
            }
        }
    }

    pub(super) fn handle_tray_popup_click(&mut self, mx: usize, my: usize, sh: &Shell) -> Option<ClickAction> {
        let kind = self.tray_popup?;
        let (px, py, pw, ph) = self.tray_popup_rect(kind);
        if mx < px || mx >= px + pw || my < py || my >= py + ph {
            self.tray_popup = None;
            self.redraw_all(sh);
            return None;
        }
        let sw = pw - 28;
        match kind {
            TrayPopup::Audio => {
                if mx >= px + 14 && mx < px + 14 + sw && my >= py + 72 && my < py + 94 {
                    let pct = (((mx - (px + 14)) * 100) / sw.max(1)).min(100) as u8;
                    audio::set_volume(pct);self.save_theme_to_disk();
                    self.redraw_all(sh);
                } else if my >= py + 104 && my < py + 130 {
                    audio::toggle_mute();
                    self.redraw_all(sh);
                } else if my >= py + 136 && my < py + 162 {
                    audio::toggle_mic_mute();
                    self.redraw_all(sh);
                } else if my >= py + 170 && my < py + 198 {
                    audio::play_startup_chime();
                }
            }
            TrayPopup::Network => {
                if my >= py + 96 && my < py + 180 {
                    let idx = (my - (py + 96)) / 28;
                    if idx < WIFI_LIST.len() {
                        self.wifi_selected = idx;
                        self.redraw_all(sh);
                    }
                } else if my >= py + 186 && my < py + 212 && mx >= px + 14 + sw - 86 {
                    let ssid = WIFI_LIST[self.wifi_selected.min(WIFI_LIST.len() - 1)];
                    self.wifi_connected = Some(String::from(ssid));
                    self.show_toast("Wi-Fi Conectado", &format!("Conectado a {}", ssid));
                    self.redraw_all(sh);
                } else if my >= py + 220 && my < py + 246 {
                    self.hotspot_on = !self.hotspot_on;
                    self.show_toast("Hotspot Móvel", if self.hotspot_on { "Hotspot 'Yasmin-AP' ativado!" } else { "Hotspot desativado." });
                    self.redraw_all(sh);
                } else if my >= py + 254 && my < py + 280 {
                    if mx < px + 14 + sw / 2 {
                        let _ = net::dhcp_discover();
                        self.redraw_all(sh);
                    } else {
                        self.tray_popup = None;
                        self.redraw_all(sh);
                        return self.try_launch_system_app("BROWSER.ELF");
                    }
                }
            }
            TrayPopup::Battery => {
                for i in 0..3 {
                    let my_b = py + 106 + i * 42;
                    if my >= my_b && my < my_b + 36 {
                        self.power_mode = i as u8;
                        let lbl = match i { 0 => "Economia de Energia", 2 => "Alto Desempenho", _ => "Uso Moderado" };
                        self.show_toast("Plano de Energia", &format!("Modo alterado para: {}", lbl));
                        self.redraw_all(sh);
                        break;
                    }
                }
            }
            TrayPopup::Bluetooth => {
                if my >= py + 36 && my < py + 64 {
                    self.bt_enabled = !self.bt_enabled;
                    if !self.bt_enabled { self.bt_connected = None; }
                    self.redraw_all(sh);
                } else if my >= py + 96 && my < py + 210 && self.bt_enabled {
                    let idx = (my - (py + 96)) / 38;
                    if idx < BT_DEVICES.len() {
                        let dev = BT_DEVICES[idx];
                        if self.bt_connected.as_deref() == Some(dev) {
                            self.bt_connected = None;
                            self.show_toast("Bluetooth", &format!("{} desconectado.", dev));
                        } else {
                            self.bt_connected = Some(String::from(dev));
                            self.show_toast("Bluetooth Conectado", &format!("Pareado com {}", dev));
                        }
                        self.redraw_all(sh);
                    }
                } else if my >= py + 214 && my < py + 240 {
                    self.show_toast("Bluetooth", "Busca concluída: 3 dispositivos encontrados.");
                    self.redraw_all(sh);
                }
            }
            TrayPopup::Notifications => {
                let by_cl = py + ph - 66;
                let qy = py + ph - 34;
                let qw = (sw - 8) / 3;
                if my >= by_cl && my < by_cl + 24 {
                    self.notif_history.clear();
                    self.redraw_all(sh);
                } else if my >= qy && my < qy + 24 {
                    if mx < px + 14 + qw {
                        self.tray_popup = Some(TrayPopup::Battery);
                        self.redraw_all(sh);
                    } else if mx < px + 18 + qw * 2 {
                        self.tray_popup = Some(TrayPopup::Bluetooth);
                        self.redraw_all(sh);
                    } else {
                        self.tray_popup = None;
                        self.lock_session(sh);
                    }
                }
            }
            TrayPopup::Clock => {
                if my >= py + 140 && my < py + 174 {
                    self.cycle_agenda_note();
                    self.redraw_all(sh);
                } else {
                    self.tray_popup = None;
                    self.redraw_all(sh);
                }
            }
        }
        Some(ClickAction::None)
    }

    pub fn handle_tray_popup_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        if self.tray_popup != Some(TrayPopup::Network) { return false; }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if self.wifi_pass.len() < 24 {
                    self.wifi_pass.push(c);
                    self.redraw_all(sh);
                }
                true
            }
            KeyEvent::Backspace => {
                self.wifi_pass.pop();
                self.redraw_all(sh);
                true
            }
            KeyEvent::Enter => {
                let ssid = WIFI_LIST[self.wifi_selected.min(WIFI_LIST.len() - 1)];
                self.wifi_connected = Some(String::from(ssid));
                self.show_toast("Wi-Fi Conectado", &format!("Conectado a {}", ssid));
                self.redraw_all(sh);
                true
            }
            _ => false,
        }
    }

    pub(super) fn handle_tray_icon_click(&mut self, mx: usize, sh: &Shell) -> bool {
        let tray_w = Self::TRAY_W;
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
        } else {
            TrayPopup::Clock
        };
        self.tray_popup = if self.tray_popup == Some(target) { None } else { Some(target) };
        self.menu_open = false;
        self.context_menu = None;
        self.redraw_all(sh);
        true
    }

    // ---- PAINEL DE CONTROLE ESTILO WINDOWS VISTA ----

    pub(super) fn draw_control_panel_content(&mut self, bx: usize, by: usize, bw: usize, _bh: usize) {
        self.draw_vista_command_bar(bx, by, bw, "Painel de Controle   •   Configurações do Yasmin OS");
        let cy = by + 36;
        self.draw_text_bold(bx + 18, cy, "Ajustar as configurações do computador", 15, (20, 74, 134), bw - 36);

        let items = [
            ("Yasmin Store (Apps & Jogos)", "Instalar Snake, Paint v2, Minas, HTTPD"),
            ("Aparência, Vidro & Bolhas", "Trocar wallpaper, cor Aero e telas"),
            ("Yasmin Update (GitHub)", "Verificar atualizações via TLS 1.3"),
            ("Teclado Virtual (OSK)", "Abrir teclado clicável na tela"),
            ("Áudio, Rede & Wi-Fi", "Volume, microfone e DHCP/Ethernet"),
            ("Protetor de Tela (Bolhas)", "Iniciar Bolhas Aero imediatamente"),
        ];
        let cw = (bw.saturating_sub(48)) / 2;
        for (i, (t, sub)) in items.iter().enumerate() {
            let px = bx + 18 + (i % 2) * (cw + 12);
            let py = cy + 34 + (i / 2) * 76;
            self.fill_rect(px, py, cw, 64, (204, 220, 236));
            self.fill_vgrad(px + 1, py + 1, cw - 2, 62, (252, 254, 255), (236, 246, 254));
            self.draw_text_bold(px + 14, py + 14, t, 13, (18, 72, 126), cw - 24);
            self.draw_text_aa(px + 14, py + 36, sub, 11, (76, 102, 124), cw - 24);
        }
    }

    pub(super) fn handle_control_panel_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, bw: usize, sh: &Shell) {
        let cy = by + 36;
        let cw = (bw.saturating_sub(48)) / 2;
        for i in 0..6 {
            let px = bx + 18 + (i % 2) * (cw + 12);
            let py = cy + 34 + (i / 2) * 76;
            if mx >= px && mx < px + cw && my >= py && my < py + 64 {
                match i {
                    0 => self.open_or_focus(WindowId::Store, sh),
                    1 => self.open_or_focus(WindowId::Personalize, sh),
                    2 => self.open_or_focus(WindowId::Updater, sh),
                    3 => self.open_or_focus(WindowId::Osk, sh),
                    4 => {
                        self.tray_popup = Some(TrayPopup::Network);
                        self.redraw_all(sh);
                    }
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
        self.draw_text_shadow_bold(bx + 20, ban_y + 14, "Yasmin Update (GitHub)", 18, (255, 255, 255), bw - 40);
        self.draw_text_aa(bx + 20, ban_y + 42, "Versão instalada: Yasmin OS v6.0 (Rust AMD64 Aero Vista)", 12, (224, 252, 232), bw - 40);

        let cy = ban_y + 84;
        let repo = self.update_repo.clone();
        let line1 = format!("Repositório GitHub: https://github.com/{}", repo);
        self.draw_text_bold(bx + 20, cy, &line1, 12, (24, 58, 92), bw - 40);

        let st = self.update_status.clone();
        self.draw_text_aa(bx + 20, cy + 28, &st, 12, (36, 84, 52), bw - 40);

        // Barra de progresso estilo Vista
        let pw = bw.saturating_sub(40);
        self.fill_rect(bx + 20, cy + 56, pw, 18, (168, 192, 214));
        self.fill_rect(bx + 21, cy + 57, pw.saturating_sub(2), 16, (238, 244, 250));
        let fill = ((self.update_progress as usize) * pw.saturating_sub(2)) / 100;
        if fill > 0 {
            self.fill_vgrad(bx + 21, cy + 57, fill, 16, (94, 214, 112), (34, 158, 58));
        }

        // Botao Verificar Atualizacoes no GitHub + Botao Instalar OTA na Particao UEFI
        let btn_y = cy + 94;
        self.fill_rect(bx + 20, btn_y, 224, 32, (28, 106, 178));
        self.fill_vgrad(bx + 21, btn_y + 1, 222, 30, (74, 164, 236), (28, 106, 178));
        self.draw_text_shadow_bold(bx + 32, btn_y + 9, "Verificar no GitHub (TLS)", 12, (255, 255, 255), 206);

        self.fill_rect(bx + 256, btn_y, 228, 32, (28, 134, 72));
        self.fill_vgrad(bx + 257, btn_y + 1, 226, 30, (72, 186, 108), (24, 126, 62));
        self.draw_text_shadow_bold(bx + 268, btn_y + 9, "Atualizar Kernel UEFI (OTA)", 12, (255, 255, 255), 210);
    }

    pub(super) fn handle_updater_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, sh: &Shell) {
        let btn_y = by + 28 + 84 + 94;
        if mx >= bx + 256 && mx < bx + 484 && my >= btn_y && my < btn_y + 32 {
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
        let q = self.start_search.to_ascii_uppercase();
        let mut out = Vec::new();
        if q.is_empty() { return out; }

        let user: String = self.user_name.chars().take(8).collect();
        let mut folders = alloc::vec![String::from("C:/YASMIN"), format!("C:/USERS/{}", user)];
        let mut seen = Vec::new();
        while let Some(path) = folders.pop() {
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
                    if e.name.to_ascii_uppercase().contains(&q) {
                        out.push((target.clone(), target.clone()));
                    }
                    folders.push(target);
                } else if e.name.to_ascii_uppercase().contains(&q) && e.name != "CODE.DRF" {
                    out.push((target.clone(), target));
                    if out.len() == 6 {
                        return out;
                    }
                }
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
            if lbl.to_ascii_uppercase().contains(&q) || cmd.contains(&q) {
                out.push((String::from(lbl), String::from(cmd)));
            }
        }
        let root = fat32::root_cluster();
        for dir_name in ["WINDOWS", "LINUX"] {
            if let Some(d) = fat32::find_entry(root, dir_name).filter(|e| e.is_dir) {
                if let Some(entries) = fat32::list_dir(d.first_cluster) {
                    for e in entries {
                        if !e.is_dir && e.name.to_ascii_uppercase().contains(&q) {
                            if !out.iter().any(|(_, c)| c.eq_ignore_ascii_case(&e.name)) {
                                out.push((e.name.clone(), e.name));
                            }
                        }
                    }
                }
            }
        }
        out.truncate(6);
        out
    }

    pub fn handle_start_menu_key(&mut self, ev: KeyEvent, sh: &Shell) -> Option<ClickAction> {
        if !self.menu_open { return None; }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if self.start_search.len() < 24 {
                    self.start_search.push(c);
                    self.redraw_all(sh);
                }
                Some(ClickAction::None)
            }
            KeyEvent::Backspace => {
                self.start_search.pop();
                self.redraw_all(sh);
                Some(ClickAction::None)
            }
            KeyEvent::Enter => {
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
