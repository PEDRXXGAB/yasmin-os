use super::{
    Desktop, ScreenMode, TOTAL_WINDOW_SLOTS, WindowId, WindowRect, blend_u32, rects_overlap,
};
use crate::drivers::mouse::MouseSnapshot;
use crate::shell::Shell;
use alloc::{format, string::String, vec::Vec};

pub(super) const DEFAULT_ICONS: [(usize, usize); super::DESKTOP_ICONS.len()] = {
    let mut out = [(10usize, 12usize); super::DESKTOP_ICONS.len()];
    let mut i = 0;
    while i < super::DESKTOP_ICONS.len() {
        let col = i / 6;
        let row = i % 6;
        out[i] = (10 + col * 98, 12 + row * 84);
        i += 1;
    }
    out
};

#[derive(Default)]
struct Preview {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

#[derive(Clone, Copy)]
pub(super) struct Exit {
    id: WindowId,
    from: WindowRect,
    to: WindowRect,
    frame: usize,
    closing: bool,
}
struct Drag {
    index: usize,
    origin: (usize, usize),
    press: (usize, usize),
    moved: bool,
}
pub(super) struct Aero {
    pub(super) transparency: u32,
    pub(super) blur: usize,
    previews: [Preview; TOTAL_WINDOW_SLOTS],
    pub(super) exit: Option<Exit>,
    drag: Option<Drag>,
    slider: Option<(usize, usize, bool)>,
    pub(super) marquee: Option<(usize, usize, usize, usize)>,
    pub(super) selected_icons: u32,
    pub(super) icon_hidden: u32,
    pub(super) icon_count_match: bool,
    pub(super) custom_icons: Vec<(String, String, usize, usize)>,
}

impl Default for Aero {
    fn default() -> Self {
        Self {
            transparency: 100,
            blur: 5,
            previews: core::array::from_fn(|_| Preview::default()),
            exit: None,
            drag: None,
            slider: None,
            marquee: None,
            selected_icons: 0,
            icon_hidden: 0,
            icon_count_match: false,
            custom_icons: Vec::new(),
        }
    }
}

fn fit_preview(w:usize,h:usize,max_w:usize,max_h:usize)->(usize,usize) {
    if w*max_h > h*max_w {
        (max_w,(max_w*h/w).max(1))
    } else {
        ((max_h*w/h).max(1),max_h)
    }
}

fn average_preview(a:u32,b:u32,c:u32,d:u32)->u32 {
    const RB:u32=0x00ff00ff;
    const G:u32=0x0000ff00;
    let rb=((a&RB)+(b&RB)+(c&RB)+(d&RB))>>2;
    let g=((a&G)+(b&G)+(c&G)+(d&G))>>2;
    (rb&RB)|(g&G)
}

impl Desktop {
    pub(super) fn reset_aero(&mut self) {
        self.aero = Aero::default();
        self.icon_positions = DEFAULT_ICONS;
        self.dismiss_peek();
        self.hover_icon = None;
    }
    pub(super) fn load_aero_field(&mut self, line: &str) {
        let Some((key, value)) = line.split_once('=') else {
            return;
        };
        match key {
            "TRANSPARENCY" => self.aero.transparency = value.parse::<u32>().unwrap_or(100).min(100),
            "BLUR" => self.aero.blur = value.parse::<usize>().unwrap_or(5).min(10),
            "ICON_COUNT" => {
                self.aero.icon_count_match = value.parse::<usize>().ok() == Some(self.icon_positions.len());
            }
            _ => {
                if !self.aero.icon_count_match {
                    return;
                }
                let Some(i) = key
                    .strip_prefix("ICON")
                    .and_then(|v| v.parse::<usize>().ok())
                else {
                    return;
                };
                if let Some((x, y)) = value.split_once(',') {
                    if let (Ok(x), Ok(y)) = (x.parse(), y.parse()) {
                        self.move_desktop_icon(i, x, y);
                    }
                }
            }
        }
    }
    pub(super) fn draw_glass_controls(&mut self, x: usize, y: usize, w: usize) {
        let pal = self.ui_palette();
        let width = w.saturating_sub(218);
        for (i, (label, value)) in [
            ("Transparência", self.aero.transparency as usize),
            ("Desfoque", self.aero.blur * 10),
        ]
        .into_iter()
        .enumerate()
        {
            let top = y + 32 * i;
            self.draw_text_bold(x + 18, top, label, 12, pal.text, 112);
            self.fill_rect(x + 140, top + 6, width, 5, pal.border);
            let filled = width * value / 100;
            self.fill_rect(x + 140, top + 6, filled, 5, pal.accent);
            self.fill_vgrad(
                x + 135 + filled,
                top,
                11,
                17,
                pal.accent_hover,
                pal.accent,
            );
            let text = if i == 0 {
                format!("{}%", value)
            } else {
                format!("{} px", value / 10)
            };
            self.draw_text_bold(x + w - 63, top, &text, 12, pal.text, 58);
        }
    }
    pub(super) fn glass_click(
        &mut self,
        mx: usize,
        my: usize,
        x: usize,
        y: usize,
        w: usize,
        sh: &Shell,
    ) -> bool {
        let width = w.saturating_sub(218).max(1);
        if !(x + 134..=x + 146 + width).contains(&mx) {
            return false;
        }
        let blur = if (y.saturating_sub(4)..y + 22).contains(&my) {
            false
        } else if (y + 28..y + 54).contains(&my) {
            true
        } else {
            return false;
        };
        self.capture_draft();
        self.aero.slider = Some((x + 140, width, blur));
        self.update_slider(mx, sh);
        true
    }

    fn update_slider(&mut self, mx: usize, sh: &Shell) {
        let Some((start, width, blur)) = self.aero.slider else {
            return;
        };
        let value = (mx.saturating_sub(start).min(width) * 100 + width / 2) / width;
        if blur {
            self.aero.blur = (value + 5) / 10;
        } else {
            self.aero.transparency = value as u32;
        }
        self.redraw_all(sh);
    }

    pub fn aero_drag_active(&self) -> bool {
        self.aero.drag.is_some() || self.aero.slider.is_some() || self.aero.marquee.is_some()
    }

    pub(super) fn draw_desktop_marquee(&mut self) {
        let Some((x0, y0, x1, y1)) = self.aero.marquee else { return; };
        let rx = x0.min(x1);
        let ry = y0.min(y1);
        let rw = x0.abs_diff(x1).max(2);
        let rh = y0.abs_diff(y1).max(2);
        if rw < 3 && rh < 3 { return; }
        // Retangulo azul translucido identico ao Windows Vista Desktop Selection!
        self.fill_rect_alpha(rx, ry, rw, rh, (51, 153, 255), 76);
        self.fill_rect(rx, ry, rw, 1, (42, 134, 232));
        self.fill_rect(rx, ry + rh.saturating_sub(1), rw, 1, (42, 134, 232));
        self.fill_rect(rx, ry, 1, rh, (42, 134, 232));
        self.fill_rect(rx + rw.saturating_sub(1), ry, 1, rh, (42, 134, 232));
    }

    pub fn add_desktop_shortcut(&mut self, label: &str, target: &str, mx: usize, my: usize, sh: &Shell) {
        if self.aero.custom_icons.len() >= 10 { return; }
        let (icon_w, icon_h, _) = self.icon_metrics();
        let x = mx.min(self.width.saturating_sub(self.sidebar_w + icon_w));
        let y = my.min(self.bar_y.saturating_sub(icon_h));
        self.aero.custom_icons.push((String::from(label), String::from(target), x, y));
        self.redraw_all(sh);
    }

    pub fn remove_desktop_icon(&mut self, idx: usize, sh: &Shell) {
        let builtin_count = self.icon_positions.len();
        if idx < builtin_count {
            self.aero.icon_hidden |= 1u32 << idx;
            self.aero.selected_icons &= !(1u32 << idx);
        } else {
            let ci = idx - builtin_count;
            if ci < self.aero.custom_icons.len() {
                self.aero.custom_icons.remove(ci);
            }
        }
        self.redraw_all(sh);
    }

    pub fn restore_desktop_icons(&mut self, sh: &Shell) {
        self.aero.icon_hidden = 0;
        self.aero.selected_icons = 0;
        self.icon_positions = DEFAULT_ICONS;
        self.redraw_all(sh);
    }

    pub fn route_aero_mouse(&mut self, ms: &MouseSnapshot, sh: &Shell) -> Option<(usize, usize)> {
        let press_changed = self.pointer_pressed != ms.left_down;
        self.pointer_pressed = ms.left_down;
        if press_changed && self.is_aurora() {
            self.move_cursor(ms.x, ms.y, sh);
            self.redraw_all(sh);
        }
        if self.aero.slider.is_some() {
            if ms.moved && !ms.left_pressed {
                self.update_slider(ms.x, sh);
            }
            if ms.left_released || !ms.left_down || ms.left_pressed {
                self.aero.slider = None;
                self.save_theme_to_disk();
            }
            if !ms.left_pressed {
                return None;
            }
        }
        let (x, y) = (ms.x, ms.y);
        let (icon_w, icon_h, _) = self.icon_metrics();
        let builtin_count = self.icon_positions.len();

        // Atualiza selecao azul (Marquee) enquanto o botao esquerdo estiver pressionado no fundo do desktop
        if let Some((sx, sy, _, _)) = self.aero.marquee {
            if ms.left_released || !ms.left_down {
                self.aero.marquee = None;
                self.redraw_all(sh);
                return None;
            }
            if ms.moved {
                self.aero.marquee = Some((sx, sy, x, y.min(self.bar_y.saturating_sub(1))));
                let rx = sx.min(x);
                let ry = sy.min(y);
                let rw = sx.abs_diff(x).max(1);
                let rh = sy.abs_diff(y).max(1);
                let mut mask = 0u32;
                for i in 0..self.icon_positions.len() {
                    if (self.aero.icon_hidden & (1u32 << i)) != 0 { continue; }
                    let r = self.icon_rect(i);
                    if rects_overlap(rx, ry, rw, rh, r.x, r.y, r.w, r.h) {
                        mask |= 1u32 << i;
                    }
                }
                for (ci, (_, _, cx, cy)) in self.aero.custom_icons.iter().enumerate() {
                    if rects_overlap(rx, ry, rw, rh, *cx, *cy, icon_w, icon_h) {
                        mask |= 1u32 << (builtin_count + ci);
                    }
                }
                self.aero.selected_icons = mask;
                self.redraw_all(sh);
            }
            return None;
        }

        if ms.left_pressed
            && !self.is_tablet_start_visible()
            && !self.visual.hide_icons
            && !self.visual.overview
            && y < self.bar_y
            && x < self.width.saturating_sub(self.sidebar_w)
            && self.screen_mode == ScreenMode::Desktop
            && !self.menu_open
            && self.dialog.is_none()
            && self.context_menu.is_none()
            && self.picker.is_none()
            && self.tray_popup.is_none()
            && self.flip3d.is_none()
            && self.alt_tab.is_none()
            && !self.z_order.iter().any(|id| {
                !self.minimized[id.index()]
                    && self.win_workspace[id.index()] == self.active_workspace
                    && self.rects[id.index()].contains(x, y)
            })
        {
            if let Some(index) = (0..self.icon_positions.len()).find(|&i| {
                (self.aero.icon_hidden & (1u32 << i)) == 0 && self.icon_rect(i).contains(x, y)
            }) {
                self.aero.selected_icons = 1u32 << index;
                self.aero.drag = Some(Drag {
                    index,
                    origin: self.icon_positions[index],
                    press: (x, y),
                    moved: false,
                });
            } else if let Some(ci) = self.aero.custom_icons.iter().position(|(_, _, cx, cy)| {
                WindowRect { x: *cx, y: *cy, w: icon_w, h: icon_h }.contains(x, y)
            }) {
                let (_, _, cx, cy) = self.aero.custom_icons[ci];
                self.aero.selected_icons = 1u32 << (builtin_count + ci);
                self.aero.drag = Some(Drag {
                    index: builtin_count + ci,
                    origin: (cx, cy),
                    press: (x, y),
                    moved: false,
                });
            } else {
                // Clique no fundo vazio -> inicia selecao azul (Marquee)!
                self.aero.selected_icons = 0;
                self.aero.marquee = Some((x, y, x, y));
                self.redraw_all(sh);
                return None;
            }
        }
        let Some(mut drag) = self.aero.drag.take() else {
            return ms.left_pressed.then_some((x, y));
        };
        let (px, py) = drag.press;
        drag.moved |= x.abs_diff(px).max(y.abs_diff(py)) >= 5;
        if drag.moved {
            let nx = x.saturating_sub(px.saturating_sub(drag.origin.0));
            let ny = y.saturating_sub(py.saturating_sub(drag.origin.1));
            if drag.index < builtin_count {
                self.move_desktop_icon(drag.index, nx, ny);
            } else if let Some(ci) = self.aero.custom_icons.get_mut(drag.index - builtin_count) {
                ci.2 = nx.min(self.width.saturating_sub(self.sidebar_w + icon_w));
                ci.3 = ny.min(self.bar_y.saturating_sub(icon_h));
            }
            self.hover_icon = Some(drag.index);
        }
        if ms.left_released || !ms.left_down {
            if !drag.moved {
                return Some(drag.press);
            }
            if drag.index < builtin_count {
                let dest = self.icon_rect(drag.index);
                let collides_builtin = (0..self.icon_positions.len()).any(|i| {
                    if (self.aero.icon_hidden & (1u32 << i)) != 0 { return false; }
                    let r = self.icon_rect(i);
                    i != drag.index && rects_overlap(dest.x, dest.y, dest.w, dest.h, r.x, r.y, r.w, r.h)
                });
                let collides_custom = self.aero.custom_icons.iter().any(|(_, _, cx, cy)| {
                    rects_overlap(dest.x, dest.y, dest.w, dest.h, *cx, *cy, icon_w, icon_h)
                });
                if collides_builtin || collides_custom {
                    self.icon_positions[drag.index] = drag.origin;
                }
                self.save_theme_to_disk();
            } else {
                let ci = drag.index - builtin_count;
                if let Some((dx, dy)) = self.aero.custom_icons.get(ci).map(|(_, _, x, y)| (*x, *y)) {
                    let collides_builtin = (0..self.icon_positions.len()).any(|i| {
                        if (self.aero.icon_hidden & (1u32 << i)) != 0 { return false; }
                        let r = self.icon_rect(i);
                        rects_overlap(dx, dy, icon_w, icon_h, r.x, r.y, r.w, r.h)
                    });
                    let collides_custom = self
                        .aero
                        .custom_icons
                        .iter()
                        .enumerate()
                        .any(|(j, (_, _, cx, cy))| {
                            j != ci && rects_overlap(dx, dy, icon_w, icon_h, *cx, *cy, icon_w, icon_h)
                        });
                    if collides_builtin || collides_custom {
                        if let Some(slot) = self.aero.custom_icons.get_mut(ci) {
                            slot.2 = drag.origin.0;
                            slot.3 = drag.origin.1;
                        }
                    }
                }
            }
            self.hover_icon = None;
            self.redraw_all(sh);
        } else {
            self.aero.drag = Some(drag);
            if ms.moved {
                self.redraw_all(sh);
            }
        }
        None
    }

    // Sample immediately after painting this window, before higher layers cover it.
    pub(super) fn cache_window(&mut self, id: WindowId, r: WindowRect) {
        let w = r.w.min(self.width.saturating_sub(r.x));
        let h = r.h.min(self.bar_y.saturating_sub(r.y));
        if w == 0 || h == 0 {
            return;
        }
        let (tw, th) = fit_preview(w, h, w.min(258), h.min(154));
        let Some(needed) = tw.checked_mul(th) else {
            return;
        };
        let thumb = &mut self.aero.previews[id.index()];
        thumb.pixels.clear();
        if thumb.pixels.capacity() < needed {
            if thumb.pixels.try_reserve_exact(needed - thumb.pixels.capacity()).is_err() {
                thumb.width = 0;
                thumb.height = 0;
                return;
            }
        } else if thumb.pixels.capacity() > needed.saturating_mul(2) {
            thumb.pixels.shrink_to(needed);
        }
        thumb.width = tw;
        thumb.height = th;
        // Two samples per axis reduce aliasing when fine window content is scaled down.
        for y in 0..th {
            let a = (r.y + (4*y+1)*h/(4*th)) * self.width + r.x;
            let b = (r.y + (4*y+3)*h/(4*th)) * self.width + r.x;
            for x in 0..tw {
                let left = (4*x+1)*w/(4*tw);
                let right = (4*x+3)*w/(4*tw);
                thumb.pixels.push(average_preview(
                    self.back_buf[a+left],self.back_buf[a+right],
                    self.back_buf[b+left],self.back_buf[b+right],
                ));
            }
        }
    }

    pub fn preview_cache_bytes(&self) -> usize {
        self.aero
            .previews
            .iter()
            .map(|p| p.pixels.capacity() * core::mem::size_of::<u32>())
            .sum()
    }

    pub(super) fn preview_cache_count(&self) -> usize {
        self.aero.previews.iter().filter(|p| !p.pixels.is_empty()).count()
    }

    pub(super) fn clear_preview_cache(&mut self) {
        for p in &mut self.aero.previews {
            *p = Preview::default();
        }
    }

    pub(super) fn thumbnail_dimensions(&self, id: WindowId, w: usize, h: usize) -> Option<(usize, usize)> {
        let thumb = &self.aero.previews[id.index()];
        (!thumb.pixels.is_empty()).then(|| fit_preview(thumb.width,thumb.height,w,h))
    }

    pub(super) fn blit_preview(&mut self, id: WindowId, r: WindowRect, alpha: u8) {
        let t = &self.aero.previews[id.index()];
        if t.pixels.is_empty() || r.w == 0 || r.h == 0 {
            return;
        }
        for y in 0..r.h.min(self.bar_y.saturating_sub(r.y)) {
            let src = y * t.height / r.h * t.width;
            let dst = (r.y + y) * self.width + r.x;
            for x in 0..r.w.min(self.width.saturating_sub(r.x)) {
                let p = t.pixels[src + x * t.width / r.w];
                self.back_buf[dst + x] = blend_u32(
                    self.back_buf[dst + x],
                    (p >> 16) as u8,
                    (p >> 8) as u8,
                    p as u8,
                    alpha,
                );
            }
        }
    }
    pub(super) fn release_preview(&mut self, id: WindowId) {
        let thumb = &mut self.aero.previews[id.index()];
        thumb.width = 0;
        thumb.height = 0;
        thumb.pixels.clear();
        thumb.pixels.shrink_to_fit();
    }

    pub(super) fn clear_transition(&mut self, id: WindowId) {
        if self.aero.exit.is_some_and(|e| e.id == id) {
            self.aero.exit = None;
        }
    }
    pub(super) fn minimize_window(&mut self, id: WindowId, sh: &Shell) {
        self.begin_exit(id, true);
        self.minimized[id.index()] = true;
        if let WindowId::App(slot) = id {
            crate::sched::set_window_efficiency_mode(slot, true);
        }
        self.redraw_all(sh);
    }
    pub(super) fn begin_exit(&mut self, id: WindowId, minimize: bool) {
        let i = id.index();
        self.dismiss_peek();
        if let Some(prev) = self.aero.exit.take() {
            if prev.closing && prev.id != id {
                self.release_preview(prev.id);
            }
        }
        if self.visual.reduce_motion || self.minimized[i] || self.win_workspace[i] != self.active_workspace {
            if !minimize {
                self.release_preview(id);
            }
            return;
        }
        let from = self.rects[i];
        let to = if minimize {
            let index = self.taskbar_order.iter().position(|w| *w == id).unwrap_or(0);
            self.taskbar_button_rect(index)
        } else {
            WindowRect {
                x: from.x + from.w / 12,
                y: from.y + from.h / 12,
                w: from.w * 5 / 6,
                h: from.h * 5 / 6,
            }
        };
        self.aero.exit = Some(Exit {
            id,
            from,
            to,
            frame: 1,
            closing: !minimize,
        });
    }
    pub(super) fn advance_exit(&mut self) -> bool {
        let Some(e) = self.aero.exit.as_mut() else {
            return false;
        };
        e.frame += 1;
        if e.frame >= 8 {
            let finished = self.aero.exit.take();
            if let Some(ex) = finished {
                if ex.closing && !self.z_order.contains(&ex.id) {
                    self.release_preview(ex.id);
                }
            }
        }
        true
    }
    pub(super) fn draw_exit(&mut self) {
        let Some(e) = self.aero.exit else {
            return;
        };
        if self.win_workspace[e.id.index()] != self.active_workspace {
            return;
        }
        let t = e.frame * e.frame;
        let mix = |a, b| (a * (64 - t) + b * t) / 64;
        let r = WindowRect {
            x: mix(e.from.x, e.to.x),
            y: mix(e.from.y, e.to.y),
            w: mix(e.from.w, e.to.w),
            h: mix(e.from.h, e.to.h),
        };
        self.blit_preview(e.id, r, ((8 - e.frame) * 31) as u8);
    }
}
