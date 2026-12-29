use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

static ARIAL_REG: &[u8] = include_bytes!("../../assets/arial.ttf");
static ARIAL_BOLD: &[u8] = include_bytes!("../../assets/arial_bold.ttf");

pub struct CachedGlyph {
    pub width: usize,
    pub height: usize,
    pub min_x: i32,
    pub min_y: i32,
    pub advance: i32,
    pub alpha: Vec<u8>,
}

pub struct ArialFont {
    regular: FontRef<'static>,
    bold: FontRef<'static>,
    ui_growth: u16,
    cache: BTreeMap<(char, u16, bool), CachedGlyph>,
}

const MAX_CACHED_GLYPHS: usize = 1024;

/// Fast integer gamma-boost curve for crisper anti-aliased text coverage (no floats).
#[allow(dead_code)]
#[inline]
pub fn gamma_boost_alpha(alpha: u8) -> u8 {
    let a = alpha as u32;
    let boosted = (a * (510 - a)) / 255;
    boosted.min(255) as u8
}

impl ArialFont {
    pub fn new() -> Option<Self> {
        let regular = FontRef::try_from_slice(ARIAL_REG).ok()?;
        let bold = FontRef::try_from_slice(ARIAL_BOLD).unwrap_or(regular.clone());
        Some(Self {
            regular,
            bold,
            cache: BTreeMap::new(),
            ui_growth: 0,
        })
    }

    pub fn get_glyph(&mut self, ch: char, px: u16) -> &CachedGlyph {
        self.get_glyph_ex(ch, px, false)
    }

    pub fn set_ui_growth(&mut self,growth:u8){self.ui_growth=u16::from(growth.min(2));}
    pub fn get_glyph_ex(&mut self, ch: char, px: u16, is_bold: bool) -> &CachedGlyph {
        let px=if (10..=15).contains(&px){px+self.ui_growth}else{px};
        let key = (ch, px, is_bold);
        if !self.cache.contains_key(&key) {
            let fref = if is_bold { &self.bold } else { &self.regular };
            let scale = PxScale::from(px as f32);
            let scaled = fref.as_scaled(scale);
            let gid = fref.glyph_id(ch);
            let advance = (scaled.h_advance(gid) + 0.5) as i32;
            let ascent = scaled.ascent();

            let glyph = gid.with_scale_and_position(scale, point(0.0, ascent));
            let cached = if let Some(outlined) = fref.outline_glyph(glyph) {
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
            if self.cache.len() >= MAX_CACHED_GLYPHS {
                // Evict oldest key in BTreeMap order to cap RAM usage.
                if let Some(&first_key) = self.cache.keys().next() {
                    self.cache.remove(&first_key);
                }
            }
            self.cache.insert(key, cached);
        }
        self.cache.get(&key).unwrap()
    }

    #[allow(dead_code)]
    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    #[allow(dead_code)]
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    pub fn measure_width(&mut self, text: &str, px: u16) -> usize {
        self.measure_width_ex(text, px, false)
    }

    pub fn measure_width_ex(&mut self, text: &str, px: u16, is_bold: bool) -> usize {
        let mut total = 0i32;
        for ch in text.chars() {
            total += self.get_glyph_ex(ch, px, is_bold).advance;
        }
        total.max(0) as usize
    }
}
