//! Extras v2.1 do Yasmin OS:
//! Aero Peek, Cores do Vidro Aero, Protetor de Tela (Bolhas Aero),
//! Notificacoes Toast, Teclado Virtual (OSK), Yasmin Store e Lembretes (AGENDA.INI).

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use super::{ClickAction, Desktop, WindowId};
use crate::arch::idt;
use crate::drivers::keyboard::KeyEvent;
use crate::fs::fat32;
use crate::gui::{gfx, qoi};
use crate::serial::StackStr;
use crate::shell::Shell;

pub const GLASS_PALETTES: [(&str, (u8, u8, u8), (u8, u8, u8)); 8] = [
    ("Vermelho", (228, 72, 86), (252, 152, 162)),
    ("Laranja", (240, 134, 54), (255, 194, 136)),
    ("Amarelo", (236, 198, 56), (255, 232, 140)),
    ("Verde", (64, 196, 118), (144, 238, 182)),
    ("Ciano", (52, 188, 224), (148, 228, 250)),
    ("Azul", (58, 116, 232), (148, 186, 255)),
    ("Anil", (94, 72, 224), (168, 154, 255)),
    ("Roxo Yasmin", (164, 92, 240), (218, 174, 255)),
];

const OSK_ROWS: [&str; 4] = [
    "1234567890",
    "QWERTYUIOP",
    "ASDFGHJKL<",
    "ZXCVBNM .!",
];

impl Desktop {
    // ---- #8 CORES PERSONALIZAVEIS DO VIDRO AERO ----

    pub fn glass_tint_colors(&self) -> ((u8, u8, u8), (u8, u8, u8)) {
        if self.auto_glass {
            let tint=self.wallpaper_tint;
            return (tint,gfx::lerp_rgb(tint,(250,254,255),132));
        }
        if let Some(rgb) = self.custom_glass_rgb {
            return (rgb, gfx::lerp_rgb(rgb, (252, 254, 255), 118));
        }
        let idx = self.glass_tint.min(GLASS_PALETTES.len() - 1);
        (GLASS_PALETTES[idx].1, GLASS_PALETTES[idx].2)
    }

    pub(super) fn sample_wallpaper_color(&mut self) {
        self.lock_backdrop.clear();
        // Pick a dominant hue from a grid of samples. Shadows and neutral pixels
        // receive less weight so the glass remains legible on dark photographs.
        let mut bins = [[0u32;4];12];
        for y in 1..24 {
            for x in 1..32 {
                let rgb=self.bg_buf[(y*self.height/24)*self.width+x*self.width/32];
                let (r,g,b)=((rgb>>16)&255,(rgb>>8)&255,rgb&255);
                let hi=r.max(g).max(b);
                let lo=r.min(g).min(b);
                let range=hi-lo;
                if range<15 || hi<35{continue;}
                let (r,g,b)=(r as i32,g as i32,b as i32);
                let slope=if r==hi as i32{(g-b)*2}
                    else if g==hi as i32{4*range as i32+(b-r)*2}
                    else{8*range as i32+(r-g)*2};
                let bin=&mut bins[slope.div_euclid(range as i32).rem_euclid(12) as usize];
                let weight=range.min(96);
                for (slot,value) in bin[..3].iter_mut().zip([r,g,b]){*slot+=value as u32*weight;}
                bin[3]+=weight;
            }
        }
        let top=bins.iter().enumerate().max_by_key(|(i,_)|bins[*i][3]+bins[(*i+1)%12][3]).map_or(0,|(i,_)|i);
        let a=bins[top];let b=bins[(top+1)%12];
        let weight=a[3]+b[3];
        self.wallpaper_tint=if weight==0{(156,182,209)}else{
            let channel=|i:usize|((a[i]+b[i])/weight) as u8;
            gfx::lerp_rgb((channel(0),channel(1),channel(2)),(182,211,234),94)
        };
    }

    pub fn set_glass_tint(&mut self, idx: usize) {
        self.auto_glass=false;
        self.custom_glass_rgb = None;
        self.glass_tint = idx % GLASS_PALETTES.len();
        let (r, g, b) = GLASS_PALETTES[self.glass_tint].1;
        self.hex_input = format!("#{:02X}{:02X}{:02X}", r, g, b);
        self.hex_error = false;
        self.save_theme_to_disk();
        let name = GLASS_PALETTES[self.glass_tint].0;
        self.show_toast("Vidro Aero Atualizado", &format!("Cor aplicada: {}", name));
    }

    pub fn set_custom_glass_rgb(&mut self, rgb: (u8, u8, u8)) {
        self.auto_glass = false;
        self.custom_glass_rgb = Some(rgb);
        self.hex_input = format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2);
        self.hex_error = false;
        self.save_theme_to_disk();
    }

    // ---- #11 NOTIFICACOES TOAST ESTILO VISTA ----

    pub(super) fn draw_toast(&mut self) {
        if self.dnd_mode || self.tray_popup == Some(super::TrayPopup::Notifications) { return; }
        let Some((ref title, ref msg, until)) = self.toast else { return; };
        if idt::uptime_seconds() > until {
            self.toast = None;
            return;
        }
        let title_s = title.clone();
        let msg_s = msg.clone();
        let tw = 296usize.min(self.width.saturating_sub(24));
        let th = 64usize;
        let tx = self.width.saturating_sub(tw + 14);
        let ty = self.bar_y.saturating_sub(th + 12);

        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, tx as i32, ty as i32, tw as i32, th as i32, self.bar_y, true);
        if self.is_hyper() {
            // #111 & #112: Rounded capsule toast above the dock with circular icon & countdown bar
            let pal = self.ui_palette();
            let h_ty = self.height.saturating_sub(super::hyper::HYPER_DOCK_H + super::hyper::HYPER_DOCK_MARGIN_B + th + 14);
            self.fill_aurora_round_rect(tx, h_ty + 3, tw, th, (0, 0, 0), 86, 18);
            self.fill_aurora_round_rect(tx, h_ty, tw, th, pal.border, 235, 18);
            self.fill_aurora_round_rect(tx + 1, h_ty + 1, tw.saturating_sub(2), th.saturating_sub(2), pal.window_bg, 248, 17);
            self.fill_aurora_round_rect(tx + 12, h_ty + 14, 34, 34, pal.accent_soft, 255, 17);
            qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_mini, tx + 20, h_ty + 22, 18, 18);
            self.draw_text_bold(tx + 54, h_ty + 14, &title_s, 12, pal.text, tw.saturating_sub(66));
            self.draw_text_aa(tx + 54, h_ty + 32, &msg_s, 10, pal.text_muted, tw.saturating_sub(66));
            let rem = until.saturating_sub(idt::uptime_seconds()).min(5) as usize;
            let bar_track = tw.saturating_sub(28);
            let bar_w = (bar_track * rem) / 5;
            self.fill_aurora_round_rect(tx + 14, h_ty + th - 8, bar_track, 3, pal.surface_alt, 220, 1);
            if bar_w > 0 {
                self.fill_aurora_round_rect(tx + 14, h_ty + th - 8, bar_w, 3, pal.accent, 255, 1);
            }
            return;
        }
        if self.is_aurora() {
            let pal = self.ui_palette();
            self.fill_rect(tx, ty, tw, th, pal.border);
            self.fill_rect(tx + 1, ty + 1, tw.saturating_sub(2), th.saturating_sub(2), pal.window_bg);
            self.fill_rect(tx + 1, ty + 1, 3, th.saturating_sub(2), pal.accent);
            let rem = until.saturating_sub(idt::uptime_seconds()).min(5) as usize;
            let bar_w = (tw.saturating_sub(4) * rem) / 5;
            if bar_w > 0 {
                self.fill_rect(tx + 4, ty + th - 3, bar_w, 2, pal.accent);
            }
            qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, (tx + 12) as i32, (ty + 18) as i32);
            self.draw_text_bold(tx + 40, ty + 12, &title_s, 12, pal.text, tw - 52);
            self.draw_text_aa(tx + 40, ty + 32, &msg_s, 11, pal.text_muted, tw - 52);
            return;
        }
        self.blur_rect(tx, ty, tw, th, 5);
        let (glass_c, _) = self.glass_tint_colors();
        self.fill_rect_alpha(tx, ty, tw, th, (16, 26, 40), 220);
        // Subtle Vista top glass sheen + double specular rim (Aero #9)
        self.fill_rect_alpha(tx + 1, ty + 1, tw.saturating_sub(2), th / 3, (255, 255, 255), 24);
        self.fill_rect_alpha(tx, ty, 4, th, glass_c, 235);
        self.fill_rect_alpha(tx, ty, tw, 1, (228, 244, 255), 192);
        self.fill_rect_alpha(tx + 1, ty + 1, tw.saturating_sub(2), 1, (255, 255, 255), 72);
        self.fill_rect_alpha(tx, ty + th - 1, tw, 1, (8, 16, 24), 225);

        let rem = until.saturating_sub(idt::uptime_seconds()).min(5) as usize;
        let bar_w = (tw.saturating_sub(4) * rem) / 5;
        if bar_w > 0 {
            self.fill_rect_alpha(tx + 4, ty + th - 3, bar_w, 2, glass_c, 220);
        }

        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, (tx + 12) as i32, (ty + 18) as i32);
        self.draw_text_shadow_bold(tx + 40, ty + 12, &title_s, 12, (245, 252, 255), tw - 52);
        self.draw_text_aa(tx + 40, ty + 32, &msg_s, 11, (194, 224, 248), tw - 52);
    }

    // ---- #9 PROTETOR DE TELA ANIMADO (BOLHAS AERO) ----

    pub fn activate_screensaver(&mut self, sh: &Shell) {
        crate::gui::clipboard::clear();
        self.screensaver_active = true;
        self.menu_open = false;
        self.tray_popup = None;
        self.redraw_all(sh);
    }

    pub fn dismiss_screensaver(&mut self, sh: &Shell) {
        self.last_activity_sec = idt::uptime_seconds();
        if self.screensaver_active {
            self.screensaver_active = false;
            self.redraw_all(sh);
        }
    }

    pub(super) fn draw_screensaver(&mut self) {
        let t = idt::ticks() as usize;
        // Fundo escuro translucido sobre o papel de parede
        self.back_buf.copy_from_slice(self.bg_buf);
        self.fill_rect_alpha(0, 0, self.width, self.height, (6, 12, 24), 175);

        let colors: [(u8, u8, u8); 6] = [
            (92, 198, 255),
            (218, 112, 255),
            (96, 238, 178),
            (255, 134, 184),
            (138, 168, 255),
            (255, 206, 112),
        ];
        for i in 0..10usize {
            let rad = 26 + (i % 4) * 14;
            let span_x = self.width.saturating_sub(rad * 2 + 20).max(1);
            let span_y = self.height.saturating_sub(rad * 2 + 20).max(1);
            let vx = (t * (2 + (i % 3)) + i * 173) % (span_x * 2);
            let vy = (t * (1 + (i % 4)) + i * 119) % (span_y * 2);
            let cx = rad + 10 + if vx < span_x { vx } else { span_x * 2 - vx };
            let cy = rad + 10 + if vy < span_y { vy } else { span_y * 2 - vy };
            let col = colors[i % colors.len()];
            let r2 = (rad * rad) as i32;
            let inner_r2 = ((rad.saturating_sub(4)) * (rad.saturating_sub(4))) as i32;
            for dy in -(rad as i32)..=(rad as i32) {
                let py = cy as i32 + dy;
                if py < 0 || py >= self.height as i32 { continue; }
                for dx in -(rad as i32)..=(rad as i32) {
                    let d2 = dx * dx + dy * dy;
                    if d2 > r2 { continue; }
                    let px = cx as i32 + dx;
                    if px < 0 || px >= self.width as i32 { continue; }
                    if d2 >= inner_r2 {
                        self.blend_px(px as usize, py as usize, col.0, col.1, col.2, 195);
                    } else {
                        let hx = dx + (rad as i32) / 3;
                        let hy = dy + (rad as i32) / 3;
                        let hr = (rad as i32 / 4).max(4);
                        if hx * hx + hy * hy <= hr * hr {
                            self.blend_px(px as usize, py as usize, 255, 255, 255, 165);
                        } else {
                            self.blend_px(px as usize, py as usize, col.0, col.1, col.2, 46);
                        }
                    }
                }
            }
        }
        self.draw_text_shadow_bold(self.width / 2 - 140, self.height - 54, "Protetor de Tela - Bolhas Aero (Mova o mouse para sair)", 12, (226, 240, 255), 420);
    }

    // ---- #12 TECLADO VIRTUAL NA TELA (OSK) ----

    pub(super) fn draw_osk_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let (bg, key_edge, key_top, key_bot, key_fg, hov_top, hov_bot) = if self.dark_theme {
            ((20, 26, 36), (62, 78, 98), (42, 52, 68), (30, 38, 52), (232, 242, 255), (62, 92, 132), (44, 68, 102))
        } else {
            ((246, 250, 254), (148, 174, 198), (252, 254, 255), (222, 234, 246), (20, 48, 78), (218, 238, 255), (176, 212, 244))
        };
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), bh.saturating_sub(2), bg);
        self.draw_vista_command_bar(bx, by, bw, "Teclado Virtual (OSK)   •   Clique nas teclas para digitar");
        let start_y = by + 36;
        let kw = (bw.saturating_sub(32)) / 10;
        let kh = 34usize;
        let (mx, my) = (self.cursor_x, self.cursor_y);
        for (row_idx, row) in OSK_ROWS.iter().enumerate() {
            for (col_idx, ch) in row.chars().enumerate() {
                let kx = bx + 12 + col_idx * kw;
                let ky = start_y + row_idx * (kh + 6);
                let kw_box = kw.saturating_sub(4);
                let hovered = mx >= kx && mx < kx + kw_box && my >= ky && my < ky + kh;
                self.fill_rect(kx, ky, kw_box, kh, key_edge);
                self.fill_vgrad(
                    kx + 1,
                    ky + 1,
                    kw.saturating_sub(6),
                    kh - 2,
                    if hovered { hov_top } else { key_top },
                    if hovered { hov_bot } else { key_bot },
                );
                let mut lbl = StackStr::<4>::new();
                if ch == '<' {
                    let _ = lbl.write_str("BK");
                } else {
                    let _ = lbl.write_char(ch);
                }
                self.draw_text_bold(kx + kw / 2 - 7, ky + 9, lbl.as_str(), 12, key_fg, kw);
            }
        }
        // Barra de Espaco + Enter
        let sp_y = start_y + 4 * (kh + 6);
        let sp_w = (bw.saturating_sub(36)) * 65 / 100;
        let sp_hov = mx >= bx + 12 && mx < bx + 12 + sp_w && my >= sp_y && my < sp_y + 32;
        self.fill_rect(bx + 12, sp_y, sp_w, 32, key_edge);
        self.fill_vgrad(bx + 13, sp_y + 1, sp_w - 2, 30, if sp_hov { hov_top } else { key_top }, if sp_hov { hov_bot } else { key_bot });
        self.draw_text_bold(bx + 12 + sp_w / 2 - 26, sp_y + 8, "ESPACO", 12, key_fg, 80);

        let en_x = bx + 18 + sp_w;
        let en_w = bw.saturating_sub(30 + sp_w);
        let en_hov = mx >= en_x && mx < en_x + en_w && my >= sp_y && my < sp_y + 32;
        self.fill_rect(en_x, sp_y, en_w, 32, (36, 112, 184));
        self.fill_vgrad(en_x + 1, sp_y + 1, en_w.saturating_sub(2), 30, if en_hov { (98, 182, 248) } else { (78, 166, 238) }, (32, 108, 180));
        self.draw_text_shadow_bold(en_x + 16, sp_y + 8, "ENTER", 12, (255, 255, 255), en_w);
    }

    pub(super) fn handle_osk_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, bw: usize, sh: &mut Shell) {
        let start_y = by + 36;
        let kw = (bw.saturating_sub(32)) / 10;
        let kh = 34usize;
        let mut ev: Option<KeyEvent> = None;

        for (row_idx, row) in OSK_ROWS.iter().enumerate() {
            for (col_idx, ch) in row.chars().enumerate() {
                let kx = bx + 12 + col_idx * kw;
                let ky = start_y + row_idx * (kh + 6);
                if mx >= kx && mx < kx + kw.saturating_sub(4) && my >= ky && my < ky + kh {
                    ev = Some(if ch == '<' { KeyEvent::Backspace } else { KeyEvent::Char(ch.to_ascii_lowercase()) });
                    break;
                }
            }
        }
        let sp_y = start_y + 4 * (kh + 6);
        let sp_w = (bw.saturating_sub(36)) * 65 / 100;
        if ev.is_none() && my >= sp_y && my < sp_y + 32 {
            if mx >= bx + 12 && mx < bx + 12 + sp_w {
                ev = Some(KeyEvent::Char(' '));
            } else if mx >= bx + 18 + sp_w {
                ev = Some(KeyEvent::Enter);
            }
        }

        if let Some(key) = ev {
            // Envia a tecla para a janela logo abaixo do OSK (Notepad ou Console)
            let target = self.z_order.iter().rev().copied().find(|&id| id != WindowId::Osk && !self.minimized[id.index()]);
            match target {
                Some(WindowId::Notepad) => {
                    self.notepad.handle_key(key);
                }
                Some(WindowId::Console) => {
                    sh.handle_key(key);
                }
                _ => {
                    self.notepad.handle_key(key);
                }
            }
            self.redraw_all(sh);
        }
    }

    // ---- #13 YASMIN STORE (LOJA DE APPS E JOGOS) ----

    pub(super) fn draw_store_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        use crate::packages::{self, CATALOG};
        let modern = self.is_aurora() || self.is_hyper();
        let (bg, sel_bg, id_fg, desc_fg, hint_fg) = if modern {
            let pal = self.ui_palette();
            (pal.window_bg, pal.accent_soft, pal.accent, pal.text_muted, pal.text)
        } else if self.dark_theme {
            ((20, 26, 36), (42, 68, 102), (148, 202, 255), (176, 196, 218), (156, 194, 236))
        } else {
            ((250, 252, 255), (220, 234, 250), (24, 58, 108), (60, 80, 100), (24, 58, 108))
        };
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), bh.saturating_sub(2), bg);
        self.draw_vista_command_bar(bx, by, bw, "Yasmin Store   |   Pacotes locais");
        let mask = packages::installed();
        let rows = bh.saturating_sub(60) / 30;
        let offset = self.store_page * rows.max(1);
        let pill_rad = if self.is_hyper() { 10 } else if modern { 5 } else { 0 };
        for (row, (id, _, category, desc)) in CATALOG.iter().skip(offset).take(rows).enumerate() {
            let y = by + 34 + row * 30;
            if self.store_selection == offset + row {
                if modern {
                    self.fill_aurora_round_rect(bx + 6, y - 2, bw - 12, 24, sel_bg, 255, pill_rad);
                } else {
                    self.fill_rect(bx + 4, y - 2, bw - 8, 24, sel_bg);
                }
            }
            self.draw_text_bold(bx + 12, y, id, 12, id_fg, 74);
            self.draw_text_aa(bx + 90, y, &format!("[{}] {}", category, desc), 10, desc_fg, bw.saturating_sub(248));
            let installed = mask.is_ok_and(|m| m & (1 << (offset + row)) != 0);
            let pill_bg = if installed { (34, 124, 194) } else { (38, 146, 84) };
            if modern {
                self.fill_aurora_round_rect(bx + bw - 154, y - 1, 68, 20, pill_bg, 255, pill_rad);
            } else {
                self.fill_rect(bx + bw - 154, y - 1, 68, 20, pill_bg);
            }
            self.draw_text_bold(
                bx + bw - 144,
                y + 1,
                if installed { "Abrir" } else { "Instalar" },
                11,
                (255, 255, 255),
                56,
            );
            if installed {
                if modern {
                    self.fill_aurora_round_rect(bx + bw - 80, y - 1, 68, 20, (176, 52, 46), 255, pill_rad);
                } else {
                    self.fill_rect(bx + bw - 80, y - 1, 68, 20, (176, 52, 46));
                }
                self.draw_text_bold(bx + bw - 72, y + 1, "Remover", 11, (255, 255, 255), 58);
            }
        }
        self.draw_text_bold(
            bx + 12,
            by + bh - 24,
            "< Anterior       Proxima >     Enter: instalar/abrir    Backspace: remover",
            11,
            hint_fg,
            bw.saturating_sub(24),
        );
    }

    pub fn store_key(
        &mut self,
        ev: crate::drivers::keyboard::KeyEvent,
        sh: &Shell,
    ) -> Option<ClickAction> {
        use crate::drivers::keyboard::KeyEvent;
        if self.menu_open
            || self.dialog.is_some()
            || self.top_visible_window() != Some(WindowId::Store)
        {
            return None;
        }
        let rows = ((self.rects[WindowId::Store.index()]
            .h
            .saturating_sub(self.window_top_chrome_h(WindowId::Store) + 8 + 60))
            / 30)
            .max(1);
        match ev {
            KeyEvent::Down => {
                self.store_selection =
                    (self.store_selection + 1).min(crate::packages::CATALOG.len() - 1)
            }
            KeyEvent::Up => self.store_selection = self.store_selection.saturating_sub(1),
            KeyEvent::Enter => return self.store_action(self.store_selection, false, sh),
            KeyEvent::Backspace => return self.store_action(self.store_selection, true, sh),
            _ => return None,
        }
        self.store_page = self.store_selection / rows;
        self.redraw_all(sh);
        Some(ClickAction::None)
    }
    pub(super) fn handle_store_click(
        &mut self,
        mx: usize,
        my: usize,
        bx: usize,
        by: usize,
        bw: usize,
        sh: &Shell,
    ) -> Option<ClickAction> {
        use crate::packages::CATALOG;
        let bh = self.rects[WindowId::Store.index()]
            .h
            .saturating_sub(self.window_top_chrome_h(WindowId::Store) + 8);
        let rows = (bh.saturating_sub(60) / 30).max(1);
        if my >= by + bh - 28 {
            if mx < bx + 84 {
                self.store_page = self.store_page.saturating_sub(1);
            } else if mx < bx + 200 && (self.store_page + 1) * rows < CATALOG.len() {
                self.store_page += 1;
            }
        } else if my >= by + 34 && mx >= bx + bw - 148 {
            let index = self.store_page * rows + (my - by - 34) / 30;
            if index >= CATALOG.len() {
                return None;
            }
            self.store_selection = index;
            return self.store_action(index, mx >= bx + bw - 76, sh);
        }
        self.store_selection = (self.store_page * rows).min(CATALOG.len() - 1);
        self.redraw_all(sh);
        Some(ClickAction::None)
    }
    fn store_action(&mut self, index: usize, remove: bool, sh: &Shell) -> Option<ClickAction> {
        use crate::packages::{self, CATALOG};
        let &(id, file, _, _) = CATALOG.get(index)?;
        match packages::installed() {
            Ok(mask) => {
                let installed = mask & (1 << index) != 0;
                if installed && !remove {
                    return self.try_launch_system_app(file);
                }
                if !installed && remove {
                    return None;
                }
                match packages::set(index, !installed) {
                    Ok(()) => {
                        crate::serial_println!(
                            "Store {} {}",
                            id,
                            if installed { "removido" } else { "instalado" }
                        );
                        self.show_toast(
                            "Yasmin Store",
                            &format!(
                                "{} {}",
                                id,
                                if installed { "removido" } else { "instalado" }
                            ),
                        );
                    }
                    Err(e) => self.show_toast("Yasmin Store", e),
                }
            }
            Err(e) => self.show_toast("Yasmin Store", e),
        }
        self.redraw_all(sh);
        Some(ClickAction::None)
    }

    // ---- #17 LEMBRETES PERSISTENTES (C:\YASMIN\AGENDA.INI) ----

    pub fn load_agenda_note(&mut self) {
        let root = fat32::root_cluster();
        if let Some(ydir) = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir) {
            if let Some(entry) = fat32::find_entry(ydir.first_cluster, "AGENDA.INI") {
                if let Ok(bytes) = fat32::read_file(&entry, 512) {
                    if let Ok(txt) = core::str::from_utf8(&bytes) {
                        let clean = txt.trim();
                        if !clean.is_empty() {
                            self.agenda_note = String::from(clean);
                            return;
                        }
                    }
                }
            }
        }
        self.agenda_note = format!("Lembrete: Yasmin OS {} pronto!", crate::OS_VERSION);
    }

    pub fn cycle_agenda_note(&mut self) {
        let first = format!("Lembrete: Yasmin OS {} pronto!", crate::OS_VERSION);
        let presets = [
            first.as_str(),
            "Lembrete: Testar Snake e Paint v2",
            "Lembrete: Fazer push no GitHub",
        ];
        let next = presets.iter().position(|&p| p == self.agenda_note).map(|i| (i + 1) % presets.len()).unwrap_or(0);
        self.agenda_note = String::from(presets[next]);
        let root = fat32::root_cluster();
        let ydir = match fat32::find_entry(root, "YASMIN") {
            Some(e) if e.is_dir => e.first_cluster,
            _ => {
                let _ = fat32::create_dir(root, "YASMIN");
                fat32::find_entry(root, "YASMIN").map(|d| d.first_cluster).unwrap_or(root)
            }
        };
        let _ = fat32::save_file_exact(ydir, "AGENDA.INI", self.agenda_note.as_bytes());
        self.show_toast("Agenda Salva", &self.agenda_note.clone());
    }
}
