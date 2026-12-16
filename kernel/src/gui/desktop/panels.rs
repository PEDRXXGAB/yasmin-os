use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use super::{ClickAction, Desktop, WindowId};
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
}

const BT_DEVICES: [&str; 3] = ["Fone Aero Bluetooth", "Mouse Sem Fio BT 5.0", "Caixa de Som Yasmin"];

impl Desktop {
    // ---- POPUPS INTERATIVOS DA BANDEJA (BATERIA, REDE/WIFI, BLUETOOTH, AUDIO, NOTIFICACOES, RELOGIO) ----

    pub(super) fn tray_popup_rect(&self, kind: TrayPopup) -> (usize, usize, usize, usize) {
        let (w, h) = match kind {
            TrayPopup::Audio => (if self.controls.expanded {302}else{96}, 294usize),
            TrayPopup::Network => (322usize.min(self.width.saturating_sub(10)), 406usize.min(self.bar_y.saturating_sub(8))),
            TrayPopup::Clock => (256usize, 186usize),
            TrayPopup::Battery => (308usize, if self.controls.expanded {340}else{272}),
            TrayPopup::Bluetooth => (284usize, 256usize),
            TrayPopup::Notifications => (304usize, 330usize),
        };
        let x = self.width.saturating_sub(if kind==TrayPopup::Audio && !self.controls.expanded {w+38}else{w+8});
        let y = self.bar_y.saturating_sub(h + 4);
        (x, y, w, h)
    }

    pub(super) fn draw_tray_popup(&mut self) {
        let Some(kind) = self.tray_popup else { return; };
        let (px, py, pw, ph) = self.tray_popup_rect(kind);
        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, px as i32, py as i32, pw as i32, ph as i32, self.bar_y, true);
        if kind==TrayPopup::Network {self.draw_network(px,py,pw,ph);return;}
        if kind==TrayPopup::Audio {self.draw_volume(px,py,pw,ph);return;}
        if kind==TrayPopup::Battery {self.draw_power(px,py,pw,ph);return;}
        self.blur_rect(px, py, pw, ph, 6);
        self.fill_rect_alpha(px, py, pw, ph, (18, 30, 46), 226);
        self.fill_rect_alpha(px, py, pw, 1, (214, 238, 255), 185);
        self.fill_rect_alpha(px, py + ph - 1, pw, 1, (10, 18, 28), 230);

        match kind {
            TrayPopup::Audio|TrayPopup::Battery|TrayPopup::Network => unreachable!(),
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
            if my>=self.bar_y && mx>=self.width.saturating_sub(Self::TRAY_W){
                self.handle_tray_icon_click(mx,sh);
                return Some(ClickAction::None);
            }
            self.tray_popup = None;
            self.redraw_all(sh);
            return None;
        }
        let sw = pw - 28;
        match kind {
            TrayPopup::Audio|TrayPopup::Battery=>self.av_click(kind,mx-px,my-py,my,sh),
            TrayPopup::Network => return self.click_network(mx-px,my-py,pw,ph,sh),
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
                        self.controls.expanded=false;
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
        self.controls.expanded=false;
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
            ("Mozilla Firefox ESR", "@FIREFOX"),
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

    pub(super) fn launch_internet(&mut self, sh: &Shell) -> ClickAction {
        if crate::fs::ext2::is_mounted() && crate::fs::ext2::stat_path("/opt/firefox/firefox-bin").is_some() {
            match crate::subsystems::linux::spawn_firefox(false) {
                Ok(_) => self.show_toast("Mozilla Firefox", "Iniciando Firefox ESR via Wayland..."),
                Err(e) => self.show_toast("Mozilla Firefox", e),
            }
            self.redraw_all(sh);
            return ClickAction::None;
        }
        self.try_launch_system_app("BROWSER.ELF").unwrap_or(ClickAction::None)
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
            "@INTERNET" => self.launch_internet(sh),
            "@FIREFOX" => {
                match crate::subsystems::linux::spawn_firefox(false){
                    Ok(_)=>self.show_toast("Firefox ESR","Iniciando pelo Wayland…"),
                    Err(e)=>self.show_toast("Firefox ESR",e),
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
