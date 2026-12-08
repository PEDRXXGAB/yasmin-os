use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

static ARIAL_TTF: &[u8] = include_bytes!("../../assets/arial.ttf");

pub struct CachedGlyph {
    pub width: usize,
    pub height: usize,
    pub min_x: i32,
    pub min_y: i32,
    pub advance: i32,
    pub alpha: Vec<u8>,
}

pub struct ArialFont {
    font: FontRef<'static>,
    cache: BTreeMap<(char, u16), CachedGlyph>,
}

impl ArialFont {
    pub fn new() -> Option<Self> {
        let font = FontRef::try_from_slice(ARIAL_TTF).ok()?;
        Some(Self {
            font,
            cache: BTreeMap::new(),
        })
    }

    pub fn get_glyph(&mut self, ch: char, px: u16) -> &CachedGlyph {
        let key = (ch, px);
        if !self.cache.contains_key(&key) {
            let scale = PxScale::from(px as f32);
            let scaled = self.font.as_scaled(scale);
            let gid = self.font.glyph_id(ch);
            let advance = (scaled.h_advance(gid) + 0.5) as i32;
            let ascent = scaled.ascent();

            let glyph = gid.with_scale_and_position(scale, point(0.0, ascent));
            let cached = if let Some(outlined) = self.font.outline_glyph(glyph) {
                let bb = outlined.px_bounds();
                let w = ((bb.max.x - bb.min.x) as i32).max(0) as usize;
                let h = ((bb.max.y - bb.min.y) as i32).max(0) as usize;
                let mut alpha = vec![0u8; w * h];
                outlined.draw(|gx, gy, cov| {
                    let idx = (gy as usize) * w + (gx as usize);
                    if idx < alpha.len() {
                        let a = (cov * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                        if a > alpha[idx] {
                            alpha[idx] = a;
                        }
                    }
                });
                let min_x = if bb.min.x < 0.0 { (bb.min.x - 0.5) as i32 } else { (bb.min.x + 0.5) as i32 };
                let min_y = if bb.min.y < 0.0 { (bb.min.y - 0.5) as i32 } else { (bb.min.y + 0.5) as i32 };
                CachedGlyph { width: w, height: h, min_x, min_y, advance, alpha }
            } else {
                CachedGlyph { width: 0, height: 0, min_x: 0, min_y: 0, advance, alpha: Vec::new() }
            };
            self.cache.insert(key, cached);
        }
        self.cache.get(&key).unwrap()
    }

    pub fn measure_width(&mut self, text: &str, px: u16) -> usize {
        let mut total = 0i32;
        for ch in text.chars() {
            total += self.get_glyph(ch, px).advance;
        }
        total.max(0) as usize
    }
}
