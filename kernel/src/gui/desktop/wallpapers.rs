//! Built-in wallpaper collections and the shared Personalize layout.
use super::{Desktop, WindowRect, extras::GLASS_PALETTES};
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
    fn tab(&self, i: usize) -> WindowRect {
        WindowRect {
            x: self.body.x + 16 + i * 108,
            y: self.body.y + 39,
            w: 104,
            h: 26,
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
        if selected || hovered {
            crate::gui::gfx::draw_vista_selection_pill(
                self.back_buf,
                self.width,
                self.height,
                r.x,
                r.y,
                r.w,
                r.h,
                selected,
            );
        } else {
            let (bd, top, bot) = if self.dark_theme {
                ((64, 92, 118), (34, 48, 62), (24, 36, 48))
            } else {
                ((156, 182, 206), (250, 253, 255), (224, 236, 248))
            };
            self.fill_rect(r.x, r.y, r.w, r.h, bd);
            self.fill_vgrad(r.x + 1, r.y + 1, r.w.saturating_sub(2), r.h.saturating_sub(2), top, bot);
        }
        let fg = if self.dark_theme {
            if selected { (246, 252, 255) } else { (214, 232, 248) }
        } else if selected {
            (12, 54, 98)
        } else {
            TITLE
        };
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

    fn wallpaper_swatch(&mut self, id: usize, r: WindowRect, mode: Placement) {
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
        self.draw_vista_command_bar(x, y, w, "Personalizar • Papéis de parede e vidro Aero");
        let p = Panel::new(x, y, w, h);
        let vista = self.wallpaper_collection.vista;
        for (i, label) in ["Vista Clássico", "Vista Beta (7)", "Temas e opções"].iter().enumerate() {
            self.gallery_button(p.tab(i),label,if i==2{self.visual.themes_open}else{!self.visual.themes_open && vista==(i==1)});
        }
        if self.visual.themes_open { self.draw_visual_settings(x,y,w);return; }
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
                ((36, 134, 206), (218, 239, 254))
            } else if is_active {
                ((74, 152, 204), (234, 245, 253))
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
        self.draw_text_bold(r.x, r.y, title, 14, TITLE, r.w);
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
        let p = Panel::new(x, y, w, h);
        for i in 0..3 {
            if p.tab(i).contains(mx, my) {
                self.visual.themes_open=i==2;
                if i<2{self.wallpaper_collection.vista = i == 1;}
                self.redraw_all(sh);
                return;
            }
        }
        if self.visual.themes_open {self.click_visual_settings(x,y,w,mx,my,sh);return;}
        let vista = self.wallpaper_collection.vista;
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
