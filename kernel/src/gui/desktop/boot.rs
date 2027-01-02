use super::Desktop;
use crate::arch::idt;
use crate::gui::gfx;

const CREDIT: &str = "© Programado por Pedro Gabriel Pereira da Silva";
const TITLE: &str = "Yasmin OS";
const BAR_WIDTH: usize = 224;
const BAR_HEIGHT: usize = 12;
const LOGO_RADIUS: i32 = 42;
const MIN_BOOT_TICKS: u64 = 5 * 100;

/// Interpolação linear entre duas cores RGB com fator `t` em `0..=255`.
#[inline]
fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: u32) -> (u8, u8, u8) {
    let t = t.min(255);
    let inv = 255 - t;
    (
        ((a.0 as u32 * inv + b.0 as u32 * t) / 255) as u8,
        ((a.1 as u32 * inv + b.1 as u32 * t) / 255) as u8,
        ((a.2 as u32 * inv + b.2 as u32 * t) / 255) as u8,
    )
}

/// Curva suave quadrática (aproximação inteira de `sin^2`/cosseno) para o cometa Vista.
#[inline]
fn smooth_falloff(dist: i32, half_width: i32) -> u32 {
    if dist >= half_width || half_width <= 0 {
        return 0;
    }
    let rem = (half_width - dist) as u32;
    let hw = half_width as u32;
    (rem * rem * 255) / (hw * hw)
}

/// Raiz quadrada inteira rápida (`isqrt`) para cápsula anti-aliased.
#[inline]
fn isqrt_u32(n: u32) -> u32 {
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

impl Desktop {
    fn boot_bar_origin(&self) -> (usize, usize) {
        ((self.width - BAR_WIDTH) / 2, self.height * 3 / 4)
    }

    fn boot_logo_center(&self) -> (i32, i32) {
        let (_, bar_y) = self.boot_bar_origin();
        let cx = (self.width / 2) as i32;
        let cy = (bar_y as i32) / 2 + 10;
        (cx, cy)
    }

    fn boot_bar_fits(&self) -> bool {
        self.width >= 320 && self.height >= 200
    }

    #[inline]
    fn put_boot_px(&mut self, x: usize, y: usize, col: (u8, u8, u8)) {
        if x < self.width && y < self.height {
            self.back_buf[y * self.width + x] =
                ((col.0 as u32) << 16) | ((col.1 as u32) << 8) | (col.2 as u32);
        }
    }

    /// Desenha halo roxo radial suave atrás do logo Yasmin OS (pulso estilo Vista).
    fn draw_boot_logo(&mut self, tick: u64) {
        let (cx, cy) = self.boot_logo_center();
        let glow_r = LOGO_RADIUS + 26;
        // Pulso respiratório suave entre 75% e 100%.
        let phase = (tick % 160) as i32;
        let tri = if phase < 80 { phase } else { 160 - phase };
        let pulse = 185u32 + (tri as u32 * 70) / 80; // 185..=255

        for dy in -glow_r..=glow_r {
            let py = cy + dy;
            if py < 0 || (py as usize) >= self.height {
                continue;
            }
            for dx in -glow_r..=glow_r {
                let px = cx + dx;
                if px < 0 || (px as usize) >= self.width {
                    continue;
                }
                let d2 = (dx * dx + dy * dy) as u32;
                let max_d2 = (glow_r * glow_r) as u32;
                if d2 >= max_d2 {
                    self.put_boot_px(px as usize, py as usize, (0, 0, 0));
                    continue;
                }
                let d = isqrt_u32(d2) as i32;
                let fall = smooth_falloff(d, glow_r);
                let strength = (fall * pulse) / 255;
                let col = lerp_rgb((0, 0, 0), (112, 42, 198), (strength * 155) / 255);
                self.put_boot_px(px as usize, py as usize, col);
            }
        }

        gfx::draw_yasmin_logo_aa(
            &mut self.back_buf,
            self.width,
            self.height,
            cx,
            cy,
            LOGO_RADIUS,
            true,
        );
    }

    pub fn show_boot(&mut self) {
        self.back_buf.fill(0);
        if self.boot_bar_fits() {
            self.draw_boot_logo(0);

            let (cx, cy) = self.boot_logo_center();
            let title_size = 18;
            let title_w = self.font.measure_width(TITLE, title_size);
            self.draw_text_aa(
                (cx as usize).saturating_sub(title_w / 2),
                (cy + LOGO_RADIUS + 14) as usize,
                TITLE,
                title_size,
                (230, 224, 240),
                title_w + 2,
            );

            let (_, bar_y) = self.boot_bar_origin();
            let credit_size = 11;
            let credit_w = self.font.measure_width(CREDIT, credit_size);
            self.draw_text_aa(
                self.width.saturating_sub(credit_w) / 2,
                (bar_y + BAR_HEIGHT + 22).min(self.height.saturating_sub(18)),
                CREDIT,
                credit_size,
                (164, 158, 176),
                credit_w + 2,
            );

            self.draw_boot_bar(0);
        }
        self.present_pixels(0, 0, self.width, self.height);
    }

    /// Barra em cápsula arredondada estilo Windows Vista com cometa roxo suave.
    fn draw_boot_bar(&mut self, tick: u64) {
        let (bx, by) = self.boot_bar_origin();
        let w = BAR_WIDTH as i32;
        let h = BAR_HEIGHT as i32;
        let radius = h / 2; // semicírculos perfeitos nas extremidades
        let inner_r = radius - 1;
        let half_w = w - 2 * radius;

        // Cometa roxo estilo Vista deslizando suavemente da esquerda para a direita.
        let travel = w + 120;
        let head = ((tick * 3) / 2) as i32 % travel - 60;

        for ly in 0..h {
            // Altura normalizada 0..=255 dentro da barra para gradiente vertical + brilho de vidro.
            let v_t = (ly as u32 * 255) / (h - 1).max(1) as u32;
            let top_gloss = if ly <= 3 { 75 - (ly as u32) * 18 } else { 0 };

            for lx in 0..w {
                // Distância até o segmento central da cápsula (SDF de pill horizontal).
                let cx = if lx < radius {
                    radius
                } else if lx > radius + half_w {
                    radius + half_w
                } else {
                    lx
                };
                let dx = lx - cx;
                let dy = ly - radius;
                let d2 = (dx * dx + dy * dy) as u32;
                let outer_d2 = (radius * radius) as u32;
                let inner_d2 = (inner_r * inner_r) as u32;

                if d2 > outer_d2 {
                    self.put_boot_px(bx + lx as usize, by + ly as usize, (0, 0, 0));
                    continue;
                }

                // Borda metálica escura com leve bisel superior/inferior (estilo Vista).
                if d2 >= inner_d2 || ly == 0 || ly == h - 1 {
                    let rim = lerp_rgb((138, 128, 158), (52, 44, 66), v_t);
                    self.put_boot_px(bx + lx as usize, by + ly as usize, rim);
                    continue;
                }

                // Fundo interno escuro da cavidade de vidro.
                let mut col = lerp_rgb((22, 16, 30), (9, 6, 14), v_t);

                // Cometa roxo principal + 2 ondas suaves (efeito triplo luminoso do Windows Vista).
                let g1 = smooth_falloff((lx - head).abs(), 38);
                let g2 = (smooth_falloff((lx - (head - 22)).abs(), 28) * 185) / 255;
                let g3 = (smooth_falloff((lx - (head - 42)).abs(), 22) * 120) / 255;
                let glow = g1.max(g2).max(g3);

                if glow > 0 {
                    // Paleta roxa Vista: borda violeta escura -> roxo vibrante -> núcleo lavanda brilhante.
                    let base_purple = if ly < 4 {
                        lerp_rgb((196, 130, 255), (242, 224, 255), (glow * 210) / 255)
                    } else if ly < 8 {
                        lerp_rgb((122, 44, 212), (208, 134, 255), (glow * 220) / 255)
                    } else {
                        lerp_rgb((66, 20, 128), (138, 60, 220), glow)
                    };
                    col = lerp_rgb(col, base_purple, glow);
                }

                // Reflexo especular de vidro na faixa superior da cápsula.
                if top_gloss > 0 {
                    col = lerp_rgb(col, (235, 225, 250), top_gloss);
                }

                self.put_boot_px(bx + lx as usize, by + ly as usize, col);
            }
        }
    }

    pub fn animate_boot(&mut self, start: u64) {
        if !self.boot_bar_fits() {
            return;
        }
        let (bx, by) = self.boot_bar_origin();
        let (cx, cy) = self.boot_logo_center();
        let glow_r = LOGO_RADIUS + 26;
        let lx = (cx - glow_r).max(0) as usize;
        let ly = (cy - glow_r).max(0) as usize;
        let lw = ((glow_r * 2 + 1) as usize).min(self.width.saturating_sub(lx));
        let lh = ((glow_r * 2 + 1) as usize).min(self.height.saturating_sub(ly));

        let mut last_tick = None;
        loop {
            let elapsed = idt::ticks().saturating_sub(start);
            if elapsed >= MIN_BOOT_TICKS {
                break;
            }
            if last_tick != Some(elapsed) {
                self.draw_boot_bar(elapsed);
                self.present_pixels(bx, by, BAR_WIDTH, BAR_HEIGHT);
                if elapsed % 3 == 0 {
                    self.draw_boot_logo(elapsed);
                    self.present_pixels(lx, ly, lw, lh);
                }
                last_tick = Some(elapsed);
            }
            x86_64::instructions::hlt();
        }
    }
}
