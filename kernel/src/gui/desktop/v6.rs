//! Yasmin OS v6.0 — Yasmin Assistant, Yasmin Firewall & Filtros da Galeria de Fotos!

use alloc::format;
use alloc::string::String;

use super::{ClickAction, Desktop, WindowId};
use crate::drivers::{audio, keyboard::KeyEvent};
use crate::memory::pmm;
use crate::net;
use crate::shell::Shell;

const QUICK_PROMPTS: [&str; 4] = [
    "Ativar Modo Escuro",
    "Abrir Planilha Calc",
    "Ver RAM & CPU",
    "Abrir Tetris Aero",
];

impl Desktop {
    // ---- #2 YASMIN ASSISTANT (ASSISTENTE INTELIGENTE LOCAL) ----

    pub fn is_assistant_active(&self) -> bool {
        !self.menu_open && self.dialog.is_none() && self.top_visible_window() == Some(WindowId::Assistant)
    }

    pub fn handle_assistant_key(&mut self, ev: KeyEvent, sh: &Shell) -> Option<ClickAction> {
        if !self.is_assistant_active() { return None; }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if self.assist_input.len() < 48 {
                    self.assist_input.push(c);
                    self.redraw_all(sh);
                }
                Some(ClickAction::None)
            }
            KeyEvent::Backspace => {
                self.assist_input.pop();
                self.redraw_all(sh);
                Some(ClickAction::None)
            }
            KeyEvent::Enter => {
                let q = self.assist_input.clone();
                self.assist_input.clear();
                Some(self.run_assistant_query(&q, sh))
            }
            _ => None,
        }
    }

    pub fn run_assistant_query(&mut self, query: &str, sh: &Shell) -> ClickAction {
        let q = query.to_ascii_lowercase();
        let mut act = ClickAction::None;
        if q.contains("escuro") || q.contains("dark") || q.contains("obsidian") {
            self.dark_theme = true;self.save_theme_to_disk();
            self.notepad.dark_mode = true;
            self.assist_reply = String::from("Pronto! Modo Vista Obsidian Dark ativado em todo o sistema.");
        } else if q.contains("claro") || q.contains("light") {
            self.dark_theme = false;self.save_theme_to_disk();
            self.notepad.dark_mode = false;
            self.assist_reply = String::from("Pronto! Modo Vista Claro clássico restaurado.");
        } else if q.contains("planilha") || q.contains("calc") || q.contains("excel") {
            self.assist_reply = String::from("Abrindo Yasmin Calc (.CSV com fórmulas =SOMA e =MEDIA)!");
            self.open_or_focus(WindowId::CalcSheet, sh);
        } else if q.contains("word") || q.contains("texto") || q.contains("doc") {
            self.assist_reply = String::from("Abrindo Yasmin WordPad (Editor Rich Text .MD)!");
            self.open_or_focus(WindowId::WordPad, sh);
        } else if q.contains("firewall") || q.contains("rede") {
            self.assist_reply = String::from("Abrindo Yasmin Firewall e Monitor de Tráfego!");
            self.open_or_focus(WindowId::Firewall, sh);
        } else if q.contains("ram") || q.contains("mem") || q.contains("cpu") {
            let (used, tot) = pmm::current_stats()
                .map(|m| ((m.allocated_by_kernel_bytes / (1024 * 1024)).max(1), m.total_usable_bytes / (1024 * 1024)))
                .unwrap_or((16, 512));
            let cpu = crate::arch::cpu_meter::current_percent();
            self.assist_reply = format!("Sistema saudável: RAM {} MB / {} MB em uso | CPU atual: {}%.", used, tot, cpu);
        } else if q.contains("som") || q.contains("music") || q.contains("audio") {
            if self.dnd_mode {
                self.assist_reply = String::from("O modo silencioso está ligado.");
            } else if audio::is_muted() || audio::volume() == 0 {
                self.assist_reply = String::from("A saída de áudio está sem volume.");
            } else {
                self.system_sound(audio::SystemSound::Start);
                self.assist_reply = format!("Som de teste no dispositivo {}", audio::device_name());
            }
        } else if q.contains("bloquear") || q.contains("lock") {
            self.assist_reply = String::from("Bloqueando sessão...");
            self.lock_session(sh);
            return ClickAction::None;
        } else if q.contains("tetris") {
            self.assist_reply = String::from("Iniciando Tetris Aero (TETRIS.ELF) em Ring 3!");
            if let Some(a) = self.try_launch_system_app("TETRIS.ELF") { act = a; }
        } else if q.contains("velha") {
            self.assist_reply = String::from("Iniciando Jogo da Velha IA (VELHA.ELF)!");
            if let Some(a) = self.try_launch_system_app("VELHA.ELF") { act = a; }
        } else if q.contains("space") || q.contains("nave") {
            self.assist_reply = String::from("Iniciando Yasmin Starfighter (SPACE.ELF)!");
            if let Some(a) = self.try_launch_system_app("SPACE.ELF") { act = a; }
        } else if q.contains("telnet") {
            self.assist_reply = String::from("Iniciando Servidor Telnet Remoto (TELNETD.ELF :2323)!");
            if let Some(a) = self.try_launch_system_app("TELNETD.ELF") { act = a; }
        } else if q.contains("code") || q.contains("ide") || q.contains("editor") {
            self.assist_reply = String::from("Abrindo Yasmin Code IDE (Syntax Highlighting + Executar)!");
            self.open_or_focus(WindowId::CodeEditor, sh);
        } else if q.contains("relogio") || q.contains("crono") || q.contains("alarme") || q.contains("clima") {
            self.assist_reply = String::from("Abrindo Relogio, Cronometro, Alarme & Clima!");
            self.open_or_focus(WindowId::ClockApp, sh);
        } else if q.contains("print") || q.contains("captura") {
            self.assist_reply = String::from("Capturando tela para C:\\YASMIN\\CAPTURA.BMP!");
            self.capture_screenshot_bmp(sh);
            return ClickAction::None;
        } else if q.contains("wei") || q.contains("bench") || q.contains("nota") {
            self.assist_reply = String::from("Executando Indice de Experiencia do Vista (WEI)!");
            self.open_or_focus(WindowId::WeiBench, sh);
            self.run_wei_benchmark(sh);
        } else if q.contains("regedit") || q.contains("registro") {
            self.assist_reply = String::from("Abrindo Yasmin RegEdit (C:\\WINDOWS\\REGISTRY.INI)!");
            self.load_regedit_entries();
            self.open_or_focus(WindowId::RegEdit, sh);
        } else if q.contains("mail") || q.contains("email") {
            self.assist_reply = String::from("Abrindo Yasmin Mail!");
            self.open_or_focus(WindowId::MailApp, sh);
        } else if q.contains("vault") || q.contains("cofre") || q.contains("senha") {
            self.assist_reply = String::from("Abrindo Cofre SHA-256 (Yasmin Vault)!");
            self.open_or_focus(WindowId::VaultApp, sh);
        } else if q.contains("hex") || q.contains("binario") {
            self.assist_reply = String::from("Abrindo HexView (Inspetor ELF64/PE32+)!");
            self.load_hex_sample(0);
            self.open_or_focus(WindowId::HexView, sh);
        } else if q.contains("3d") || q.contains("ray") {
            self.assist_reply = String::from("Iniciando Yasmin 3D Raycaster!");
            if let Some(a) = self.try_launch_system_app("RAY3D.ELF") { act = a; }
        } else {
            self.assist_reply = format!("Entendi '{}'. Tente: 'modo escuro', 'planilha', 'ver ram', 'firewall', 'tetris' ou 'bloquear'.", query.trim());
        }
        self.redraw_all(sh);
        act
    }

    pub(super) fn draw_assistant_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 48, (88, 44, 168), (44, 24, 108));
        self.draw_text_shadow_bold(bx + 16, by + 10, "Yasmin Assistant v6.0", 15, (255, 255, 255), bw - 32);
        self.draw_text_aa(bx + 16, by + 30, "Digite um comando em português ou clique em uma ação rápida", 11, (226, 212, 255), bw - 32);

        let bg = if self.dark_theme { (20, 26, 36) } else { (248, 251, 255) };
        let fg = if self.dark_theme { (236, 244, 252) } else { (24, 48, 76) };
        self.fill_rect(bx + 1, by + 50, bw.saturating_sub(2), bh.saturating_sub(52), bg);

        // Resposta do assistente
        self.fill_rect(bx + 16, by + 64, bw - 32, 74, if self.dark_theme { (30, 40, 56) } else { (232, 242, 254) });
        let rep = self.assist_reply.clone();
        let ai_col = if self.dark_theme { (184, 142, 255) } else { (98, 62, 186) };
        self.draw_text_bold(bx + 26, by + 74, "Yasmin AI:", 11, ai_col, bw - 52);
        self.draw_text_aa(bx + 26, by + 94, &rep, 12, fg, bw - 52);

        // Acoes rapidas (chips)
        let cw = (bw - 44) / 2;
        for (i, label) in QUICK_PROMPTS.iter().enumerate() {
            let px = bx + 16 + (i % 2) * (cw + 12);
            let py = by + 152 + (i / 2) * 38;
            self.fill_vgrad(px, py, cw, 30, (66, 134, 206), (34, 88, 156));
            self.draw_text_shadow_bold(px + 12, py + 8, label, 11, (255, 255, 255), cw - 20);
        }

        // Caixa de entrada inferior
        let iy = by + bh.saturating_sub(48);
        let inp_bg = if self.dark_theme { (16, 22, 30) } else { (255, 255, 255) };
        let inp_fg = if self.dark_theme { (232, 242, 255) } else { (20, 40, 64) };
        self.fill_rect(bx + 16, iy, bw - 116, 32, (124, 152, 182));
        self.fill_rect(bx + 17, iy + 1, bw - 118, 30, inp_bg);
        let disp = format!("{}|", self.assist_input);
        self.draw_text_aa(bx + 24, iy + 8, &disp, 12, inp_fg, bw - 130);

        self.fill_vgrad(bx + bw - 92, iy, 76, 32, (112, 62, 206), (72, 34, 156));
        self.draw_text_shadow_bold(bx + bw - 76, iy + 9, "Enviar", 12, (255, 255, 255), 60);
    }

    pub(super) fn handle_assistant_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, bw: usize, bh: usize, sh: &Shell) -> Option<ClickAction> {
        let cw = (bw - 44) / 2;
        for (i, label) in QUICK_PROMPTS.iter().enumerate() {
            let px = bx + 16 + (i % 2) * (cw + 12);
            let py = by + 152 + (i / 2) * 38;
            if mx >= px && mx < px + cw && my >= py && my < py + 30 {
                return Some(self.run_assistant_query(label, sh));
            }
        }
        let iy = by + bh.saturating_sub(48);
        if my >= iy && my < iy + 32 && mx >= bx + bw - 92 {
            let q = self.assist_input.clone();
            self.assist_input.clear();
            return Some(self.run_assistant_query(&q, sh));
        }
        None
    }

    // ---- #6 YASMIN FIREWALL & MONITOR DE TRAFEGO ----

    pub(super) fn draw_firewall_content(&mut self, bx: usize, by: usize, bw: usize, _bh: usize) {
        self.draw_vista_command_bar(bx, by, bw, "Yasmin Firewall   •   Proteção de Rede & Monitor RX/TX");
        let on = net::is_firewall_enabled();
        let ban_y = by + 28;
        let (c1, c2) = if on { ((42, 152, 82), (22, 108, 52)) } else { ((188, 96, 38), (138, 62, 22)) };
        self.fill_vgrad(bx + 1, ban_y, bw.saturating_sub(2), 54, c1, c2);
        let st_txt = if on {
            "Firewall ATIVO — entrada bloqueada por padrão; regras por app"
        } else {
            "Firewall desativado — conexões permitidas"
        };
        self.draw_text_shadow_bold(bx + 16, ban_y + 16, st_txt, 12, (255, 255, 255), bw - 32);

        let cy = ban_y + 68;
        let fg = if self.dark_theme { (232, 242, 252) } else { (22, 48, 76) };
        let (rx, tx, ip_s) = if let Some(s) = net::status() {
            (s.rx_packets, s.tx_packets, format!("{}.{}.{}.{}", s.ip[0], s.ip[1], s.ip[2], s.ip[3]))
        } else {
            (0, 0, String::from("Offline"))
        };
        let ipv6_s = net::status().filter(|s| s.ipv6_ok).map(|s| net::format_ipv6(s.ipv6)).unwrap_or_else(|| String::from("aguardando RA"));
        let l1 = format!("IPv4: {}   |   IPv6: {}", ip_s, ipv6_s);
        self.draw_text_bold(bx + 16, cy, &l1, 12, fg, bw - 32);

        // Barras visuais RX / TX
        let max_p = (rx.max(tx).max(10)) as usize;
        let rw = (((rx as usize) * (bw - 120)) / max_p).clamp(12, bw - 120);
        let tw = (((tx as usize) * (bw - 120)) / max_p).clamp(12, bw - 120);
        self.draw_text_aa(bx + 16, cy + 28, "RX:", 11, fg, 40);
        self.fill_vgrad(bx + 52, cy + 28, rw, 14, (64, 198, 128), (32, 138, 82));
        self.draw_text_aa(bx + 16, cy + 50, "TX:", 11, fg, 40);
        self.fill_vgrad(bx + 52, cy + 50, tw, 14, (74, 168, 244), (32, 108, 186));

        self.draw_text_bold(bx + 16, cy + 82, "Firewall stateful • eventos recentes:", 11, fg, bw - 32);
        let l2 = format!("Ativas: {}   Permitidas: {}   Bloqueadas: {}", net::tracked_connections().len(), net::firewall_allowed_count(), net::firewall_blocked_count());
        self.draw_text_aa(bx + 16, cy + 101, &l2, 10, fg, bw - 32);
        for (i, event) in net::firewall_events().iter().rev().take(2).enumerate() {
            let action = if event.allowed { "PERMITIU" } else { "BLOQUEOU" };
            let direction = if event.inbound { "ENTRADA" } else { "SAÍDA" };
            let row = format!("{} {} {}:{} ({})", action, direction, net::format_ip(event.remote), event.port, event.app);
            self.draw_text_aa(bx + 16, cy + 118 + i * 15, &row, 9, if event.allowed { (70, 176, 112) } else { (222, 104, 86) }, bw - 32);
        }
        for (i, conn) in net::tracked_connections().iter().take(2).enumerate() {
            let row = format!("ATIVA {} {}:{} → porta local {}", conn.app, net::format_ip(conn.remote), conn.remote_port, conn.local_port);
            self.draw_text_aa(bx + 16, cy + 152 + i * 14, &row, 9, (92, 166, 220), bw - 32);
        }
        let rng_lbl = if crate::rng::is_hw_seeded() {
            "CSPRNG: Hardware (RDSEED/RDRAND + SHA-256 DRBG)"
        } else {
            "CSPRNG: Jitter RDTSC + SHA-256 DRBG (emulador)"
        };
        self.draw_text_aa(bx + 16, cy + 184, rng_lbl, 10, if crate::rng::is_hw_seeded() { (74, 198, 132) } else { (224, 168, 72) }, bw - 32);

        // Botao Alternar Firewall + Perfil Yasmin Guard + Lockdown
        let by_btn = cy + 202;
        self.fill_vgrad(bx + 16, by_btn, 220, 30, if on { (196, 68, 62) } else { (42, 148, 84) }, if on { (148, 38, 34) } else { (24, 108, 56) });
        self.draw_text_shadow_bold(
            bx + 26,
            by_btn + 8,
            if on { "Desativar Bloqueio" } else { "Ativar Bloqueio (Firewall)" },
            11,
            (255, 255, 255),
            200,
        );
        self.fill_vgrad(bx + 244, by_btn, 130, 30, (66, 98, 178), (44, 68, 132));
        self.draw_text_shadow_bold(bx + 256, by_btn + 8, "Trocar Perfil", 11, (255, 255, 255), 112);
        self.fill_vgrad(bx + 382, by_btn, 136, 30, (164, 34, 52), (112, 18, 34));
        self.draw_text_shadow_bold(bx + 394, by_btn + 8, "Lockdown Guard", 11, (255, 255, 255), 118);

        let guard_line = crate::subsystems::guard::format_summary_line();
        self.draw_text_aa(bx + 16, by_btn + 34, &guard_line, 9, (120, 188, 228), bw - 32);

        // Visualizador do Log de Auditoria de Seguranca (audit.rs) + Yasmin Routines
        let ay = by_btn + 50;
        let audit_total = crate::subsystems::audit::count();
        self.draw_text_bold(bx + 16, ay, &format!("Auditoria ({}) • Routines (C:\\YASMIN\\ROUTINES.INI):", audit_total), 10, fg, bw - 32);
        let events = crate::subsystems::audit::recent(2);
        if events.is_empty() {
            self.draw_text_aa(bx + 16, ay + 15, "Nenhum evento de segurança registrado.", 9, (128, 152, 174), bw - 32);
        } else {
            for (i, ev) in events.iter().enumerate() {
                let row = format!("[{}] PID {} — {}", ev.category, ev.pid, ev.detail);
                self.draw_text_aa(bx + 16, ay + 15 + i * 13, &row, 9, (196, 172, 108), bw - 32);
            }
        }
        let ry = ay + 43;
        for (i, (lbl, _id)) in [
            ("Eco<20%", "battery_low_eco"),
            ("Guard Pub", "unknown_net_public_guard"),
            ("Purge App", "heavy_app_purge_cache"),
        ].iter().enumerate() {
            let rx = bx + 16 + i * 168;
            self.fill_vgrad(rx, ry, 160, 22, (52, 74, 118), (34, 52, 86));
            self.draw_text_shadow_bold(rx + 10, ry + 5, lbl, 9, (238, 244, 255), 140);
        }
    }

    pub(super) fn handle_firewall_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, sh: &Shell) {
        let by_btn = by + 28 + 68 + 202;
        if my >= by_btn && my < by_btn + 30 {
            if mx >= bx + 16 && mx < bx + 236 {
                let next = !net::is_firewall_enabled();
                net::set_firewall_enabled(next);
                let _ = net::save_firewall_rules_to_disk();
                self.show_toast("Yasmin Firewall", if next { "Bloqueio de entrada ativado e salvo!" } else { "Firewall em modo aberto e salvo." });
                self.redraw_all(sh);
            } else if mx >= bx + 244 && mx < bx + 374 {
                let prof = crate::subsystems::guard::cycle_firewall_profile();
                self.show_toast("Yasmin Guard", &format!("Perfil alterado: {:?}", prof));
                self.redraw_all(sh);
            } else if mx >= bx + 382 && mx < bx + 518 {
                crate::subsystems::guard::emergency_lockdown();
                self.show_toast("Yasmin Guard", "LOCKDOWN ativado: rede restrita, /YASMIN Read-Only!");
                self.redraw_all(sh);
            }
            return;
        }
        let ry = by_btn + 50 + 43;
        if my >= ry && my < ry + 22 {
            let ids = ["battery_low_eco", "unknown_net_public_guard", "heavy_app_purge_cache"];
            for (i, id) in ids.iter().enumerate() {
                let rx = bx + 16 + i * 168;
                if mx >= rx && mx < rx + 160 {
                    if let Some(enabled) = crate::subsystems::routines::toggle_rule(id) {
                        let _ = crate::subsystems::routines::save_to_disk();
                        self.show_toast("Yasmin Routines", &format!("{}: {}", id, if enabled { "ATIVADA" } else { "DESATIVADA" }));
                        self.redraw_all(sh);
                    }
                    break;
                }
            }
        }
    }

    // ---- #4 FILTROS EM TEMPO REAL NA GALERIA DE FOTOS ----

    pub fn apply_photo_filter(&mut self, mode: u8, sh: &Shell) {
        if let Some(ref mut img) = self.photo_img {
            for px in img.pixels.iter_mut() {
                let r = ((*px >> 16) & 0xFF) as u32;
                let g = ((*px >> 8) & 0xFF) as u32;
                let b = (*px & 0xFF) as u32;
                let a = *px & 0xFF00_0000;
                let (nr, ng, nb) = match mode {
                    0 => {
                        let y = (r * 77 + g * 150 + b * 29) >> 8;
                        (y, y, y)
                    }
                    1 => {
                        let sr = ((r * 100 + g * 196 + b * 48) >> 8).min(255);
                        let sg = ((r * 89 + g * 175 + b * 43) >> 8).min(255);
                        let sb = ((r * 69 + g * 136 + b * 33) >> 8).min(255);
                        (sr, sg, sb)
                    }
                    _ => (255 - r, 255 - g, 255 - b),
                };
                *px = a | (nr << 16) | (ng << 8) | nb;
            }
            self.redraw_all(sh);
        }
    }
}
