//! Yasmin OS "Doce de Leite" — Caixa "Executar..." (Win+R),
//! Contas de Usuario (Criar/Trocar Conta) & Mostrar Area de Trabalho (Win+D)!

use alloc::format;
use alloc::string::String;

use super::{ClickAction, Desktop, WindowId};
use crate::drivers::{audio, keyboard::KeyEvent};
use crate::fs::fat32;
use crate::shell::Shell;

impl Desktop {
    // ---- ATALHO Win+D: MOSTRAR / RESTAURAR AREA DE TRABALHO ----
    pub fn toggle_show_desktop(&mut self, sh: &Shell) {
        let any_vis = self.z_order.iter().any(|id| !self.minimized[id.index()]);
        let order = self.z_order.clone();
        for id in order {
            self.minimized[id.index()] = any_vis;
        }
        self.redraw_all(sh);
    }

    // ---- #2 CAIXA "EXECUTAR..." DO WINDOWS VISTA (Win+R) ----
    pub fn is_run_dialog_active(&self) -> bool {
        !self.menu_open && self.dialog.is_none() && self.top_visible_window() == Some(WindowId::RunDialog)
    }

    pub fn handle_run_dialog_key(&mut self, ev: KeyEvent, sh: &Shell) -> Option<ClickAction> {
        if !self.is_run_dialog_active() { return None; }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if self.run_input.len() < 48 {
                    self.run_input.push(c);
                    self.redraw_all(sh);
                }
                Some(ClickAction::None)
            }
            KeyEvent::Backspace => {
                self.run_input.pop();
                self.redraw_all(sh);
                Some(ClickAction::None)
            }
            KeyEvent::Enter => {
                let cmd = self.run_input.clone();
                self.run_input.clear();
                Some(self.execute_run_dialog(&cmd, sh))
            }
            _ => None,
        }
    }

    pub fn execute_run_dialog(&mut self, raw: &str, sh: &Shell) -> ClickAction {
        let q = raw.trim().to_ascii_lowercase();
        if q.is_empty() { return ClickAction::None; }
        self.run_last = String::from(raw.trim());
        // Fecha a caixa Executar ao lancar
        self.z_order.retain(|&w| w != WindowId::RunDialog);
        match q.as_str() {
            "setup" | "oobe" => { self.reopen_setup(sh); ClickAction::None }
            "taskmgr" | "taskmgr.exe" => { self.open_or_focus(WindowId::TaskManager, sh); ClickAction::None }
            "resmon" | "resmon.exe" => { self.open_or_focus(WindowId::ResMon, sh); ClickAction::None }
            "cmd" | "prompt" => { self.open_or_focus(WindowId::Console, sh); ClickAction::None }
            "regedit" => { self.load_regedit_entries(); self.open_or_focus(WindowId::RegEdit, sh); ClickAction::None }
            "calc" => { self.open_or_focus(WindowId::CalcSheet, sh); ClickAction::None }
            "code" => { self.open_or_focus(WindowId::CodeEditor, sh); ClickAction::None }
            "explorer" => { self.open_or_focus(WindowId::Explorer, sh); ClickAction::None }
            "slides" => { self.open_or_focus(WindowId::SlidesApp, sh); ClickAction::None }
            "news" => { self.refresh_news_rss(); self.open_or_focus(WindowId::NewsApp, sh); ClickAction::None }
            "users" => { self.open_or_focus(WindowId::UsersApp, sh); ClickAction::None }
            "browser" | "chrome" => self.try_launch_system_app("BROWSER.ELF").unwrap_or(ClickAction::None),
            "chess" | "xadrez" => self.try_launch_system_app("CHESS.ELF").unwrap_or(ClickAction::None),
            "radio" => self.try_launch_system_app("RADIO.ELF").unwrap_or(ClickAction::None),
            "draw" => self.try_launch_system_app("DRAW.ELF").unwrap_or(ClickAction::None),
            "racing" => self.try_launch_system_app("RACING.ELF").unwrap_or(ClickAction::None),
            "solitaire" => self.try_launch_system_app("SOLITAIRE.ELF").unwrap_or(ClickAction::None),
            "photoedit" => self.try_launch_system_app("PHOTOEDIT.ELF").unwrap_or(ClickAction::None),
            "firefox" | "firefox-esr" => self.launch_search_target("@FIREFOX",sh),
            "wayland" => self.try_launch_system_app("WLCLIENT.ELF").unwrap_or(ClickAction::None),
            other => {
                let mut up = other.to_ascii_uppercase();
                if !up.contains('.') { up.push_str(".ELF"); }
                self.try_launch_system_app(&up).unwrap_or_else(|| {
                    self.redraw_all(sh);
                    ClickAction::None
                })
            }
        }
    }

    pub(super) fn draw_run_dialog_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), bh.saturating_sub(2), (242, 246, 252));
        self.draw_text_bold(bx + 16, by + 14, "Digite o nome de um programa ou aplicativo do Yasmin OS:", 11, (22, 50, 86), bw - 32);
        self.draw_text_aa(bx + 16, by + 32, "Exemplos: cmd, regedit, chrome, chess, racing, draw, solitaire, slides", 10, (78, 98, 122), bw - 32);

        self.draw_text_bold(bx + 16, by + 62, "Abrir:", 12, (20, 42, 72), 54);
        self.fill_rect(bx + 68, by + 56, bw.saturating_sub(86), 28, (76, 134, 198));
        self.fill_rect(bx + 69, by + 57, bw.saturating_sub(88), 26, (255, 255, 255));
        let disp = format!("{}|", self.run_input);
        self.draw_text_aa(bx + 76, by + 63, &disp, 12, (16, 36, 62), bw.saturating_sub(100));

        if !self.run_last.is_empty() {
            let l = format!("Ultimo executado: {}", self.run_last);
            self.draw_text_aa(bx + 16, by + 94, &l, 10, (82, 104, 128), bw - 32);
        }

        self.fill_vgrad(bx + bw.saturating_sub(196), by + 116, 86, 28, (54, 136, 212), (28, 92, 162));
        self.draw_text_bold(bx + bw.saturating_sub(168), by + 123, "OK", 12, (255, 255, 255), 50);
        self.fill_rect(bx + bw.saturating_sub(100), by + 116, 84, 28, (112, 128, 148));
        self.draw_text_bold(bx + bw.saturating_sub(84), by + 123, "Cancelar", 11, (255, 255, 255), 68);
    }

    pub(super) fn handle_run_dialog_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 116 && ly <= 144 {
            if lx >= bw.saturating_sub(196) && lx <= bw.saturating_sub(110) {
                let cmd = self.run_input.clone();
                self.run_input.clear();
                return self.execute_run_dialog(&cmd, sh);
            } else if lx >= bw.saturating_sub(100) {
                self.z_order.retain(|&w| w != WindowId::RunDialog);
                self.redraw_all(sh);
            }
        }
        ClickAction::None
    }

    // ---- #3 CONTAS DE USUARIO (CRIAR / TROCAR USUARIO) ----
    pub(super) fn draw_users_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 48, (32, 92, 162), (18, 56, 108));
        self.draw_text_bold(bx + 16, by + 10, "Contas de Usuario do Yasmin OS (Doce de Leite)", 13, (255, 255, 255), bw - 32);
        let cur = format!("Usuario ativo: {}  |  Nao Perturbe: {}", self.user_name, if self.dnd_mode { "ATIVO" } else { "Desligado" });
        self.draw_text_aa(bx + 16, by + 29, &cur, 10, (206, 236, 255), bw - 32);

        self.fill_rect(bx + 1, by + 49, bw.saturating_sub(2), bh.saturating_sub(50), (246, 250, 255));

        let accounts = [
            ("Pedro", "Administrador • C:\\USERS\\PEDRO", (42, 134, 224)),
            ("Convidado", "Conta Padrao • C:\\USERS\\CONVIDADO", (134, 68, 198)),
            ("YasminDev", "Desenvolvedor • C:\\USERS\\YASMINDEV", (36, 152, 92)),
        ];
        for (i, (name, desc, col)) in accounts.iter().enumerate() {
            let ay = by + 62 + i * 52;
            let active = self.user_name.eq_ignore_ascii_case(name);
            self.fill_rect(bx + 16, ay, bw.saturating_sub(32), 44, if active { (216, 236, 255) } else { (236, 242, 250) });
            self.fill_rect(bx + 24, ay + 8, 28, 28, *col);
            self.draw_text_bold(bx + 62, ay + 7, name, 12, (20, 48, 86), 200);
            self.draw_text_aa(bx + 62, ay + 24, desc, 10, (74, 96, 122), 260);
            self.fill_rect(bx + bw.saturating_sub(114), ay + 10, 88, 24, if active { (36, 142, 78) } else { (48, 106, 174) });
            self.draw_text_bold(bx + bw.saturating_sub(100), ay + 15, if active { "Ativo" } else { "Trocar" }, 11, (255, 255, 255), 70);
        }

        // Botao Modo Nao Perturbe (Focus Assist)
        self.fill_rect(bx + 16, by + 226, 224, 28, if self.dnd_mode { (176, 54, 72) } else { (68, 88, 118) });
        self.draw_text_bold(bx + 28, by + 233, if self.dnd_mode { "Desligar Nao Perturbe" } else { "Ativar Modo Nao Perturbe" }, 11, (255, 255, 255), 204);
    }

    pub(super) fn handle_users_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        let names = ["Pedro", "Convidado", "YasminDev"];
        for i in 0..3 {
            let ay = 62 + i * 52;
            if ly >= ay && ly <= ay + 44 && lx >= bw.saturating_sub(114) {
                self.user_name = String::from(names[i]);
                if fat32::is_mounted() {
                    let root = fat32::root_cluster();
                    if let Some(udir) = fat32::find_entry(root, "USERS").filter(|e| e.is_dir) {
                        let _ = fat32::create_dir(udir.first_cluster, &names[i].to_ascii_uppercase());
                    }
                }
                if !self.dnd_mode { audio::play_tone(880, 45); }
                self.notif_history.push((String::from("Contas de Usuario"), format!("Sessao alternada para {}!", names[i])));
                self.redraw_all(sh);
                return ClickAction::None;
            }
        }
        if ly >= 226 && ly <= 254 && lx >= 16 && lx <= 240 {
            self.dnd_mode = !self.dnd_mode;
            self.redraw_all(sh);
        }
        ClickAction::None
    }
}
