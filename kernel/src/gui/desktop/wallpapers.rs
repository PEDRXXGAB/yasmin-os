//! Built-in wallpaper collections and the shared Personalize layout.
use super::{Desktop, WindowRect, extras::GLASS_PALETTES, visual::AppearancePage};
use crate::{gui::qoi, shell::Shell};

type Color = (u8, u8, u8);
pub(super) const FIRST_VISTA: usize = 8;

pub(super) struct Photo {
    title: &'static str,
    pub(super) compressed: &'static [u8],
    thumb: &'static [u8],
}

macro_rules! photo {
    ($n:literal, $title:literal) => {
        Photo {
            title: $title,
            compressed: include_bytes!(concat!(
                "../../../assets/wallpapers/vista-beta/windows_vista_beta_",
                $n,
                ".qoz"
            )),
            thumb: include_bytes!(concat!(
                "../../../assets/wallpapers/vista-beta/windows_vista_beta_",
                $n,
                ".qoi"
            )),
        }
    };
}
macro_rules! yasmin_photo {
    ($n:literal, $title:literal) => {
        Photo {
            title: $title,
            compressed: include_bytes!(concat!(
                "../../../assets/wallpapers/vista-beta/yasmin_wp_",
                $n,
                ".qoz"
            )),
            thumb: include_bytes!(concat!(
                "../../../assets/wallpapers/vista-beta/yasmin_wp_",
                $n,
                ".qoi"
            )),
        }
    };
}
const PHOTOS: [Photo; 19] = [
    photo!("35", "Floresta Gelada"),
    photo!("32", "Cânion ao Pôr do Sol"),
    photo!("20", "Bosque à Janela"),
    photo!("16", "Lago da Montanha"),
    photo!("13", "Flor Dourada"),
    photo!("15", "Estrada nas Colinas"),
    photo!("3", "Vidros Coloridos"),
    yasmin_photo!("01", "Peixe Dourado"),
    yasmin_photo!("02", "Monte Fuji"),
    yasmin_photo!("03", "Bosque de Lavanda"),
    yasmin_photo!("04", "Cidade Noturna"),
    yasmin_photo!("05", "Tartaruga Marinha"),
    yasmin_photo!("06", "Flores Laranjas"),
    yasmin_photo!("07", "Farol na Costa"),
    yasmin_photo!("08", "Lago ao Amanhecer"),
    yasmin_photo!("09", "Montanhas Espelhadas"),
    yasmin_photo!("10", "Aqueduto Romano"),
    yasmin_photo!("11", "Ponte na Neve"),
    yasmin_photo!("12", "Muralha da China"),
];

pub(super) fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some((r, g, b))
}

fn hue_to_rgb(x: usize, w: usize) -> (u8, u8, u8) {
    let w = w.max(1);
    let pos = (x.min(w) * 1530) / w;
    let sector = pos / 255;
    let off = (pos % 255) as u8;
    let (r, g, b) = match sector {
        0 => (255, off, 0),
        1 => (255 - off, 255, 0),
        2 => (0, 255, off),
        3 => (0, 255 - off, 255),
        4 => (off, 0, 255),
        _ => (255, 0, 255 - off),
    };
    // Slightly soften to match Aero glass richness
    crate::gui::gfx::lerp_rgb((r, g, b), (18, 18, 30), 22)
}
const BUILTIN: [(&str, Color, Color); FIRST_VISTA] = [
    ("Vista Aurora", (8, 64, 86), (92, 188, 128)),
    ("Yasmin Aurora", (46, 22, 74), (218, 96, 172)),
    ("Oceano Profundo", (8, 46, 98), (28, 152, 212)),
    ("Esmeralda 6801", (10, 74, 62), (144, 204, 58)),
    ("Azul Vista", (22, 76, 138), (22, 76, 138)),
    ("Verde Petróleo", (11, 88, 92), (11, 88, 92)),
    ("Noite Safira", (14, 34, 72), (34, 88, 146)),
    ("Grafite Vista", (28, 34, 43), (46, 58, 72)),
];

pub(super) fn vista_photo(id: usize) -> Option<&'static Photo> {
    PHOTOS.get(id.checked_sub(FIRST_VISTA)?)
}

use qoi::Placement;
const MODES: [(Placement, &str); 3] = [
    (Placement::Fill, "Preencher"),
    (Placement::Fit, "Ajustar"),
    (Placement::Center, "Centralizar"),
];
const TABS: [(AppearancePage, &str); 5] = [
    (AppearancePage::Themes, "Temas"),
    (AppearancePage::Wallpapers, "Fundos"),
    (AppearancePage::Photos, "Fotos"),
    (AppearancePage::Glass, "Vidro e cor"),
    (AppearancePage::Options, "Opções"),
];
const TITLE: Color = (20, 54, 86);

#[derive(Default)]
pub(super) struct Collection {
    pub(super) vista: bool,
    pub(super) placement: Placement,
    pub(super) selected: Option<usize>,
    pub(super) pending: Placement,
    photo_page: usize,
    draft_backup: Option<(usize, Placement, bool, usize, Option<(u8, u8, u8)>, bool, u32, usize)>,
    thumbs: [Option<qoi::RgbaImage>; PHOTOS.len()],
    home: Option<qoi::RgbaImage>,
}

struct AppearanceLayout {
    window: WindowRect,
    rail: usize,
}

impl AppearanceLayout {
    fn new(x: usize, y: usize, w: usize, h: usize) -> Self {
        let rail = if w >= 504 { (w / 5).clamp(106, 152).min(w - 388) } else { 0 };
        Self { window: WindowRect { x, y, w, h }, rail }
    }

    fn content(&self) -> WindowRect {
        let WindowRect { x, y, w, h } = self.window;
        WindowRect { x: x + self.rail, y, w: w - self.rail, h }
    }

    fn link(&self, i: usize) -> WindowRect {
        let WindowRect { x, y, w, .. } = self.window;
        if self.rail != 0 {
            WindowRect { x: x + 11, y: y + 58 + i * 35, w: self.rail - 22, h: 29 }
        } else {
            let step = ((w - 32) / TABS.len()).min(115);
            WindowRect { x: x + 16 + i * step, y: y + 39, w: step - 4, h: 26 }
        }
    }
}

struct Panel {
    body: WindowRect,
    grid: WindowRect,
    preview: WindowRect,
    footer: usize,
}
impl Panel {
    fn new(x: usize, y: usize, w: usize, h: usize, aurora: bool) -> Self {
        let grid_w = (w * 45 / 100).max(156);
        let footer = y + h - if aurora || h < 414 { 12 } else { 156 };
        let column_y = y + 76;
        let column_h = footer - column_y - 24;
        Self {
            body: WindowRect { x, y, w, h },
            grid: WindowRect {
                x: x + 16,
                y: column_y,
                w: grid_w - 16,
                h: column_h,
            },
            preview: WindowRect {
                x: x + grid_w + 15,
                y: column_y,
                w: w - grid_w - 32,
                h: column_h,
            },
            footer,
        }
    }
    fn inline_glass(&self) -> bool {
        self.footer + 156 <= self.body.y + self.body.h
    }

    fn glass_layout(&mut self) {
        self.footer = self.body.y + 176;
        self.preview = WindowRect {
            x: self.body.x + 16, y: self.body.y + 71, w: self.body.w - 32, h: 96,
        };
    }

    fn card(&self, i: usize) -> WindowRect {
        let w = (self.grid.w - 12) / 3;
        let h = (self.grid.h - 12) / 3;
        WindowRect {
            x: self.grid.x + (i % 3) * (w + 6),
            y: self.grid.y + (i / 3) * (h + 6),
            w,
            h,
        }
    }
    fn mode(&self, i: usize) -> WindowRect {
        let r = self.preview;
        let w = (r.w - 8) / 3;
        WindowRect {
            x: r.x + i * (w + 4),
            y: r.y + r.h - 50,
            w,
            h: 23,
        }
    }
    fn apply(&self) -> WindowRect {
        let r = self.preview;
        WindowRect {
            x: r.x + r.w - 86,
            y: r.y + r.h - 23,
            w: 86,
            h: 23,
        }
    }
    fn cancel(&self) -> WindowRect {
        let r = self.preview;
        WindowRect {
            x: r.x + r.w - 178,
            y: r.y + r.h - 23,
            w: 86,
            h: 23,
        }
    }
    fn auto(&self) -> WindowRect {
        WindowRect {
            x: self.body.x + 16,
            y: self.footer,
            w: 142,
            h: 23,
        }
    }
    fn swatch(&self, i: usize) -> WindowRect {
        let step = ((self.body.w - 266) / GLASS_PALETTES.len()).min(60);
        WindowRect {
            x: self.body.x + 167 + i * step,
            y: self.footer,
            w: step - 3,
            h: 23,
        }
    }
    fn dark(&self) -> WindowRect {
        WindowRect {
            x: self.body.x + self.body.w - 94,
            y: self.footer,
            w: 78,
            h: 23,
        }
    }
    fn hue_bar(&self) -> WindowRect {
        let w = self.body.w.saturating_sub(200).max(96);
        WindowRect {
            x: self.body.x + 16,
            y: self.footer + 30,
            w,
            h: 18,
        }
    }
    fn hex_box(&self) -> WindowRect {
        let hb = self.hue_bar();
        WindowRect {
            x: hb.x + hb.w + 10,
            y: self.footer + 28,
            w: 98,
            h: 22,
        }
    }
    fn hex_apply(&self) -> WindowRect {
        let hx = self.hex_box();
        WindowRect {
            x: hx.x + hx.w + 6,
            y: self.footer + 28,
            w: 44,
            h: 22,
        }
    }
    fn photo_prev(&self) -> WindowRect {
        WindowRect {
            x: self.grid.x,
            y: self.grid.y + self.grid.h + 3,
            w: 28,
            h: 18,
        }
    }
    fn photo_next(&self) -> WindowRect {
        WindowRect {
            x: self.grid.x + 76,
            y: self.grid.y + self.grid.h + 3,
            w: 28,
            h: 18,
        }
    }
}

impl Desktop {
    pub(super) fn gallery_button(&mut self, r: WindowRect, label: &str, selected: bool) {
        let hovered = r.contains(self.cursor_x, self.cursor_y);
        let fg = if self.is_aurora() {
            let pal = self.ui_palette();
            let pressed = hovered && self.aurora_control_pressed(r);
            let edge = if selected || hovered { pal.accent } else { pal.border };
            let fill = if pressed { crate::gui::gfx::lerp_rgb(pal.accent_soft, pal.accent, 65) }
                else if selected || hovered { pal.accent_soft } else { pal.surface };
            self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, edge, 255, 6);
            self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w.saturating_sub(2), r.h.saturating_sub(2), fill, 255, 5);
            pal.text
        } else {
            crate::gui::gfx::draw_yasmin_pill(
                self.back_buf, self.width, self.height, r.x, r.y, r.w, r.h,
                selected, hovered, self.dark_theme,
            );
            if self.dark_theme { (242, 229, 255) } else { (58, 34, 96) }
        };
        let px = self.scale_px(11).max(8);
        let tw = self.font.measure_width(label, px as u16).min(r.w.saturating_sub(8));
        self.draw_text_aa(
            r.x + (r.w.saturating_sub(tw)) / 2,
            r.y + r.h.saturating_sub(px) / 2,
            label,
            11,
            fg,
            r.w.saturating_sub(8),
        );
    }

    pub(super) fn wallpaper_swatch(&mut self, id: usize, r: WindowRect, mode: Placement) {
        if let Some(photo) = vista_photo(id) {
            let slot = &mut self.wallpaper_collection.thumbs[id - FIRST_VISTA];
            if slot.is_none() {
                *slot = qoi::decode_rgba(photo.thumb);
            }
        } else if id == 1 && self.wallpaper_collection.home.is_none() {
            self.wallpaper_collection.home = qoi::decode_rgba(include_bytes!(
                "../../../assets/theme/wallpaper_preview.qoi"
            ));
        }
        self.fill_rect(r.x, r.y, r.w, r.h, (16, 23, 35));
        if id == 0 {
            let pixel = if self.is_aurora() { super::aurora::aurora_wallpaper_pixel }
                else { crate::gui::gfx::vista_aurora_pixel };
            for y in 0..r.h.min(self.height.saturating_sub(r.y)) {
                let row = (r.y + y) * self.width + r.x;
                for x in 0..r.w.min(self.width.saturating_sub(r.x)) {
                    let (cr, cg, cb) = pixel(x, y, r.w, r.h);
                    self.back_buf[row + x] = super::pack_rgb24(cr, cg, cb);
                }
            }
            return;
        }
        let image = match id {
            1 => self.wallpaper_collection.home.as_ref(),
            FIRST_VISTA.. => self
                .wallpaper_collection
                .thumbs
                .get(id - FIRST_VISTA)
                .and_then(Option::as_ref),
            _ => None,
        };
        if let Some(image) = image {
            // The monitor preview uses the current desktop aspect ratio and scales
            // the source relative to the desktop for the native-size Center mode.
            let dw = self.width;
            let dh = self.height;
            let sw = if id == 1 { 1280 } else { image.width * 4 };
            let sh = if id == 1 { 800 } else { image.height * 4 };
            let [(left, top, cw, ch), (dx, dy, tw, th)] = mode.regions(sw, sh, dw, dh);
            let (pw, ph) = if dw * r.h > dh * r.w {
                (r.w, (r.w * dh / dw).max(1))
            } else {
                ((r.h * dw / dh).max(1), r.h)
            };
            let x0 = r.x + (r.w - pw) / 2;
            let y0 = r.y + (r.h - ph) / 2;
            for y in 0..ph.min(self.height.saturating_sub(y0)) {
                let yy = y * dh / ph;
                if yy < dy || yy >= dy + th {
                    continue;
                }
                let sy = (top + (yy - dy) * ch / th) * image.height / sh;
                for x in 0..pw.min(self.width.saturating_sub(x0)) {
                    let xx = x * dw / pw;
                    if xx < dx || xx >= dx + tw {
                        continue;
                    }
                    let sx = (left + (xx - dx) * cw / tw) * image.width / sw;
                    self.back_buf[(y0 + y) * self.width + x0 + x] =
                        image.pixels[sy * image.width + sx] & 0x00ff_ffff;
                }
            }
        } else if let Some(&(_, a, b)) = BUILTIN.get(id) {
            self.fill_vgrad(r.x, r.y, r.w, r.h, a, b);
        } else {
            // Custom backgrounds are already positioned in the desktop buffer.
            for y in 0..r.h.min(self.height.saturating_sub(r.y)) {
                for x in 0..r.w.min(self.width.saturating_sub(r.x)) {
                    self.back_buf[(r.y + y) * self.width + r.x + x] =
                        self.bg_buf[(y * self.height / r.h) * self.width + x * self.width / r.w];
                }
            }
        }
    }

    pub(super) fn capture_draft(&mut self) {
        if self.wallpaper_collection.draft_backup.is_none() {
            self.wallpaper_collection.draft_backup = Some((
                self.active_wallpaper,
                self.wallpaper_collection.placement,
                self.auto_glass,
                self.glass_tint,
                self.custom_glass_rgb,
                self.dark_theme,
                self.aero.transparency,
                self.aero.blur,
            ));
        }
    }

    pub(super) fn finish_wallpaper_draft(&mut self) {
        self.wallpaper_collection.selected = None;
        self.wallpaper_collection.draft_backup = None;
    }

    fn has_pending_draft(&self) -> bool {
        self.wallpaper_collection.selected.is_some()
            || self.wallpaper_collection.draft_backup.is_some()
    }

    fn draw_mini_desktop_preview(&mut self, r: WindowRect, id: usize, mode: Placement) {
        self.wallpaper_swatch(id, r, mode);
        if r.w < 84 || r.h < 66 {
            return;
        }
        // Mini Aero window inside the preview reflecting live tint, transparency, blur & dark theme
        let mw = (r.w * 64 / 100).clamp(64, r.w.saturating_sub(20));
        let mh = (r.h * 58 / 100).clamp(42, r.h.saturating_sub(24));
        let mx = r.x + (r.w - mw) / 2;
        let my = r.y + (r.h.saturating_sub(14 + mh)) / 2;
        let blur_px = self.aero.blur.min(4);
        if blur_px > 0 {
            self.blur_rect(mx, my, mw, mh, blur_px);
        }
        let (tint, light) = self.glass_tint_colors();
        let frame_a = (220u32.saturating_sub(self.aero.transparency * 120 / 100)).clamp(64, 232) as u8;
        self.fill_rect_alpha(mx, my, mw, mh, tint, frame_a);
        self.fill_rect_alpha(mx, my, mw, 1, light, 220);
        self.fill_rect_alpha(mx, my, 1, mh, light, 150);
        self.fill_rect_alpha(mx + mw - 1, my, 1, mh, (18, 12, 32), 180);
        self.fill_rect_alpha(mx, my + mh - 1, mw, 1, (18, 12, 32), 180);
        // Tiny titlebar buttons
        if mw > 50 {
            self.fill_rect_alpha(mx + mw - 18, my + 3, 14, 7, (192, 62, 74), 220);
        }
        self.draw_text_aa(mx + 6, my + 2, "Yasmin", 9, (250, 246, 255), mw.saturating_sub(28));
        // Inner reading surface
        let body_bg = if self.dark_theme { (28, 24, 42) } else { (248, 246, 254) };
        let body_fg = if self.dark_theme { (232, 220, 255) } else { (42, 30, 68) };
        if mh > 20 {
            self.fill_rect_alpha(mx + 4, my + 14, mw - 8, mh - 18, body_bg, 238);
            if mh > 34 {
                self.fill_rect_alpha(mx + 10, my + 22, mw.saturating_sub(24).min(56), 4, (132, 86, 232), 230);
                self.fill_rect_alpha(mx + 10, my + 30, mw.saturating_sub(28).min(82), 3, body_fg, 130);
            }
        }
        // Mini taskbar with purple Start orb
        let tb_h = 13usize.min(r.h / 5).max(8);
        let tb_y = r.y + r.h - tb_h;
        self.fill_rect_alpha(r.x, tb_y, r.w, tb_h, (18, 14, 30), frame_a.max(150));
        self.fill_rect_alpha(r.x, tb_y, r.w, 1, (196, 162, 255), 185);
        self.fill_rect_alpha(r.x + 4, tb_y + 2, tb_h.saturating_sub(4).max(4), tb_h.saturating_sub(4).max(4), (156, 98, 255), 245);
    }

    pub(super) fn personalize_gallery_bounds(&self) -> Option<(WindowRect, bool)> {
        let window = self.rects[super::WindowId::Personalize.index()];
        let top = self.window_top_chrome_h(super::WindowId::Personalize);
        let (w, h) = (window.w.saturating_sub(16), window.h.saturating_sub(top + 8));
        if w < 388 || h < 318 {
            return None;
        }
        let layout = AppearanceLayout::new(window.x + 8, window.y + top, w, h);
        Some((layout.content(), layout.rail != 0))
    }

    pub(super) fn draw_personalize_content(&mut self, x: usize, y: usize, w: usize, h: usize) {
        if w < 388 || h < 318 {
            self.draw_text_aa(
                x + 12,
                y + 12,
                "Amplie a janela para abrir a galeria.",
                12,
                TITLE,
                w.saturating_sub(24),
            );
            return;
        }
        let aurora = self.is_aurora();
        let pal = self.ui_palette();
        let accent = if aurora { pal.accent } else { (124, 78, 224) };
        if aurora {
            self.fill_rect(x, y, w, h, pal.window_bg);
            self.fill_rect(x, y, w, 28, pal.surface);
            self.fill_rect(x, y + 27, w, 1, pal.border);
            self.draw_text_bold(x + 16, y + 6, "Personalizar o Aurora", 13, pal.text, w - 32);
        } else {
            self.fill_vgrad(x, y, w, 28, (110, 68, 162), (47, 28, 78));
            self.fill_rect_alpha(x, y, w, 1, (233, 204, 255), 185);
            self.draw_text_shadow_bold(x + 16, y + 6, "Personalizar o Yasmin OS", 13, (252, 246, 255), w - 32);
        }
        let layout = AppearanceLayout::new(x, y, w, h);
        if layout.rail != 0 {
            let (top, bottom, edge, ink) = if aurora {
                (pal.surface, pal.surface, pal.border, pal.text)
            } else if self.dark_theme {
                ((49, 37, 73), (30, 25, 47), (91, 66, 128), (235, 214, 255))
            } else {
                ((241, 231, 252), (224, 211, 242), (186, 164, 214), (79, 44, 131))
            };
            self.fill_vgrad(x, y + 28, layout.rail, h - 28, top, bottom);
            self.fill_rect(x + layout.rail - 1, y + 28, 1, h - 28, edge);
            self.draw_text_bold(x + 12, y + 36, "Aparência", 12, ink, layout.rail - 24);
        }
        for (i, &(page, label)) in TABS.iter().enumerate() {
            self.gallery_button(layout.link(i), label, self.visual.page == page);
        }
        let bounds = layout.content();
        let WindowRect { x, y, w, h } = bounds;
        let mut p = Panel::new(x, y, w, h, self.is_aurora());
        match self.visual.page {
            AppearancePage::Themes => {
                self.draw_theme_gallery(bounds, layout.rail != 0);
                return;
            }
            AppearancePage::Options => {
                self.draw_visual_settings(x, y, w);
                return;
            }
            AppearancePage::Glass => {
                p.glass_layout();
                if layout.rail != 0 {
                    self.draw_text_bold(x + 16, y + 35, "Cor e transparência", 14, pal.text, w - 32);
                }
                let prev = WindowRect { h: 68, ..p.preview };
                self.fill_rect(prev.x - 1, prev.y - 1, prev.w + 2, prev.h + 2, accent);
                let id = self.wallpaper_collection.selected.unwrap_or(self.active_wallpaper);
                self.draw_mini_desktop_preview(prev, id, self.wallpaper_collection.pending);
                self.draw_draft_actions(&p);
                self.draw_personalize_glass(&p);
                return;
            }
            _ => {}
        }
        let vista = self.visual.page == AppearancePage::Photos;
        let selected = self
            .wallpaper_collection
            .selected
            .unwrap_or(self.active_wallpaper);
        let mode = self.wallpaper_collection.pending;
        let page_start = if vista { self.wallpaper_collection.photo_page.min(PHOTOS.len().saturating_sub(1) / 9) * 9 } else { 0 };
        let count = if vista { PHOTOS.len().saturating_sub(page_start).min(9) } else { BUILTIN.len() };
        for i in 0..count {
            let r = p.card(i);
            let idx = page_start + i;
            let id = idx + if vista { FIRST_VISTA } else { 0 };
            let title = if aurora && id == 0 { "Aurora" } else if vista { PHOTOS[idx].title } else { BUILTIN[idx].0 };
            let is_active = self.active_wallpaper == id;
            let is_sel = selected == id;
            let (border, bg) = if aurora {
                let hovered = r.contains(self.cursor_x, self.cursor_y);
                (if is_sel || hovered { pal.accent } else { pal.border },
                 if is_sel { pal.accent_soft } else { pal.surface })
            } else if is_sel {
                ((131, 71, 217), (231, 214, 255))
            } else if is_active {
                ((151, 111, 213), (242, 233, 255))
            } else {
                ((186, 206, 222), (249, 252, 255))
            };
            self.fill_rect(r.x, r.y, r.w, r.h, border);
            self.fill_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, bg);
            self.wallpaper_swatch(
                id,
                WindowRect {
                    x: r.x + 3,
                    y: r.y + 3,
                    w: r.w - 6,
                    h: r.h - 19,
                },
                Placement::Fill,
            );
            if is_active {
                self.fill_rect_alpha(r.x + 5, r.y + 5, 42, 14, (16, 108, 162), 228);
                self.draw_text_bold(r.x + 8, r.y + 6, "EM USO", 9, (255, 255, 255), 38);
            }
            self.draw_text_aa(r.x + 4, r.y + r.h - 14, title, 10, if aurora { pal.text } else { TITLE }, r.w - 8);
        }
        if vista {
            let pages = PHOTOS.len().div_ceil(9);
            let cur = self.wallpaper_collection.photo_page.min(pages - 1);
            self.gallery_button(p.photo_prev(), "<", false);
            let lbl = alloc::format!("{}/{}", cur + 1, pages);
            let fg = if aurora { pal.text } else if self.dark_theme { (232, 218, 255) } else { TITLE };
            self.draw_text_bold(p.grid.x + 40, p.grid.y + p.grid.h + 6, &lbl, 11, fg, 36);
            self.gallery_button(p.photo_next(), ">", false);
        }
        let r = p.preview;
        let title = vista_photo(selected)
            .map(|p| p.title)
            .or_else(|| BUILTIN.get(selected).map(|p| p.0))
            .unwrap_or("Imagem personalizada");
        let title = if aurora && selected == 0 { "Aurora" } else { title };
        let preview_ink = if aurora { pal.text } else if self.dark_theme { (235, 220, 255) } else { TITLE };
        self.draw_text_bold(r.x, r.y, title, 14, preview_ink, r.w);
        self.fill_rect(r.x, r.y + 23, r.w, r.h - 77, accent);
        self.draw_mini_desktop_preview(
            WindowRect {
                x: r.x + 2,
                y: r.y + 25,
                w: r.w - 4,
                h: r.h - 81,
            },
            selected,
            mode,
        );
        if selected == 1 || vista_photo(selected).is_some() {
            for (i, (m, label)) in MODES.iter().enumerate() {
                self.gallery_button(p.mode(i), label, *m == mode);
            }
        }
        self.draw_draft_actions(&p);
        if p.inline_glass() {
            self.draw_personalize_glass(&p);
        }
    }

    fn draw_draft_actions(&mut self, p: &Panel) {
        let changed = self.has_pending_draft();
        if changed {
            self.gallery_button(p.cancel(), "Cancelar", false);
        }
        self.gallery_button(
            p.apply(),
            if changed { "Aplicar" } else { "Em uso" },
            changed,
        );
    }

    fn draw_personalize_glass(&mut self, p: &Panel) {
        let WindowRect { x, w, .. } = p.body;
        let pal = self.ui_palette();
        let accent = if self.is_aurora() { pal.accent } else { (124, 78, 224) };
        self.fill_rect(x + 16, p.footer - 6, w - 32, 1, pal.border);
        self.gallery_button(p.auto(), "Cor Aero automática", self.auto_glass);
        for (i, (_, color, _)) in GLASS_PALETTES.iter().enumerate() {
            let r = p.swatch(i);
            let active = !self.auto_glass && self.custom_glass_rgb.is_none() && self.glass_tint == i;
            self.fill_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                if active { accent } else { pal.border },
            );
            self.fill_vgrad(
                r.x + 2,
                r.y + 2,
                r.w - 4,
                r.h - 4,
                crate::gui::gfx::lerp_rgb(*color, (252, 254, 255), 100),
                *color,
            );
        }
        self.gallery_button(p.dark(), "Modo escuro", self.dark_theme);

        // Micro rainbow hue picker bar
        let hb = p.hue_bar();
        self.fill_rect(hb.x.saturating_sub(1), hb.y.saturating_sub(1), hb.w + 2, hb.h + 2, accent);
        for col in 0..hb.w {
            let c = hue_to_rgb(col, hb.w);
            self.fill_rect(hb.x + col, hb.y, 1, hb.h, c);
        }
        // Highlight current custom color swatch + hex input box
        let hx = p.hex_box();
        let border = if self.hex_error {
            (196, 52, 68)
        } else if self.hex_editing {
            accent
        } else {
            pal.border
        };
        let (bg, fg) = (pal.surface, pal.text);
        self.fill_rect(hx.x, hx.y, hx.w, hx.h, border);
        self.fill_rect(hx.x + 1, hx.y + 1, hx.w - 2, hx.h - 2, bg);
        let (cr, cg, cb) = self.glass_tint_colors().0;
        self.fill_rect(hx.x + 4, hx.y + 4, 14, 14, (cr, cg, cb));
        let shown = if self.hex_editing {
            alloc::format!("{}|", self.hex_input)
        } else {
            self.hex_input.clone()
        };
        self.draw_text_bold(hx.x + 22, hx.y + 5, &shown, 11, fg, hx.w - 26);
        self.gallery_button(p.hex_apply(), "OK", self.hex_editing);

        self.draw_glass_controls(x, p.footer + 64, w);
    }

    pub(super) fn personalize_hex_key(&mut self, key: crate::drivers::keyboard::KeyEvent, sh: &Shell) -> bool {
        if !self.hex_editing {
            return false;
        }
        use crate::drivers::keyboard::KeyEvent;
        match key {
            KeyEvent::Char(c) if c.is_ascii_hexdigit() || c == '#' => {
                if self.hex_input.len() < 7 {
                    self.hex_input.push(c.to_ascii_uppercase());
                    self.hex_error = false;
                }
            }
            KeyEvent::Backspace => {
                self.hex_input.pop();
                self.hex_error = false;
            }
            KeyEvent::Escape => {
                self.hex_editing = false;
                self.hex_error = false;
            }
            KeyEvent::Enter => {
                let raw = self.hex_input.clone();
                if let Some(rgb) = parse_hex_rgb(&raw) {
                    self.capture_draft();
                    self.set_custom_glass_rgb(rgb);
                    self.hex_editing = false;
                } else {
                    self.hex_error = true;
                }
            }
            _ => return true,
        }
        self.redraw_all(sh);
        true
    }

    pub(super) fn click_wallpaper_panel(
        &mut self,
        mx: usize,
        my: usize,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        sh: &Shell,
    ) {
        if w < 388 || h < 318 {
            return;
        }
        let layout = AppearanceLayout::new(x, y, w, h);
        for (i, &(page, _)) in TABS.iter().enumerate() {
            if layout.link(i).contains(mx, my) {
                self.hex_editing = false;
                self.hex_error = false;
                self.visual.page = page;
                self.redraw_all(sh);
                return;
            }
        }
        if mx < x + layout.rail {
            return;
        }
        let bounds = layout.content();
        let WindowRect { x, y, w, h } = bounds;
        let mut p = Panel::new(x, y, w, h, self.is_aurora());
        match self.visual.page {
            AppearancePage::Themes => {
                self.click_theme_gallery(bounds, layout.rail != 0, mx, my, sh);
                return;
            }
            AppearancePage::Options => {
                self.click_visual_settings(x, y, w, mx, my, sh);
                return;
            }
            AppearancePage::Glass => {
                p.glass_layout();
                if !self.click_draft_actions(&p, mx, my, sh) {
                    self.click_personalize_glass(&p, mx, my, sh);
                }
                return;
            }
            _ => {}
        }
        let vista = self.visual.page == AppearancePage::Photos;
        if vista {
            let pages = PHOTOS.len().div_ceil(9);
            if p.photo_prev().contains(mx, my) {
                self.wallpaper_collection.photo_page = self.wallpaper_collection.photo_page.saturating_sub(1);
                self.redraw_all(sh);
                return;
            }
            if p.photo_next().contains(mx, my) {
                self.wallpaper_collection.photo_page = (self.wallpaper_collection.photo_page + 1).min(pages - 1);
                self.redraw_all(sh);
                return;
            }
        }
        let page_start = if vista { self.wallpaper_collection.photo_page.min(PHOTOS.len().saturating_sub(1) / 9) * 9 } else { 0 };
        let count = if vista { PHOTOS.len().saturating_sub(page_start).min(9) } else { BUILTIN.len() };
        for i in 0..count {
            if p.card(i).contains(mx, my) {
                self.capture_draft();
                self.wallpaper_collection.selected = Some(page_start + i + if vista { FIRST_VISTA } else { 0 });
                self.redraw_all(sh);
                return;
            }
        }
        for (i, (mode, _)) in MODES.iter().enumerate() {
            if p.mode(i).contains(mx, my) {
                if let Some(id) = self
                    .wallpaper_collection
                    .selected
                    .or(Some(self.active_wallpaper))
                    .filter(|&id| id == 1 || vista_photo(id).is_some())
                {
                    self.capture_draft();
                    self.wallpaper_collection.pending = *mode;
                    self.wallpaper_collection.selected = Some(id);
                }
                self.redraw_all(sh);
                return;
            }
        }
        if !self.click_draft_actions(&p, mx, my, sh) && p.inline_glass() {
            self.click_personalize_glass(&p, mx, my, sh);
        }
    }

    fn click_draft_actions(&mut self, p: &Panel, mx: usize, my: usize, sh: &Shell) -> bool {
        if self.has_pending_draft() && p.cancel().contains(mx, my) {
            if let Some((wp, mode, auto, tint, custom, dark, trans, blur)) =
                self.wallpaper_collection.draft_backup.take()
            {
                self.active_wallpaper = wp;
                self.wallpaper_collection.placement = mode;
                self.wallpaper_collection.pending = mode;
                self.auto_glass = auto;
                self.glass_tint = tint;
                self.custom_glass_rgb = custom;
                self.dark_theme = dark;
                self.notepad.dark_mode = dark;
                self.aero.transparency = trans;
                self.aero.blur = blur;
                let (r, g, b) = custom.unwrap_or(GLASS_PALETTES[tint].1);
                self.hex_input = alloc::format!("#{:02X}{:02X}{:02X}", r, g, b);
                self.save_theme_to_disk();
            }
            self.hex_editing = false;
            self.hex_error = false;
            self.wallpaper_collection.selected = None;
            self.redraw_all(sh);
            return true;
        }
        if p.apply().contains(mx, my) {
            self.hex_editing = false;
            self.hex_error = false;
            if let Some(id) = self.wallpaper_collection.selected {
                self.apply_wallpaper_preset(id, sh);
                return true;
            }
            if self.wallpaper_collection.draft_backup.take().is_some() {
                self.save_theme_to_disk();
                self.redraw_all(sh);
            }
            return true;
        }
        false
    }

    fn click_personalize_glass(&mut self, p: &Panel, mx: usize, my: usize, sh: &Shell) {
        let WindowRect { x, w, .. } = p.body;
        if self.glass_click(mx, my, x, p.footer + 64, w, sh) {
            return;
        }
        let hb = p.hue_bar();
        if hb.contains(mx, my) {
            self.capture_draft();
            let rgb = hue_to_rgb(mx.saturating_sub(hb.x), hb.w);
            self.set_custom_glass_rgb(rgb);
            self.hex_editing = false;
            self.redraw_all(sh);
            return;
        }
        if p.hex_box().contains(mx, my) {
            self.hex_editing = true;
            self.hex_error = false;
            self.redraw_all(sh);
            return;
        }
        if p.hex_apply().contains(mx, my) {
            let raw = self.hex_input.clone();
            if let Some(rgb) = parse_hex_rgb(&raw) {
                self.capture_draft();
                self.set_custom_glass_rgb(rgb);
                self.hex_editing = false;
            } else {
                self.hex_error = true;
            }
            self.redraw_all(sh);
            return;
        }
        self.hex_editing = false;
        if p.auto().contains(mx, my) {
            self.capture_draft();
            self.auto_glass = !self.auto_glass;
            self.save_theme_to_disk();
        } else if p.dark().contains(mx, my) {
            self.capture_draft();
            self.dark_theme = !self.dark_theme;
            self.notepad.dark_mode = self.dark_theme;
            self.save_theme_to_disk();
        } else if let Some(i) = (0..GLASS_PALETTES.len()).find(|&i| p.swatch(i).contains(mx, my)) {
            self.capture_draft();
            self.set_glass_tint(i);
        }
        self.redraw_all(sh);
    }
}
