#[inline]
pub fn blend(bg: (u8, u8, u8), fg: (u8, u8, u8), alpha: u8) -> (u8, u8, u8) {
    let a = alpha as u32;
    let inv = 255 - a;
    let r = (fg.0 as u32 * a + bg.0 as u32 * inv) / 255;
    let g = (fg.1 as u32 * a + bg.1 as u32 * inv) / 255;
    let b = (fg.2 as u32 * a + bg.2 as u32 * inv) / 255;
    (r as u8, g as u8, b as u8)
}

/// Papel de parede oficial estilo Windows Vista Aurora (esmeralda, ciano e luz limao)
#[inline]
pub fn wallpaper_color(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8) {
    let w1 = w.max(1);
    let h1 = h.max(1);
    let tx = (x * 255) / w1;
    let ty = (y * 255) / h1;

    // Base turquesa profunda -> verde-azulado Vista
    let mut r = (4 + (tx * 10) / 255 + (ty * 8) / 255) as i32;
    let mut g = (38 + (ty * 62) / 255 + (tx * 24) / 255) as i32;
    let mut b = (78 + (tx * 55) / 255 - (ty * 12) / 255) as i32;

    // Faixa Aurora 1: onda ciano-esmeralda atravessando a tela
    let wave1 = (h * 42) / 100 + ((x * h) / (w1 * 4)) - (h / 8);
    let d1 = y.abs_diff(wave1);
    let band1 = (h / 3).max(1);
    if d1 < band1 {
        let p = ((band1 - d1) * 255) / band1;
        let glow = (p * p) / 255;
        r += ((glow * (12 + (tx * 30) / 255)) / 255) as i32;
        g += ((glow * (112 + (tx * 28) / 255)) / 255) as i32;
        b += ((glow * (118 - (tx * 32) / 255)) / 255) as i32;
    }

    // Faixa Aurora 2: brilho verde-limao sedoso no canto inferior esquerdo (estilo img0 Vista!)
    let wave2 = (h * 78) / 100 - ((x * h) / (w1 * 3)) + (h / 9);
    let d2 = y.abs_diff(wave2);
    let band2 = (h / 4).max(1);
    if d2 < band2 {
        let p = ((band2 - d2) * 255) / band2;
        let glow = (p * p) / 255;
        let left_fade = 255usize.saturating_sub(tx / 2);
        let f = (glow * left_fade) / 255;
        r += ((f * 95) / 255) as i32;
        g += ((f * 135) / 255) as i32;
        b += ((f * 28) / 255) as i32;
    }

    // Raio diagonal fino brilhante estilo Vista
    let ray_y = (h * 22) / 100 + ((x * h) / (w1 * 2));
    let d3 = y.abs_diff(ray_y);
    if d3 < 28 {
        let g3 = ((28 - d3) * (28 - d3) * 40) / (28 * 28);
        r += g3 as i32;
        g += (g3 * 2) as i32;
        b += (g3 * 2) as i32;
    }

    (r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8)
}

/// Logo oficial do Yasmin OS (anel espiral roxo/magenta/lavanda baseado na sua imagem!)
/// Retorna Some((r, g, b, alpha)) para pixels dentro da espiral.
#[inline]
pub fn yasmin_logo_pixel(dx: i32, dy: i32, radius: i32) -> Option<(u8, u8, u8, u8)> {
    let r2 = radius * radius;
    let d2 = dx * dx + dy * dy;
    if d2 > r2 || radius < 4 {
        return None;
    }

    // Centro vazado da espiral
    let hole_r = (radius * 44) / 100;
    if d2 < hole_r * hole_r {
        return None;
    }

    // 3 arcos crescentes sobrepostos que formam o vortice roxo/rosa/lavanda
    let c_pink_x = (radius * 18) / 100;
    let c_pink_y = (radius * 22) / 100;
    let r_pink = (radius * 72) / 100;
    let in_pink_arc = (dx - c_pink_x).pow(2) + (dy - c_pink_y).pow(2) > r_pink * r_pink;

    let c_dark_x = -(radius * 18) / 100;
    let c_dark_y = -(radius * 16) / 100;
    let r_dark = (radius * 74) / 100;
    let in_dark_arc = (dx - c_dark_x).pow(2) + (dy - c_dark_y).pow(2) > r_dark * r_dark;

    let c_lav_x = (radius * 10) / 100;
    let c_lav_y = -(radius * 14) / 100;
    let r_lav = (radius * 62) / 100;
    let in_lav_arc = (dx - c_lav_x).pow(2) + (dy - c_lav_y).pow(2) <= r_lav * r_lav
        && (dx + (radius * 8) / 100).pow(2) + (dy - (radius * 4) / 100).pow(2) >= ((radius * 42) / 100).pow(2);

    let (mut r, mut g, mut b) = if in_pink_arc && dy < (radius * 35) / 100 && dx < (radius * 55) / 100 {
        // Arco superior esquerdo rosa-magenta brilhante
        (246i32, 104i32, 178i32)
    } else if in_dark_arc && (dx > -(radius * 30) / 100 || dy > (radius * 15) / 100) {
        // Arco externo inferior direito roxo real profundo
        if dy > (radius * 25) / 100 {
            (66, 18, 128)
        } else {
            (108, 28, 162)
        }
    } else if in_lav_arc {
        // Espiral interna lavanda brilhante
        (166, 124, 248)
    } else if dx > 0 && dy > -(radius * 20) / 100 {
        // Faixa orquidea vibrante a direita
        (196, 86, 214)
    } else {
        // Transicao violeta suave a esquerda
        (146, 88, 224)
    };

    // Brilho especular suave de vidro na metade superior da espiral
    if dy < -(radius * 15) / 100 && dx > -(radius * 60) / 100 && dx < (radius * 55) / 100 {
        r = (r + 28).min(255);
        g = (g + 26).min(255);
        b = (b + 28).min(255);
    }

    // Suavizacao de borda externa
    let edge_alpha = if d2 > (radius - 1) * (radius - 1) { 185u8 } else { 255u8 };
    Some((r as u8, g as u8, b as u8, edge_alpha))
}

/// Tabela inteira (escala 100) de seno e cosseno para os 60 segundos do Relogio Analogico Vista
pub const SIN60: [i32; 60] = [
      0,  10,  21,  31,  41,  50,  59,  67,  74,  81,
     87,  91,  95,  98,  99, 100,  99,  98,  95,  91,
     87,  81,  74,  67,  59,  50,  41,  31,  21,  10,
      0, -10, -21, -31, -41, -50, -59, -67, -74, -81,
    -87, -91, -95, -98, -99,-100, -99, -98, -95, -91,
    -87, -81, -74, -67, -59, -50, -41, -31, -21, -10,
];

pub const COS60: [i32; 60] = [
    100,  99,  98,  95,  91,  87,  81,  74,  67,  59,
     50,  41,  31,  21,  10,   0, -10, -21, -31, -41,
    -50, -59, -67, -74, -81, -87, -91, -95, -98, -99,
   -100, -99, -98, -95, -91, -87, -81, -74, -67, -59,
    -50, -41, -31, -21, -10,   0,  10,  21,  31,  41,
     50,  59,  67,  74,  81,  87,  91,  95,  98,  99,
];
