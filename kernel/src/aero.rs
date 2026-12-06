use alloc::string::String;
use core::fmt::Write;
use limine::framebuffer::Framebuffer;

use crate::memory::pmm::MemoryStats;
use crate::serial::StackStr;

pub struct Screen {
    addr: *mut u8,
    pub width: usize,
    pub height: usize,
    pitch: usize,
    r_shift: u8,
    g_shift: u8,
    b_shift: u8,
    // Geometria em cache para Dirty Rectangles (otimizacao AeroLite!)
    bar_h: usize,
    bar_y: usize,
    term_x: usize,
    term_y: usize,
    term_w: usize,
    term_h: usize,
}

impl Screen {
    pub fn from_limine(fb: &Framebuffer) -> Option<Self> {
        if fb.bpp != 32 || fb.width == 0 || fb.height == 0 {
            return None;
        }
        let w = fb.width as usize;
        let h = fb.height as usize;
        let bar_h = 44usize.min(h / 6);
        let bar_y = h - bar_h;

        let win_w = 780usize.min(w.saturating_sub(40));
        let win_h = 450usize.min(h.saturating_sub(bar_h + 48));
        let win_x = (w - win_w) / 2;
        let win_y = (h.saturating_sub(bar_h) - win_h) / 2;

        let border = 8usize;
        let title_h = 34usize;
        let header_h = 56usize;

        let term_x = win_x + border + 10;
        let term_y = win_y + title_h + header_h;
        let term_w = win_w.saturating_sub(border * 2 + 20);
        let term_h = win_h.saturating_sub(title_h + header_h + border + 10);

        Some(Self {
            addr: fb.address() as *mut u8,
            width: w,
            height: h,
            pitch: fb.pitch as usize,
            r_shift: fb.red_mask_shift,
            g_shift: fb.green_mask_shift,
            b_shift: fb.blue_mask_shift,
            bar_h,
            bar_y,
            term_x,
            term_y,
            term_w,
            term_h,
        })
    }

    pub fn max_terminal_lines(&self) -> usize {
        // Linha de 18px de altura, deixando 1 linha reservada para o prompt C:\>
        (self.term_h.saturating_sub(24) / 18).saturating_sub(1).max(6)
    }

    #[inline]
    pub fn put_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        if x >= self.width || y >= self.height {
            return;
        }
        let color: u32 = ((r as u32) << self.r_shift)
            | ((g as u32) << self.g_shift)
            | ((b as u32) << self.b_shift);
        let offset = y * self.pitch + x * 4;
        unsafe {
            let ptr = self.addr.add(offset) as *mut u32;
            ptr.write_volatile(color);
        }
    }

    #[inline]
    fn put_blended_over_bg(&mut self, x: usize, y: usize, fg: (u8, u8, u8), alpha: u8) {
        let bg = wallpaper_color(x, y, self.width, self.height);
        let (r, g, b) = blend(bg, fg, alpha);
        self.put_pixel(x, y, r, g, b);
    }

    fn draw_taskbar_slice(&mut self, x_start: usize, x_end: usize) {
        let bar_h = self.bar_h;
        let bar_y = self.bar_y;
        let xe = x_end.min(self.width);
        for y in bar_y..self.height {
            let local_y = y - bar_y;
            for x in x_start..xe {
                if local_y == 0 {
                    self.put_blended_over_bg(x, y, (8, 18, 28), 220);
                } else if local_y == 1 {
                    self.put_blended_over_bg(x, y, (220, 245, 255), 140);
                } else if local_y < bar_h / 2 {
                    self.put_blended_over_bg(x, y, (45, 95, 125), 175);
                } else {
                    self.put_blended_over_bg(x, y, (8, 22, 34), 210);
                }
            }
        }
    }

    pub fn draw_desktop_frame(&mut self, cpu_brand: &str, mem: Option<MemoryStats>) {
        let w = self.width;
        let h = self.height;

        // 1. Papel de parede Vista Aurora
        for y in 0..h {
            for x in 0..w {
                let (r, g, b) = wallpaper_color(x, y, w, h);
                self.put_pixel(x, y, r, g, b);
            }
        }

        // 2. Barra de tarefas completa + Botao Orb Vista
        self.draw_taskbar_slice(0, w);

        let orb_r = 16i32;
        let orb_cx = 26i32;
        let orb_cy = (self.bar_y + self.bar_h / 2) as i32;
        for dy in -orb_r..=orb_r {
            for dx in -orb_r..=orb_r {
                let d2 = dx * dx + dy * dy;
                if d2 <= orb_r * orb_r {
                    let px = (orb_cx + dx) as usize;
                    let py = (orb_cy + dy) as usize;
                    if d2 >= (orb_r - 2) * (orb_r - 2) {
                        self.put_pixel(px, py, 160, 235, 255);
                    } else if dy < 0 {
                        self.put_pixel(px, py, 75, 200, 230);
                    } else {
                        self.put_pixel(px, py, 18, 125, 165);
                    }
                }
            }
        }
        self.draw_text(58, self.bar_y + 16, "YASMIN OS V0.2", 2, (235, 248, 255));

        // 3. Janela AeroLite Glass principal
        let win_w = 780usize.min(w.saturating_sub(40));
        let win_h = 450usize.min(h.saturating_sub(self.bar_h + 48));
        let win_x = (w - win_w) / 2;
        let win_y = (h.saturating_sub(self.bar_h) - win_h) / 2;
        let title_h = 34usize;
        let border = 8usize;

        // Sombra suave
        for y in (win_y + 8)..(win_y + win_h + 12).min(self.bar_y) {
            for x in (win_x + 8)..(win_x + win_w + 12).min(w) {
                self.put_blended_over_bg(x, y, (0, 0, 0), 95);
            }
        }

        // Moldura Aero Glass
        for y in win_y..(win_y + win_h) {
            for x in win_x..(win_x + win_w) {
                let on_outer = x == win_x || x == win_x + win_w - 1 || y == win_y || y == win_y + win_h - 1;
                let on_inner = x == win_x + 1 || x == win_x + win_w - 2 || y == win_y + 1 || y == win_y + win_h - 2;
                if on_outer {
                    self.put_blended_over_bg(x, y, (12, 34, 52), 230);
                } else if on_inner {
                    self.put_blended_over_bg(x, y, (230, 248, 255), 180);
                } else {
                    let diag = (x - win_x) + (y - win_y) * 2;
                    let shine = if (diag > 90 && diag < 170) || (diag > 290 && diag < 360) {
                        130u8
                    } else {
                        85u8
                    };
                    self.put_blended_over_bg(x, y, (175, 225, 248), shine);
                }
            }
        }

        // Botao X vermelho
        let btn_w = 40usize;
        let btn_h = 20usize;
        let btn_x = win_x + win_w - border - btn_w;
        let btn_y = win_y + 4;
        for y in btn_y..(btn_y + btn_h) {
            for x in btn_x..(btn_x + btn_w) {
                let color = if y < btn_y + btn_h / 2 { (235, 115, 105) } else { (195, 45, 38) };
                self.put_blended_over_bg(x, y, color, 215);
            }
        }
        self.draw_text(btn_x + 16, btn_y + 6, "X", 1, (255, 255, 255));
        self.draw_text(win_x + 14, win_y + 11, "YASMIN OS - CONSOLE AEROLITE (C:\\)", 2, (245, 252, 255));

        // Corpo interno da janela (cabecalho claro + moldura do terminal)
        let body_x = win_x + border;
        let body_y = win_y + title_h;
        let body_w = win_w.saturating_sub(border * 2);
        let body_h = win_h.saturating_sub(title_h + border);

        for y in body_y..(body_y + body_h) {
            for x in body_x..(body_x + body_w) {
                let edge = x == body_x || x == body_x + body_w - 1 || y == body_y || y == body_y + body_h - 1;
                if edge {
                    self.put_pixel(x, y, 130, 165, 190);
                } else {
                    self.put_pixel(x, y, 236, 245, 251);
                }
            }
        }

        // Cabecalho compacto de hardware no topo da janela
        let mut line1 = StackStr::<64>::new();
        let _ = write!(line1, "CPU: {}", cpu_brand);
        self.draw_text(body_x + 12, body_y + 10, line1.as_str(), 2, (14, 72, 108));

        let mut line2 = StackStr::<64>::new();
        if let Some(m) = mem {
            let _ = write!(
                line2,
                "RAM: {} MB LIVRE / {} MB | VIDEO: {}X{}",
                m.free_bytes / (1024 * 1024),
                m.total_usable_bytes / (1024 * 1024),
                w,
                h
            );
        } else {
            let _ = write!(line2, "VIDEO: {}X{} 32-BIT UEFI GOP", w, h);
        }
        self.draw_text(body_x + 12, body_y + 32, line2.as_str(), 2, (20, 118, 72));
    }

    /// Dirty Rectangle #1: redesenha APENAS a caixa do terminal!
    pub fn draw_terminal(&mut self, lines: &[String], input: &str) {
        let tx = self.term_x;
        let ty = self.term_y;
        let tw = self.term_w;
        let th = self.term_h;

        for y in ty..(ty + th) {
            for x in tx..(tx + tw) {
                let border = x == tx || x == tx + tw - 1 || y == ty || y == ty + th - 1;
                if border {
                    self.put_pixel(x, y, 52, 115, 148);
                } else {
                    self.put_pixel(x, y, 10, 24, 36);
                }
            }
        }

        let max_chars = tw.saturating_sub(24) / 12;
        let mut cy = ty + 12;

        for line in lines {
            let slice = if line.len() > max_chars { &line[..max_chars] } else { line.as_str() };
            let color = if slice.starts_with("C:\\>") {
                (120, 235, 255)
            } else if slice.starts_with("COMANDO DESCONHECIDO") {
                (255, 130, 120)
            } else {
                (215, 242, 235)
            };
            self.draw_text(tx + 12, cy, slice, 2, color);
            cy += 18;
            if cy + 18 >= ty + th - 10 {
                break;
            }
        }

        // Linha ativa do prompt C:\>
        let mut prompt = StackStr::<64>::new();
        let _ = write!(prompt, "C:\\> {}_", input);
        let pstr = prompt.as_str();
        let pslice = if pstr.len() > max_chars { &pstr[..max_chars] } else { pstr };
        self.draw_text(tx + 12, cy, pslice, 2, (110, 255, 165));
    }

    /// Dirty Rectangle #2: redesenha APENAS o canto direito da barra de tarefas (relogio + RAM)!
    pub fn draw_taskbar_tray(&mut self, uptime_secs: u64, used_kb: u64) {
        let mins = uptime_secs / 60;
        let secs = uptime_secs % 60;

        let mut tray = StackStr::<40>::new();
        let _ = write!(tray, "RAM: {} KB | {:02}:{:02}", used_kb, mins, secs);
        let s = tray.as_str();

        let tray_w = 340usize.min(self.width / 2);
        let x0 = self.width.saturating_sub(tray_w);
        self.draw_taskbar_slice(x0, self.width);

        let text_x = self.width.saturating_sub(s.len() * 12 + 16);
        self.draw_text(text_x, self.bar_y + 16, s, 2, (205, 248, 228));
    }

    pub fn draw_text(&mut self, x: usize, y: usize, text: &str, scale: usize, color: (u8, u8, u8)) {
        let mut cx = x;
        for ch in text.chars() {
            let bitmap = glyph(ch.to_ascii_uppercase());
            for (row, &bits) in bitmap.iter().enumerate() {
                for col in 0..5 {
                    if (bits & (1 << (4 - col))) != 0 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                self.put_pixel(
                                    cx + col * scale + sx,
                                    y + row * scale + sy,
                                    color.0,
                                    color.1,
                                    color.2,
                                );
                            }
                        }
                    }
                }
            }
            cx += 6 * scale;
        }
    }
}

#[inline]
fn blend(bg: (u8, u8, u8), fg: (u8, u8, u8), alpha: u8) -> (u8, u8, u8) {
    let a = alpha as u32;
    let inv = 255 - a;
    let r = (fg.0 as u32 * a + bg.0 as u32 * inv) / 255;
    let g = (fg.1 as u32 * a + bg.1 as u32 * inv) / 255;
    let b = (fg.2 as u32 * a + bg.2 as u32 * inv) / 255;
    (r as u8, g as u8, b as u8)
}

#[inline]
fn wallpaper_color(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8) {
    let t_y = (y * 255) / h.max(1);
    let t_x = (x * 255) / w.max(1);

    let mut r = (4 + (t_y * 12) / 255) as i32;
    let mut g = (30 + (t_y * 65) / 255) as i32;
    let mut b = (58 + (t_y * 85) / 255) as i32;

    let wave_center = (h * 45) / 100 + ((x * h) / (w.max(1) * 3)) - (h / 6);
    let dist = y.abs_diff(wave_center);
    let band = (h / 4).max(1);
    if dist < band {
        let glow = ((band - dist) * 255) / band;
        let glow2 = (glow * glow) / 255;
        r += ((glow2 * 16) / 255) as i32;
        g += ((glow2 * (80 + (t_x * 45) / 255)) / 255) as i32;
        b += ((glow2 * (95 - (t_x * 35) / 255)) / 255) as i32;
    }

    (r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8)
}

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        ';' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x08],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '\\' => [0x10, 0x08, 0x08, 0x04, 0x02, 0x02, 0x01],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        _   => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}
