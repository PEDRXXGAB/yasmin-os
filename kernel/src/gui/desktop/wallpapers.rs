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
const PHOTOS: [Photo; 7] = [
    photo!("35", "Floresta Gelada"),
    photo!("32", "Cânion ao Pôr do Sol"),
    photo!("20", "Bosque à Janela"),
    photo!("16", "Lago da Montanha"),
    photo!("13", "Flor Dourada"),
    photo!("15", "Estrada nas Colinas"),
    photo!("3", "Vidros Coloridos"),
];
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
    fn new(x: usize, y: usize, w: usize, h: usize) -> Self {
        let grid_w = (w * 45 / 100).max(156);
        let footer = y + h - 124;
        let column_y = y + 76;
        let column_h = footer - column_y - 10;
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
            x: r.x + r.w - 92,
            y: r.y + r.h - 23,
            w: 92,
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
}

impl Desktop {
    pub(super) fn gallery_button(&mut self, r: WindowRect, label: &str, selected: bool) {
        let hovered = r.contains(self.cursor_x, self.cursor_y);
        crate::gui::gfx::draw_yasmin_pill(
            self.back_buf, self.width, self.height, r.x, r.y, r.w, r.h,
            selected, hovered, self.dark_theme,
        );
        let fg = if self.dark_theme { (242, 229, 255) } else { (58, 34, 96) };
        let tw = self.font.measure_width(label, 11).min(r.w.saturating_sub(8));
        self.draw_text_aa(
            r.x + (r.w.saturating_sub(tw)) / 2,
            r.y + (r.h.saturating_sub(12)) / 2,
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
            for y in 0..r.h.min(self.height.saturating_sub(r.y)) {
                let row = (r.y + y) * self.width + r.x;
                for x in 0..r.w.min(self.width.saturating_sub(r.x)) {
                    let (cr, cg, cb) = crate::gui::gfx::vista_aurora_pixel(x, y, r.w, r.h);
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

    pub(super) fn personalize_gallery_bounds(&self) -> Option<(WindowRect, bool)> {
        let window = self.rects[super::WindowId::Personalize.index()];
        let top = Self::window_top_chrome_h(super::WindowId::Personalize);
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
        self.fill_vgrad(x, y, w, 28, (110, 68, 162), (47, 28, 78));
        self.fill_rect_alpha(x, y, w, 1, (233, 204, 255), 185);
        self.draw_text_shadow_bold(x + 16, y + 6, "Personalizar o Yasmin OS", 13, (252, 246, 255), w - 32);
        let layout = AppearanceLayout::new(x, y, w, h);
        if layout.rail != 0 {
            let (top, bottom, edge, ink) = if self.dark_theme {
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
        let mut p = Panel::new(x, y, w, h);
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
                let ink = if self.dark_theme { (230, 212, 255) } else { (83, 42, 150) };
                self.draw_text_bold(x + 16, y + 81, "Cor e transparência do vidro Aero", 14, ink, w - 32);
                p.footer = y + 114;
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
        let count = if vista { PHOTOS.len() } else { BUILTIN.len() };
        for i in 0..count {
            let r = p.card(i);
            let id = i + if vista { FIRST_VISTA } else { 0 };
            let title = if vista { PHOTOS[i].title } else { BUILTIN[i].0 };
            let is_active = self.active_wallpaper == id;
            let is_sel = selected == id;
            let (border, bg) = if is_sel {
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
            self.draw_text_aa(r.x + 4, r.y + r.h - 14, title, 10, TITLE, r.w - 8);
        }
        let r = p.preview;
        let title = vista_photo(selected)
            .map(|p| p.title)
            .or_else(|| BUILTIN.get(selected).map(|p| p.0))
            .unwrap_or("Imagem personalizada");
        let preview_ink = if self.dark_theme { (235, 220, 255) } else { TITLE };
        self.draw_text_bold(r.x, r.y, title, 14, preview_ink, r.w);
        self.fill_rect(r.x, r.y + 23, r.w, r.h - 77, (44, 118, 174));
        self.wallpaper_swatch(
            selected,
            WindowRect {
                x: r.x + 2,
                y: r.y + 25,
                w: r.w - 4,
                h: r.h - 81,
            },
            mode,
        );
        if selected == 1 || vista_photo(selected).is_some() {
            for (i, (m, label)) in MODES.iter().enumerate() {
                self.gallery_button(p.mode(i), label, *m == mode);
            }
        }
        let changed = self.wallpaper_collection.selected.is_some();
        self.gallery_button(
            p.apply(),
            if changed { "Aplicar" } else { "Em uso" },
            changed,
        );
        self.draw_personalize_glass(&p);
    }

    fn draw_personalize_glass(&mut self, p: &Panel) {
        let WindowRect { x, w, .. } = p.body;
        self.fill_rect(x + 16, p.footer - 6, w - 32, 1, (186, 206, 222));
        self.gallery_button(p.auto(), "Cor Aero automática", self.auto_glass);
        for (i, (_, color, _)) in GLASS_PALETTES.iter().enumerate() {
            let r = p.swatch(i);
            let active = !self.auto_glass && self.glass_tint == i;
            self.fill_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                if active {
                    (28, 106, 168)
                } else {
                    (171, 191, 208)
                },
            );
            self.fill_vgrad(
                r.x + 2,
                r.y + 2,
                r.w - 4,
                r.h - 4,
                crate::gui::gfx::lerp_rgb(*color, (252, 254, 255), 112),
                *color,
            );
        }
        self.gallery_button(p.dark(), "Modo escuro", self.dark_theme);
        self.draw_glass_controls(x, p.footer + 36, w);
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
        let mut p = Panel::new(x, y, w, h);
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
                p.footer = y + 114;
                self.click_personalize_glass(&p, mx, my, sh);
                return;
            }
            _ => {}
        }
        let vista = self.visual.page == AppearancePage::Photos;
        for i in 0..if vista { PHOTOS.len() } else { BUILTIN.len() } {
            if p.card(i).contains(mx, my) {
                self.wallpaper_collection.selected = Some(i + if vista { FIRST_VISTA } else { 0 });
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
                    self.wallpaper_collection.pending = *mode;
                    self.wallpaper_collection.selected = Some(id);
                }
                self.redraw_all(sh);
                return;
            }
        }
        if p.apply().contains(mx, my) {
            if let Some(id) = self.wallpaper_collection.selected {
                self.apply_wallpaper_preset(id, sh);
            }
            return;
        }
        self.click_personalize_glass(&p, mx, my, sh);
    }

    fn click_personalize_glass(&mut self, p: &Panel, mx: usize, my: usize, sh: &Shell) {
        let WindowRect { x, w, .. } = p.body;
        if self.glass_click(mx, my, x, p.footer + 36, w, sh) {
            return;
        }
        if p.auto().contains(mx, my) {
            self.auto_glass = !self.auto_glass;
            self.save_theme_to_disk();
        } else if p.dark().contains(mx, my) {
            self.dark_theme = !self.dark_theme;
            self.notepad.dark_mode = self.dark_theme;
            self.save_theme_to_disk();
        } else if let Some(i) = (0..GLASS_PALETTES.len()).find(|&i| p.swatch(i).contains(mx, my)) {
            self.set_glass_tint(i);
        }
        self.redraw_all(sh);
    }
}
