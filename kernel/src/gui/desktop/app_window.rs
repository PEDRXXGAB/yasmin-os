use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use super::{Desktop, WindowId, WindowRect, blend_u32, pack_rgb24};
use crate::shell::Shell;

pub struct AppCanvas {
    pub title: String,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl AppCanvas {
    pub fn empty() -> Self {
        Self {
            title: String::from("Aplicativo Ring 3"),
            width: 320,
            height: 240,
            pixels: Vec::new(),
        }
    }
}

impl Desktop {
    pub fn open_app_window(&mut self, title: &str, w: usize, h: usize, sh: &Shell) {
        let cw = w.clamp(220, 620);
        let ch = h.clamp(160, 440);
        let win_w = cw + 18;
        let win_h = ch + 41;
        let work_w = self.width.saturating_sub(self.sidebar_w);
        let wx = (work_w.saturating_sub(win_w)) / 2;
        let wy = (self.bar_y.saturating_sub(win_h)) / 2;

        self.rects[WindowId::AppWindow.index()] = WindowRect { x: wx, y: wy, w: win_w, h: win_h };
        self.saved_rects[WindowId::AppWindow.index()] = self.rects[WindowId::AppWindow.index()];
        self.minimized[WindowId::AppWindow.index()] = false;
        self.maximized[WindowId::AppWindow.index()] = false;

        self.app_canvas = AppCanvas {
            title: title.to_string(),
            width: cw,
            height: ch,
            pixels: vec![pack_rgb24(240, 245, 250); cw * ch],
        };

        self.open_or_focus(WindowId::AppWindow, sh);
    }

    pub fn app_fill_rect(&mut self, x: i32, y: i32, rw: i32, rh: i32, rgb: u32) {
        let cw = self.app_canvas.width as i32;
        let ch = self.app_canvas.height as i32;
        if self.app_canvas.pixels.is_empty() || rw <= 0 || rh <= 0 {
            return;
        }
        let x0 = x.clamp(0, cw) as usize;
        let y0 = y.clamp(0, ch) as usize;
        let x1 = (x + rw).clamp(0, cw) as usize;
        let y1 = (y + rh).clamp(0, ch) as usize;
        let w = self.app_canvas.width;
        let col = rgb & 0x00FF_FFFF;
        for py in y0..y1 {
            let row = py * w;
            self.app_canvas.pixels[row + x0..row + x1].fill(col);
        }
    }

    pub fn app_put_pixel(&mut self, x: i32, y: i32, rgb: u32) {
        if x < 0 || y < 0 {
            return;
        }
        let ux = x as usize;
        let uy = y as usize;
        if ux < self.app_canvas.width && uy < self.app_canvas.height && !self.app_canvas.pixels.is_empty() {
            self.app_canvas.pixels[uy * self.app_canvas.width + ux] = rgb & 0x00FF_FFFF;
        }
    }

    pub fn app_draw_text(&mut self, x: i32, y: i32, text: &str, px: u16, rgb: u32) {
        if self.app_canvas.pixels.is_empty() {
            return;
        }
        let cw = self.app_canvas.width;
        let ch = self.app_canvas.height;
        let r = ((rgb >> 16) & 0xFF) as u8;
        let g = ((rgb >> 8) & 0xFF) as u8;
        let b = (rgb & 0xFF) as u8;
        let mut pen_x = x;

        for ch_c in text.chars() {
            let gl = self.font.get_glyph(ch_c, px);
            for gy in 0..gl.height {
                let py = y + gl.min_y + gy as i32;
                if py < 0 || py >= ch as i32 {
                    continue;
                }
                let row = (py as usize) * cw;
                let g_row = gy * gl.width;
                for gx in 0..gl.width {
                    let a = gl.alpha[g_row + gx];
                    if a == 0 {
                        continue;
                    }
                    let px_i = pen_x + gl.min_x + gx as i32;
                    if px_i >= 0 && px_i < cw as i32 {
                        let idx = row + px_i as usize;
                        self.app_canvas.pixels[idx] = blend_u32(self.app_canvas.pixels[idx], r, g, b, a);
                    }
                }
            }
            pen_x += gl.advance;
        }
    }

    pub(super) fn draw_app_canvas_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let cw = self.app_canvas.width.min(bw.saturating_sub(2));
        let ch = self.app_canvas.height.min(bh.saturating_sub(2));
        if self.app_canvas.pixels.is_empty() {
            return;
        }
        let dst_w = self.width;
        let src_w = self.app_canvas.width;
        for row in 0..ch {
            let dst_y = by + 1 + row;
            if dst_y >= self.height {
                break;
            }
            let src_off = row * src_w;
            let dst_off = dst_y * dst_w + bx + 1;
            let copy_n = cw.min(dst_w.saturating_sub(bx + 1));
            self.back_buf[dst_off..dst_off + copy_n]
                .copy_from_slice(&self.app_canvas.pixels[src_off..src_off + copy_n]);
        }
    }

    pub fn present_app_canvas(&mut self) {
        if !self.z_order.contains(&WindowId::AppWindow) || self.minimized[WindowId::AppWindow.index()] {
            return;
        }
        let r = self.rects[WindowId::AppWindow.index()];
        let bx = r.x + 8;
        let by = r.y + 31;
        let bw = r.w.saturating_sub(16);
        let bh = r.h.saturating_sub(39);
        self.draw_app_canvas_content(bx, by, bw, bh);
        self.present_rect(bx + 1, by + 1, bw.saturating_sub(2), bh.saturating_sub(2));
    }

    pub fn app_hit_close(&self, mx: usize, my: usize) -> bool {
        let r = self.rects[WindowId::AppWindow.index()];
        let close_x = r.x + r.w - 8 - 42;
        mx >= close_x && mx < close_x + 42 && my >= r.y + 1 && my < r.y + 21
    }

    pub fn app_hit_title(&self, mx: usize, my: usize) -> Option<(usize, usize)> {
        let r = self.rects[WindowId::AppWindow.index()];
        if mx >= r.x && mx < r.x + r.w && my >= r.y && my < r.y + 31 && !self.app_hit_close(mx, my) {
            Some((mx - r.x, my - r.y))
        } else {
            None
        }
    }

    pub fn app_hit_client(&self, mx: usize, my: usize) -> Option<(u16, u16)> {
        let r = self.rects[WindowId::AppWindow.index()];
        let cx0 = r.x + 9;
        let cy0 = r.y + 32;
        let cw = self.app_canvas.width;
        let ch = self.app_canvas.height;
        if mx >= cx0 && mx < cx0 + cw && my >= cy0 && my < cy0 + ch {
            Some(((mx - cx0) as u16, (my - cy0) as u16))
        } else {
            None
        }
    }
}
