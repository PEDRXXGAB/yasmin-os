/// Motor grafico 2D anti-aliased fiel ao Windows Vista Aero (zero float no loop critico!)

/// Rectangle describing a modified framebuffer region for unified damage tracking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub struct DamageRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

#[allow(dead_code)]
impl DamageRect {
    pub fn union(self, other: Self) -> Self {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.x.saturating_add(self.w).max(other.x.saturating_add(other.w));
        let y1 = self.y.saturating_add(self.h).max(other.y.saturating_add(other.h));
        Self { x: x0, y: y0, w: x1.saturating_sub(x0), h: y1.saturating_sub(y0) }
    }
}

/// Unified damage tracker merging dirty rects before flushing to the GOP framebuffer.
#[allow(dead_code)]
pub struct DamageTracker {
    dirty: Option<DamageRect>,
}

#[allow(dead_code)]
impl DamageTracker {
    pub const fn new() -> Self {
        Self { dirty: None }
    }

    pub fn mark(&mut self, rect: DamageRect) {
        if rect.w == 0 || rect.h == 0 {
            return;
        }
        self.dirty = Some(match self.dirty {
            Some(existing) => existing.union(rect),
            None => rect,
        });
    }

    pub fn take(&mut self) -> Option<DamageRect> {
        self.dirty.take()
    }
}

/// Delta-time helper keeping animations consistent across 25/50/100 Hz refresh rates.
#[allow(dead_code)]
pub fn frame_delta_ms(prev_tick: u64, now_tick: u64) -> u32 {
    (now_tick.saturating_sub(prev_tick).saturating_mul(10)).clamp(1, 100) as u32
}

/// Integer cubic ease-out (`0..=255` input -> `0..=255` output).
#[allow(dead_code)]
#[inline]
pub fn ease_out_cubic(t255: u32) -> u32 {
    let inv = 255u32.saturating_sub(t255.min(255));
    let cube = (inv * inv * inv) / (255 * 255);
    255u32.saturating_sub(cube)
}

/// Unified window snap layout presets shared across Aero, Aurora, and Hyper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SnapLayout {
    LeftHalf,
    RightHalf,
    TwoThirdsLeft,
    OneThirdRight,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[allow(dead_code)]
pub fn snap_rect(layout: SnapLayout, wx: usize, wy: usize, ww: usize, wh: usize) -> (usize, usize, usize, usize) {
    let hw = ww / 2;
    let hh = wh / 2;
    let tw = (ww * 2) / 3;
    let ow = ww.saturating_sub(tw);
    match layout {
        SnapLayout::LeftHalf => (wx, wy, hw, wh),
        SnapLayout::RightHalf => (wx + hw, wy, ww - hw, wh),
        SnapLayout::TwoThirdsLeft => (wx, wy, tw, wh),
        SnapLayout::OneThirdRight => (wx + tw, wy, ow, wh),
        SnapLayout::TopLeft => (wx, wy, hw, hh),
        SnapLayout::TopRight => (wx + hw, wy, ww - hw, hh),
        SnapLayout::BottomLeft => (wx, wy + hh, hw, wh - hh),
        SnapLayout::BottomRight => (wx + hw, wy + hh, ww - hw, wh - hh),
    }
}

/// Samples a wallpaper framebuffer slice and computes an average dominant accent RGB color.
#[allow(dead_code)]
pub fn extract_dominant_accent(pixels_rgb24: &[u32]) -> (u8, u8, u8) {
    if pixels_rgb24.is_empty() {
        return (108, 92, 231); // Yasmin default purple accent
    }
    let step = (pixels_rgb24.len() / 512).max(1);
    let (mut sr, mut sg, mut sb, mut n) = (0u64, 0u64, 0u64, 0u64);
    for &px in pixels_rgb24.iter().step_by(step) {
        let r = (px >> 16) & 0xFF;
        let g = (px >> 8) & 0xFF;
        let b = px & 0xFF;
        sr += r as u64;
        sg += g as u64;
        sb += b as u64;
        n += 1;
    }
    if n == 0 {
        (108, 92, 231)
    } else {
        ((sr / n) as u8, (sg / n) as u8, (sb / n) as u8)
    }
}

/// Lightweight inline integer calculator (`a + b`, `a - b`, `a * b`, `a / b`) for global search.
#[allow(dead_code)]
pub fn evaluate_inline_calc(expr: &str) -> Option<i64> {
    let clean = expr.trim();
    for (op_ch, op_id) in [('+', 0u8), ('-', 1), ('*', 2), ('/', 3)] {
        if let Some((lhs, rhs)) = clean.split_once(op_ch) {
            let a: i64 = lhs.trim().parse().ok()?;
            let b: i64 = rhs.trim().parse().ok()?;
            return match op_id {
                0 => a.checked_add(b),
                1 => a.checked_sub(b),
                2 => a.checked_mul(b),
                3 if b != 0 => a.checked_div(b),
                _ => None,
            };
        }
    }
    None
}

#[inline]
pub fn pack_rgb24(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
fn div255(t: u32) -> u32 {
    (t + 1 + (t >> 8)) >> 8
}

#[inline]
pub fn blend_u32(dst: u32, r: u8, g: u8, b: u8, alpha: u8) -> u32 {
    if alpha == 0 {
        return dst;
    }
    if alpha == 255 {
        return pack_rgb24(r, g, b);
    }
    let a = alpha as u32;
    let inv = 255 - a;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let nr = div255(r as u32 * a + dr * inv);
    let ng = div255(g as u32 * a + dg * inv);
    let nb = div255(b as u32 * a + db * inv);
    (nr << 16) | (ng << 8) | nb
}

#[allow(dead_code)]
#[inline]
pub fn blend_rgb(bg: (u8, u8, u8), fg: (u8, u8, u8), alpha: u8) -> (u8, u8, u8) {
    let a = alpha as u32;
    let inv = 255 - a;
    (
        div255(fg.0 as u32 * a + bg.0 as u32 * inv) as u8,
        div255(fg.1 as u32 * a + bg.1 as u32 * inv) as u8,
        div255(fg.2 as u32 * a + bg.2 as u32 * inv) as u8,
    )
}

#[inline]
pub fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t255: u32) -> (u8, u8, u8) {
    let t = t255.min(255);
    let inv = 255 - t;
    (
        div255(a.0 as u32 * inv + b.0 as u32 * t) as u8,
        div255(a.1 as u32 * inv + b.1 as u32 * t) as u8,
        div255(a.2 as u32 * inv + b.2 as u32 * t) as u8,
    )
}

pub fn isqrt(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

#[inline]
pub fn blend_px(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32, c: (u8, u8, u8), alpha: u8) {
    if x >= 0 && y >= 0 && (x as usize) < bw && (y as usize) < bh && alpha > 0 {
        let idx = (y as usize) * bw + (x as usize);
        buf[idx] = blend_u32(buf[idx], c.0, c.1, c.2, alpha);
    }
}

/// Cobertura anti-aliased (0..255) para um retangulo com cantos arredondados independentes (top_r, bot_r)
#[inline]
pub fn rrect_coverage(lx: i32, ly: i32, w: i32, h: i32, top_r: i32, bot_r: i32) -> u8 {
    if lx < 0 || ly < 0 || lx >= w || ly >= h {
        return 0;
    }
    let (r, cx, cy) = if top_r > 0 && lx < top_r && ly < top_r {
        (top_r, top_r, top_r)
    } else if top_r > 0 && lx >= w - top_r && ly < top_r {
        (top_r, w - 1 - top_r, top_r)
    } else if bot_r > 0 && lx < bot_r && ly >= h - bot_r {
        (bot_r, bot_r, h - 1 - bot_r)
    } else if bot_r > 0 && lx >= w - bot_r && ly >= h - bot_r {
        (bot_r, w - 1 - bot_r, h - 1 - bot_r)
    } else {
        return 255;
    };

    // Supersampling 2x2 no canto arredondado para borda sedosa!
    let mut hits = 0u32;
    let r2 = (r * 2) * (r * 2);
    for sy in 0..2 {
        for sx in 0..2 {
            let dx = (lx * 2 + sx) - (cx * 2);
            let dy = (ly * 2 + sy) - (cy * 2);
            if dx * dx + dy * dy <= r2 {
                hits += 1;
            }
        }
    }
    ((hits * 255) / 4) as u8
}

const fn isqrt_const(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

const fn build_shadow_lut<const N: usize>(spread: i32, max_a: i32) -> [[u8; N]; N] {
    let mut lut = [[0u8; N]; N];
    let mut dy = 0usize;
    while dy < N {
        let mut dx = 0usize;
        while dx < N {
            let dxi = dx as i32;
            let dyi = dy as i32;
            let dist = isqrt_const(dxi * dxi + dyi * dyi);
            if dist < spread {
                let t = spread - dist;
                lut[dy][dx] = ((t * t * max_a) / (spread * spread)) as u8;
            }
            dx += 1;
        }
        dy += 1;
    }
    lut
}

// 169 + 64 = 233 bytes in .rodata (0 heap allocation)
const SHADOW_LUT_ACTIVE: [[u8; 13]; 13] = build_shadow_lut::<13>(12, 118);
const SHADOW_LUT_INACTIVE: [[u8; 8]; 8] = build_shadow_lut::<8>(7, 62);

/// Desenha sombra difusa suave estilo Windows Vista DWM ao redor de uma janela
pub fn draw_soft_shadow(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32, w: i32, h: i32, max_y: usize, active: bool) {
    let t0 = crate::arch::cpu_meter::rdtsc();
    let spread = if active { 12i32 } else { 7i32 };
    let y_off = if active { 4i32 } else { 2i32 };

    let x0 = (x - spread).max(0);
    let y0 = (y - spread + y_off).max(0);
    let x1 = (x + w + spread).min(bw as i32);
    let y1 = (y + h + spread + y_off).min(max_y.min(bh) as i32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let left_end = x.clamp(x0, x1);
    let right_start = (x + w).clamp(x0, x1);

    for py in y0..y1 {
        let dy = if py < y + y_off {
            ((y + y_off) - py) as usize
        } else if py >= y + h + y_off {
            (py - (y + h + y_off - 1)) as usize
        } else {
            0usize
        };
        let row = (py as usize) * bw;

        // Left band (corners + left vertical edge)
        if left_end > x0 {
            if active {
                let lut_row = &SHADOW_LUT_ACTIVE[dy];
                for px in x0..left_end {
                    let a = lut_row[(x - px) as usize];
                    if a > 0 {
                        let idx = row + px as usize;
                        buf[idx] = blend_u32(buf[idx], 0, 0, 0, a);
                    }
                }
            } else {
                let lut_row = &SHADOW_LUT_INACTIVE[dy];
                for px in x0..left_end {
                    let a = lut_row[(x - px) as usize];
                    if a > 0 {
                        let idx = row + px as usize;
                        buf[idx] = blend_u32(buf[idx], 0, 0, 0, a);
                    }
                }
            }
        }

        // Center band: skip completely inside window body (py in y..y+h)
        if py < y || py >= y + h {
            let a = if active {
                SHADOW_LUT_ACTIVE[dy][0]
            } else {
                SHADOW_LUT_INACTIVE[dy][0]
            };
            if a > 0 && right_start > left_end {
                let slice = &mut buf[row + left_end as usize..row + right_start as usize];
                for p in slice.iter_mut() {
                    *p = blend_u32(*p, 0, 0, 0, a);
                }
            }
        }

        // Right band (corners + right vertical edge)
        if x1 > right_start {
            let base = x + w - 1;
            if active {
                let lut_row = &SHADOW_LUT_ACTIVE[dy];
                for px in right_start..x1 {
                    let a = lut_row[(px - base) as usize];
                    if a > 0 {
                        let idx = row + px as usize;
                        buf[idx] = blend_u32(buf[idx], 0, 0, 0, a);
                    }
                }
            } else {
                let lut_row = &SHADOW_LUT_INACTIVE[dy];
                for px in right_start..x1 {
                    let a = lut_row[(px - base) as usize];
                    if a > 0 {
                        let idx = row + px as usize;
                        buf[idx] = blend_u32(buf[idx], 0, 0, 0, a);
                    }
                }
            }
        }
    }
    crate::perf::record_shadow(crate::arch::cpu_meter::rdtsc().saturating_sub(t0));
}

/// Pilula de selecao azul-vidro brilhante oficial do Windows Vista (hover em icones/arquivos/menus!)
pub fn draw_vista_selection_pill(buf: &mut [u32], bw: usize, bh: usize, x: usize, y: usize, w: usize, h: usize, strong: bool) {
    let wi = w as i32;
    let hi = h as i32;
    let alpha_mul: u32 = if strong { 255 } else { 185 };
    for ly in 0..hi {
        let top_half = ly < hi / 2;
        for lx in 0..wi {
            let cov = rrect_coverage(lx, ly, wi, hi, 3, 3);
            if cov == 0 { continue; }
            let border = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1;
            let inner = lx == 1 || lx == wi - 2 || ly == 1 || ly == hi - 2;
            let (col, base_a) = if border {
                ((125, 198, 245), 220u32)
            } else if inner {
                ((245, 252, 255), 160u32)
            } else if top_half {
                ((212, 240, 255), 135u32)
            } else {
                ((168, 218, 252), 145u32)
            };
            let a = ((cov as u32 * base_a * alpha_mul) / (255 * 255)) as u8;
            blend_px(buf, bw, bh, x as i32 + lx, y as i32 + ly, col, a);
        }
    }
}

/// Botao/item em pilula Aero com identidade roxa do Yasmin OS (selecao, foco, hover).
pub fn draw_yasmin_pill(
    buf: &mut [u32],
    bw: usize,
    bh: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    selected: bool,
    hovered: bool,
    dark: bool,
) {
    let wi = w as i32;
    let hi = h as i32;
    let (border, inner, top, bot, alpha_mul) = match (dark, selected, hovered) {
        (true, true, _) => ((172, 134, 255), (218, 198, 255), (96, 62, 178), (64, 42, 128), 245u32),
        (true, false, true) => ((138, 108, 212), (186, 166, 232), (62, 48, 102), (46, 36, 78), 215u32),
        (false, true, _) => ((112, 66, 214), (242, 234, 255), (232, 222, 255), (208, 192, 248), 245u32),
        (false, false, true) => ((148, 118, 224), (248, 244, 255), (242, 236, 255), (226, 216, 252), 210u32),
        (true, false, false) => ((74, 76, 102), (108, 110, 140), (42, 44, 62), (34, 36, 52), 185u32),
        (false, false, false) => ((192, 194, 214), (248, 248, 252), (246, 246, 252), (232, 234, 244), 195u32),
    };
    for ly in 0..hi {
        let top_half = ly < hi / 2;
        for lx in 0..wi {
            let cov = rrect_coverage(lx, ly, wi, hi, 4, 4);
            if cov == 0 { continue; }
            let is_border = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1;
            let is_inner = lx == 1 || lx == wi - 2 || ly == 1 || ly == hi - 2;
            let (col, base_a) = if is_border {
                (border, 238u32)
            } else if is_inner {
                (inner, if selected { 165u32 } else { 110u32 })
            } else if top_half {
                (top, if selected { 210u32 } else { 165u32 })
            } else {
                (bot, if selected { 220u32 } else { 175u32 })
            };
            let a = ((cov as u32 * base_a * alpha_mul) / (255 * 255)) as u8;
            blend_px(buf, bw, bh, x as i32 + lx, y as i32 + ly, col, a);
        }
    }
    if selected && w > 8 && h > 10 {
        let bar_col = if dark { (194, 164, 255) } else { (104, 56, 212) };
        for ly in 5..h.saturating_sub(5) {
            blend_px(buf, bw, bh, x as i32 + 2, y as i32 + ly as i32, bar_col, 245);
            blend_px(buf, bw, bh, x as i32 + 3, y as i32 + ly as i32, bar_col, 245);
        }
    }
}

/// Botao circular de vidro azul brilhante do Windows Vista (< Voltar / > Avancar / ? Ajuda)
pub fn draw_vista_round_orb(buf: &mut [u32], bw: usize, bh: usize, cx: i32, cy: i32, r: i32, enabled: bool) {
    let r2_4 = (r * 2) * (r * 2);
    for dy in -r..=r {
        for dx in -r..=r {
            let mut hits = 0u32;
            for sy in 0..2 {
                for sx in 0..2 {
                    let rx = dx * 2 + sx;
                    let ry = dy * 2 + sy;
                    if rx * rx + ry * ry <= r2_4 {
                        hits += 1;
                    }
                }
            }
            if hits == 0 { continue; }
            let dist = isqrt(dx * dx + dy * dy);
            let col = if dist >= r - 1 {
                if enabled { (26, 68, 112) } else { (92, 118, 142) }
            } else if dist == r - 2 {
                (220, 240, 255)
            } else if dy < 0 {
                let t = ((dy + r) * 255 / r.max(1)) as u32;
                if enabled {
                    lerp_rgb((168, 224, 255), (68, 156, 222), t)
                } else {
                    lerp_rgb((210, 226, 238), (156, 180, 202), t)
                }
            } else {
                let t = ((dy) * 255 / r.max(1)) as u32;
                if enabled {
                    lerp_rgb((26, 102, 178), (58, 162, 224), t)
                } else {
                    lerp_rgb((124, 152, 178), (168, 192, 212), t)
                }
            };
            let a = ((hits * 255) / 4) as u8;
            blend_px(buf, bw, bh, cx + dx, cy + dy, col, a);
        }
    }
}

/// Desenha linha anti-aliased grossa ou fina
pub fn draw_line_buf(buf: &mut [u32], bw: usize, bh: usize, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: (u8, u8, u8), alpha: u8) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        blend_px(buf, bw, bh, x0, y0, c, alpha);
        if x0 == x1 && y0 == y1 { break; }
        let e2 = 2 * err;
        if e2 >= dy { err += dy; x0 += sx; }
        if e2 <= dx { err += dx; y0 += sy; }
    }
}

// =========================================================================
// LOGO OFICIAL YASMIN OS (ESPIRAL ROXO/ROSA/LILAS EM SDF SUPERSAMPLED 2x2!)
// =========================================================================

#[allow(dead_code)]
fn sample_yasmin_swirl(fx: i32, fy: i32, r_scaled: i32, in_orb: bool) -> Option<(u8, u8, u8)> {
    // Coordenadas normalizadas em -100..+100
    let nx = (fx * 100) / r_scaled.max(1);
    let ny = (fy * 100) / r_scaled.max(1);
    let d2 = nx * nx + ny * ny;
    if d2 > 100 * 100 {
        return None;
    }
    let rn = isqrt(d2);

    // 1. Aro cromado + vidro do Botao Iniciar Vista Orb
    if in_orb && rn >= 90 {
        let rim = if ny < -10 {
            lerp_rgb((242, 248, 255), (156, 178, 206), ((ny + 100) * 255 / 110) as u32)
        } else {
            lerp_rgb((78, 52, 118), (22, 16, 40), ((ny + 10) * 255 / 110) as u32)
        };
        return Some(rim);
    }

    // 2. Geometria de crescentes sobrepostos fiel ao logo roxo espiral!
    // Base do disco (fundo vidro escuro no Orb, branco luminoso no emblema)
    let mut col = if in_orb {
        lerp_rgb((52, 20, 96), (22, 10, 48), ((ny + 100) * 255 / 200) as u32)
    } else {
        (252, 248, 255)
    };

    let scale_r = if in_orb { 84 } else { 96 };
    let sx = (nx * 100) / scale_r;
    let sy = (ny * 100) / scale_r;
    let sd = isqrt(sx * sx + sy * sy);

    if sd <= 100 {
        // Arco 1 (externo direito/inferior): Roxo Real profundo (#54138C -> #7B22BC)
        let h1x = sx + 12;
        let h1y = sy + 10;
        let in_deep_purple = sd <= 100 && (h1x * h1x + h1y * h1y) >= 68 * 68;
        if in_deep_purple {
            let t = ((sx + sy + 200) * 255 / 400).clamp(0, 255) as u32;
            col = lerp_rgb((128, 38, 198), (64, 14, 128), t);
        }

        // Arco 2 (inferior-esquerdo/direito medio): Violeta luminoso (#9C42DF -> #B85CE8)
        let c2x = sx + 6;
        let c2y = sy - 8;
        let h2x = sx - 10;
        let h2y = sy + 12;
        if (c2x * c2x + c2y * c2y) <= 92 * 92 && (h2x * h2x + h2y * h2y) >= 58 * 58 && sy > -42 {
            let t = ((sx + 100) * 255 / 200).clamp(0, 255) as u32;
            col = blend_rgb(col, lerp_rgb((118, 46, 204), (192, 92, 232), t), 225);
        }

        // Arco 3 (superior-esquerdo dominante): Rosa/Magenta vibrante (#F568B4 -> #FF9AD2)
        let c3x = sx + 8;
        let c3y = sy + 10;
        let h3x = sx - 16;
        let h3y = sy - 12;
        if (c3x * c3x + c3y * c3y) <= 92 * 92 && (h3x * h3x + h3y * h3y) >= 56 * 56 && (sy < 45 || sx < 10) {
            let t = ((sy + 100) * 255 / 160).clamp(0, 255) as u32;
            col = blend_rgb(col, lerp_rgb((255, 148, 212), (238, 86, 174), t), 235);
        }

        // Arco 4 (espiral interna): Lilas/Lavanda translucido (#B388FF)
        let c4x = sx - 2;
        let c4y = sy - 2;
        let h4x = sx + 12;
        let h4y = sy - 10;
        if (c4x * c4x + c4y * c4y) <= 70 * 70 && (h4x * h4x + h4y * h4y) >= 44 * 44 && (sx < 38 || sy < 24) {
            col = blend_rgb(col, (176, 128, 252), 205);
        }

        // Arco 5 (cauda interna rosa-violeta a direita)
        let c5x = sx - 10;
        let c5y = sy - 4;
        let h5x = sx + 8;
        let h5y = sy + 10;
        if (c5x * c5x + c5y * c5y) <= 68 * 68 && (h5x * h5x + h5y * h5y) >= 48 * 48 && sx > -8 && sy > -35 {
            col = blend_rgb(col, (218, 92, 214), 210);
        }

        // Miolo central limpo (branco no logo, vidro violeta luminoso no Orb)
        if sd < 38 {
            if in_orb {
                col = blend_rgb(col, (238, 224, 255), 42);
            } else {
                col = (252, 248, 255);
            }
        }
    }

    // 3. Reflexo de cupula de vidro curvo estilo Windows Vista Start Orb!
    if in_orb && rn < 88 {
        // Elipse de reflexo brilhante na metade superior
        let gx = nx;
        let gy = (ny + 48) * 145 / 100;
        let gd = isqrt(gx * gx + gy * gy);
        if gd < 68 && ny < -4 {
            let strength = (((68 - gd) * 130) / 68).clamp(0, 145) as u8;
            col = blend_rgb(col, (255, 250, 255), strength);
        }
        // Brilho suave na borda inferior do Orb (efeito vidro Vista)
        if ny > 45 && rn > 58 {
            col = blend_rgb(col, (215, 168, 255), 72);
        }
    }

    Some(col)
}

#[allow(dead_code)]
pub fn draw_yasmin_logo_aa(buf: &mut [u32], bw: usize, bh: usize, cx: i32, cy: i32, radius: i32, in_orb: bool) {
    let r2 = radius * 2;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let px = cx + dx;
            let py = cy + dy;
            if px < 0 || py < 0 || (px as usize) >= bw || (py as usize) >= bh {
                continue;
            }
            let mut sr = 0u32;
            let mut sg = 0u32;
            let mut sb = 0u32;
            let mut hits = 0u32;
            for sy in 0..2 {
                for sx in 0..2 {
                    if let Some((r, g, b)) = sample_yasmin_swirl(dx * 2 + sx, dy * 2 + sy, r2, in_orb) {
                        sr += r as u32;
                        sg += g as u32;
                        sb += b as u32;
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let col = ((sr / hits) as u8, (sg / hits) as u8, (sb / hits) as u8);
                let a = ((hits * 255) / 4) as u8;
                blend_px(buf, bw, bh, px, py, col, a);
            }
        }
    }
}

// =========================================================================
// ICONES 3D SOMBREADOS ESTILO WINDOWS VISTA (40x40 + MINI ICONES 18x18)
// =========================================================================

#[allow(dead_code)]
pub fn draw_vista_icon_computer(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32) {
    // Sombra no chao
    for dy in 0..5 {
        for dx in 2..38 {
            blend_px(buf, bw, bh, x + dx, y + 36 + dy, (0, 0, 0), (48 - dy * 9) as u8);
        }
    }
    // Gabinete prata-vidro a esquerda (como no Welcome Center do Vista!)
    for ly in 8..34 {
        for lx in 1..12 {
            let edge = lx == 1 || lx == 11 || ly == 8 || ly == 33;
            let col = if edge { (86, 102, 118) } else { lerp_rgb((238, 245, 252), (162, 180, 198), ((lx - 1) * 255 / 10) as u32) };
            blend_px(buf, bw, bh, x + lx, y + ly, col, 255);
        }
    }
    // LED azul brilhante no gabinete
    blend_px(buf, bw, bh, x + 6, y + 14, (72, 210, 255), 255);
    blend_px(buf, bw, bh, x + 7, y + 14, (140, 238, 255), 255);

    // Base oval metalica do monitor
    for ly in 31..37 {
        for lx in 14..34 {
            let t = ((ly - 31) * 255 / 6) as u32;
            blend_px(buf, bw, bh, x + lx, y + ly, lerp_rgb((236, 244, 252), (128, 146, 166), t), 255);
        }
    }
    // Pescoço do monitor
    for ly in 27..32 {
        for lx in 21..27 {
            blend_px(buf, bw, bh, x + lx, y + ly, (152, 170, 188), 255);
        }
    }
    // Moldura LCD prata/preta com tela Vista azul brilhante + reflexo diagonal
    for ly in 4..28 {
        for lx in 9..39 {
            let cov = rrect_coverage(lx - 9, ly - 4, 30, 24, 3, 3);
            if cov == 0 { continue; }
            let bezel = lx < 11 || lx > 36 || ly < 6 || ly > 25;
            let col = if bezel {
                lerp_rgb((72, 92, 114), (24, 34, 48), ((ly - 4) * 255 / 24) as u32)
            } else {
                let mut sc = lerp_rgb((36, 134, 218), (10, 62, 148), ((ly - 6) * 255 / 20) as u32);
                // Reflexo diagonal branco de vidro na tela
                if (lx - 11) + (ly - 6) * 2 < 24 {
                    sc = blend_rgb(sc, (215, 245, 255), 95);
                }
                // Brilho verde-aurora Vista no canto inferior esquerdo da telinha!
                if lx < 24 && ly > 18 {
                    sc = blend_rgb(sc, (124, 232, 138), 115);
                }
                sc
            };
            blend_px(buf, bw, bh, x + lx, y + ly, col, cov);
        }
    }
}

#[allow(dead_code)]
pub fn draw_vista_icon_recycle(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32) {
    // Lixeira cilindrica de vidro translucido classica do Windows Vista!
    for dy in 0..5 {
        for dx in 7..33 {
            blend_px(buf, bw, bh, x + dx, y + 36 + dy, (0, 0, 0), (50 - dy * 9) as u8);
        }
    }
    for ly in 6..36 {
        let inset = (ly - 6) / 7;
        let x0 = 8 + inset;
        let x1 = 32 - inset;
        for lx in x0..x1 {
            let rim = ly < 10;
            let edge = lx == x0 || lx == x1 - 1 || ly == 35;
            let (col, a) = if edge {
                ((76, 118, 146), 235u8)
            } else if rim {
                (lerp_rgb((242, 250, 255), (156, 188, 212), ((ly - 6) * 255 / 4) as u32), 235u8)
            } else {
                let shine = if lx < x0 + 6 { 185 } else if lx > x1 - 5 { 155 } else { 118 };
                let base = lerp_rgb((196, 232, 250), (112, 168, 204), ((ly - 10) * 255 / 26) as u32);
                (base, shine)
            };
            blend_px(buf, bw, bh, x + lx, y + ly, col, a);
        }
    }
    // Folhinha/reflexo verde reciclagem sutil dentro do vidro
    for ly in 18..27 {
        for lx in 16..24 {
            if (lx + ly) % 3 == 0 {
                blend_px(buf, bw, bh, x + lx, y + ly, (118, 218, 142), 165);
            }
        }
    }
}

#[allow(dead_code)]
pub fn draw_vista_icon_console(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32) {
    draw_soft_shadow(buf, bw, bh, x + 2, y + 5, 36, 30, bh, false);
    for ly in 5..35 {
        for lx in 2..38 {
            let cov = rrect_coverage(lx - 2, ly - 5, 36, 30, 4, 2);
            if cov == 0 { continue; }
            let edge = lx == 2 || lx == 37 || ly == 5 || ly == 34;
            let title = ly < 13;
            let col = if edge {
                (44, 86, 118)
            } else if title {
                lerp_rgb((162, 218, 248), (58, 134, 186), ((ly - 5) * 255 / 8) as u32)
            } else {
                lerp_rgb((18, 28, 40), (8, 14, 22), ((ly - 13) * 255 / 22) as u32)
            };
            blend_px(buf, bw, bh, x + lx, y + ly, col, cov);
        }
    }
    // Simbolo C:\>_ nitido dentro da janela
    draw_line_buf(buf, bw, bh, x + 8, y + 18, x + 13, y + 22, (110, 255, 162), 255);
    draw_line_buf(buf, bw, bh, x + 13, y + 22, x + 8, y + 26, (110, 255, 162), 255);
    draw_line_buf(buf, bw, bh, x + 16, y + 26, x + 23, y + 26, (110, 255, 162), 255);
}

#[allow(dead_code)]
pub fn draw_vista_icon_notepad(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32) {
    draw_soft_shadow(buf, bw, bh, x + 6, y + 3, 28, 34, bh, false);
    for ly in 3..37 {
        for lx in 6..34 {
            let fold = lx >= 25 && ly <= 11;
            if fold && (lx - 25) > (ly - 3) {
                continue;
            }
            let edge = lx == 6 || lx == 33 || ly == 3 || ly == 36 || (fold && (lx - 25) == (ly - 3));
            let col = if edge {
                (118, 150, 178)
            } else if fold {
                lerp_rgb((232, 242, 252), (182, 208, 230), ((ly - 3) * 255 / 9) as u32)
            } else {
                lerp_rgb((255, 255, 255), (232, 242, 250), ((ly - 3) * 255 / 34) as u32)
            };
            blend_px(buf, bw, bh, x + lx, y + ly, col, 255);
        }
    }
    // Espiral azul no topo + linhas de texto
    for lx in 7..25 {
        blend_px(buf, bw, bh, x + lx, y + 4, (64, 152, 212), 255);
        blend_px(buf, bw, bh, x + lx, y + 5, (112, 192, 240), 255);
    }
    for row in 0..4 {
        let ry = y + 14 + row * 5;
        let len = if row == 3 { 12 } else { 19 };
        draw_line_buf(buf, bw, bh, x + 10, ry, x + 10 + len, ry, (112, 156, 196), 220);
    }
}

/// Pasta dourada 3D estilo Windows Vista (com folhas brancas dentro!)
#[allow(dead_code)]
pub fn draw_vista_folder_small(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32) {
    // Aba traseira dourada
    for ly in 1..6 {
        for lx in 1..10 {
            blend_px(buf, bw, bh, x + lx, y + ly, (226, 172, 46), 255);
        }
    }
    // Folhinha branca espiando dentro da pasta (marca registrada do Vista!)
    for ly in 4..10 {
        for lx in 3..18 {
            blend_px(buf, bw, bh, x + lx, y + ly, (250, 252, 255), 245);
        }
    }
    // Frente translucida dourada brilhante
    for ly in 6..18 {
        let t = ((ly - 6) * 255 / 12) as u32;
        for lx in 0..20 {
            let cov = rrect_coverage(lx, ly - 6, 20, 12, 2, 2);
            if cov == 0 { continue; }
            let edge = lx == 0 || lx == 19 || ly == 6 || ly == 17;
            let col = if edge {
                (176, 124, 24)
            } else if ly < 10 {
                lerp_rgb((255, 236, 146), (248, 204, 76), t)
            } else {
                lerp_rgb((242, 188, 52), (218, 156, 28), t)
            };
            blend_px(buf, bw, bh, x + lx, y + ly, col, cov);
        }
    }
}

#[allow(dead_code)]
pub fn draw_vista_doc_small(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32) {
    for ly in 1..18 {
        for lx in 3..17 {
            let fold = lx >= 12 && ly <= 5;
            if fold && (lx - 12) > (ly - 1) { continue; }
            let edge = lx == 3 || lx == 16 || ly == 1 || ly == 17;
            let col = if edge { (124, 156, 184) } else { lerp_rgb((255, 255, 255), (234, 243, 250), ((ly - 1) * 255 / 17) as u32) };
            blend_px(buf, bw, bh, x + lx, y + ly, col, 255);
        }
    }
    draw_line_buf(buf, bw, bh, x + 6, y + 7, x + 13, y + 7, (96, 152, 204), 220);
    draw_line_buf(buf, bw, bh, x + 6, y + 11, x + 12, y + 11, (124, 174, 214), 220);
}

// =========================================================================
// WALLPAPER WINDOWS VISTA AURORA CURVO SEDOSO (COM MICRO-DITHER SEM BANDING!)
// =========================================================================

pub fn vista_aurora_pixel(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8) {
    let u = ((x as i64) * 1000) / (w.max(1) as i64); // 0..1000
    let v = ((y as i64) * 1000) / (h.max(1) as i64); // 0..1000

    // 1. Fundo oceanico profundo do Vista (azul-petroleo -> turquesa -> safira)
    let mut r = 4 + (v * 14) / 1000 + ((1000 - u) * 8) / 1000;
    let mut g = 46 + (v * 68) / 1000 + (u * 36) / 1000;
    let mut b = 68 + (u * 78) / 1000 + (v * 34) / 1000;

    // 2. Cortinas verticais sutis de luz Aurora no terco superior
    let curtain_wave = ((u * 7 + (v / 5)) % 400 - 200).abs(); // 0..200 onda suave triangular
    let top_fade = (1000 - v).max(0);
    let curtain_glow = ((200 - curtain_wave) * top_fade) / 2000; // 0..100
    r += (curtain_glow * 12) / 100;
    g += (curtain_glow * 46) / 100;
    b += (curtain_glow * 44) / 100;

    // 3. Onda curva organica inferior-esquerda (dourado-lima -> esmeralda Vista!)
    // Curva parabolica suave subindo e arqueando em direcao a direita
    let c1_y = 870 - (u * 120) / 1000 - ((u * u) / 6500);
    let d1 = (v - c1_y).abs();
    if d1 < 360 {
        let s = (360 - d1) * 255 / 360;
        let s2 = (s * s) / 255;
        let left_weight = (1000 - (u * 72) / 100).max(0);
        r += (s2 * left_weight * 146) / (255 * 1000);
        g += (s2 * left_weight * 142) / (255 * 1000);
        b -= (s2 * left_weight * 28) / (255 * 1000);
    }

    // 4. Grande fita sedosa curva de Aurora atravessando o centro (borda superior nitida!)
    let c2_y = 780 - (u * 620) / 1000 + ((u * u) / 3800);
    let rel2 = v - c2_y;
    if rel2 > -140 && rel2 < 260 {
        let s = if rel2 < 0 {
            // Borda superior nitida luminosa (como seda retroiluminada!)
            (140 + rel2) * 255 / 140
        } else {
            // Queda longa e macia para baixo
            (260 - rel2) * 255 / 260
        };
        let s2 = (s * s) / 255;
        r += (s2 * 48) / 255;
        g += (s2 * 116) / 255;
        b += (s2 * 96) / 255;
    }

    // 5. Filamentos finos luminosos curvos (assinatura visual do Vista Ultimate!)
    let f1_y = 820 - (u * 420) / 1000 + ((u * u) / 3100);
    let df1 = (v - f1_y).abs();
    if df1 < 44 {
        let s = (44 - df1) * 255 / 44;
        let s2 = (s * s) / 255;
        r += (s2 * 76) / 255;
        g += (s2 * 118) / 255;
        b += (s2 * 92) / 255;
    }

    let f2_y = 260 + (u * 290) / 1000 - ((u * u) / 4800);
    let df2 = (v - f2_y).abs();
    if df2 < 65 {
        let s = (65 - df2) * 255 / 65;
        let s2 = (s * s) / 255;
        r += (s2 * 26) / 255;
        g += (s2 * 72) / 255;
        b += (s2 * 82) / 255;
    }

    // 6. Micro-dither Bayer 2x2 para degradês 100% lisos sem faixas!
    let dither = match ((x & 1) << 1) | (y & 1) {
        0 => -1,
        1 => 1,
        2 => 1,
        _ => 0,
    };

    (
        (r + dither).clamp(0, 255) as u8,
        (g + dither).clamp(0, 255) as u8,
        (b + dither).clamp(0, 255) as u8,
    )
}
