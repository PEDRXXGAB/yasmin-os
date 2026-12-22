use super::{Desktop, Shell, WindowId, WindowRect, alloc_pixel_buffer};
use alloc::vec::Vec;

const MAX_PLANES: usize = 8;
const FRAMES: usize = 8;

#[derive(Clone)]
pub struct Flip {
    // None is the desktop, included in the switcher after the applications.
    items: Vec<Option<WindowId>>,
    selected: usize,
    frame: usize,
    reverse: bool,
    opening: bool,
}

#[derive(Clone, Copy)]
struct Plane {
    left: usize,
    width: usize,
    center: usize,
    height: usize,
    opacity: u32,
    distance: usize,
}
impl Plane {
    // At a fixed yaw the reciprocal depth varies linearly in screen space.
    // Use the same projected edges for rasterization and picking.
    fn span(self, x: usize) -> (usize, usize) {
        let t = x - self.left;
        // Keep eight fractional bits through the texture lookup to avoid stair steps.
        let height = self.height * 256 * (70 * self.width + 30 * t) / (100 * self.width);
        let mid = self.center * 256 + self.height * 16 * (self.width - t) / self.width;
        (mid.saturating_sub(height / 2), height)
    }
    fn contains(self, x: usize, y: usize) -> bool {
        if x < self.left || x >= self.left + self.width || self.opacity < 80 {
            return false;
        }
        let (top, h) = self.span(x);
        let sample = y * 256 + 128;
        sample >= top && sample < top + h
    }
}

impl Desktop {
    pub fn step_flip3d(&mut self, sh: &Shell) {
        if self.flip3d.is_some() {
            self.rotate_flip(false, sh);
            return;
        }
        if self.dialog.is_some() || self.picker.is_some() || self.snipping {
            return;
        }
        self.dismiss_start();
        self.alt_tab = None;
        self.tray_popup = None;
        self.context_menu = None;
        self.caption_hot = None;
        self.aero.exit = None;
        let mut items: Vec<_> = self
            .z_order
            .iter()
            .rev()
            .copied()
            .filter(|id| self.win_workspace[id.index()] == self.active_workspace)
            .map(Some)
            .collect();
        if items.is_empty() {
            self.redraw_all(sh);
            return;
        }
        // Minimizing a window keeps it in z_order. Only skip the first
        // candidate when it actually owns focus.
        let selected = usize::from(items.len() > 1 && items[0] == self.top_visible_window());
        items.push(None);
        if self.flip_surface.is_none() {
            self.flip_surface = alloc_pixel_buffer(self.width * self.height);
        }
        if self.flip_surface.is_none() {
            self.show_toast("WinFlip 3D", "Memória insuficiente para a visualização.");
            self.redraw_all(sh);
            return;
        }
        self.flip3d = Some(Flip {
            items,
            selected,
            frame: 0,
            opening: true,
            reverse: false,
        });
        self.redraw_all(sh);
    }
    pub fn rotate_flip(&mut self, reverse: bool, sh: &Shell) {
        if let Some(f) = self.flip3d.as_mut() {
            let n = f.items.len();
            if n == 0 {
                return;
            }
            f.selected = (f.selected + if reverse { n - 1 } else { 1 }) % n;
            f.frame = 0;
            f.reverse = reverse;
            f.opening = false;
            self.redraw_all(sh);
        }
    }
    pub(super) fn animate_flip(&mut self) -> bool {
        if let Some(f) = self.flip3d.as_mut() {
            if f.frame < FRAMES {
                f.frame += 1;
                return true;
            }
        }
        false
    }
    pub fn commit_flip3d(&mut self, sh: &Shell) {
        let Some(f) = self.flip3d.take() else {
            return;
        };
        match f.items[f.selected] {
            Some(id)
                if self.z_order.contains(&id)
                    && self.win_workspace[id.index()] == self.active_workspace =>
            {
                self.open_or_focus(id, sh)
            }
            None => {
                for id in &self.z_order {
                    if self.win_workspace[id.index()] == self.active_workspace {
                        self.minimized[id.index()] = true;
                    }
                }
                self.redraw_all(sh);
            }
            _ => self.redraw_all(sh),
        }
    }
    pub fn cancel_flip3d(&mut self, sh: &Shell) {
        if self.flip3d.take().is_some() {
            self.redraw_all(sh);
        }
    }

    fn planes(&self, f: &Flip) -> Vec<(usize, Plane)> {
        let n = f.items.len();
        let count = n.min(MAX_PLANES);
        let mut result = Vec::with_capacity(count + 1);
        let (w, h) = (self.width, self.bar_y);
        let remaining = (FRAMES - f.frame).pow(2) * 1024 / (FRAMES * FRAMES);
        let moving = remaining != 0 && !f.opening;
        let shift = if moving {
            if f.reverse {
                1024 - remaining
            } else {
                remaining
            }
        } else {
            0
        };
        let start = if moving && f.reverse {
            (f.selected + 1) % n
        } else {
            f.selected
        };
        // When more than eight windows are open, keep the outgoing front plane
        // until it has faded, even if it wraps beyond the visible stack.
        for k in (0..count).chain((moving && count < n).then_some(n - 1)) {
            let idx = (start + k) % n;
            let flying = moving && k == n - 1;
            let depth = if flying { 0 } else { k * 1024 + shift };
            let fade = if flying {
                shift
            } else if depth > (count - 1) * 1024 {
                count * 1024 - depth
            } else {
                1024
            };
            let z = depth * 1024 / ((count - 1) * 1024).max(1024);
            let z = z.min(1024);
            let spread = if count == 2 { 260 } else { 360 };
            // Align the exposed edges so even a narrow window remains selectable.
            let mut right = w * (552 + spread * z / 1024) / 1000;
            let mut center_y = h * (569 - 296 * z / 1024) / 1000;
            let mut scale = 1024 - 452 * z / 1024;
            if f.opening {
                scale = scale * (1024 - remaining / 5) / 1024;
            }
            if flying {
                right = right.saturating_sub(w * (1024 - shift) / 4000);
                center_y += h * (1024 - shift) / 8000;
            }
            let (sw, sh) = if let Some(id) = f.items[idx] {
                let r = self.rects[id.index()];
                (r.w, r.h)
            } else {
                (w, h)
            };
            let ph = (h * 67 / 100).min(w * 56 * sh / (sw * 76)).max(1) * scale / 1024;
            let pw = (ph * sw * 76 / (sh * 100)).max(1);
            let left = right.saturating_sub(pw).min(w.saturating_sub(pw + 5));
            let p = Plane {
                left,
                width: pw,
                center: center_y,
                height: ph.max(1),
                opacity: (fade / 4) as u32,
                distance: z,
            };
            if flying {
                result.insert(0, (idx, p));
            } else {
                result.push((idx, p));
            }
        }
        result
    }
    pub fn handle_flip3d_click(&mut self, x: usize, y: usize, sh: &Shell) {
        let Some(f) = self.flip3d.as_ref() else {
            return;
        };
        let hit = self
            .planes(f)
            .iter()
            .find(|(_, p)| p.contains(x, y))
            .map(|(idx, _)| *idx);
        if let Some(idx) = hit {
            if let Some(flip) = self.flip3d.as_mut() {
                flip.selected = idx;
            }
            self.commit_flip3d(sh);
        } else {
            self.cancel_flip3d(sh);
        }
    }

    pub(super) fn draw_flip3d(&mut self, sh: &Shell) {
        if let Some(f) = self.flip3d.as_mut() {
            let current = f.items[f.selected];
            f.items
                .retain(|id| id.is_none_or(|w| self.z_order.contains(&w)));
            f.selected = f.items.iter().position(|&id| id == current).unwrap_or(0);
        }
        let Some(f) = self.flip3d.clone() else {
            return;
        };
        let Some(mut surface) = self.flip_surface.take() else {
            return;
        };
        self.restore_wallpaper_rect(0, 0, self.width, self.height);
        self.fill_rect_alpha(0, 0, self.width, self.height, (7, 19, 41), 103);
        let screen = WindowRect {
            x: 0,
            y: 0,
            w: self.width,
            h: self.height,
        };
        for (idx, p) in self.planes(&f).into_iter().rev() {
            if p.opacity == 0 {
                continue;
            }
            let id = f.items[idx];

            // One reusable offscreen target for all planes, independent of the heap.
            core::mem::swap(&mut self.back_buf, &mut surface);
            let src = if let Some(id) = id {
                let r = self.rects[id.index()];
                self.restore_wallpaper_rect(r.x, r.y, r.w, r.h);
                self.draw_window(id, sh);
                r
            } else {
                self.restore_wallpaper_rect(0, 0, self.width, self.height);
                self.draw_desktop_icons();
                self.draw_sidebar_full();
                self.draw_taskbar_full();
                screen
            };
            core::mem::swap(&mut self.back_buf, &mut surface);
            project(self.back_buf, self.width, self.height, surface, src, p);
        }
        self.flip_surface = Some(surface);
        let hint = "Tab / Setas: alternar   •   Enter: focar   •   Esc: fechar";
        let hw = self.font.measure_width(hint, 11);
        let hx = (self.width.saturating_sub(hw)) / 2;
        let hy = self.bar_y.saturating_sub(28);
        self.fill_rect_alpha(hx.saturating_sub(12), hy.saturating_sub(4), hw + 24, 22, (12, 24, 42), 175);
        self.draw_text_shadow(hx, hy, hint, 11, (226, 242, 255), hw + 8);
    }
}

// Blend two RGB pixels with a fixed-point coefficient in 0..=256.
#[inline]
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let rb = (a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t;
    let g = (a & 0xff00) * (256 - t) + (b & 0xff00) * t;
    ((rb >> 8) & 0xff00ff) | ((g >> 8) & 0xff00)
}
fn project(dst: &mut [u32], stride: usize, height: usize, src: &[u32], r: WindowRect, p: Plane) {
    let sw = r.w.min(stride.saturating_sub(r.x));
    let sh = r.h.min(height.saturating_sub(r.y));
    if sw == 0 || sh == 0 {
        return;
    }
    for x in p.left.saturating_sub(14)..(p.left + p.width + 14).min(stride) {
        let cx = x.clamp(p.left, p.left + p.width - 1);
        let (top8, h8) = p.span(cx);
        let top = top8 / 256;
        let bottom8 = top8 + h8;
        let h = bottom8.div_ceil(256) - top;
        if h8 < 512 {
            continue;
        }
        let dx = x.abs_diff(cx);
        let u = cx - p.left;
        let sx = 256 * (sw - 1) * 100 * u / (70 * p.width + 30 * u);
        let col = r.x + sx / 256;
        let next = (col + 1).min(r.x + sw - 1);
        let fx = (sx % 256) as u32;
        let step = (sh << 24) / h8;
        for y in top.saturating_sub(8)..(top + h + 19).min(height) {
            let pixel = &mut dst[y * stride + x];
            if dx != 0 || y < top || y >= top + h {
                let dy = (top + 5)
                    .saturating_sub(y)
                    .max(y.saturating_sub(top + h + 4));
                let d = (dx * dx + dy * dy).min(196);
                *pixel = mix(*pixel, 0x030813, (196 - d) as u32 * p.opacity / 450);
                continue;
            }
            let begin = (y * 256).max(top8);
            let end = ((y + 1) * 256).min(bottom8);
            let cover = end - begin;
            let sy = (((begin + end) / 2 - top8) * step / 256)
                .saturating_sub(32768)
                .min((sh - 1) << 16);
            let row = (r.y + (sy >> 16)) * stride;
            let row2 = (row + stride).min((r.y + sh - 1) * stride);
            let a = mix(src[row + col], src[row + next], fx);
            let b = mix(src[row2 + col], src[row2 + next], fx);
            let mut c = mix(a, b, ((sy >> 8) & 255) as u32);
            c = mix(c, 0x102033, (p.distance / 15) as u32);
            let edge = u.min(p.width - 1 - u).min(y - top).min(top + h - 1 - y);
            if edge == 0 {
                c = mix(c, 0xd6f3ff, 90);
            }
            let radius = if r.w == stride {
                0
            } else {
                (p.width * 7 / sw).clamp(2, 6)
            } as i32;
            let rounding = if edge < 6 {
                super::gfx::rrect_coverage(
                    u as i32,
                    (y - top) as i32,
                    p.width as i32,
                    h as i32,
                    radius,
                    radius,
                ) as u32
            } else {
                255
            };
            *pixel = mix(*pixel, c, p.opacity * cover as u32 * rounding / (256 * 255));
        }
    }
}
