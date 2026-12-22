use super::{Desktop, WindowId, WindowRect, gfx};

impl Desktop {
    pub(super) fn caption_rects(r: WindowRect) -> [WindowRect; 3] {
        let x = r.x + r.w.saturating_sub(112);
        let y = r.y + 1;
        [
            WindowRect { x, y, w: 31, h: 20 },
            WindowRect {
                x: x + 31,
                y,
                w: 31,
                h: 20,
            },
            WindowRect {
                x: x + 62,
                y,
                w: 50,
                h: 20,
            },
        ]
    }

    pub(super) fn caption_at(&self, x: usize, y: usize) -> Option<(WindowId, usize)> {
        let id = *self.z_order.iter().rev().find(|id| {
            self.win_workspace[id.index()] == self.active_workspace
                && !self.minimized[id.index()]
                && self.rects[id.index()].contains(x, y)
        })?;
        Self::caption_rects(self.rects[id.index()])
            .iter()
            .position(|b| b.contains(x, y))
            .map(|i| (id, i))
    }

    pub(super) fn glass_frame(&mut self, id: WindowId, r: WindowRect, top: usize, active: bool) {
        let (tint, sky) = self.glass_tint_colors();
        let max = self.maximized[id.index()] && self.flip3d.is_none();
        let (w, h) = (r.w as i32, r.h as i32);
        let radius = if max { 0 } else { 7 };
        let strength = if self.visual.contrast{self.aero.transparency.min(42)}else{self.aero.transparency};
        for j in 0..r.h.min(self.bar_y.saturating_sub(r.y)) {
            let edge_only = j >= top && j + 8 < r.h && r.w >= 16;
            let y = j as i32;
            let gloss = if j < 16 { (16 - j) as u32 * 7 } else { 0 };
            let top_gloss = if j == 1 && active { 170 } else { 0 };
            let base = if max {
                (11, 18, 27)
            } else if active {
                gfx::lerp_rgb(tint, sky, gloss)
            } else {
                gfx::lerp_rgb((94, 109, 126), tint, 35)
            };
            let count = if edge_only { 16 } else { r.w };
            for i in 0..count {
                let dx = if edge_only && i >= 8 { r.w - 16 + i } else { i };
                let x = dx as i32;
                let cov = gfx::rrect_coverage(x, y, w, h, radius, radius);
                if cov == 0 {
                    continue;
                }
                let rim = gfx::rrect_coverage(
                    x - 1,
                    y - 1,
                    w - 2,
                    h - 2,
                    (radius - 1).max(0),
                    (radius - 1).max(0),
                );
                let lip = gfx::rrect_coverage(
                    x - 2,
                    y - 2,
                    w - 4,
                    h - 4,
                    (radius - 2).max(0),
                    (radius - 2).max(0),
                );
                let (c, a) = if rim < 160 {
                    (if active { (28, 22, 48) } else { (32, 34, 48) }, if active { 228 } else { 142 })
                } else if lip < 160 {
                    (
                        if active { gfx::lerp_rgb(sky, (238, 228, 255), 186) } else { (198, 200, 218) },
                        if max {
                            58
                        } else if active {
                            226
                        } else {
                            68
                        },
                    )
                } else {
                    // Slanted highlights follow the same plane across the title and side rails.
                    let u = (x + 2 * y / 3) * 1000 / w.max(1);
                    let streak = match u {
                        60..=185 => (186 - u) * 70 / 126,
                        202..=222 => 26,
                        525..=765 => (u - 525) * 43 / 240,
                        775..=820 => 20,
                        _ => 0,
                    };
                    let shine = if max {
                        gloss / 4
                    } else if !active {
                        gloss / 6
                    } else {
                        gloss + streak as u32 + if j + 4 >= r.h { 38 } else { 0 }
                    };
                    let c = gfx::lerp_rgb(base, (253, 255, 255), shine + top_gloss);
                    // Micro-textura determinística no vidro fosco para evitar banding em degradês.
                    let grain = (((dx.wrapping_mul(17) ^ j.wrapping_mul(31)) & 3) as i32) - 1;
                    let c = (
                        (c.0 as i32 + grain).clamp(0, 255) as u8,
                        (c.1 as i32 + grain).clamp(0, 255) as u8,
                        (c.2 as i32 + grain).clamp(0, 255) as u8,
                    );
                    let opacity = if max {
                        229
                    } else if active {
                        63 + shine / 3
                    } else {
                        46 + shine / 4
                    };
                    (c, 255 - (255 - opacity) * strength / 100)
                };
                self.blend_px(
                    r.x + dx,
                    r.y + j,
                    c.0,
                    c.1,
                    c.2,
                    (a * cov as u32 / 255) as u8,
                );
            }
        }
    }

    pub(super) fn draw_vista_caption_btn(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        close: bool,
        active: bool,
    ) {
        self.caption_face(
            WindowRect { x, y, w, h },
            if close { 2 } else { 0 },
            active,
            false,
        );
    }
    fn caption_face(&mut self, b: WindowRect, index: usize, active: bool, hot: bool) {
        let red = index == 2 && (active || hot);
        let tint = if red { (255, 67, 24) } else { (55, 192, 255) };
        if hot {
            for j in 0..b.h + 9 {
                for i in 0..b.w + 18 {
                    let dx = 9usize.saturating_sub(i).max(i.saturating_sub(b.w + 8));
                    let dy = j.saturating_sub(b.h - 1);
                    let power = 90usize.saturating_sub(dx * dx + dy * dy);
                    self.blend_px(
                        (b.x + i).saturating_sub(9),
                        b.y + j,
                        tint.0,
                        tint.1,
                        tint.2,
                        (power * 2) as u8,
                    );
                }
            }
        }
        for y in 0..b.h {
            let split = b.h * 45 / 100;
            let (a, z) = match (red, hot, y < split) {
                (true, _, true) => ((255, 199, 174), (230, 92, 69)),
                (true, _, false) => ((166, 31, 14), (255, 106, 60)),
                (_, true, true) => ((192, 239, 255), (78, 176, 229)),
                (_, true, false) => ((2, 96, 171), (74, 213, 255)),
                (_, _, true) => ((246, 253, 255), (140, 170, 191)),
                _ => ((49, 86, 117), (124, 170, 198)),
            };
            let f = if y < split {
                y * 255 / split.max(1)
            } else {
                (y - split) * 255 / (b.h - split).max(1)
            };
            let color = gfx::lerp_rgb(a, z, f as u32);
            for x in 0..b.w {
                let curve = (index == 0 && x < 4) || (index == 2 && x + 4 >= b.w);
                let cov = gfx::rrect_coverage(
                    x as i32,
                    y as i32,
                    b.w as i32,
                    b.h as i32,
                    0,
                    if curve { 4 } else { 0 },
                );
                let (c, alpha) = if x == 0 || x + 1 == b.w || y + 1 == b.h || cov < 200 {
                    ((26, 42, 57), 188)
                } else if x == 1 || x + 2 == b.w || y == 0 || y + 2 == b.h {
                    ((255, 255, 255), if hot { 215 } else if active { 154 } else { 97 })
                } else {
                    (
                        color,
                        if red || hot {
                            231
                        } else if active {
                            146
                        } else {
                            65
                        },
                    )
                };
                self.blend_px(
                    b.x + x,
                    b.y + y,
                    c.0,
                    c.1,
                    c.2,
                    (alpha * cov as usize / 255) as u8,
                );
            }
        }
    }
    pub(super) fn caption_buttons(&mut self, id: WindowId, r: WindowRect, active: bool) {
        for (i, b) in Self::caption_rects(r).into_iter().enumerate() {
            let hot = self.caption_hot == Some((id, i)) && self.flip3d.is_none() && !self.menu_open;
            self.caption_face(b, i, active, hot);
            let (x, y) = (b.x + (b.w / 2).saturating_sub(5), b.y + 4);
            for dy in [1, 0] {
                let ink = if dy == 1 {
                    (30, 48, 63)
                } else if active || hot {
                    (255, 255, 255)
                } else {
                    (192, 211, 224)
                };
                let y = y + dy;
                match i {
                    0 => self.fill_rect(x, y + 7, 10, 2, ink),
                    1 => {
                        let restore = self.maximized[id.index()];
                        let d = if restore { 2 } else { 0 };
                        if restore {
                            self.fill_rect(x + 2, y, 8, 2, ink);
                            self.fill_rect(x + 9, y, 1, 7, ink);
                        }
                        self.fill_rect(x, y + d, 10 - d, 2, ink);
                        self.fill_rect(x, y + 8, 10 - d, 1, ink);
                        self.fill_rect(x, y + d, 1, 9 - d, ink);
                        self.fill_rect(x + 9 - d, y + d, 1, 9 - d, ink);
                    }
                    _ => {
                        for k in 0..8 {
                            self.fill_rect(x + k, y + k, 3, 1, ink);
                            self.fill_rect(x + 7 - k, y + k, 3, 1, ink);
                        }
                    }
                }
            }
        }
    }
}
