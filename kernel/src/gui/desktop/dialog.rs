use alloc::format;
use alloc::string::{String, ToString};

use super::{Desktop, WindowRect};

impl Desktop {
    pub(super) fn dialog_rect(&self) -> WindowRect {
        let dw = 480usize.min(self.width.saturating_sub(40));
        let dh = 206usize;
        WindowRect {
            x: (self.width.saturating_sub(dw)) / 2,
            y: (self.bar_y.saturating_sub(dh)) / 2,
            w: dw,
            h: dh,
        }
    }

    pub(super) fn draw_dialog_box(&mut self) {
        let Some(dlg) = self.dialog.clone() else { return; };
        let r = self.dialog_rect();
        let title_h = 31usize;
        let border = 8usize;

        for layer in (1..=6).rev() {
            self.fill_rect_alpha(
                r.x.saturating_sub(layer / 2),
                r.y + layer,
                r.w + layer,
                r.h + layer,
                (0, 0, 0),
                (26 - layer * 2) as u8,
            );
        }

        self.blur_rect(r.x, r.y, r.w, r.h, 5);
        for y in r.y..(r.y + r.h).min(self.bar_y) {
            let ly = y - r.y;
            for x in r.x..(r.x + r.w).min(self.width) {
                let lx = x - r.x;
                let rx = r.w - 1 - lx;
                if (ly == 0 && (lx < 4 || rx < 4)) || (ly == 1 && (lx < 2 || rx < 2)) {
                    continue;
                }
                let outer = lx == 0 || rx == 0 || ly == 0 || ly == r.h - 1;
                let inner = lx == 1 || rx == 1 || ly == 1 || ly == r.h - 2;
                if outer {
                    self.blend_px(x, y, 16, 36, 54, 232);
                } else if inner {
                    self.blend_px(x, y, 248, 253, 255, 215);
                } else {
                    self.blend_px(x, y, 168, 218, 246, 125);
                }
            }
        }

        // Botao X vermelho estilo Vista
        let close_x = r.x + r.w - border - 42;
        self.draw_vista_caption_btn(close_x, r.y + 1, 42, 20, true, true);
        self.draw_text_aa(close_x + 16, r.y + 3, "x", 15, (255, 255, 255), 16);
        self.draw_text_aero_title(r.x + 14, r.y + 8, &dlg.title, 14, r.w.saturating_sub(74));

        // Corpo branco + rodape cinza com botao [ OK ]
        let bx = r.x + border;
        let by = r.y + title_h;
        let bw = r.w.saturating_sub(border * 2);
        let bh = r.h.saturating_sub(title_h + border);
        let foot_h = 44usize;

        let (body_bg, sep_col, foot_bg, text_fg) = if self.dark_theme {
            ((22, 28, 38), (58, 74, 94), (30, 38, 50), (228, 238, 252))
        } else {
            ((255, 255, 255), (212, 220, 228), (240, 240, 240), (22, 34, 48))
        };
        self.fill_rect(bx, by, bw, bh, (86, 124, 152));
        self.fill_rect(bx + 1, by + 1, bw - 2, bh.saturating_sub(foot_h + 1), body_bg);
        self.fill_rect(bx + 1, by + bh - foot_h, bw - 2, 1, sep_col);
        self.fill_rect(bx + 1, by + bh - foot_h + 1, bw - 2, foot_h - 2, foot_bg);

        // Icone azul brilhante de Informacao (i) estilo Windows Vista
        let icx = (bx + 36) as i32;
        let icy = (by + 44) as i32;
        for dy in -18i32..=18 {
            for dx in -18i32..=18 {
                let d2 = dx * dx + dy * dy;
                if d2 <= 18 * 18 {
                    let c = if d2 >= 16 * 16 {
                        (32, 86, 156)
                    } else if dy < -2 {
                        (106, 184, 246)
                    } else {
                        (32, 114, 204)
                    };
                    self.put_px((icx + dx) as usize, (icy + dy) as usize, c.0, c.1, c.2);
                }
            }
        }
        self.draw_text_aa(bx + 33, by + 31, "i", 24, (255, 255, 255), 14);

        // Quebra de linhas automatica da mensagem Win32
        let mut cy = by + 18;
        let max_w = bw.saturating_sub(84);
        for raw_line in dlg.text.split('\n') {
            if raw_line.trim().is_empty() {
                cy += 10;
                continue;
            }
            let mut cur = String::new();
            for word in raw_line.split_whitespace() {
                let cand = if cur.is_empty() { word.to_string() } else { format!("{} {}", cur, word) };
                if self.font.measure_width(&cand, 14) > max_w && !cur.is_empty() {
                    self.draw_text_aa(bx + 68, cy, &cur, 14, text_fg, max_w);
                    cy += 19;
                    cur = word.to_string();
                } else {
                    cur = cand;
                }
            }
            if !cur.is_empty() {
                self.draw_text_aa(bx + 68, cy, &cur, 14, text_fg, max_w);
                cy += 20;
            }
        }

        // Botao [ OK ] estilo Windows Vista
        let ok_w = 88usize;
        let ok_h = 26usize;
        let ok_x = bx + bw - ok_w - 14;
        let ok_y = by + bh - foot_h + 9;
        let ok_hov = self.cursor_x >= ok_x && self.cursor_x < ok_x + ok_w && self.cursor_y >= ok_y && self.cursor_y < ok_y + ok_h;
        let (ok_border, ok_t1, ok_t2, ok_b1, ok_b2, ok_fg) = if self.dark_theme {
            if ok_hov {
                ((98, 168, 232), (62, 108, 156), (44, 82, 124), (36, 68, 104), (48, 88, 134), (244, 250, 255))
            } else {
                ((74, 114, 156), (46, 64, 88), (36, 50, 70), (30, 42, 60), (40, 56, 78), (224, 238, 252))
            }
        } else if ok_hov {
            ((60, 148, 218), (232, 246, 255), (206, 232, 252), (186, 218, 248), (172, 210, 244), (16, 46, 78))
        } else {
            ((60, 127, 177), (244, 249, 254), (226, 238, 248), (214, 230, 244), (196, 220, 240), (18, 42, 66))
        };
        self.fill_rect(ok_x, ok_y, ok_w, ok_h, ok_border);
        self.fill_vgrad(ok_x + 1, ok_y + 1, ok_w - 2, ok_h / 2 - 1, ok_t1, ok_t2);
        self.fill_vgrad(ok_x + 1, ok_y + ok_h / 2, ok_w - 2, ok_h / 2 - 1, ok_b1, ok_b2);
        self.draw_text_aa(ok_x + 33, ok_y + 5, "OK", 14, ok_fg, 36);
    }

    pub(super) fn handle_dialog_click(&mut self, mx: usize, my: usize) -> bool {
        let r = self.dialog_rect();
        let close_x = r.x + r.w - 8 - 42;
        let bx = r.x + 8;
        let by = r.y + 31;
        let bw = r.w.saturating_sub(16);
        let bh = r.h.saturating_sub(39);
        let ok_x = bx + bw - 88 - 14;
        let ok_y = by + bh - 44 + 9;
        let hit_close = mx >= close_x && mx < close_x + 42 && my >= r.y + 1 && my < r.y + 21;
        let hit_ok = mx >= ok_x && mx < ok_x + 88 && my >= ok_y && my < ok_y + 26;
        if hit_close || hit_ok {
            self.dialog = None;
            return true;
        }
        false
    }
}
