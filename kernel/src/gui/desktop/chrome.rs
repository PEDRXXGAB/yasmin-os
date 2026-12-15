use alloc::format;
use alloc::string::String;

use super::{Desktop, WindowId};
use crate::gui::{gfx, qoi};
use crate::shell::Shell;

impl Desktop {
    pub(super) fn window_top_chrome_h(id: WindowId) -> usize {
        match id {
            WindowId::Explorer | WindowId::SysMonitor => 64,
            _ => 30,
        }
    }

    /// Botao de legenda gel brilhante oficial do Windows Vista Aero (usado tambem em dialog.rs)
    pub(super) fn draw_vista_caption_btn(&mut self, x0: usize, y0: usize, bw: usize, bh: usize, is_close: bool, active: bool) {
        let wi = bw as i32;
        let hi = bh as i32;
        let split = (hi * 46) / 100;
        for ly in 0..hi {
            let top = ly < split;
            for lx in 0..wi {
                let cov = gfx::rrect_coverage(lx, ly, wi, hi, 0, if is_close { 3 } else { 2 });
                if cov == 0 { continue; }
                let edge = lx == 0 || lx == wi - 1 || ly == hi - 1;
                let inner = lx == 1 || lx == wi - 2 || ly == hi - 2;
                let (c, ba) = if edge {
                    ((20, 42, 62), 205u32)
                } else if inner && !is_close {
                    ((248, 253, 255), if active { 145u32 } else { 80u32 })
                } else if is_close {
                    if top {
                        if active { ((248, 174, 162), 232u32) } else { ((212, 164, 158), 185u32) }
                    } else if active {
                        let t = ((ly - split) * 255 / (hi - split).max(1)) as u32;
                        (gfx::lerp_rgb((196, 36, 26), (232, 92, 74), t), 240u32)
                    } else {
                        ((158, 96, 94), 185u32)
                    }
                } else if top {
                    ((244, 250, 255), if active { 165u32 } else { 115u32 })
                } else if active {
                    let t = ((ly - split) * 255 / (hi - split).max(1)) as u32;
                    (gfx::lerp_rgb((66, 114, 156), (118, 172, 214), t), 155u32)
                } else {
                    ((118, 144, 166), 115u32)
                };
                self.blend_px(x0 + lx as usize, y0 + ly as usize, c.0, c.1, c.2, ((cov as u32 * ba) / 255) as u8);
            }
        }
    }

    pub(super) fn draw_window(&mut self, id: WindowId, sh: &Shell) {
        if self.minimized[id.index()] { return; }
        let mut r = self.rects[id.index()];
        let anim = self.win_anim[id.index()] as usize;
        if anim < 255 {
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
        let is_active = self.top_visible_window() == Some(id);
        let top_h = Self::window_top_chrome_h(id);
        let border = 8usize;

        // 1. Sombra suave DWM
        gfx::draw_soft_shadow(
            self.back_buf, self.width, self.height,
            r.x as i32, r.y as i32, r.w as i32, r.h as i32,
            self.bar_y, is_active,
        );

        // 2. Desfoque 2-pass real (vidro fosco fino cristalino do Vista!)
        let rad = self.aero.blur;
        self.blur_rect(r.x, r.y, r.w, top_h, rad);
        self.blur_rect(r.x, r.y + top_h, border, r.h.saturating_sub(top_h), rad);
        self.blur_rect(r.x + r.w.saturating_sub(border), r.y + top_h, border, r.h.saturating_sub(top_h), rad);
        self.blur_rect(r.x, r.y + r.h.saturating_sub(border), r.w, border, rad);

        // 3. Vidro Aero CRISTALINO (com cor personalizavel do usuario!)
        let (glass_main, glass_top) = self.glass_tint_colors();
        let wi = r.w as i32;
        let hi = r.h as i32;
        for y in r.y..(r.y + r.h).min(self.bar_y) {
            let ly = (y - r.y) as i32;
            let in_center_y = (ly as usize) >= top_h && (ly as usize) < r.h.saturating_sub(border);
            for x in r.x..(r.x + r.w).min(self.width) {
                let lx = (x - r.x) as i32;
                if in_center_y && (lx as usize) >= border && (lx as usize) < r.w.saturating_sub(border) {
                    continue;
                }
                let cov = gfx::rrect_coverage(lx, ly, wi, hi, 6, 3);
                if cov == 0 { continue; }

                let outer = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1 || cov < 200;
                let inner = lx == 1 || lx == wi - 2 || ly == 1 || ly == hi - 2;

                let (c, a_raw) = if outer {
                    ((22, 46, 66), if is_active { 195u32 } else { 140u32 })
                } else if inner {
                    ((255, 255, 255), if is_active { 215u32 } else { 145u32 })
                } else if ly < 14 {
                    // Reflexo branco suave de vidro no topo da janela (identico ao Vista!)
                    let t = (ly * 255 / 14) as u32;
                    (gfx::lerp_rgb((248, 253, 255), glass_top, t), if is_active { 108u32 } else { 78u32 })
                } else {
                    // Vidro cristalino com a tonalidade escolhida em Personalizar!
                    let diag = lx + ly * 3;
                    let soft_glint = diag > 120 && diag < 260;
                    if soft_glint {
                        ((235, 249, 255), if is_active { 78u32 } else { 52u32 })
                    } else if is_active {
                        (glass_main, 68u32)
                    } else {
                        ((214, 228, 238), 48u32)
                    }
                };
                let a_raw=if id==WindowId::Explorer && !outer && !inner {a_raw*2/3} else {a_raw};
                let alpha = if outer || inner {a_raw} else {255 - (255-a_raw)*self.aero.transparency/100};
                self.blend_px(x, y, c.0, c.1, c.2, ((cov as u32 * alpha) / 255) as u8);
            }
        }

        // 4. Capsula colada no topo Vista Aero: [ — ][ □ ][ × ] (altura 18px, sem buracos!)
        let by = r.y + 1;
        let bh = 18usize;
        let close_w = 43usize;
        let cap_w = 26usize;
        let close_x = r.x + r.w - border - close_w;
        let max_x = close_x - cap_w + 1;
        let min_x = max_x - cap_w + 1;

        if is_active {
            self.fill_rect_alpha(close_x.saturating_sub(1), by, close_w + 2, bh + 2, (238, 62, 48), 32);
        }

        self.draw_vista_caption_btn(min_x, by, cap_w, bh, false, is_active);
        self.fill_rect(min_x + 9, by + 12, 8, 2, (32, 52, 72));
        self.fill_rect(min_x + 9, by + 11, 8, 2, (255, 255, 255));

        self.draw_vista_caption_btn(max_x, by, cap_w, bh, false, is_active);
        self.fill_rect(max_x + 8, by + 5, 10, 9, (32, 52, 72));
        self.fill_rect(max_x + 8, by + 4, 10, 9, (255, 255, 255));
        self.fill_rect(max_x + 10, by + 7, 6, 4, (86, 138, 180));

        self.draw_vista_caption_btn(close_x, by, close_w, bh, true, is_active);
        let (xc, yc) = ((close_x + 18) as i32, (by + 5) as i32);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, xc, yc + 1, xc + 6, yc + 7, (76, 16, 12), 170);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, xc + 6, yc + 1, xc, yc + 7, (76, 16, 12), 170);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, xc, yc, xc + 6, yc + 6, (255, 255, 255), 255);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, xc + 1, yc, xc + 7, yc + 6, (255, 255, 255), 255);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, xc + 6, yc, xc, yc + 6, (255, 255, 255), 255);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, xc + 7, yc, xc + 1, yc + 6, (255, 255, 255), 255);

        // 5. Mini icone RGBA real + Titulo nitido com halo branco Aero
        let (ix, iy) = ((r.x + 11) as i32, (r.y + 6) as i32);
        match id {
            WindowId::Explorer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, ix, iy),
            WindowId::SysMonitor => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, ix + 1, iy + 1),
            WindowId::Notepad | WindowId::WordPad | WindowId::CodeEditor => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, ix, iy),
            WindowId::Console => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console_mini, ix, iy + 1),
            WindowId::Personalize => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, ix, iy + 1),
            WindowId::PhotoViewer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, ix, iy),
            WindowId::ControlPanel | WindowId::Updater | WindowId::Osk | WindowId::TaskManager | WindowId::DiskManager | WindowId::Firewall | WindowId::ClockApp | WindowId::WeiBench | WindowId::RegEdit | WindowId::HexView | WindowId::DevMgr | WindowId::DefragApp => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, ix, iy + 1),
            WindowId::Store | WindowId::MediaPlayer | WindowId::CalcSheet | WindowId::Assistant | WindowId::MailApp | WindowId::VaultApp | WindowId::CalendarApp => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, ix + 1, iy + 1),
            WindowId::App(slot) => {
                let (_, is_win) = crate::gui::app_host::slot_title_and_kind(slot);
                if is_win {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp_mini, ix, iy + 1);
                } else {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, ix + 1, iy + 1);
                }
            }
        }

        let title_str = match id {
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
            WindowId::App(slot) => crate::gui::app_host::slot_title_and_kind(slot).0,
        };
        let tabs=matches!(id,WindowId::Explorer|WindowId::Console);
        self.draw_text_aero_title(r.x + 34, r.y + 7, &title_str, 13, r.w.saturating_sub(if tabs{280}else{148}));
        if tabs{
            let x=r.x+r.w-105-132;
            for (i,label) in ["+ Aba","Trocar","- Aba"].iter().enumerate(){
                if id==WindowId::Explorer {
                    let bx=x+i*44;
                    self.fill_rect_alpha(bx,r.y+3,43,19,(29,59,82),108);
                    self.fill_rect_alpha(bx+1,r.y+4,41,17,(233,246,255),145);
                    self.fill_rect_alpha(bx+1,r.y+4,41,8,(255,255,255),85);
                    self.draw_text_aa(bx+5,r.y+6,label,11,(16,36,56),37);
                }else{self.draw_text_bold(x+i*44,r.y+7,label,10,(24,43,69),42);}
            }
        }

        // 6. Barra de Navegacao DWM sobre o vidro (orbs 4x supersampled < e > + breadcrumb translucido!)
        if id==WindowId::Explorer {self.draw_explorer_navigation(r);} else if id==WindowId::SysMonitor {
            let nav_y = r.y + 30;
            qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.nav_back, (r.x + 10) as i32, nav_y as i32);
            qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.nav_fwd, (r.x + 38) as i32, nav_y as i32);

            let addr_x = r.x + 70;
            let srch_w = 158usize.min(r.w / 4);
            let addr_w = r.w.saturating_sub(78 + srch_w + 16);
            self.fill_rect_alpha(addr_x, nav_y + 2, addr_w, 22, (48, 86, 118), 165);
            self.fill_rect_alpha(addr_x + 1, nav_y + 3, addr_w.saturating_sub(2), 20, (255, 255, 255), 218);
            let breadcrumb=String::from("Sistema e Manutenção  >  Central de Boas-Vindas");
            self.draw_text_aa(addr_x + 10, nav_y + 6, &breadcrumb, 12, (20, 44, 72), addr_w.saturating_sub(18));

            let sx = addr_x + addr_w + 6;
            self.fill_rect_alpha(sx, nav_y + 2, srch_w, 22, (48, 86, 118), 165);
            self.fill_rect_alpha(sx + 1, nav_y + 3, srch_w.saturating_sub(2), 20, (255, 255, 255), 224);
            self.draw_text_aa(sx + 9, nav_y + 6, "Pesquisar", 12, (118, 138, 156), srch_w.saturating_sub(28));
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
        self.fill_rect_alpha(bx.saturating_sub(1), bby.saturating_sub(1), bw + 2, bbh + 2, (255, 255, 255), 145);
        self.fill_rect(bx, bby, bw, bbh, (86, 118, 144));
        let recess_bg = if self.dark_theme { (20, 26, 36) } else { (255, 255, 255) };
        self.fill_rect(bx + 1, bby + 1, bw.saturating_sub(2), bbh.saturating_sub(2), recess_bg);

        match id {
            WindowId::Explorer => self.draw_explorer_content(bx, bby, bw, bbh),
            WindowId::SysMonitor => self.draw_welcome_center_content(bx, bby, bw, bbh),
            WindowId::Notepad => self.draw_notepad_content(bx, bby, bw, bbh),
            WindowId::Console => self.draw_console_inner(bx, bby, bw, bbh, sh),
            WindowId::Personalize => self.draw_personalize_content(bx, bby, bw, bbh),
            WindowId::PhotoViewer => self.draw_photo_viewer_content(bx, bby, bw, bbh),
            WindowId::ControlPanel => self.draw_control_panel_content(bx, bby, bw, bbh),
            WindowId::Updater => self.draw_updater_content(bx, bby, bw, bbh),
            WindowId::Store => self.draw_store_content(bx, bby, bw, bbh),
            WindowId::Osk => self.draw_osk_content(bx, bby, bw, bbh),
            WindowId::TaskManager => self.draw_taskmgr_content(bx, bby, bw, bbh),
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
            WindowId::App(slot) => self.draw_app_canvas_content(slot, bx, bby, bw, bbh),
        }
        self.cache_window(id,r);
    }

    pub(super) fn draw_vista_command_bar(&mut self, bx: usize, by: usize, bw: usize, text: &str) {
        let h = 26usize;
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), h / 2, (74, 148, 166), (34, 112, 132));
        self.fill_vgrad(bx + 1, by + 1 + h / 2, bw.saturating_sub(2), h - h / 2, (14, 84, 104), (30, 116, 136));
        self.fill_rect_alpha(bx + 1, by + 1, bw.saturating_sub(2), 1, (200, 242, 250), 115);
        self.fill_rect(bx + 1, by + h, bw.saturating_sub(2), 1, (24, 68, 82));
        self.draw_text_shadow(bx + 14, by + 6, text, 12, (248, 253, 255), bw.saturating_sub(48));

        let (qx, qy) = ((bx + bw - 16) as i32, (by + 13) as i32);
        gfx::draw_vista_round_orb(self.back_buf, self.width, self.height, qx, qy, 8, true);
        self.draw_text_bold((qx - 3) as usize, (qy - 6) as usize, "?", 11, (255, 255, 255), 10);
    }
}
