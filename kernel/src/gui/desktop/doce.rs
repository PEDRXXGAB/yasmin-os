//! Yasmin OS "Doce de Leite" — Caixa "Executar..." (Win+R),
//! Contas de Usuario (Criar/Trocar Conta) & Mostrar Area de Trabalho (Win+D)!

use alloc::format;
use alloc::string::String;

use super::{ClickAction, Desktop, WindowId};
use crate::drivers::keyboard::KeyEvent;
use crate::fs::fat32;
use crate::shell::Shell;

impl Desktop {
    // ---- ATALHO Win+D: MOSTRAR / RESTAURAR AREA DE TRABALHO ----
    pub fn toggle_show_desktop(&mut self, sh: &Shell) {
        let any_vis = self.z_order.iter().any(|id| !self.minimized[id.index()]);
        let (order, n) = self.snapshot_z_order();
        for &id in &order[..n] {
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
        if q.is_empty() || q.contains("..") { return ClickAction::None; }
        self.run_last = String::from(raw.trim());
        // Fecha a caixa Executar ao lancar
        self.z_order.retain(|&w| w != WindowId::RunDialog);

        // Busca Instantanea: Calculadora inline (`2+2`, `15*8`, etc.)
        if let Some(val) = crate::gui::gfx::evaluate_inline_calc(&q) {
            let msg = alloc::format!("{} = {}", raw.trim(), val);
            crate::gui::clipboard::set_text(&alloc::format!("{}", val));
            self.show_toast("Calculadora Rápida (copiado)", &msg);
            self.redraw_all(sh);
            return ClickAction::None;
        }
        // Busca Instantanea: `kill <pid_ou_nome>`
        if let Some(arg) = q.strip_prefix("kill ") {
            let target = arg.trim();
            let pid = target.parse::<u64>().ok().or_else(|| {
                crate::sched::list_processes()
                    .into_iter()
                    .find(|p| p.name.to_ascii_lowercase().contains(target))
                    .map(|p| p.pid)
            });
            if let Some(p) = pid {
                let ok = crate::sched::kill_pid(p);
                self.show_toast("Busca Instantânea", if ok { "Processo encerrado." } else { "Falha ao encerrar processo." });
            } else {
                self.show_toast("Busca Instantânea", "Processo não encontrado.");
            }
            self.redraw_all(sh);
            return ClickAction::None;
        }

        match q.as_str() {
            "picker" | "apppicker" | "instalar" => { self.open_app_picker(sh); ClickAction::None }
            "guard" | "firewall" | "routines" | "seguranca" => { self.open_or_focus(WindowId::Firewall, sh); ClickAction::None }
            "eject" | "ejetar" => {
                match crate::fs::extra_fs::eject_drive_d() {
                    Ok(v) => self.show_toast("Ejeção Segura", &alloc::format!("D:\\ ({}) ejetado!", v.label)),
                    Err(e) => self.show_toast("Ejeção Segura", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "recovery" | "recuperacao" | "fsck" => {
                let fsck = crate::fs::fat32::check_consistency().unwrap_or_else(|e| alloc::string::String::from(e));
                self.dialog = Some(crate::subsystems::windows::WinMessageBox {
                    title: "Modo Recuperação — Yasmin OS".into(),
                    text: alloc::format!(
                        "{}\n\nComandos rápidos (Win+R / Win+S):\n• fsck — Verificar FAT32\n• rollback — Voltar slot OTA anterior\n• resetconfig — Restaurar CONFIG.INI padrão",
                        fsck
                    ),
                    flags: 0,
                });
                self.redraw_all(sh);
                ClickAction::None
            }
            "rollback" => {
                match crate::fs::installer::rollback_boot_slot() {
                    Ok(slot) => self.show_toast("Rollback OTA", &alloc::format!("Boot configurado para slot {}.", slot)),
                    Err(e) => self.show_toast("Rollback OTA", e),
                }
                self.redraw_all(sh);
                ClickAction::None
            }
            "resetconfig" => {
                let res = crate::fs::journal::atomic_save_file("C:/YASMIN", "CONFIG.INI", b"THEME=0\nDARK=0\n");
                self.show_toast("Recuperação", if res.is_ok() { "CONFIG.INI restaurado com backup!" } else { "Falha ao restaurar CONFIG.INI" });
                self.redraw_all(sh);
                ClickAction::None
            }
            "setup" | "oobe" => { self.reopen_setup(sh); ClickAction::None }
            "space" | "spaceanalyzer" | "analisador" | "serenity" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::SpaceAnalyzer, sh); ClickAction::None }
            "crash" | "crashreporter" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::CrashReporter, sh); ClickAction::None }
            "theme" | "tema" | "themeeditor" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::ThemeEditor, sh); ClickAction::None }
            "about" | "sobre" | "help" | "ajuda" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::AboutHelp, sh); ClickAction::None }
            "launch" | "launchserver" | "associacoes" => { self.open_serenity_tool(super::serenity_pack::SerenityTab::LaunchServer, sh); ClickAction::None }
            "pledge" | "unveil" | "sandbox" | "extra" => { self.open_extra_tool(super::serenity_extra::ExtraTab::PledgeUnveil, sh); ClickAction::None }
            "spice" | "spiceagent" | "ssh" | "sshd" => { self.open_extra_tool(super::serenity_extra::ExtraTab::SpiceSsh, sh); ClickAction::None }
            "charmap" | "charactermap" | "mapa" => { self.open_extra_tool(super::serenity_extra::ExtraTab::CharacterMap, sh); ClickAction::None }
            "3d" | "3dviewer" | "viewer3d" | "obj" => { self.open_extra_tool(super::serenity_extra::ExtraTab::Viewer3D, sh); ClickAction::None }
            "font" | "fonteditor" | "fonte" => { self.open_extra_tool(super::serenity_extra::ExtraTab::FontEditor, sh); ClickAction::None }
            "dev" | "devcenter" | "puter" | "kv" | "kvstore" => { self.open_dev_center(super::puter_pack::DevTab::KvStore, sh); ClickAction::None }
            "sdk" | "syscalls" => { self.open_dev_center(super::puter_pack::DevTab::SdkSyscalls, sh); ClickAction::None }
            "whoami" => { self.open_dev_center(super::puter_pack::DevTab::SessionInfo, sh); ClickAction::None }
            "telemetry" | "telemetria" => { self.open_dev_center(super::puter_pack::DevTab::AppTelemetry, sh); ClickAction::None }
            "ai" | "ia" | "aimodels" | "ollama-mon" => { self.open_dev_center(super::puter_pack::DevTab::AiModels, sh); ClickAction::None }
            "apps" | "registro" | "installed" => { self.open_puter_registry(super::puter_registry::RegistryTab::InstalledApps, sh); ClickAction::None }
            "watcher" | "devwatcher" => { self.open_puter_registry(super::puter_registry::RegistryTab::FileWatcher, sh); ClickAction::None }
            "thumbs" | "miniaturas" | "cache" => { self.open_puter_registry(super::puter_registry::RegistryTab::Thumbnails, sh); ClickAction::None }
            "services" | "servicos" | "serverinfo" | "dropzone" => { self.open_puter_registry(super::puter_registry::RegistryTab::ServicesDrop, sh); ClickAction::None }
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
            "browser" | "chrome" => self.launch_internet(sh),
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
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        let bg = if aurora { pal.window_bg } else if self.dark_theme { (24, 30, 40) } else { (242, 246, 252) };
        let title_col = if aurora { pal.text } else if self.dark_theme { (214, 232, 252) } else { (22, 50, 86) };
        let sub_col = if aurora { pal.text_muted } else if self.dark_theme { (152, 174, 198) } else { (78, 98, 122) };
        let lbl_col = if aurora { pal.text } else if self.dark_theme { (194, 218, 244) } else { (20, 42, 72) };
        let inp_bg = if aurora { pal.surface } else if self.dark_theme { (16, 22, 30) } else { (255, 255, 255) };
        let inp_fg = if aurora { pal.text } else if self.dark_theme { (232, 242, 255) } else { (16, 36, 62) };

        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), bh.saturating_sub(2), bg);
        if aurora {
            self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 2, pal.accent);
        }
        self.draw_text_bold(
            bx + 16,
            by + 14,
            if aurora {
                "KRunner — Executar aplicativo ou comando:"
            } else {
                "Digite o nome de um programa ou aplicativo do Yasmin OS:"
            },
            11,
            title_col,
            bw - 32,
        );
        self.draw_text_aa(bx + 16, by + 32, "Exemplos: cmd, regedit, chrome, chess, racing, draw, solitaire, slides", 10, sub_col, bw - 32);

        self.draw_text_bold(bx + 16, by + 62, "Abrir:", 12, lbl_col, 54);
        self.fill_rect(bx + 68, by + 56, bw.saturating_sub(86), 28, if aurora { pal.accent } else { (76, 134, 198) });
        self.fill_rect(bx + 69, by + 57, bw.saturating_sub(88), 26, inp_bg);
        let disp = format!("{}|", self.run_input);
        self.draw_text_aa(bx + 76, by + 63, &disp, 12, inp_fg, bw.saturating_sub(100));

        if !self.run_last.is_empty() {
            let l = format!("Ultimo (clique p/ preencher): {}", self.run_last);
            self.draw_text_aa(bx + 16, by + 94, &l, 10, sub_col, bw - 32);
        }

        let (mx, my) = (self.cursor_x, self.cursor_y);
        let ok_x = bx + bw.saturating_sub(196);
        let ca_x = bx + bw.saturating_sub(100);
        let ok_hov = mx >= ok_x && mx < ok_x + 86 && my >= by + 116 && my < by + 144;
        let ca_hov = mx >= ca_x && mx < ca_x + 84 && my >= by + 116 && my < by + 144;
        if aurora {
            self.draw_text_aa(bx + 16, by + 123, "[Esc] Fechar", 10, pal.text_muted, 96);
        }
        if aurora {
            self.fill_rect(ok_x, by + 116, 86, 28, if ok_hov { pal.accent_hover } else { pal.accent });
        } else {
            self.fill_vgrad(ok_x, by + 116, 86, 28, if ok_hov { (78, 162, 238) } else { (54, 136, 212) }, (28, 92, 162));
        }
        self.draw_text_bold(bx + bw.saturating_sub(168), by + 123, "OK", 12, (255, 255, 255), 50);
        self.fill_rect(ca_x, by + 116, 84, 28, if aurora { if ca_hov { pal.accent_soft } else { pal.border } } else if ca_hov { (134, 152, 174) } else { (112, 128, 148) });
        self.draw_text_bold(bx + bw.saturating_sub(84), by + 123, "Cancelar", 11, if aurora { pal.text } else { (255, 255, 255) }, 68);
    }

    pub(super) fn handle_run_dialog_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 90 && ly <= 110 && !self.run_last.is_empty() {
            self.run_input = self.run_last.clone();
            self.redraw_all(sh);
            return ClickAction::None;
        }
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

        let bg = if self.dark_theme { (22, 28, 38) } else { (246, 250, 255) };
        let card_act = if self.dark_theme { (36, 56, 82) } else { (216, 236, 255) };
        let card_idle = if self.dark_theme { (30, 38, 50) } else { (236, 242, 250) };
        let name_col = if self.dark_theme { (224, 238, 255) } else { (20, 48, 86) };
        let desc_col = if self.dark_theme { (156, 178, 204) } else { (74, 96, 122) };
        self.fill_rect(bx + 1, by + 49, bw.saturating_sub(2), bh.saturating_sub(50), bg);

        let accounts = [
            ("Pedro", "Administrador • C:\\USERS\\PEDRO", (42, 134, 224), "P"),
            ("Convidado", "Conta Padrao • C:\\USERS\\CONVIDADO", (134, 68, 198), "C"),
            ("YasminDev", "Desenvolvedor • C:\\USERS\\YASMINDEV", (36, 152, 92), "Y"),
        ];
        let (mx, my) = (self.cursor_x, self.cursor_y);
        for (i, (name, desc, col, init)) in accounts.iter().enumerate() {
            let ay = by + 62 + i * 52;
            let active = self.user_name.eq_ignore_ascii_case(name);
            self.fill_rect(bx + 16, ay, bw.saturating_sub(32), 44, if active { card_act } else { card_idle });
            self.fill_rect(bx + 24, ay + 8, 28, 28, *col);
            self.draw_text_bold(bx + 33, ay + 14, init, 13, (255, 255, 255), 18);
            self.draw_text_bold(bx + 62, ay + 7, name, 12, name_col, 200);
            self.draw_text_aa(bx + 62, ay + 24, desc, 10, desc_col, 260);
            let bx_btn = bx + bw.saturating_sub(114);
            let hov = !active && mx >= bx_btn && mx < bx_btn + 88 && my >= ay + 10 && my < ay + 34;
            let btn_col = if active { (36, 142, 78) } else if hov { (66, 132, 208) } else { (48, 106, 174) };
            self.fill_rect(bx_btn, ay + 10, 88, 24, btn_col);
            self.draw_text_bold(bx + bw.saturating_sub(100), ay + 15, if active { "Ativo" } else { "Trocar" }, 11, (255, 255, 255), 70);
        }

        // Botao Modo Nao Perturbe (Focus Assist)
        let dnd_hov = mx >= bx + 16 && mx < bx + 240 && my >= by + 226 && my < by + 254;
        let dnd_col = if self.dnd_mode {
            if dnd_hov { (204, 68, 86) } else { (176, 54, 72) }
        } else if dnd_hov {
            (88, 114, 148)
        } else {
            (68, 88, 118)
        };
        self.fill_rect(bx + 16, by + 226, 224, 28, dnd_col);
        self.draw_text_bold(bx + 28, by + 233, if self.dnd_mode { "Desligar Nao Perturbe" } else { "Ativar Modo Nao Perturbe" }, 11, (255, 255, 255), 204);
    }

    pub(super) fn handle_users_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        let names = ["Pedro", "Convidado", "YasminDev"];
        for i in 0..3 {
            let ay = 62 + i * 52;
            if ly >= ay && ly <= ay + 44 && lx >= bw.saturating_sub(114) {
                let target = names[i];
                let need_auth = self.password_required() && target.eq_ignore_ascii_case("Pedro") && !self.user_name.eq_ignore_ascii_case("Pedro");
                crate::gui::clipboard::clear();
                self.user_name = String::from(target);
                if fat32::is_mounted() {
                    let root = fat32::root_cluster();
                    if let Some(udir) = fat32::find_entry(root, "USERS").filter(|e| e.is_dir) {
                        let _ = fat32::create_dir(udir.first_cluster, &target.to_ascii_uppercase());
                    }
                }
                if need_auth {
                    self.lock_session(sh);
                    return ClickAction::None;
                }
                self.show_toast("Contas de Usuario", &format!("Sessao alternada para {}!", target));
                self.redraw_all(sh);
                return ClickAction::None;
            }
        }
        if ly >= 226 && ly <= 254 && lx >= 16 && lx <= 240 {
            self.toggle_quiet(sh);
        }
        ClickAction::None
    }
}
