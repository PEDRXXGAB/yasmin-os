use alloc::vec;
use alloc::vec::Vec;

use crate::gui::gfx::blend_u32;

pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    /// Formato 0xAARRGGBB
    pub pixels: Vec<u32>,
}

fn read_be_u32(b: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Decodificador QOI 100% no_std (32-bit RGBA com transparencia real!)
pub fn decode_rgba(data: &[u8]) -> Option<RgbaImage> {
    if data.len() < 22 || &data[0..4] != b"qoif" {
        return None;
    }
    let w = read_be_u32(data, 4) as usize;
    let h = read_be_u32(data, 8) as usize;
    let total = w.checked_mul(h)?;
    let mut pixels = vec![0u32; total];

    let mut index = [[0u8; 4]; 64];
    let mut px = [0u8, 0u8, 0u8, 255u8];
    let mut run = 0usize;
    let mut p = 14usize;
    let end = data.len().saturating_sub(8);

    for out_px in pixels.iter_mut() {
        if run > 0 {
            run -= 1;
        } else if p < end {
            let b1 = data[p];
            p += 1;
            if b1 == 0xFE && p + 3 <= end {
                px[0] = data[p]; px[1] = data[p + 1]; px[2] = data[p + 2];
                p += 3;
            } else if b1 == 0xFF && p + 4 <= end {
                px[0] = data[p]; px[1] = data[p + 1]; px[2] = data[p + 2]; px[3] = data[p + 3];
                p += 4;
            } else {
                match b1 & 0xC0 {
                    0x00 => px = index[(b1 & 0x3F) as usize],
                    0x40 => {
                        px[0] = px[0].wrapping_add(((b1 >> 4) & 3).wrapping_sub(2));
                        px[1] = px[1].wrapping_add(((b1 >> 2) & 3).wrapping_sub(2));
                        px[2] = px[2].wrapping_add((b1 & 3).wrapping_sub(2));
                    }
                    0x80 if p < end => {
                        let b2 = data[p]; p += 1;
                        let dg = (b1 & 0x3F).wrapping_sub(32);
                        px[0] = px[0].wrapping_add(dg.wrapping_add(((b2 >> 4) & 0x0F).wrapping_sub(8)));
                        px[1] = px[1].wrapping_add(dg);
                        px[2] = px[2].wrapping_add(dg.wrapping_add((b2 & 0x0F).wrapping_sub(8)));
                    }
                    0xC0 => run = (b1 & 0x3F) as usize,
                    _ => {}
                }
            }
            let hidx = ((px[0] as usize) * 3 + (px[1] as usize) * 5 + (px[2] as usize) * 7 + (px[3] as usize) * 11) % 64;
            index[hidx] = px;
        }
        *out_px = ((px[3] as u32) << 24) | ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | (px[2] as u32);
    }

    Some(RgbaImage { width: w, height: h, pixels })
}

/// Decodifica o wallpaper QOI DIRETO no buffer bg_buf (0 MB de Heap gasto!) e adapta a qualquer resolucao!
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Fill,
    Fit,
    Center,
}

impl Placement {
    pub fn regions(self, sw: usize, sh: usize, dw: usize, dh: usize) -> [(usize,usize,usize,usize);2] {
        let wide = sw * dh > dw * sh;
        let (cw,ch,tw,th) = match self {
            Self::Fill if wide => ((sh*dw/dh).max(1),sh,dw,dh),
            Self::Fill => (sw,(sw*dh/dw).max(1),dw,dh),
            Self::Fit if wide => (sw,sh,dw,(sh*dw/sw).max(1)),
            Self::Fit => (sw,sh,(sw*dh/sh).max(1),dh),
            Self::Center => (sw.min(dw),sh.min(dh),sw.min(dw),sh.min(dh)),
        };
        [((sw-cw)/2,(sh-ch)/2,cw,ch),((dw-tw)/2,(dh-th)/2,tw,th)]
    }

    pub fn key(self) -> &'static str {
        match self { Self::Fill=>"FILL", Self::Fit=>"FIT", Self::Center=>"CENTER" }
    }

    pub fn parse(key: &str) -> Self {
        match key { "FIT"=>Self::Fit, "CENTER"=>Self::Center, _=>Self::Fill }
    }
}

#[allow(dead_code)]
pub fn decode_wallpaper_direct(data: &[u8], dst: &mut [u32], dst_w: usize, dst_h: usize) -> bool {
    decode_wallpaper(data, dst, dst_w, dst_h, None)
}

pub fn decode_wallpaper(data: &[u8], dst: &mut [u32], dst_w: usize, dst_h: usize, placement: Option<Placement>) -> bool {
    if data.len() < 22 || &data[0..4] != b"qoif" { return false; }
    let sw = read_be_u32(data, 4) as usize;
    let sh = read_be_u32(data, 8) as usize;
    let Some(dst_pixels) = dst_w.checked_mul(dst_h) else { return false; };
    if sw == 0 || sh == 0 || sw > 8192 || sh > 8192 || dst_pixels == 0 || dst.len() < dst_pixels {
        return false;
    }
    let mut row_buf = Vec::new();
    if row_buf.try_reserve_exact(sw).is_err() {
        return false;
    }
    row_buf.resize(sw, 0u32);
    let [(left,top,cw,ch),(dx,dy,tw,th)] = placement.map_or(
        [(0,0,sw,sh),(0,0,dst_w,dst_h)], |mode|mode.regions(sw,sh,dst_w,dst_h));
    if tw != dst_w || th != dst_h { dst[..dst_pixels].fill(0x101723); }

    let mut index = [[0u8; 4]; 64];
    let mut px = [0u8, 0u8, 0u8, 255u8];
    let mut run = 0usize;
    let mut p = 14usize;
    let end = data.len().saturating_sub(8);

    let mut next_dst_y = 0usize;
    for sy in 0..sh {
        for sx in 0..sw {
            if run > 0 {
                run -= 1;
            } else if p < end {
                let b1 = data[p]; p += 1;
                if b1 == 0xFE && p + 3 <= end {
                    px[0] = data[p]; px[1] = data[p + 1]; px[2] = data[p + 2]; p += 3;
                } else if b1 == 0xFF && p + 4 <= end {
                    px[0] = data[p]; px[1] = data[p + 1]; px[2] = data[p + 2]; px[3] = data[p + 3]; p += 4;
                } else {
                    match b1 & 0xC0 {
                        0x00 => px = index[(b1 & 0x3F) as usize],
                        0x40 => {
                            px[0] = px[0].wrapping_add(((b1 >> 4) & 3).wrapping_sub(2));
                            px[1] = px[1].wrapping_add(((b1 >> 2) & 3).wrapping_sub(2));
                            px[2] = px[2].wrapping_add((b1 & 3).wrapping_sub(2));
                        }
                        0x80 if p < end => {
                            let b2 = data[p]; p += 1;
                            let dg = (b1 & 0x3F).wrapping_sub(32);
                            px[0] = px[0].wrapping_add(dg.wrapping_add(((b2 >> 4) & 0x0F).wrapping_sub(8)));
                            px[1] = px[1].wrapping_add(dg);
                            px[2] = px[2].wrapping_add(dg.wrapping_add((b2 & 0x0F).wrapping_sub(8)));
                        }
                        0xC0 => run = (b1 & 0x3F) as usize,
                        _ => {}
                    }
                }
                let hidx = ((px[0] as usize) * 3 + (px[1] as usize) * 5 + (px[2] as usize) * 7 + (px[3] as usize) * 11) % 64;
                index[hidx] = px;
            }
            row_buf[sx] = ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | (px[2] as u32);
        }

        // Mapeia esta linha para todas as linhas destino correspondentes (funciona em 1280x800, 1366x768, 1920x1080!)
        while next_dst_y < th && top + (next_dst_y * ch) / th == sy {
            let dst_off = (dy+next_dst_y) * dst_w+dx;
            if cw == tw {
                dst[dst_off..dst_off + tw].copy_from_slice(&row_buf[left..left+cw]);
            } else {
                for x in 0..tw {
                    dst[dst_off + x] = row_buf[left+(x * cw) / tw];
                }
            }
            next_dst_y += 1;
        }
    }
    true
}

/// Blit 32-bit RGBA real com alpha blending suave!
pub fn blit_rgba(dst: &mut [u32], dw: usize, dh: usize, img: &RgbaImage, x: i32, y: i32) {
    blit_rgba_opacity(dst,dw,dh,img,x,y,255);
}

pub fn blit_rgba_opacity(dst: &mut [u32], dw: usize, dh: usize, img: &RgbaImage, x: i32, y: i32, opacity:u8) {
    for sy in 0..img.height {
        let dy = y + sy as i32;
        if dy < 0 || dy >= dh as i32 { continue; }
        let d_row = (dy as usize) * dw;
        let s_row = sy * img.width;
        for sx in 0..img.width {
            let dx = x + sx as i32;
            if dx < 0 || dx >= dw as i32 { continue; }
            let p = img.pixels[s_row + sx];
            let a = (((p >> 24) & 0xFF) * u32::from(opacity) / 255) as u8;
            if a == 0 { continue; }
            let r = ((p >> 16) & 0xFF) as u8;
            let g = ((p >> 8) & 0xFF) as u8;
            let b = (p & 0xFF) as u8;
            dst[d_row + dx as usize] = blend_u32(dst[d_row + dx as usize], r, g, b, a);
        }
    }
}

fn read_le_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_le_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_le_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Decodificador BMP 24/32-bit (BI_RGB) 100% no_std
pub fn decode_bmp(data: &[u8]) -> Option<RgbaImage> {
    if data.len() < 54 || &data[0..2] != b"BM" {
        return None;
    }
    let data_off = read_le_u32(data, 10) as usize;
    let dib_size = read_le_u32(data, 14);
    if dib_size < 40 || data_off >= data.len() {
        return None;
    }
    let w = read_le_i32(data, 18);
    let h_raw = read_le_i32(data, 22);
    let bpp = read_le_u16(data, 28);
    let comp = read_le_u32(data, 30);
    if w <= 0 || h_raw == 0 || (bpp != 24 && bpp != 32) || (comp != 0 && comp != 3) {
        return None;
    }
    let width = w as usize;
    let top_down = h_raw < 0;
    let height = h_raw.unsigned_abs() as usize;
    if width > 4096 || height > 4096 {
        return None;
    }
    let row_bytes = ((width * bpp as usize + 31) / 32) * 4;
    let mut pixels = vec![0xFF00_0000u32; width.checked_mul(height)?];
    for row in 0..height {
        let src_row = if top_down { row } else { height - 1 - row };
        let src_off = data_off + src_row * row_bytes;
        if src_off + width * (bpp as usize / 8) > data.len() {
            break;
        }
        let dst_off = row * width;
        for col in 0..width {
            let p = src_off + col * (bpp as usize / 8);
            let b = data[p] as u32;
            let g = data[p + 1] as u32;
            let r = data[p + 2] as u32;
            let a = if bpp == 32 { data[p + 3] as u32 } else { 255 };
            pixels[dst_off + col] = (a << 24) | (r << 16) | (g << 8) | b;
        }
    }
    Some(RgbaImage { width, height, pixels })
}

/// Decodificador PPM binario (P6) 100% no_std
pub fn decode_ppm(data: &[u8]) -> Option<RgbaImage> {
    if data.len() < 11 || &data[0..2] != b"P6" {
        return None;
    }
    let mut i = 2usize;
    let mut nums = [0usize; 3];
    let mut n = 0usize;
    while i < data.len() && n < 3 {
        if data[i] == b'#' {
            while i < data.len() && data[i] != b'\n' { i += 1; }
            continue;
        }
        if data[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let mut val = 0usize;
        while i < data.len() && data[i].is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add((data[i] - b'0') as usize);
            i += 1;
        }
        nums[n] = val;
        n += 1;
    }
    if n < 3 || nums[0] == 0 || nums[1] == 0 || nums[2] == 0 || i >= data.len() {
        return None;
    }
    i += 1; // pula um espaco/newline apos maxval
    let (width, height) = (nums[0], nums[1]);
    let total = width.checked_mul(height)?;
    if i + total * 3 > data.len() {
        return None;
    }
    let mut pixels = vec![0xFF00_0000u32; total];
    for idx in 0..total {
        let p = i + idx * 3;
        pixels[idx] = 0xFF00_0000 | ((data[p] as u32) << 16) | ((data[p + 1] as u32) << 8) | (data[p + 2] as u32);
    }
    Some(RgbaImage { width, height, pixels })
}

/// Decodificador PNG (RGB/RGBA 8-bit, filtros 0..4) 100% no_std usando miniz_oxide
pub fn decode_png(data: &[u8]) -> Option<RgbaImage> {
    if data.len() < 33 || &data[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let mut off = 8usize;
    let mut width = 0usize;
    let mut height = 0usize;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut idat = Vec::new();
    while off + 12 <= data.len() {
        let len = read_be_u32(data, off) as usize;
        let ctype = &data[off + 4..off + 8];
        let body_start = off + 8;
        let body_end = body_start.checked_add(len)?;
        if body_end + 4 > data.len() { break; }
        let body = &data[body_start..body_end];
        if ctype == b"IHDR" && body.len() >= 13 {
            width = read_be_u32(body, 0) as usize;
            height = read_be_u32(body, 4) as usize;
            bit_depth = body[8];
            color_type = body[9];
        } else if ctype == b"IDAT" {
            idat.extend_from_slice(body);
        } else if ctype == b"IEND" {
            break;
        }
        off = body_end + 4;
    }
    if width == 0 || height == 0 || width > 2048 || height > 2048 || bit_depth != 8 {
        return None;
    }
    let bpp = match color_type {
        2 => 3usize, // RGB
        6 => 4usize, // RGBA
        0 => 1usize, // Gray
        _ => return None,
    };
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat, (width*bpp+1)*height).ok()?;
    let stride = width * bpp;
    if raw.len() < height * (stride + 1) {
        return None;
    }
    let mut prev = vec![0u8; stride];
    let mut curr = vec![0u8; stride];
    let mut pixels = vec![0xFF00_0000u32; width * height];

    for y in 0..height {
        let row_in = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        let filt = row_in[0];
        let src = &row_in[1..];
        for i in 0..stride {
            let a = if i >= bpp { curr[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            let val = match filt {
                0 => src[i],
                1 => src[i].wrapping_add(a),
                2 => src[i].wrapping_add(b),
                3 => src[i].wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => {
                    let p = a as i32 + b as i32 - c as i32;
                    let pa = (p - a as i32).abs();
                    let pb = (p - b as i32).abs();
                    let pc = (p - c as i32).abs();
                    let pr = if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c };
                    src[i].wrapping_add(pr)
                }
                _ => src[i],
            };
            curr[i] = val;
        }
        let dst_row = y * width;
        for x in 0..width {
            let (r, g, b, a) = match bpp {
                4 => (curr[x * 4], curr[x * 4 + 1], curr[x * 4 + 2], curr[x * 4 + 3]),
                3 => (curr[x * 3], curr[x * 3 + 1], curr[x * 3 + 2], 255),
                _ => (curr[x], curr[x], curr[x], 255),
            };
            pixels[dst_row + x] = ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
        }
        prev.copy_from_slice(&curr);
    }
    Some(RgbaImage { width, height, pixels })
}

/// Decodificador JPEG 100% no_std usando zune-jpeg
pub fn decode_jpeg(data: &[u8]) -> Option<RgbaImage> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut dec = zune_jpeg::JpegDecoder::new(data);
    let rgb = dec.decode().ok()?;
    let info = dec.info()?;
    let width = info.width as usize;
    let height = info.height as usize;
    let total = width.checked_mul(height)?;
    if rgb.len() < total * 3 {
        return None;
    }
    let mut pixels = vec![0xFF00_0000u32; total];
    for i in 0..total {
        let p = i * 3;
        pixels[i] = 0xFF00_0000 | ((rgb[p] as u32) << 16) | ((rgb[p + 1] as u32) << 8) | (rgb[p + 2] as u32);
    }
    Some(RgbaImage { width, height, pixels })
}

/// Codificador BMP 24-bit (usado pelo PrintScreen)
pub fn encode_bmp_24(buf: &[u32], width: usize, height: usize) -> Vec<u8> {
    let row_bytes = ((width * 3 + 3) / 4) * 4;
    let img_bytes = row_bytes * height;
    let file_size = 54 + img_bytes;
    let mut out = vec![0u8; file_size];
    out[0] = b'B';
    out[1] = b'M';
    out[2..6].copy_from_slice(&(file_size as u32).to_le_bytes());
    out[10..14].copy_from_slice(&54u32.to_le_bytes());
    out[14..18].copy_from_slice(&40u32.to_le_bytes());
    out[18..22].copy_from_slice(&(width as i32).to_le_bytes());
    out[22..26].copy_from_slice(&(height as i32).to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes());
    out[28..30].copy_from_slice(&24u16.to_le_bytes());
    out[34..38].copy_from_slice(&(img_bytes as u32).to_le_bytes());

    for y in 0..height {
        let src_row = (height - 1 - y) * width;
        let dst_row = 54 + y * row_bytes;
        for x in 0..width {
            let p = buf[src_row + x];
            let d = dst_row + x * 3;
            out[d] = (p & 0xFF) as u8;
            out[d + 1] = ((p >> 8) & 0xFF) as u8;
            out[d + 2] = ((p >> 16) & 0xFF) as u8;
        }
    }
    out
}

pub fn decode_image_auto(data: &[u8]) -> Option<RgbaImage> {
    if data.len() >= 4 && &data[0..4] == b"qoif" {
        decode_rgba(data)
    } else if data.len() >= 8 && &data[0..8] == b"\x89PNG\r\n\x1a\n" {
        decode_png(data)
    } else if data.len() >= 2 && data[0] == 0xFF && data[1] == 0xD8 {
        decode_jpeg(data)
    } else if data.len() >= 2 && &data[0..2] == b"BM" {
        decode_bmp(data)
    } else if data.len() >= 2 && &data[0..2] == b"P6" {
        decode_ppm(data)
    } else {
        None
    }
}

pub fn blit_fit(dst: &mut [u32], dw: usize, dh: usize, img: &RgbaImage, bx: usize, by: usize, bw: usize, bh: usize) {
    if img.width == 0 || img.height == 0 || bw == 0 || bh == 0 { return; }
    let (tw, th) = if img.width * bh > bw * img.height {
        (bw, (img.height * bw / img.width).max(1))
    } else {
        ((img.width * bh / img.height).max(1), bh)
    };
    let ox = bx + (bw.saturating_sub(tw)) / 2;
    let oy = by + (bh.saturating_sub(th)) / 2;
    for dy in 0..th {
        let py = oy + dy;
        if py >= dh { break; }
        let sy = (dy * img.height) / th;
        let s_row = sy * img.width;
        let d_row = py * dw;
        for dx in 0..tw {
            let px = ox + dx;
            if px >= dw { break; }
            let sx = (dx * img.width) / tw;
            let p = img.pixels[s_row + sx];
            let a = ((p >> 24) & 0xFF) as u8;
            if a == 0 { continue; }
            dst[d_row + px] = blend_u32(dst[d_row + px], ((p >> 16) & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, (p & 0xFF) as u8, a);
        }
    }
}

pub fn fill_bg_from_image(bg: &mut [u32], dw: usize, dh: usize, img: &RgbaImage) {
    if img.width == 0 || img.height == 0 || bg.len() < dw * dh { return; }
    for y in 0..dh {
        let sy = (y * img.height) / dh;
        let s_row = sy * img.width;
        let d_row = y * dw;
        for x in 0..dw {
            let sx = (x * img.width) / dw;
            bg[d_row + x] = img.pixels[s_row + sx] & 0x00FF_FFFF;
        }
    }
}
