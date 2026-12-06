use limine::framebuffer::Framebuffer;

pub struct Screen {
    addr: *mut u8,
    pub width: usize,
    pub height: usize,
    pitch: usize,
    r_shift: u8,
    g_shift: u8,
    b_shift: u8,
}

impl Screen {
    pub fn from_limine(fb: &Framebuffer) -> Option<Self> {
        if fb.bpp != 32 || fb.width == 0 || fb.height == 0 {
            return None;
        }
        Some(Self {
            addr: fb.address() as *mut u8,
            width: fb.width as usize,
            height: fb.height as usize,
            pitch: fb.pitch as usize,
            r_shift: fb.red_mask_shift,
            g_shift: fb.green_mask_shift,
            b_shift: fb.blue_mask_shift,
        })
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

    pub fn draw_vista_desktop(&mut self) {
        let w = self.width;
        let h = self.height;

        // 1. Papel de parede Vista Aurora
        for y in 0..h {
            for x in 0..w {
                let (r, g, b) = wallpaper_color(x, y, w, h);
                self.put_pixel(x, y, r, g, b);
            }
        }

        // 2. Barra de tarefas inferior estilo Vista Aero Glass
        let bar_h = 44usize.min(h / 6);
        let bar_y = h - bar_h;
        for y in bar_y..h {
            let local_y = y - bar_y;
            for x in 0..w {
                if local_y == 0 {
                    // Borda superior escura
                    self.put_blended_over_bg(x, y, (8, 18, 28), 220);
                } else if local_y == 1 {
                    // Reflexo fino branco de vidro
                    self.put_blended_over_bg(x, y, (220, 245, 255), 140);
                } else if local_y < bar_h / 2 {
                    // Metade superior brilhante (gloss Vista)
                    self.put_blended_over_bg(x, y, (45, 95, 125), 175);
                } else {
                    // Metade inferior escura translúcida
                    self.put_blended_over_bg(x, y, (8, 22, 34), 210);
                }
            }
        }

        // Botão Iniciar circular ("Orb" estilo Windows Vista)
        let orb_r = 16i32;
        let orb_cx = 26i32;
        let orb_cy = (bar_y + bar_h / 2) as i32;
        for dy in -orb_r..=orb_r {
            for dx in -orb_r..=orb_r {
                let d2 = dx * dx + dy * dy;
                if d2 <= orb_r * orb_r {
                    let px = (orb_cx + dx) as usize;
                    let py = (orb_cy + dy) as usize;
                    if d2 >= (orb_r - 2) * (orb_r - 2) {
                        self.put_pixel(px, py, 160, 235, 255); // Aro luminoso
                    } else if dy < 0 {
                        // Reflexo brilhante superior do Orb
                        self.put_pixel(px, py, 75, 200, 230);
                    } else {
                        // Base verde-azulada profunda do Orb
                        self.put_pixel(px, py, 18, 125, 165);
                    }
                }
            }
        }

        // 3. Janela central AeroLite Glass
        let win_w = 560usize.min(w.saturating_sub(40));
        let win_h = 260usize.min(h.saturating_sub(bar_h + 60));
        let win_x = (w - win_w) / 2;
        let win_y = (h.saturating_sub(bar_h) - win_h) / 2;
        let title_h = 34usize;
        let border = 8usize;

        // Sombra suave sob a janela
        for y in (win_y + 8)..(win_y + win_h + 12).min(bar_y) {
            for x in (win_x + 8)..(win_x + win_w + 12).min(w) {
                self.put_blended_over_bg(x, y, (0, 0, 0), 95);
            }
        }

        // Moldura de vidro translúcido Aero + reflexo diagonal
        for y in win_y..(win_y + win_h) {
            for x in win_x..(win_x + win_w) {
                let on_outer = x == win_x || x == win_x + win_w - 1 || y == win_y || y == win_y + win_h - 1;
                let on_inner = x == win_x + 1 || x == win_x + win_w - 2 || y == win_y + 1 || y == win_y + win_h - 2;

                if on_outer {
                    self.put_blended_over_bg(x, y, (12, 34, 52), 230);
                } else if on_inner {
                    self.put_blended_over_bg(x, y, (230, 248, 255), 180);
                } else {
                    // Faixa sutil de brilho diagonal no vidro
                    let diag = (x - win_x) + (y - win_y) * 2;
                    let shine = if (diag > 90 && diag < 170) || (diag > 240 && diag < 290) {
                        130u8
                    } else {
                        85u8
                    };
                    self.put_blended_over_bg(x, y, (175, 225, 248), shine);
                }
            }
        }

        // Botão vermelho translúcido "X" (fechar) na barra de título
        let btn_w = 40usize;
        let btn_h = 20usize;
        let btn_x = win_x + win_w - border - btn_w;
        let btn_y = win_y + 4;
        for y in btn_y..(btn_y + btn_h) {
            for x in btn_x..(btn_x + btn_w) {
                let top_half = y < btn_y + btn_h / 2;
                let color = if top_half { (235, 115, 105) } else { (195, 45, 38) };
                self.put_blended_over_bg(x, y, color, 215);
            }
        }
        self.draw_text(btn_x + 16, btn_y + 6, "X", 1, (255, 255, 255));

        // Título da janela
        self.draw_text(win_x + 14, win_y + 11, "YASMIN OS - AEROLITE", 2, (245, 252, 255));

        // Área interna da janela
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
                    self.put_pixel(x, y, 242, 248, 252);
                }
            }
        }

        // Textos informativos dentro da janela
        self.draw_text(body_x + 24, body_y + 22, "YASMIN OS", 4, (12, 82, 118));
        self.draw_text(body_x + 26, body_y + 64, "VERSAO 0.1 - KERNEL HIBRIDO RUST", 2, (35, 65, 85));
        self.draw_text(body_x + 26, body_y + 98, "ARQUITETURA: AMD64 (64-BIT LONG MODE)", 2, (55, 85, 105));
        self.draw_text(body_x + 26, body_y + 124, "MOTOR GRAFICO: AEROLITE ZERO-COPY", 2, (55, 85, 105));
        self.draw_text(body_x + 26, body_y + 150, "STATUS: ATIVO | CPU EM REPOUSO (HLT)", 2, (20, 128, 72));

        // Barra estilizada verde estilo Vista
        let prog_x = body_x + 26;
        let prog_y = body_y + body_h.saturating_sub(32);
        let prog_w = body_w.saturating_sub(52);
        let prog_h = 16usize;
        for y in prog_y..(prog_y + prog_h) {
            for x in prog_x..(prog_x + prog_w) {
                let border_p = x == prog_x || x == prog_x + prog_w - 1 || y == prog_y || y == prog_y + prog_h - 1;
                if border_p {
                    self.put_pixel(x, y, 150, 170, 185);
                } else if y < prog_y + prog_h / 2 {
                    self.put_pixel(x, y, 115, 225, 125);
                } else {
                    self.put_pixel(x, y, 36, 178, 64);
                }
            }
        }

        // Texto na barra de tarefas
        self.draw_text(58, bar_y + 16, "YASMIN OS V0.1", 2, (235, 248, 255));
    }

    pub fn draw_text(&mut self, x: usize, y: usize, text: &str, scale: usize, color: (u8, u8, u8)) {
        let mut cx = x;
        for ch in text.chars() {
            let bitmap = glyph(ch);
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

    // Brilho diagonal Aurora inspirado no Windows Vista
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

    (
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
    )
}

// Fonte bitmap 5x7 embutida (zero dependências)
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
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        _   => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}
