use alloc::format;
use alloc::string::String;

use super::{Desktop, WindowId};
use crate::gui::{gfx, qoi};
use crate::shell::Shell;

impl Desktop {
    pub(super) fn window_top_chrome_h(&self, id: WindowId) -> usize {
        if self.is_hyper() {
            // #62: Sleeker, lower title bar height for Hyper headerless feel
            match id {
                WindowId::Explorer | WindowId::SysMonitor => 64,
                _ => 30,
            }
        } else if self.is_aurora() {
            match id {
                WindowId::Explorer | WindowId::SysMonitor => 68,
                _ => 34,
            }
        } else {
            match id {
                WindowId::Explorer | WindowId::SysMonitor => 64,
                _ => 30,
            }
        }
    }

    pub(super) fn window_title(&self, id: WindowId, sh: &Shell) -> String {
        match id {
            WindowId::Explorer => self.explorer_title(),
            WindowId::SysMonitor => String::from("Central de Boas-Vindas"),
            WindowId::Notepad => format!("{} - Bloco de Notas", self.notepad.filename),
            WindowId::Console => format!("Terminal [{} / {}] - {}",self.terminal_tab+1,self.terminal_tabs.len()+1,sh.cwd_path),
            WindowId::Personalize => String::from("Personalizar Aparência e Wallpaper"),
            WindowId::PhotoViewer => format!("{} - Galeria de Fotos", self.photo_name),
            WindowId::ControlPanel => String::from("Painel de Controle"),
            WindowId::Updater => String::from("Yasmin Update (GitHub)"),
            WindowId::Store => String::from("Yasmin Store"),
            WindowId::Osk => String::from("Teclado Virtual (OSK)"),
            WindowId::TaskManager => String::from("Gerenciador de Tarefas do Yasmin OS"),
            WindowId::MediaPlayer => String::from("Yasmin Media Player 11"),
            WindowId::CalcSheet => String::from("Yasmin Calc - Planilha Eletrônica (.CSV)"),
            WindowId::DiskManager => String::from("Gerenciador de Discos e Partições GPT"),
            WindowId::WordPad => String::from("Yasmin WordPad - Editor Rich Text"),
            WindowId::Assistant => String::from("Yasmin Assistant (AI Local)"),
            WindowId::Firewall => String::from("Yasmin Firewall & Monitor de Rede"),
            WindowId::CodeEditor => format!("Yasmin Code IDE - {}", self.code_filename),
            WindowId::ClockApp => String::from("Relógio, Cronômetro & Alarme Aero"),
            WindowId::WeiBench => String::from("Índice de Experiência do Yasmin OS (Vista WEI)"),
            WindowId::RegEdit => String::from("Yasmin RegEdit - Editor do Registro Win32"),
            WindowId::MailApp => String::from("Yasmin Mail - Caixa de Entrada"),
            WindowId::VaultApp => String::from("Yasmin Vault - Cofre Criptografado SHA-256"),
            WindowId::HexView => String::from("HexView - Inspetor ELF64 / PE32+"),
            WindowId::DevMgr => String::from("Gerenciador de Dispositivos (Vista)"),
            WindowId::CalendarApp => String::from("Windows Calendar - Agenda Mensal"),
            WindowId::DefragApp => String::from("Desfragmentador e Saúde de Disco C:\\"),
            WindowId::NewsApp => String::from("Yasmin News - Manchetes RSS"),
            WindowId::StickyNote => String::from("Nota Rápida (Sticky Note)"),
            WindowId::RestoreApp => String::from("Backup e Restauração do Sistema"),
            WindowId::ResMon => String::from("Monitor de Recursos"),
            WindowId::SlidesApp => String::from("Yasmin Slides 2007"),
            WindowId::SchedulerApp => String::from("Agendador de Tarefas"),
            WindowId::PdfReader => String::from("Yasmin Reader (PDF)"),
            WindowId::Magnifier => String::from("Lupa Vista (200%)"),
            WindowId::RunDialog => String::from("Executar... (Win+R)"),
            WindowId::UsersApp => String::from("Contas de Usuário do Yasmin OS"),
            WindowId::App(slot) => {
                let title = crate::gui::app_host::slot_title_and_kind(slot).0;
                if crate::sched::is_window_unresponsive(slot) {
                    format!("{} (Não está respondendo)", title)
                } else {
                    title
                }
            }
        }
    }

    pub(super) fn draw_window(&mut self, id: WindowId, sh: &Shell) {
        if self.minimized[id.index()] && self.flip3d.is_none() { return; }
        let mut r = self.rects[id.index()];
        let anim = self.win_anim[id.index()] as usize;
        if anim < 255 && self.flip3d.is_none() {
            // Curva ease-out suave estilo DWM Windows Vista (leve zoom-in + subida suave)
            let rem = 255 - anim;
            let ease = (rem * rem) / 255;
            let shrink_x = (r.w * ease) / 4800;
            let shrink_y = (r.h * ease) / 4800;
            r.x = r.x.saturating_add(shrink_x / 2);
            r.y = r.y.saturating_add(ease / 14).min(self.bar_y.saturating_sub(r.h));
            r.w = r.w.saturating_sub(shrink_x).max(200);
            r.h = r.h.saturating_sub(shrink_y).max(120);
        }
        let is_active = self.flip3d.is_some() || self.top_visible_window() == Some(id);
        let top_h = self.window_top_chrome_h(id);
        let border = 8usize;

        // 1. Sombra suave DWM (em 2 camadas no Hyper para janela ativa #63)
        if self.is_hyper() && is_active && !self.hyper_reduced_fx && self.flip3d.is_none() {
            self.fill_aurora_round_rect(
                r.x.saturating_sub(4),
                r.y + 6,
                r.w + 8,
                r.h + 4,
                (0, 0, 0),
                62,
                16,
            );
            self.fill_aurora_round_rect(
                r.x.saturating_sub(1),
                r.y + 2,
                r.w + 2,
                r.h + 2,
                (0, 0, 0),
                84,
                15,
            );
        } else {
            gfx::draw_soft_shadow(
                self.back_buf, self.width, self.height,
                r.x as i32, r.y as i32, r.w as i32, r.h as i32,
                self.bar_y, is_active,
            );
        }

        // 2. Desfoque 2-pass real (apenas no Aero; Aurora/Hyper usam superficie limpa sem blur)
        if !self.is_aurora() && !self.is_hyper() {
            let rad = self.aero.blur;
            self.blur_rect(r.x, r.y, r.w, top_h, rad);
            self.blur_rect(r.x, r.y + top_h, border, r.h.saturating_sub(top_h), rad);
            self.blur_rect(r.x + r.w.saturating_sub(border), r.y + top_h, border, r.h.saturating_sub(top_h), rad);
            self.blur_rect(r.x, r.y + r.h.saturating_sub(border), r.w, border, rad);
        }

        self.glass_frame(id,r,top_h,is_active);
        self.caption_buttons(id,r,is_active);

        // 5. Mini icone RGBA real + Titulo nitido com halo branco Aero
        let (ix, iy) = ((r.x + 11) as i32, (r.y + 6) as i32);
        match id {
            WindowId::Explorer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, ix, iy),
            WindowId::SysMonitor => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, ix + 1, iy + 1),
            WindowId::Notepad | WindowId::WordPad | WindowId::CodeEditor => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, ix, iy),
            WindowId::Console => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console_mini, ix, iy + 1),
            WindowId::Personalize => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, ix, iy + 1),
            WindowId::PhotoViewer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, ix, iy),
            WindowId::ControlPanel | WindowId::Updater | WindowId::Osk | WindowId::TaskManager | WindowId::DiskManager | WindowId::Firewall | WindowId::ClockApp | WindowId::WeiBench | WindowId::RegEdit | WindowId::HexView | WindowId::DevMgr | WindowId::DefragApp | WindowId::RestoreApp | WindowId::ResMon | WindowId::SchedulerApp | WindowId::Magnifier | WindowId::RunDialog | WindowId::UsersApp => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, ix, iy + 1),
            WindowId::Store | WindowId::MediaPlayer | WindowId::CalcSheet | WindowId::Assistant | WindowId::MailApp | WindowId::VaultApp | WindowId::CalendarApp | WindowId::NewsApp | WindowId::StickyNote | WindowId::SlidesApp | WindowId::PdfReader => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, ix + 1, iy + 1),
            WindowId::App(slot) => {
                let (_, is_win) = crate::gui::app_host::slot_title_and_kind(slot);
                if is_win {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp_mini, ix, iy + 1);
                } else {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, ix + 1, iy + 1);
                }
            }
        }

        let title_str = self.window_title(id,sh);
        let tabs=matches!(id,WindowId::Explorer|WindowId::Console);
        if self.is_aurora() || self.is_hyper() {
            let pal = self.ui_palette();
            self.draw_text_aa(
                r.x + 34,
                r.y + super::aurora::metrics::SPACE_2 + 1,
                &title_str,
                super::aurora::metrics::FONT_TITLE,
                if is_active { pal.text } else { pal.text_muted },
                r.w.saturating_sub(if tabs { 280 } else { 148 }),
            );
        } else {
            self.draw_text_aero_title_state(r.x + 34, r.y + 7, &title_str, 13, r.w.saturating_sub(if tabs{280}else{148}), is_active);
        }
        if tabs {
            let buttons = Self::tab_buttons(r);
            let aurora = self.is_aurora() || self.is_hyper();
            let pal = self.ui_palette();
            for (i, label) in ["+ Aba", "Trocar", "- Aba"].iter().enumerate() {
                let bx = buttons[i].x;
                let hov = buttons[i].contains(self.cursor_x, self.cursor_y);
                if aurora {
                    self.fill_rect(bx, r.y + 3, 43, 19, if hov { pal.accent } else { pal.border });
                    self.fill_rect(bx + 1, r.y + 4, 41, 17, if hov { pal.accent_soft } else { pal.surface });
                    self.draw_text_aa(bx + 5, r.y + 5, label, super::aurora::metrics::FONT_SMALL, pal.text, 37);
                } else {
                    self.fill_rect_alpha(bx, r.y + 3, 43, 19, if hov { (48, 128, 188) } else { (29, 59, 82) }, if hov { 180 } else { 116 });
                    self.fill_rect_alpha(bx + 1, r.y + 4, 41, 17, if hov { (246, 252, 255) } else { (233, 246, 255) }, if hov { 205 } else { 152 });
                    self.fill_rect_alpha(bx + 1, r.y + 4, 41, 8, (255, 255, 255), 92);
                    self.draw_text_aa(bx + 5, r.y + 6, label, 11, (16, 36, 56), 37);
                }
            }
        }

        // 6. Barra de Navegacao DWM sobre o vidro (orbs 4x supersampled < e > + breadcrumb translucido!)
        if id==WindowId::Explorer {self.draw_explorer_navigation(r);} else if id==WindowId::SysMonitor {
            let nav_y = r.y + 34;
            for i in 0..2 {
                let bx = r.x + 10 + 28 * i;
                if (bx..bx + 26).contains(&self.cursor_x) && (nav_y..nav_y + 26).contains(&self.cursor_y) {
                    self.fill_rect_alpha(bx, nav_y, 26, 26, (148, 214, 255), 96);
                }
            }
            for (i, icon) in [&self.theme.nav_back, &self.theme.nav_fwd].iter().enumerate() {
                let bx = r.x + 10 + 28 * i;
                qoi::blit_rgba(self.back_buf, self.width, self.height, icon, bx as i32, nav_y as i32);
            }

            let addr_x = r.x + 70;
            let srch_w = 158usize.min(r.w / 4);
            let addr_w = r.w.saturating_sub(78 + srch_w + 16);
            let modern = self.is_aurora() || self.is_hyper();
            let pal = self.ui_palette();
            let (bar_bd, bar_bg, bar_fg, bar_mut) = if modern {
                (pal.border, pal.surface, pal.text, pal.text_muted)
            } else {
                ((48, 86, 118), (255, 255, 255), (20, 44, 72), (83, 99, 114))
            };
            let bar_alpha = if modern { 248 } else { 218 };
            self.fill_rect_alpha(addr_x, nav_y + 2, addr_w, 22, bar_bd, if modern { 255 } else { 165 });
            self.fill_rect_alpha(addr_x + 1, nav_y + 3, addr_w.saturating_sub(2), 20, bar_bg, bar_alpha);
            let breadcrumb=String::from("Sistema e Manutenção  >  Central de Boas-Vindas");
            self.draw_text_aa(addr_x + 10, nav_y + 6, &breadcrumb, super::aurora::metrics::FONT_SMALL, bar_fg, addr_w.saturating_sub(18));

            let sx = addr_x + addr_w + 6;
            self.fill_rect_alpha(sx, nav_y + 2, srch_w, 22, bar_bd, if modern { 255 } else { 165 });
            self.fill_rect_alpha(sx + 1, nav_y + 3, srch_w.saturating_sub(2), 20, bar_bg, bar_alpha);
            self.draw_text_aa(sx + 9, nav_y + 6, "Pesquisar", super::aurora::metrics::FONT_SMALL, bar_mut, srch_w.saturating_sub(28));
            let (lx, ly) = ((sx + srch_w - 15) as i32, (nav_y + 11) as i32);
            for d in 0..5 {
                gfx::blend_px(self.back_buf, self.width, self.height, lx + d, ly - 4, (54, 126, 188), 240);
                gfx::blend_px(self.back_buf, self.width, self.height, lx + d, ly + 2, (54, 126, 188), 240);
                gfx::blend_px(self.back_buf, self.width, self.height, lx - 1, ly - 3 + d, (54, 126, 188), 240);
                gfx::blend_px(self.back_buf, self.width, self.height, lx + 5, ly - 3 + d, (54, 126, 188), 240);
            }
            gfx::draw_line_buf(self.back_buf, self.width, self.height, lx + 4, ly + 2, lx + 8, ly + 6, (44, 104, 162), 255);
        }

        // 7. Recesso interno branco nitido
        let (bx, bby, bw, bbh) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2), r.h.saturating_sub(top_h + border));
        let (recess_rim, recess_alpha) = match (self.dark_theme, is_active) {
            (true, true) => ((212, 182, 255), 118),
            (true, false) => ((162, 178, 202), 54),
            (false, true) => ((232, 214, 255), 186),
            (false, false) => ((216, 224, 236), 112),
        };
        let recess_border = if is_active { (78, 56, 126) } else { (92, 108, 128) };
        self.fill_rect_alpha(bx.saturating_sub(1), bby.saturating_sub(1), bw + 2, bbh + 2, recess_rim, recess_alpha);
        self.fill_rect(bx, bby, bw, bbh, recess_border);
        let recess_bg = if self.dark_theme { (20, 26, 36) } else { (255, 255, 255) };
        self.fill_rect(bx + 1, bby + 1, bw.saturating_sub(2), bbh.saturating_sub(2), recess_bg);

        match id {
            WindowId::Explorer => {
                self.draw_explorer_content(bx, bby, bw, bbh);
                self.draw_explorer_addr_error(r);
            }
            WindowId::SysMonitor => self.draw_welcome_center_content(bx, bby, bw, bbh),
            WindowId::Notepad => self.draw_notepad_content(bx, bby, bw, bbh),
            WindowId::Console => self.draw_console_inner(bx, bby, bw, bbh, sh),
            WindowId::Personalize => self.draw_personalize_content(bx, bby, bw, bbh),
            WindowId::PhotoViewer => self.draw_photo_viewer_content(bx, bby, bw, bbh),
            WindowId::ControlPanel => self.draw_control_panel_content(bx, bby, bw, bbh),
            WindowId::Updater => self.draw_updater_content(bx, bby, bw, bbh),
            WindowId::Store => self.draw_store_content(bx, bby, bw, bbh),
            WindowId::Osk => self.draw_osk_content(bx, bby, bw, bbh),
            WindowId::TaskManager => self.draw_taskmgr_content(bx, bby, bw, bbh, sh),
            WindowId::MediaPlayer => self.draw_media_player_content(bx, bby, bw, bbh),
            WindowId::CalcSheet => self.draw_calc_content(bx, bby, bw, bbh),
            WindowId::DiskManager => self.draw_disk_manager_content(bx, bby, bw, bbh),
            WindowId::WordPad => self.draw_wordpad_content(bx, bby, bw, bbh),
            WindowId::Assistant => self.draw_assistant_content(bx, bby, bw, bbh),
            WindowId::Firewall => self.draw_firewall_content(bx, bby, bw, bbh),
            WindowId::CodeEditor => self.draw_code_editor_content(bx, bby, bw, bbh),
            WindowId::ClockApp => self.draw_clock_app_content(bx, bby, bw, bbh),
            WindowId::WeiBench => self.draw_wei_content(bx, bby, bw, bbh),
            WindowId::RegEdit => self.draw_regedit_content(bx, bby, bw, bbh),
            WindowId::MailApp => self.draw_mail_content(bx, bby, bw, bbh),
            WindowId::VaultApp => self.draw_vault_content(bx, bby, bw, bbh),
            WindowId::HexView => self.draw_hexview_content(bx, bby, bw, bbh),
            WindowId::DevMgr => self.draw_devmgr_content(bx, bby, bw, bbh),
            WindowId::CalendarApp => self.draw_calendar_content(bx, bby, bw, bbh),
            WindowId::DefragApp => self.draw_defrag_content(bx, bby, bw, bbh),
            WindowId::NewsApp => self.draw_news_content(bx, bby, bw, bbh),
            WindowId::StickyNote => self.draw_sticky_content(bx, bby, bw, bbh),
            WindowId::RestoreApp => self.draw_restore_content(bx, bby, bw, bbh),
            WindowId::ResMon => self.draw_resmon_content(bx, bby, bw, bbh),
            WindowId::SlidesApp => self.draw_slides_content(bx, bby, bw, bbh),
            WindowId::SchedulerApp => self.draw_scheduler_content(bx, bby, bw, bbh),
            WindowId::PdfReader => self.draw_pdf_content(bx, bby, bw, bbh),
            WindowId::Magnifier => self.draw_magnifier_content(bx, bby, bw, bbh),
            WindowId::RunDialog => self.draw_run_dialog_content(bx, bby, bw, bbh),
            WindowId::UsersApp => self.draw_users_content(bx, bby, bw, bbh),
            WindowId::App(slot) => {
                self.draw_app_canvas_content(slot, bx, bby, bw, bbh);
                if crate::sched::is_window_unresponsive(slot) {
                    self.fill_rect_alpha(
                        bx + 1,
                        bby + 1,
                        bw.saturating_sub(2),
                        bbh.saturating_sub(2),
                        (242, 246, 252),
                        110,
                    );
                }
            }
        }
        if self.flip3d.is_none(){self.cache_window(id,r);}
    }

    pub(super) fn draw_vista_command_bar(&mut self, bx: usize, by: usize, bw: usize, text: &str) {
        let h = 26usize;
        if self.is_aurora() || self.is_hyper() {
            let pal = self.ui_palette();
            self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), h, pal.header);
            self.fill_rect(bx + 1, by + h, bw.saturating_sub(2), 1, pal.border);
            self.draw_text_aa(bx + 14, by + 6, text, super::aurora::metrics::FONT_BODY, pal.text, bw.saturating_sub(48));
            let (qx, qy) = (bx + bw.saturating_sub(24), by + 6);
            self.fill_aurora_round_rect(qx, qy, 16, 16, pal.accent, 255, if self.is_hyper() { 8 } else { 3 });
            self.draw_text_bold(qx + 5, qy + 1, "?", 11, (255, 255, 255), 10);
            return;
        }
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), h / 2, (64, 142, 168), (28, 98, 124));
        self.fill_vgrad(bx + 1, by + 1 + h / 2, bw.saturating_sub(2), h - h / 2, (12, 74, 98), (32, 118, 144));
        self.fill_rect_alpha(bx + 1, by + 1, bw.saturating_sub(2), 1, (196, 240, 252), 145);
        self.fill_rect(bx + 1, by + h, bw.saturating_sub(2), 1, (16, 62, 82));
        self.draw_text_shadow(bx + 14, by + 6, text, 12, (248, 253, 255), bw.saturating_sub(48));

        let (qx, qy) = ((bx + bw.saturating_sub(16)) as i32, (by + 13) as i32);
        gfx::draw_vista_round_orb(self.back_buf, self.width, self.height, qx, qy, 8, true);
        self.draw_text_bold((qx - 3) as usize, (qy - 6) as usize, "?", 11, (255, 255, 255), 10);
    }
}
