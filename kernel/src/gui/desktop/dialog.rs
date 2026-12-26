use alloc::format;
use alloc::string::{String, ToString};

use super::{Desktop, WindowRect};
use crate::gui::gfx;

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

    fn dialog_close_rect(&self, r: WindowRect) -> WindowRect {
        if self.is_aurora() || self.is_hyper() {
            WindowRect { x: r.x + r.w.saturating_sub(38), y: r.y + 4, w: 24, h: 20 }
        } else {
            WindowRect { x: r.x + r.w.saturating_sub(50), y: r.y + 1, w: 42, h: 20 }
        }
    }

    pub(super) fn draw_dialog_box(&mut self) {
        let Some(dlg) = self.dialog.clone() else { return; };
        let r = self.dialog_rect();
        let aurora = self.is_aurora() || self.is_hyper();
        let title_h = if aurora { super::aurora::metrics::SPACE_4 * 2 } else { 31 };
        let border = if aurora { super::aurora::metrics::SPACE_2 } else { 8 };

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

        let pal = self.ui_palette();
        if aurora {
            self.fill_rect(r.x, r.y, r.w, r.h, pal.border);
            self.fill_rect(r.x + 1, r.y + 1, r.w.saturating_sub(2), r.h.saturating_sub(2), pal.window_bg);
            self.fill_rect(r.x + 1, r.y + 1, r.w.saturating_sub(2), 2, pal.accent);
            self.fill_rect(r.x + 1, r.y + 3, r.w.saturating_sub(2), title_h.saturating_sub(3), pal.header);
            self.fill_rect(r.x + 1, r.y + title_h, r.w.saturating_sub(2), super::aurora::metrics::BORDER_WIDTH, pal.divider());
            let close_rect = self.dialog_close_rect(r);
            let close_x = close_rect.x;
            let chov = close_rect.contains(self.cursor_x, self.cursor_y);
            if chov {
                let close_fill = if self.aurora_control_pressed(close_rect) { gfx::lerp_rgb(pal.danger, (0, 0, 0), 58) } else { pal.danger };
                self.fill_aurora_round_rect(close_x, r.y + 4, 24, 20, close_fill, 245, 5);
            }
            self.draw_text_bold(close_x + 8, r.y + 7, "X", super::aurora::metrics::FONT_CAPTION, if chov { pal.text_on(pal.danger) } else { pal.text }, 14);
            self.draw_text_bold(
                r.x + super::aurora::metrics::SPACE_3,
                r.y + super::aurora::metrics::SPACE_2,
                &dlg.title,
                super::aurora::metrics::FONT_TITLE,
                pal.text,
                r.w.saturating_sub(74),
            );
        } else {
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
            let close_x = self.dialog_close_rect(r).x;
            self.draw_vista_caption_btn(close_x, r.y + 1, 42, 20, true, true);
            self.draw_text_aa(close_x + 16, r.y + 3, "x", 15, (255, 255, 255), 16);
            self.draw_text_aero_title(r.x + 14, r.y + 8, &dlg.title, 14, r.w.saturating_sub(74));
        }

        // Corpo branco + rodape cinza com botao [ OK ]
        let bx = r.x + border;
        let by = r.y + title_h;
        let bw = r.w.saturating_sub(border * 2);
        let bh = r.h.saturating_sub(title_h + border);
        let foot_h = 44usize;

        let (body_bg, sep_col, foot_bg, text_fg) = if aurora {
            (pal.surface, pal.divider(), pal.header, pal.text)
        } else if self.dark_theme {
            ((22, 28, 38), (58, 74, 94), (30, 38, 50), (228, 238, 252))
        } else {
            ((255, 255, 255), (212, 220, 228), (240, 240, 240), (22, 34, 48))
        };
        self.fill_rect(bx, by, bw, bh, if aurora { pal.border } else { (86, 124, 152) });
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
        let body_px = if aurora { super::aurora::metrics::FONT_BODY } else { 14 };
        for raw_line in dlg.text.split('\n') {
            if raw_line.trim().is_empty() {
                cy += 10;
                continue;
            }
            let mut cur = String::new();
            for word in raw_line.split_whitespace() {
                let cand = if cur.is_empty() { word.to_string() } else { format!("{} {}", cur, word) };
                if self.font.measure_width(&cand, self.scale_px(body_px as usize) as u16) > max_w && !cur.is_empty() {
                    self.draw_text_aa(bx + 68, cy, &cur, body_px, text_fg, max_w);
                    cy += 19;
                    cur = word.to_string();
                } else {
                    cur = cand;
                }
            }
            if !cur.is_empty() {
                self.draw_text_aa(bx + 68, cy, &cur, body_px, text_fg, max_w);
                cy += 20;
            }
        }

        // Botao [ OK ] estilo Windows Vista
        let ok_w = 88usize;
        let ok_h = 26usize;
        let ok_x = bx + bw - ok_w - 14;
        let ok_y = by + bh - foot_h + 9;
        let ok_hov = self.cursor_x >= ok_x && self.cursor_x < ok_x + ok_w && self.cursor_y >= ok_y && self.cursor_y < ok_y + ok_h;
        let ok_rect = WindowRect { x: ok_x, y: ok_y, w: ok_w, h: ok_h };
        let ok_pressed = aurora && ok_hov && self.aurora_control_pressed(ok_rect);
        if aurora {
            let fill = if ok_pressed { gfx::lerp_rgb(pal.accent, (0, 0, 0), 62) } else if ok_hov { pal.accent_hover } else { pal.accent };
            self.fill_aurora_round_rect(ok_x, ok_y, ok_w, ok_h, fill, 250, super::aurora::metrics::CONTROL_RADIUS);
        } else {
            crate::gui::gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, ok_x, ok_y, ok_w, ok_h, true, ok_hov, self.dark_theme);
        }
        let ok_fg = if aurora { pal.text_on_accent() } else if self.dark_theme { (248, 244, 255) } else { (68, 32, 152) };
        self.draw_text_bold(ok_x + 33, ok_y + 5, "OK", if aurora { super::aurora::metrics::FONT_BODY } else { 14 }, ok_fg, 36);
    }

    pub(super) fn handle_dialog_click(&mut self, mx: usize, my: usize) -> bool {
        let r = self.dialog_rect();
        let hit_close = self.dialog_close_rect(r).contains(mx, my);
        let bx = r.x + 8;
        let by = r.y + 31;
        let bw = r.w.saturating_sub(16);
        let bh = r.h.saturating_sub(39);
        let ok_x = bx + bw - 88 - 14;
        let ok_y = by + bh - 44 + 9;
        let hit_ok = mx >= ok_x && mx < ok_x + 88 && my >= ok_y && my < ok_y + 26;
        if hit_close || hit_ok {
            self.dialog = None;
            return true;
        }
        false
    }
}
