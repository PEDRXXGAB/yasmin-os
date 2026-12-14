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

pub const GLASS_PALETTES: [(&str, (u8, u8, u8), (u8, u8, u8)); 5] = [
    ("Azul Gelo", (156, 212, 244), (178, 222, 248)),
    ("Roxo Yasmin", (176, 118, 242), (218, 168, 255)),
    ("Esmeralda", (84, 210, 152), (146, 238, 194)),
    ("Grafite", (96, 112, 128), (156, 174, 192)),
    ("Rubi", (228, 92, 118), (248, 156, 174)),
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
        let idx = self.glass_tint.min(GLASS_PALETTES.len() - 1);
        (GLASS_PALETTES[idx].1, GLASS_PALETTES[idx].2)
    }

    pub fn set_glass_tint(&mut self, idx: usize) {
        self.glass_tint = idx % GLASS_PALETTES.len();
        self.save_theme_to_disk();
        let name = GLASS_PALETTES[self.glass_tint].0;
        self.show_toast("Vidro Aero Atualizado", &format!("Cor aplicada: {}", name));
    }

    // ---- #11 NOTIFICACOES TOAST ESTILO VISTA ----

    pub fn show_toast(&mut self, title: &str, msg: &str) {
        let until = idt::uptime_seconds() + 5;
        self.toast = Some((String::from(title), String::from(msg), until));
        self.notif_history.insert(0, (String::from(title), String::from(msg)));
        self.notif_history.truncate(10);
    }

    pub(super) fn draw_toast(&mut self) {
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
        self.blur_rect(tx, ty, tw, th, 5);
        let (glass_c, _) = self.glass_tint_colors();
        self.fill_rect_alpha(tx, ty, tw, th, (16, 26, 40), 220);
        self.fill_rect_alpha(tx, ty, 4, th, glass_c, 235);
        self.fill_rect_alpha(tx, ty, tw, 1, (220, 240, 255), 175);
        self.fill_rect_alpha(tx, ty + th - 1, tw, 1, (8, 16, 24), 225);

        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, (tx + 12) as i32, (ty + 18) as i32);
        self.draw_text_shadow_bold(tx + 40, ty + 12, &title_s, 12, (245, 252, 255), tw - 52);
        self.draw_text_aa(tx + 40, ty + 32, &msg_s, 11, (194, 224, 248), tw - 52);
    }

    // ---- #7 AERO PEEK (MINI-PREVIEW NA BARRA DE TAREFAS) ----

    pub(super) fn draw_aero_peek(&mut self) {
        let Some(idx) = self.taskbar_hover else { return; };
        if idx >= self.z_order.len() || self.menu_open || self.tray_popup.is_some() {
            return;
        }
        let id = self.z_order[idx];
        let br = self.taskbar_button_rect(idx);
        let pw = 176usize;
        let ph = 118usize;
        let px = br.x.min(self.width.saturating_sub(pw + 8));
        let py = self.bar_y.saturating_sub(ph + 8);

        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, px as i32, py as i32, pw as i32, ph as i32, self.bar_y, true);
        self.blur_rect(px, py, pw, ph, 5);
        let (glass_c, _) = self.glass_tint_colors();
        self.fill_rect_alpha(px, py, pw, ph, (18, 30, 46), 215);
        self.fill_rect_alpha(px, py, pw, 22, glass_c, 92);
        self.fill_rect_alpha(px, py, pw, 1, (232, 246, 255), 195);
        self.fill_rect_alpha(px, py + ph - 1, pw, 1, (10, 18, 28), 225);

        let lbl = id.taskbar_label();
        self.draw_text_shadow_bold(px + 10, py + 5, &lbl, 11, (250, 253, 255), pw - 20);

        // Miniatura estilizada da janela
        let mx = px + 10;
        let my = py + 28;
        let mw = pw - 20;
        let mh = ph - 38;
        self.fill_rect(mx, my, mw, mh, (238, 244, 250));
        self.fill_vgrad(mx, my, mw, 14, glass_c, (36, 78, 120));
        let r = self.rects[id.index()];
        let mut info = StackStr::<32>::new();
        let _ = write!(info, "{}x{}", r.w, r.h);
        self.draw_text_bold(mx + 8, my + 22, &lbl, 11, (24, 58, 96), mw - 16);
        self.draw_text_aa(mx + 8, my + 40, if self.minimized[id.index()] { "Minimizada" } else { "Aberta" }, 10, (78, 102, 124), mw - 16);
        self.draw_text_aa(mx + 8, my + 56, info.as_str(), 10, (92, 118, 142), mw - 16);
    }

    // ---- #9 PROTETOR DE TELA ANIMADO (BOLHAS AERO) ----

    pub fn activate_screensaver(&mut self, sh: &Shell) {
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

    pub(super) fn draw_osk_content(&mut self, bx: usize, by: usize, bw: usize, _bh: usize) {
        self.draw_vista_command_bar(bx, by, bw, "Teclado Virtual (OSK)   •   Clique nas teclas para digitar");
        let start_y = by + 36;
        let kw = (bw.saturating_sub(32)) / 10;
        let kh = 34usize;
        for (row_idx, row) in OSK_ROWS.iter().enumerate() {
            for (col_idx, ch) in row.chars().enumerate() {
                let kx = bx + 12 + col_idx * kw;
                let ky = start_y + row_idx * (kh + 6);
                self.fill_rect(kx, ky, kw.saturating_sub(4), kh, (148, 174, 198));
                self.fill_vgrad(kx + 1, ky + 1, kw.saturating_sub(6), kh - 2, (252, 254, 255), (222, 234, 246));
                let mut lbl = StackStr::<4>::new();
                if ch == '<' {
                    let _ = lbl.write_str("BK");
                } else {
                    let _ = lbl.write_char(ch);
                }
                self.draw_text_bold(kx + kw / 2 - 7, ky + 9, lbl.as_str(), 12, (20, 48, 78), kw);
            }
        }
        // Barra de Espaco + Enter
        let sp_y = start_y + 4 * (kh + 6);
        let sp_w = (bw.saturating_sub(36)) * 65 / 100;
        self.fill_rect(bx + 12, sp_y, sp_w, 32, (148, 174, 198));
        self.fill_vgrad(bx + 13, sp_y + 1, sp_w - 2, 30, (252, 254, 255), (222, 234, 246));
        self.draw_text_bold(bx + 12 + sp_w / 2 - 26, sp_y + 8, "ESPACO", 12, (20, 48, 78), 80);

        let en_x = bx + 18 + sp_w;
        let en_w = bw.saturating_sub(30 + sp_w);
        self.fill_rect(en_x, sp_y, en_w, 32, (36, 112, 184));
        self.fill_vgrad(en_x + 1, sp_y + 1, en_w.saturating_sub(2), 30, (78, 166, 238), (32, 108, 180));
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
        self.draw_vista_command_bar(bx, by, bw, "Yasmin Store   |   Pacotes locais");
        let mask = packages::installed();
        let rows = bh.saturating_sub(60) / 30;
        let offset = self.store_page * rows.max(1);
        for (row, (id, _, desc)) in CATALOG.iter().skip(offset).take(rows).enumerate() {
            let y = by + 34 + row * 30;
            if self.store_selection == offset + row {
                self.fill_rect(bx + 4, y - 2, bw - 8, 24, (220, 234, 250));
            }
            self.draw_text_bold(bx + 12, y, id, 12, (24, 58, 108), 74);
            self.draw_text_aa(bx + 90, y, desc, 10, (60, 80, 100), bw.saturating_sub(248));
            let installed = mask.is_ok_and(|m| m & (1 << (offset + row)) != 0);
            self.draw_text_bold(
                bx + bw - 148,
                y,
                if installed { "Abrir" } else { "Instalar" },
                11,
                (24, 90, 144),
                64,
            );
            if installed {
                self.draw_text_bold(bx + bw - 76, y, "Remover", 11, (144, 64, 52), 68);
            }
        }
        self.draw_text_bold(
            bx + 12,
            by + bh - 24,
            "< Anterior       Proxima >     Enter: instalar/abrir    Backspace: remover",
            11,
            (24, 58, 108),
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
            .saturating_sub(Self::window_top_chrome_h(WindowId::Store) + 8 + 60))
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
            .saturating_sub(Self::window_top_chrome_h(WindowId::Store) + 8);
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
        let &(id, file, _) = CATALOG.get(index)?;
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
        self.agenda_note = String::from("Lembrete: Yasmin OS v2.1 pronto!");
    }

    pub fn cycle_agenda_note(&mut self) {
        let presets = [
            "Lembrete: Yasmin OS v2.1 pronto!",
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
