//! Taskbar thumbnails: delayed hover, a brief Aero transition, and click to restore.
use super::{Desktop, ScreenMode, WindowId, WindowRect};
use crate::{
    arch::idt,
    gui::{gfx, qoi},
    shell::Shell,
};

const HOVER_TICKS: u64 = 26;
const SWITCH_TICKS: u64 = 10;
const ENTER_TICKS: u64 = 17;
const EXIT_TICKS: u64 = 12;
const MAX_IMAGE_WIDTH: usize = 258;
const MAX_IMAGE_HEIGHT: usize = 154;
const HEADER: usize = 32;
const GUTTER: usize = 9;

#[derive(Default)]
pub(super) struct Peek {
    wanted: Option<WindowId>,
    window: Option<WindowId>,
    show_at: u64,
    started: u64,
    from: u8,
    to: u8,
    backdrop: alloc::vec::Vec<u32>,
}

impl Peek {
    pub(super) fn is_active(&self) -> bool {
        self.wanted.is_some() || self.window.is_some() || self.from != self.to
    }

    fn opacity(&self, now: u64) -> u8 {
        let duration = if self.to > self.from {
            ENTER_TICKS
        } else {
            EXIT_TICKS
        };
        let elapsed = now.saturating_sub(self.started).min(duration);
        let remaining = duration - elapsed;
        let t = 255 - remaining.pow(3) * 255 / duration.pow(3);
        ((u64::from(self.from) * (255 - t) + u64::from(self.to) * t) / 255) as u8
    }

    fn fade(&mut self, now: u64, from: u8, to: u8) {
        self.started = now;
        self.from = from;
        self.to = to;
    }

    fn hide(&mut self) -> bool {
        let redraw = self.window.take().is_some();
        self.wanted = None;
        self.from = 0;
        self.to = 0;
        redraw
    }

    fn update(&mut self, now: u64, target: Option<WindowId>) -> bool {
        let opacity = self.opacity(now);
        let mut redraw = self.window.is_some() && self.from != self.to;
        if target != self.wanted {
            self.wanted = target;
            self.show_at = now
                + if opacity == 0 {
                    HOVER_TICKS
                } else {
                    SWITCH_TICKS
                };
            if self.window.is_some() {
                self.fade(now, opacity, if self.window == target { 255 } else { 0 });
                redraw = true;
            }
        }
        if self.to == 0 && self.opacity(now) == 0 {
            self.window = None;
            self.from = 0;
        }
        if target.is_some() && self.window != target && now >= self.show_at {
            self.window = target;
            self.fade(now, 0, 255);
            redraw = true;
        }
        if self.opacity(now) == self.to {
            self.from = self.to;
        }
        redraw
    }
}

impl Desktop {
    fn peek_allowed(&self) -> bool {
        self.screen_mode == ScreenMode::Desktop
            && !self.is_hyper()
            && !self.screensaver_active
            && !self.menu_open
            && !self.snipping
            && !self.sidebar.gallery
            && self.flip3d.is_none()
            && self.tray_popup.is_none()
            && self.dialog.is_none()
            && self.context_menu.is_none()
            && self.alt_tab.is_none()
            && self.picker.is_none()
    }

    pub(super) fn advance_peek(&mut self) -> bool {
        if !self.peek_allowed() {
            self.taskbar_hover = None;
            return self.peek.hide();
        }
        if self
            .peek
            .window
            .is_some_and(|id| !self.taskbar_order.contains(&id))
        {
            self.peek.hide();
        }
        let target = self
            .taskbar_hover
            .and_then(|i| self.taskbar_order.get(i).copied());
        let now=idt::ticks();
        let changed=self.peek.update(now,target);
        if self.visual.reduce_motion && self.peek.from!=self.peek.to {
            self.peek.from=self.peek.to;
            if self.peek.to==0 {self.peek.window=None;}
        }
        changed
    }

    pub(super) fn peek_is_showing(&self) -> bool {
        self.peek.window.is_some()
    }

    pub(super) fn dismiss_peek(&mut self) {
        self.taskbar_hover = None;
        self.peek.hide();
    }

    fn peek_rect(&self, id: WindowId, opacity: u8) -> Option<(WindowRect, Option<(usize, usize)>)> {
        let index = self.taskbar_order.iter().position(|&w| w == id)?;
        let button = self.taskbar_button_rect(index);
        let max_w = MAX_IMAGE_WIDTH.min(self.width.saturating_sub(36));
        let max_h = MAX_IMAGE_HEIGHT.min(self.bar_y.saturating_sub(64));
        if button.w == 0 || max_w < 96 || max_h < 48 {
            return None;
        }
        let image = self.thumbnail_dimensions(id, max_w, max_h);
        let (w, h) = image.unwrap_or((max_w.min(200), max_h.min(88)));
        let w = w.max(max_w.min(192)) + 2 * GUTTER;
        let h = HEADER + h + GUTTER;
        let x = (button.x + button.w / 2)
            .saturating_sub(w / 2)
            .clamp(8, self.width.saturating_sub(w + 8).max(8));
        let y = self
            .bar_y
            .saturating_sub(h + 6)
            .saturating_add((255 - usize::from(opacity)) * 6 / 255);
        Some((WindowRect { x, y, w, h }, image))
    }

    fn close_rect(r: WindowRect) -> WindowRect {
        WindowRect {
            x: r.x + r.w.saturating_sub(26),
            y: r.y + 6,
            w: 18,
            h: 18,
        }
    }

    pub(super) fn peek_hit(&self, x: usize, y: usize) -> Option<WindowId> {
        self.peek_at(x, y, false)
    }

    pub(super) fn peek_close_hit(&self, x: usize, y: usize) -> Option<WindowId> {
        let id = self.peek_at(x, y, false)?;
        let opacity = self.peek.opacity(idt::ticks());
        let (rect, _) = self.peek_rect(id, opacity)?;
        Self::close_rect(rect).contains(x, y).then_some(id)
    }

    pub(super) fn peek_hover(&self, x: usize, y: usize) -> Option<WindowId> {
        self.peek_at(x, y, true)
    }

    fn peek_at(&self, x: usize, y: usize, include_gap: bool) -> Option<WindowId> {
        if !self.peek_allowed() || y >= self.bar_y {
            return None;
        }
        let id = self.peek.window?;
        let opacity = self.peek.opacity(idt::ticks());
        if opacity < 64 {
            return None;
        }
        let (rect, _) = self.peek_rect(id, opacity)?;
        let inside = rect.contains(x, y);
        // Give the cursor a continuous path from the task button into the card.
        let between = include_gap && y >= rect.y + rect.h && (rect.x..rect.x + rect.w).contains(&x);
        (inside || between).then_some(id)
    }

    pub(super) fn draw_aero_peek(&mut self, sh: &Shell) {
        self.advance_peek();
        let Some(id) = self.peek.window else {
            return;
        };
        let opacity = self.peek.opacity(idt::ticks());
        if opacity == 0 {
            return;
        }
        let Some((r, image)) = self.peek_rect(id, opacity) else {
            return;
        };
        // Fade the shadow, glass, title and image together. Preserve what's
        // behind the preview so the glass remains translucent throughout.
        let max_y = (r.y + r.h + 16).min(self.bar_y);
        let top = r.y.saturating_sub(12);
        let left = r.x.saturating_sub(12);
        let width = (r.x + r.w + 12).min(self.width) - left;
        let mut base = core::mem::take(&mut self.peek.backdrop);
        base.clear();
        let capture = opacity != 255 && base.try_reserve_exact(width * (max_y - top)).is_ok();
        if capture {
            for y in top..max_y {
                let start = y * self.width + left;
                base.extend_from_slice(&self.back_buf[start..start + width]);
            }
        }
        self.paint_peek(r, id, image, sh);
        if capture {
            for y in top..max_y {
                let start = y * self.width + left;
                let offset = (y - top) * width;
                for (p, &under) in self.back_buf[start..start + width]
                    .iter_mut()
                    .zip(&base[offset..offset + width])
                {
                    let foreground = *p;
                    *p = gfx::blend_u32(
                        under,
                        (foreground >> 16) as u8,
                        (foreground >> 8) as u8,
                        foreground as u8,
                        opacity,
                    );
                }
            }
        }
        self.peek.backdrop = base;
    }

    fn paint_peek(
        &mut self,
        r: WindowRect,
        id: WindowId,
        image: Option<(usize, usize)>,
        sh: &Shell,
    ) {
        let (x, y, w, h) = (r.x, r.y, r.w, r.h);
        gfx::draw_soft_shadow(
            self.back_buf,
            self.width,
            self.height,
            x as i32,
            y as i32,
            w as i32,
            h as i32,
            self.bar_y,
            true,
        );
        // Leave the first few pixels around the rounded border unblurred.
        self.blur_rect(x + 4, y + 4, w - 8, h - 8, self.aero.blur.min(8));
        let (tint, light) = self.glass_tint_colors();
        for row in 0..h {
            let gradient = (row * 255 / h) as u32;
            let color = if row < HEADER {
                gfx::lerp_rgb(
                    gfx::lerp_rgb(light, (246, 251, 255), 118),
                    tint,
                    (row * 200 / HEADER) as u32,
                )
            } else {
                gfx::lerp_rgb(
                    gfx::lerp_rgb(tint, (33, 55, 81), 105),
                    (21, 36, 55),
                    gradient,
                )
            };
            for column in 0..w {
                let coverage =
                    gfx::rrect_coverage(column as i32, row as i32, w as i32, h as i32, 8, 7);
                if coverage == 0 {
                    continue;
                }
                let edge = row.min(h - 1 - row).min(column.min(w - 1 - column));
                let (color, alpha) = match edge {
                    0 => ((17, 32, 49), 218),
                    1 => (
                        if row < HEADER {
                            (250, 255, 255)
                        } else {
                            (182, 218, 246)
                        },
                        235,
                    ),
                    _ if row < HEADER => (color, self.glass_alpha(156)),
                    _ => (color, self.glass_alpha(144)),
                };
                self.blend_px(
                    x + column,
                    y + row,
                    color.0,
                    color.1,
                    color.2,
                    (u16::from(alpha) * u16::from(coverage) / 255) as u8,
                );
            }
        }
        self.fill_rect_alpha(x + 7, y + HEADER - 3, w - 14, 1, (226, 212, 255), 145);
        let title = self.window_title(id, sh);
        let icon = match id {
            WindowId::Explorer => &self.theme.folder,
            WindowId::Console => &self.theme.console_mini,
            WindowId::Notepad | WindowId::CodeEditor | WindowId::WordPad => &self.theme.file,
            WindowId::SysMonitor => &self.theme.computer,
            WindowId::App(slot) if crate::gui::app_host::slot_title_and_kind(slot).1 => {
                &self.theme.winapp_mini
            }
            _ => &self.theme.logo_mini,
        };
        qoi::blit_fit(
            self.back_buf,
            self.width,
            self.height,
            icon,
            x + 11,
            y + 8,
            16,
            16,
        );
        self.draw_text_bold(x + 33, y + 8, &title, 12, (13, 30, 47), w.saturating_sub(64));

        // Botao Fechar (X) estilo Aero na miniatura do Peek
        let cb = Self::close_rect(WindowRect { x, y, w, h });
        let hot = cb.contains(self.cursor_x, self.cursor_y);
        self.fill_rect_alpha(cb.x, cb.y, cb.w, cb.h, (28, 38, 52), 130);
        self.fill_rect_alpha(
            cb.x + 1,
            cb.y + 1,
            cb.w.saturating_sub(2),
            cb.h.saturating_sub(2),
            if hot { (222, 66, 52) } else { (176, 74, 68) },
            if hot { 225 } else { 155 },
        );
        for k in 0..8 {
            self.fill_rect(cb.x + 5 + k, cb.y + 5 + k, 2, 1, (255, 255, 255));
            self.fill_rect(cb.x + 12 - k, cb.y + 5 + k, 2, 1, (255, 255, 255));
        }

        if let Some((iw, ih)) = image {
            let left = x + (w - iw) / 2;
            let top = y + HEADER;
            self.fill_rect_alpha(left - 2, top - 2, iw + 4, ih + 4, (226, 212, 255), 190);
            self.fill_rect(left - 1, top - 1, iw + 2, ih + 2, (96, 56, 178));
            self.blit_preview(
                id,
                WindowRect {
                    x: left,
                    y: top,
                    w: iw,
                    h: ih,
                },
                255,
            );
        } else {
            self.draw_text_shadow(
                x + 16,
                y + HEADER + 24,
                "Prévia indisponível",
                12,
                (241, 250, 255),
                w - 32,
            );
        }
    }
}
