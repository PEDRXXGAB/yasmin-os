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

    pub(super) fn tab_buttons(r: WindowRect) -> [WindowRect; 3] {
        let start = Self::caption_rects(r)[0].x.saturating_sub(132);
        core::array::from_fn(|i| WindowRect { x: start + i * 44, y: r.y + 3, w: 43, h: 19 })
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
        if self.is_aurora() || self.is_hyper() {
            let pal = self.ui_palette();
            let max = self.maximized[id.index()] && self.flip3d.is_none();
            let clip_bottom = if self.is_hyper() { self.height } else { self.bar_y };
            let h_vis = r.h.min(clip_bottom.saturating_sub(r.y));
            if h_vis == 0 || r.w == 0 {
                return;
            }
            let border_col = if active { pal.border_focus } else { pal.border };
            // #62: Headerless feel in Hyper (fuses titlebar with window_bg when active/inactive)
            let head_col = if self.is_hyper() {
                if active { gfx::lerp_rgb(pal.window_bg, pal.header, 140) } else { pal.window_bg }
            } else if active {
                pal.header
            } else {
                pal.surface
            };
            // #61: Consistent 14px rounded corners across all Hyper windows
            let radius = if max {
                0
            } else if self.is_hyper() {
                14
            } else {
                super::aurora::metrics::SURFACE_RADIUS
            };
            // Titlebar + flat Breeze borders (fast path: skip rrect_coverage on interior pixels)
            for j in 0..h_vis {
                let is_top_bar = j < top;
                let is_bottom = j + 1 == h_vis || j + 8 >= r.h;
                let edge_only = !is_top_bar && !is_bottom && r.w >= 16;
                let in_corner_y = radius > 0 && (j < radius as usize || j + (radius as usize) >= r.h);
                if !in_corner_y && is_top_bar && r.w >= 2 {
                    let row_col = if j == 0 {
                        border_col
                    } else if j == top.saturating_sub(1) {
                        if active { pal.border_focus } else { pal.border }
                    } else {
                        head_col
                    };
                    self.put_px(r.x, r.y + j, border_col.0, border_col.1, border_col.2);
                    if r.w > 2 {
                        self.fill_rect(r.x + 1, r.y + j, r.w - 2, 1, row_col);
                    }
                    self.put_px(r.x + r.w - 1, r.y + j, border_col.0, border_col.1, border_col.2);
                    continue;
                }
                let count = if edge_only { 16 } else { r.w };
                for i in 0..count {
                    let dx = if edge_only && i >= 8 { r.w - 16 + i } else { i };
                    let cov = gfx::rrect_coverage(dx as i32, j as i32, r.w as i32, r.h as i32, radius, radius);
                    if cov == 0 {
                        continue;
                    }
                    let is_outer = !max && (dx == 0 || dx + 1 == r.w || j == 0 || j + 1 == h_vis || cov < 180);
                    let c = if is_outer {
                        border_col
                    } else if j == top.saturating_sub(1) {
                        pal.border
                    } else if is_top_bar {
                        head_col
                    } else {
                        pal.window_bg
                    };
                    if cov == 255 {
                        self.put_px(r.x + dx, r.y + j, c.0, c.1, c.2);
                    } else {
                        self.blend_px(r.x + dx, r.y + j, c.0, c.1, c.2, cov);
                    }
                }
            }
            if active && top >= 2 {
                // Subtle accent top highlight bar + inner crystalline rim for Aurora active windows
                let highlight_inset = if max { 2 } else { radius as usize };
                self.fill_rect(
                    r.x + highlight_inset,
                    r.y,
                    r.w.saturating_sub(highlight_inset * 2),
                    2,
                    pal.accent,
                );
                self.fill_rect_alpha(r.x + 1, r.y + 2, r.w.saturating_sub(2), 1, (255, 255, 255), if self.dark_theme { 26 } else { 118 });
            }
            return;
        }
        let (tint, sky) = self.glass_tint_colors();
        let max = self.maximized[id.index()] && self.flip3d.is_none();
        let hc = self.visual.contrast;
        let (w, h) = (r.w as i32, r.h as i32);
        let radius = if max { 0 } else { 7 };
        let strength = if hc {
            self.aero.transparency.min(36)
        } else {
            self.aero.transparency
        };
        // Upper titlebar specular reflection fades smoothly before crossing the full bar (Aero #8)
        let gloss_h = (top * 58 / 100).clamp(11, 24);
        let top_lit_col = if hc {
            (246, 226, 255)
        } else {
            gfx::lerp_rgb(sky, (236, 214, 255), 184)
        };
        let side_lit_col = if hc {
            (226, 198, 255)
        } else {
            gfx::lerp_rgb(sky, (220, 200, 248), 148)
        };
        let inactive_lit_col = if hc {
            (142, 150, 168)
        } else {
            (182, 190, 206)
        };
        for j in 0..r.h.min(self.bar_y.saturating_sub(r.y)) {
            let edge_only = j >= top && j + 8 < r.h && r.w >= 16;
            let y = j as i32;
            let gloss = if j >= 2 && j < gloss_h {
                let rem = (gloss_h - j) as u32;
                let denom = (gloss_h.saturating_sub(2)).max(1) as u32;
                (rem * rem * if active { 104 } else { 42 }) / (denom * denom)
            } else {
                0
            };
            let top_band = if j == 2 && active { 128 } else if j == 3 && active { 56 } else { 0 };
            let base = if max {
                if active {
                    gfx::lerp_rgb((18, 16, 30), tint, 62)
                } else {
                    gfx::lerp_rgb((24, 26, 36), tint, 24)
                }
            } else if active {
                gfx::lerp_rgb(tint, sky, gloss / 2)
            } else {
                gfx::lerp_rgb((82, 92, 108), tint, 28)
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
                    // 1. Crisp outer dark border
                    if active {
                        ((16, 12, 28), 240u32)
                    } else {
                        ((32, 36, 48), 156u32)
                    }
                } else if lip < 160 {
                    // 2. Inner lit hairline (luminous amethyst on active window, neutral on background)
                    if active {
                        let col = if j <= 2 { top_lit_col } else { side_lit_col };
                        let alpha = if hc {
                            255
                        } else if max {
                            if j <= 2 { 210 } else { 78 }
                        } else if j <= 2 {
                            248
                        } else {
                            204
                        };
                        (col, alpha)
                    } else {
                        (inactive_lit_col, if hc { 128 } else { 88 })
                    }
                } else {
                    // 3. Soft diagonal sheen + fading upper titlebar specular reflection
                    let u = (x + 2 * y / 3) * 1000 / w.max(1);
                    let streak = match u {
                        60..=185 => (186 - u) * 62 / 126,
                        202..=222 => 22,
                        525..=765 => (u - 525) * 38 / 240,
                        775..=820 => 16,
                        _ => 0,
                    };
                    let shine = if max {
                        if active { gloss / 2 } else { gloss / 5 }
                    } else if !active {
                        gloss / 4
                    } else {
                        gloss + streak as u32 + if j + 4 >= r.h { 32 } else { 0 }
                    };
                    let c = gfx::lerp_rgb(base, (253, 255, 255), (shine + top_band).min(210));
                    // Subtle deterministic frost micro-grain to eliminate gradient banding
                    let grain = (((dx.wrapping_mul(17) ^ j.wrapping_mul(31)) & 3) as i32) - 1;
                    let c = (
                        (c.0 as i32 + grain).clamp(0, 255) as u8,
                        (c.1 as i32 + grain).clamp(0, 255) as u8,
                        (c.2 as i32 + grain).clamp(0, 255) as u8,
                    );
                    let opacity = if max {
                        if active { 232 } else { 216 }
                    } else if active {
                        72 + (shine / 3).min(78)
                    } else {
                        48 + (shine / 4).min(36)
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
                    let power = 84usize.saturating_sub(dx * dx + dy * dy);
                    self.blend_px(
                        (b.x + i).saturating_sub(9),
                        b.y + j,
                        tint.0,
                        tint.1,
                        tint.2,
                        (power * 3 / 2) as u8,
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
        if self.is_aurora() || self.is_hyper() {
            let pal = self.ui_palette();
            for (i, b) in Self::caption_rects(r).into_iter().enumerate() {
                let hot = self.caption_hot == Some((id, i)) && self.flip3d.is_none() && !self.menu_open;
                let pressed = hot && self.aurora_control_pressed(b);
                let cx = b.x + b.w / 2;
                let cy = b.y + b.h / 2 + 1;
                // #65: Subtle circular background discs in Hyper; brighten crisply on hover
                if hot || self.is_hyper() {
                    let bg = if hot && i == 2 {
                        if pressed { gfx::lerp_rgb(pal.danger, (0, 0, 0), 58) } else { pal.danger }
                    } else if hot && pressed {
                        gfx::lerp_rgb(pal.accent_soft, pal.accent, 92)
                    } else if hot {
                        pal.accent_soft
                    } else {
                        (68, 76, 108)
                    };
                    let alpha = if hot && i == 2 { 245 } else if hot { 195 } else { 78 };
                    // Circular Breeze / Material You button pill
                    let rad = 9i32;
                    for dy in -rad..=rad {
                        for dx in -rad..=rad {
                            if dx * dx + dy * dy <= rad * rad {
                                let px = cx as i32 + dx;
                                let py = cy as i32 + dy;
                                if px >= 0 && py >= 0 {
                                    self.blend_px(px as usize, py as usize, bg.0, bg.1, bg.2, alpha);
                                }
                            }
                        }
                    }
                }
                // #66: Snap Layouts preview popup when hovering the maximize button in Hyper
                if self.is_hyper() && hot && i == 1 {
                    let sx = b.x.saturating_sub(56).min(self.width.saturating_sub(116));
                    let sy = b.y + b.h + 4;
                    if sy + 36 < self.height {
                        self.fill_aurora_round_rect(sx, sy, 108, 34, pal.border, 225, 9);
                        self.fill_aurora_round_rect(sx + 1, sy + 1, 106, 32, (24, 28, 42), 245, 8);
                        // Layout 1: 2 columns
                        self.fill_aurora_round_rect(sx + 6, sy + 6, 14, 22, pal.accent_soft, 240, 2);
                        self.fill_aurora_round_rect(sx + 22, sy + 6, 14, 22, (58, 66, 94), 240, 2);
                        // Layout 2: 3 columns
                        self.fill_aurora_round_rect(sx + 42, sy + 6, 9, 22, pal.accent_soft, 240, 2);
                        self.fill_aurora_round_rect(sx + 53, sy + 6, 9, 22, (58, 66, 94), 240, 2);
                        self.fill_aurora_round_rect(sx + 64, sy + 6, 9, 22, (58, 66, 94), 240, 2);
                        // Layout 3: 4 quadrants
                        self.fill_aurora_round_rect(sx + 79, sy + 6, 10, 10, pal.accent_soft, 240, 2);
                        self.fill_aurora_round_rect(sx + 91, sy + 6, 10, 10, (58, 66, 94), 240, 2);
                        self.fill_aurora_round_rect(sx + 79, sy + 18, 10, 10, (58, 66, 94), 240, 2);
                        self.fill_aurora_round_rect(sx + 91, sy + 18, 10, 10, (58, 66, 94), 240, 2);
                    }
                }
                let ink = if hot && i == 2 {
                    (255, 255, 255)
                } else if active || hot {
                    pal.text
                } else {
                    pal.text_muted
                };
                match i {
                    0 => {
                        // Breeze minimize chevron (v)
                        for k in 0..4usize {
                            self.fill_rect(cx - 4 + k, cy - 1 + k, 2, 1, ink);
                            self.fill_rect(cx + 3 - k, cy - 1 + k, 2, 1, ink);
                        }
                    }
                    1 => {
                        let restore = self.maximized[id.index()];
                        if restore {
                            // Breeze restore diamond
                            for k in 0..4usize {
                                self.put_px(cx - k, cy - 4 + k, ink.0, ink.1, ink.2);
                                self.put_px(cx + k, cy - 4 + k, ink.0, ink.1, ink.2);
                                self.put_px(cx - k, cy + 4 - k, ink.0, ink.1, ink.2);
                                self.put_px(cx + k, cy + 4 - k, ink.0, ink.1, ink.2);
                            }
                        } else {
                            // Breeze maximize chevron (^)
                            for k in 0..4usize {
                                self.fill_rect(cx - 4 + k, cy + 2 - k, 2, 1, ink);
                                self.fill_rect(cx + 3 - k, cy + 2 - k, 2, 1, ink);
                            }
                        }
                    }
                    _ => {
                        // Breeze close cross (x)
                        for k in 0..7usize {
                            let gx = cx + k - 3;
                            let gy = cy + k - 3;
                            self.put_px(gx, gy, ink.0, ink.1, ink.2);
                            self.put_px(gx + 1, gy, ink.0, ink.1, ink.2);
                            self.put_px(cx + 3 - k, gy, ink.0, ink.1, ink.2);
                            self.put_px(cx + 4 - k, gy, ink.0, ink.1, ink.2);
                        }
                    }
                }
            }
            return;
        }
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
