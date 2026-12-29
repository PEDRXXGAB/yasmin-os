//! Profile-level appearance options, saved themes and workspace switching.
use super::{Desktop, ScreenMode, WindowId, WindowRect, extras::GLASS_PALETTES};
use crate::{
    arch::idt,
    drivers::mouse::MouseSnapshot,
    gui::{gfx, qoi::{self, Placement}},
    shell::Shell,
};
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;

const INTERVALS: [u64; 4] = [0, 30, 60, 300];


#[derive(Clone, PartialEq, Eq)]
struct Theme {
    wallpaper: usize,
    custom: Option<String>,
    placement: Placement,
    tint: usize,
    auto: bool,
    transparency: u32,
    blur: usize,
    sounds: u8,
    dark: bool,
    contrast: bool,
}
struct Preset {
    name: &'static str,
    theme: Theme,
    layers: Option<[usize; 2]>,
}

const fn aero(name: &'static str, wallpaper: usize, tint: usize, layers: [usize; 2]) -> Preset {
    Preset {
        name,
        theme: Theme {
            wallpaper, tint, custom: None, placement: Placement::Fill, auto: false,
            transparency: 94, blur: 5, sounds: 0, dark: false, contrast: false,
        },
        layers: Some(layers),
    }
}

const fn basic(name: &'static str, wallpaper: usize, tint: usize, dark: bool, contrast: bool) -> Preset {
    Preset {
        name,
        theme: Theme {
            wallpaper, tint, custom: None, placement: Placement::Fill, auto: false,
            transparency: 0, blur: 0, sounds: 0, dark, contrast,
        },
        layers: None,
    }
}

static AERO: [Preset; 7] = [
    Preset {
        name: "Aurora Yasmin",
        theme: Theme {
            wallpaper: 0, tint: 1, custom: None, placement: Placement::Fill, auto: true,
            transparency: 100, blur: 5, sounds: 0, dark: false, contrast: false,
        },
        layers: Some([14, 11]),
    },
    Preset {
        name: "Vista Azul",
        theme: Theme {
            wallpaper: 8, tint: 0, custom: None, placement: Placement::Fill, auto: false,
            transparency: 94, blur: 5, sounds: 1, dark: false, contrast: false,
        },
        layers: Some([11, 10]),
    },
    Preset {
        name: "Noite Grafite",
        theme: Theme {
            wallpaper: 7, tint: 4, custom: None, placement: Placement::Fill, auto: false,
            transparency: 80, blur: 7, sounds: 2, dark: true, contrast: false,
        },
        layers: Some([14, 9]),
    },
    aero("Bosque", 10, 3, [12, 13]),
    aero("Cânion", 9, 5, [13, 12]),
    aero("Lago", 11, 2, [8, 10]),
    aero("Prisma", 14, 1, [9, 12]),
];

static BASIC: [Preset; 4] = [
    basic("Ametista básico", 1, 2, false, false),
    basic("Azul básico", 4, 0, false, false),
    basic("Contraste escuro", 7, 2, true, true),
    basic("Contraste claro", 4, 4, false, true),
];

const FIRST_AERO_ROW: usize = 4;
const GALLERY_ROWS: usize = 4;

fn gallery_presets(row: usize) -> &'static [Preset] {
    match row {
        1 => &AERO[..FIRST_AERO_ROW],
        2 => &AERO[FIRST_AERO_ROW..],
        3 => &BASIC,
        _ => &[],
    }
}

#[derive(Clone, Copy)]
struct Switch {
    started: u64,
    slide: Option<bool>,
    duration: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum AppearancePage {
    #[default]
    Themes,
    Wallpapers,
    Photos,
    Glass,
    Options,
}

pub(super) struct Visual {
    pub(super) page: AppearancePage,
    gallery_row: usize,
    gallery_grab: Option<usize>,
    pub(super) icon_size: u8,
    pub(super) hide_icons: bool,
    pub(super) grid: bool,
    pub(super) reduce_motion: bool,
    pub(super) contrast: bool,
    pub(super) text: u8,
    pub(super) sounds: u8,
    pub(super) overview: bool,
    interval: u8,
    slide_vista: bool,
    next_slide: u64,
    slots: [Option<Theme>; 3],
    transition: Option<Switch>,
    previous: Vec<u32>,
}
impl Visual {
    pub(super) fn is_transitioning(&self) -> bool {
        self.transition.is_some()
    }
}

impl Default for Visual {
    fn default() -> Self {
        Self {
            page: AppearancePage::Themes,
            gallery_row: 0,
            gallery_grab: None,
            icon_size: 1,
            hide_icons: false,
            grid: false,
            reduce_motion: false,
            contrast: false,
            text: 0,
            sounds: 0,
            overview: false,
            interval: 0,
            slide_vista: true,
            next_slide: 0,
            slots: [const { None }; 3],
            transition: None,
            previous: Vec::new(),
        }
    }
}

impl Visual {
    pub(super) fn save(&self, cfg: &mut String) {
        let _ = writeln!(
            cfg,
            "ICONS={}, {}, {}\nA11Y={}, {}, {}\nSOUNDS={}\nSLIDES={}, {}",
            self.icon_size,
            u8::from(self.hide_icons),
            u8::from(self.grid),
            self.text,
            u8::from(self.contrast),
            u8::from(self.reduce_motion),
            self.sounds,
            self.interval,
            u8::from(self.slide_vista)
        );
        for (i, theme) in self.slots.iter().enumerate() {
            if let Some(t) = theme {
                let _ = writeln!(
                    cfg,
                    "THEME{}={},{},{},{},{},{},{},{},{}",
                    i,
                    t.wallpaper,
                    t.placement.key(),
                    t.tint,
                    u8::from(t.auto),
                    t.transparency,
                    t.blur,
                    t.sounds,
                    u8::from(t.dark) | (u8::from(t.contrast) << 1),
                    t.custom.as_deref().unwrap_or_default()
                );
            }
        }
    }

    pub(super) fn load(&mut self, key: &str, value: &str) {
        let mut parts = value.splitn(9, ',').map(str::trim);
        let mut num = || {
            parts
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0)
        };
        match key {
            "ICONS" => {
                self.icon_size = num().min(2) as u8;
                self.hide_icons = num() != 0;
                self.grid = num() != 0;
            }
            "A11Y" => {
                self.text = num().min(2) as u8;
                self.contrast = num() != 0;
                self.reduce_motion = num() != 0;
            }
            "SOUNDS" => self.sounds = num().min(2) as u8,
            "SLIDES" => {
                self.interval = num().min(3) as u8;
                self.slide_vista = num() != 0;
            }
            _ => {
                let Some(i) = key
                    .strip_prefix("THEME")
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|&i| i < 3)
                else {
                    return;
                };
                let id = num();
                if id >= 8 && id != 99 && super::wallpapers::vista_photo(id).is_none() {
                    return;
                }
                let placement = Placement::parse(parts.next().unwrap_or_default());
                let mut n = || {
                    parts
                        .next()
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0)
                };
                let tint = n().min(GLASS_PALETTES.len() - 1);
                let auto = n() != 0;
                let transparency = n().min(100) as u32;
                let blur = n().min(10);
                let sounds = n().min(2) as u8;
                // Older slots store only 0 or 1 for dark mode. The second bit stores contrast.
                let flags = n();
                self.slots[i] = Some(Theme {
                    wallpaper: id,
                    placement,
                    tint, auto, transparency, blur, sounds,
                    dark: flags & 1 != 0,
                    contrast: flags & 2 != 0,
                    custom: parts.next().filter(|s| !s.is_empty()).map(String::from),
                });
            }
        }
    }
}

struct Settings {
    x: usize,
    y: usize,
    w: usize,
}
impl Settings {
    fn option(&self, i: usize) -> WindowRect {
        let w = (self.w - 42) / 2;
        WindowRect {
            x: self.x + 15 + i % 2 * (w + 12),
            y: self.y + 111 + i / 2 * 34,
            w,
            h: 27,
        }
    }
}

struct ThemeGallery {
    bounds: WindowRect,
    top: usize,
}

impl ThemeGallery {
    fn new(bounds: WindowRect, sidebar: bool) -> Self {
        Self { bounds, top: if sidebar { 75 } else { 98 } }
    }

    fn visible_rows(&self) -> usize {
        ((self.frame().h + 18) / 105).clamp(2, GALLERY_ROWS)
    }

    fn max_row(&self) -> usize {
        GALLERY_ROWS - self.visible_rows()
    }

    fn row_top(&self, visible_row: usize) -> usize {
        let frame = self.frame();
        frame.y + 5 + visible_row * ((frame.h - 10) / self.visible_rows())
    }

    fn card(&self, i: usize, visible_row: usize) -> WindowRect {
        let frame = self.frame();
        let step = ((frame.w - 30) / 4).min(126);
        let height = ((frame.h - 10) / self.visible_rows() - 18).min(113);
        WindowRect {
            x: frame.x + 8 + i * step,
            y: self.row_top(visible_row) + 16,
            w: step - 6,
            h: height,
        }
    }

    fn frame(&self) -> WindowRect {
        let WindowRect { x, y, w, .. } = self.bounds;
        let bottom = self.shortcut(0).y - 9;
        let top = y + self.top - 18;
        WindowRect { x: x + 15, y: top, w: w - 30, h: bottom - top }
    }

    fn save(&self, i: usize, occupied: bool) -> WindowRect {
        let card = self.card(i + 1, 0);
        if occupied {
            WindowRect { x: card.x + card.w - 48, y: card.y + 3, w: 44, h: 18 }
        } else {
            WindowRect { x: card.x + 4, y: card.y + (card.h - 23) / 2, w: card.w - 8, h: 23 }
        }
    }

    fn scroll_track(&self) -> WindowRect {
        let frame = self.frame();
        WindowRect { x: frame.x + frame.w - 15, y: frame.y + 4, w: 11, h: frame.h - 8 }
    }

    fn scroll_thumb(&self, scroll: usize) -> WindowRect {
        let track = self.scroll_track();
        let h = track.h * self.visible_rows() / GALLERY_ROWS;
        let travel = track.h - h;
        let y = track.y + travel * scroll.min(self.max_row()) / self.max_row().max(1);
        WindowRect { y, h, ..track }
    }

    fn row_at_thumb(&self, thumb_y: usize) -> usize {
        let track = self.scroll_track();
        let travel = track.h - self.scroll_thumb(0).h;
        let offset = thumb_y.saturating_sub(track.y).min(travel);
        (offset * self.max_row() + travel / 2) / travel.max(1)
    }

    fn shortcut(&self, i: usize) -> WindowRect {
        let WindowRect { x, y, w, h } = self.bounds;
        let step = (w - 32) / 4;
        WindowRect {
            x: x + 16 + step * i,
            y: y + h - 71,
            w: step - 5,
            h: 62,
        }
    }
}

const THEME_SHORTCUTS: [&str; 4] = ["Fundos", "Vidro e cor", "Sons", "Testar protetor"];

impl Desktop {
    fn current_theme(&self) -> Theme {
        Theme {
            wallpaper: self.active_wallpaper,
            custom: self.custom_wallpaper.clone(),
            placement: self.wallpaper_collection.placement,
            tint: self.glass_tint,
            auto: self.auto_glass,
            transparency: self.aero.transparency,
            blur: self.aero.blur,
            sounds: self.visual.sounds,
            dark: self.dark_theme,
            contrast: self.visual.contrast,
        }
    }
    fn apply_visual_theme(&mut self, t: &Theme) -> bool {
        let placement = self.wallpaper_collection.placement;
        self.wallpaper_collection.placement = t.placement;
        let applied = if t.wallpaper == 99 {
            t.custom
                .as_deref()
                .is_some_and(|name| self.apply_custom_wallpaper(name))
        } else {
            self.apply_wallpaper_preset_buf(t.wallpaper)
        };
        if !applied {
            self.wallpaper_collection.placement = placement;
            return false;
        }
        self.wallpaper_collection.pending = t.placement;
        self.wallpaper_collection.selected = None;
        if t.wallpaper != 99 {
            self.custom_wallpaper = None;
        }
        self.glass_tint = t.tint;
        self.auto_glass = t.auto;
        self.aero.transparency = t.transparency;
        self.aero.blur = t.blur;
        self.visual.sounds = t.sounds;
        self.dark_theme = t.dark;
        self.visual.contrast = t.contrast;
        self.notepad.dark_mode = t.dark;
        self.visual.next_slide = 0;
        true
    }

    pub(super) fn draw_theme_gallery(&mut self, bounds: WindowRect, sidebar: bool) {
        let WindowRect { x, y, w, .. } = bounds;
        let gallery = ThemeGallery::new(bounds, sidebar);
        let ink = if self.dark_theme { (225, 204, 255) } else { (83, 42, 150) };
        let frame = gallery.frame();
        let (edge, surface) = if self.dark_theme {
            ((88, 69, 118), (33, 25, 49))
        } else {
            ((189, 169, 214), (252, 249, 255))
        };
        self.fill_rect(frame.x, frame.y, frame.w, frame.h, edge);
        self.fill_rect(frame.x + 1, frame.y + 1, frame.w - 2, frame.h - 2, surface);
        if sidebar {
            self.draw_text_bold(x + 16, y + 35, "Escolha a aparência do Yasmin OS", 15, ink, w - 32);
        }

        let current = self.current_theme();
        self.visual.gallery_row = self.visual.gallery_row.min(gallery.max_row());
        let first = self.visual.gallery_row;
        for visible_row in 0..gallery.visible_rows() {
            let row = first + visible_row;
            let row_y = gallery.row_top(visible_row);
            let heading = match row {
                0 => "Meus temas",
                1 => "Temas Aero",
                2 if visible_row == 0 => "Temas Aero",
                2 => "",
                _ => "Temas básicos e de alto contraste",
            };
            if !heading.is_empty() {
                self.draw_text_bold(x + 23, row_y, heading, 11, ink, w - 61);
            }
            if row == 0 {
                self.draw_theme_card(gallery.card(0, 0), "Tema atual", &current, None, true);
                for i in 0..self.visual.slots.len() {
                    let occupied = if let Some(theme) = self.visual.slots[i].clone() {
                        self.draw_theme_card(gallery.card(i + 1, 0), &format!("Tema {}", i + 1), &theme, None, false);
                        true
                    } else {
                        false
                    };
                    let label = if occupied { "Salvar".into() } else { format!("Salvar tema {}", i + 1) };
                    self.gallery_button(gallery.save(i, occupied), &label, false);
                }
            } else {
                for (i, preset) in gallery_presets(row).iter().enumerate() {
                    self.draw_theme_card(gallery.card(i, visible_row), preset.name, &preset.theme, preset.layers, preset.theme == current);
                }
            }
        }
        if gallery.max_row() > 0 {
            let track = gallery.scroll_track();
            let thumb = gallery.scroll_thumb(first);
            self.fill_rect_alpha(track.x, track.y, track.w, track.h, edge, 125);
            self.fill_vgrad(thumb.x, thumb.y, thumb.w, thumb.h, (170, 110, 241), (99, 51, 172));
            let grip = thumb.y + thumb.h / 2;
            for dy in [0, 3, 6] {
                self.fill_rect_alpha(thumb.x + 3, grip + dy - 3, thumb.w - 6, 1, (246, 225, 255), 239);
            }
        }
        let footer_y = gallery.shortcut(0).y.saturating_sub(5);
        self.fill_rect_alpha(x + 16, footer_y, w - 32, 1, ink, 72);
        for (i, label) in THEME_SHORTCUTS.iter().enumerate() {
            let r = gallery.shortcut(i);
            if r.contains(self.cursor_x, self.cursor_y) {
                gfx::draw_yasmin_pill(
                    self.back_buf, self.width, self.height, r.x, r.y, r.w, r.h,
                    false, true, self.dark_theme,
                );
            }
            let icon = match i {
                0 => &self.theme.sunset,
                1 => &self.theme.control,
                2 => &self.theme.tray_audio,
                _ => &self.theme.computer,
            };
            let size = 40;
            let ix = r.x + (r.w - size) / 2;
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, ix, r.y + 3, size, size);
            let label_width = self.font.measure_width_ex(label, 11, true).min(r.w - 8);
            self.draw_text_bold(r.x + (r.w - label_width) / 2, r.y + 46, label, 11, ink, r.w - 8);
        }
    }

    fn draw_theme_card(&mut self, r: WindowRect, label: &str, theme: &Theme, layers: Option<[usize; 2]>, active: bool) {
        let hover = r.contains(self.cursor_x, self.cursor_y);
        let dark = self.dark_theme;
        let ink = if dark { (247, 232, 255) } else { (60, 36, 96) };
        if hover || active {
            gfx::draw_yasmin_pill(
                self.back_buf, self.width, self.height, r.x, r.y, r.w, r.h,
                active, hover, dark,
            );
        }

        let preview = WindowRect {
            x: r.x + 17,
            y: r.y + 11,
            w: r.w - 29,
            h: r.h - 32,
        };
        let (_, tint, highlight) = GLASS_PALETTES[theme.tint.min(GLASS_PALETTES.len() - 1)];
        if let Some(layers) = layers {
            for ((dx, dy), wallpaper) in [(14, 9), (7, 5)].into_iter().zip(layers) {
                let layer = WindowRect { x: preview.x + dx, y: preview.y - dy, ..preview };
                self.wallpaper_swatch(wallpaper, layer, Placement::Fill);
                self.fill_rect_alpha(layer.x, layer.y, layer.w, 1, highlight, 230);
                self.fill_rect_alpha(layer.x + layer.w - 1, layer.y, 1, layer.h, ink, 155);
            }
        }
        if theme.wallpaper == 99 && (self.active_wallpaper != 99 || theme.custom != self.custom_wallpaper) {
            self.fill_vgrad(preview.x, preview.y, preview.w, preview.h, (70, 44, 109), (32, 24, 53));
            self.draw_text_aa(preview.x + 4, preview.y + 4, "Fundo pessoal", 9, (245, 230, 255), preview.w - 8);
        } else {
            self.wallpaper_swatch(theme.wallpaper, preview, theme.placement);
        }
        let chip_height = preview.h.min(34);
        let chip_y = preview.y + preview.h - chip_height + 3;
        let chip_x = r.x + 7;
        self.fill_rect_alpha(chip_x, chip_y, 30, chip_height, tint, 176);
        self.fill_rect_alpha(chip_x + 1, chip_y + 1, 28, chip_height / 2, highlight, 184);
        self.fill_rect_alpha(chip_x + 1, chip_y + chip_height - 1, 28, 1, highlight, 225);

        let text_width = self.font.measure_width(label, 11).min(r.w - 8);
        self.draw_text_aa(r.x + (r.w - text_width) / 2, r.y + r.h - 15, label, 11, ink, r.w - 8);
    }

    pub(super) fn draw_visual_settings(&mut self, x: usize, y: usize, w: usize) {
        let l = Settings { x, y, w };
        let ink = if self.dark_theme { (225, 204, 255) } else { (83, 42, 150) };
        self.draw_text_bold(x + 15, y + 80, "Sons, apresentação e acessibilidade", 14, ink, w - 30);
        let labels = [
            format!(
                "Troca de fundos · {}",
                ["Desligada", "30 s", "1 min", "5 min"][self.visual.interval as usize]
            ),
            format!(
                "Coleção · {}",
                if self.visual.slide_vista {
                    "Vista Beta"
                } else {
                    "Yasmin OS"
                }
            ),
            format!(
                "Texto · {}",
                ["Padrão", "Maior", "Grande"][self.visual.text as usize]
            ),
            format!(
                "Vidro com contraste · {}",
                if self.visual.contrast { "Sim" } else { "Não" }
            ),
            format!(
                "Reduzir animações · {}",
                if self.visual.reduce_motion {
                    "Sim"
                } else {
                    "Não"
                }
            ),
            format!(
                "Sons · {}",
                ["Originais", "Discretos", "Desligados"][self.visual.sounds as usize]
            ),
            format!("Escala DPI · {}%", self.ui_scale_pct),
        ];
        for (i, label) in labels.iter().enumerate() {
            self.gallery_button(l.option(i), label, false);
        }
    }

    fn active_theme_gallery(&self) -> Option<ThemeGallery> {
        if self.screen_mode != ScreenMode::Desktop || self.visual.page != AppearancePage::Themes
            || self.top_visible_window() != Some(WindowId::Personalize) || self.tray_popup.is_some()
            || self.menu_open || self.context_menu.is_some() || self.dialog.is_some()
            || self.screensaver_active || self.flip3d.is_some() || self.is_tablet_start_visible()
        {
            return None;
        }
        let (bounds, sidebar) = self.personalize_gallery_bounds()?;
        Some(ThemeGallery::new(bounds, sidebar))
    }

    pub(super) fn scroll_theme_gallery(&mut self, delta: i8, sh: &Shell) -> bool {
        let Some(gallery) = self.active_theme_gallery() else { return false; };
        if !gallery.frame().contains(self.cursor_x, self.cursor_y) {
            return false;
        }
        let row = self.visual.gallery_row.saturating_add_signed(delta.signum() as isize).min(gallery.max_row());
        self.move_theme_gallery(row, sh);
        true
    }

    pub fn drag_theme_scrollbar(&mut self, mouse: &MouseSnapshot, sh: &Shell) -> bool {
        let Some(grab) = self.visual.gallery_grab else { return false; };
        if !mouse.left_down || mouse.left_released {
            self.visual.gallery_grab = None;
            return mouse.left_released;
        }
        let Some(gallery) = self.active_theme_gallery() else {
            self.visual.gallery_grab = None;
            return false;
        };
        if mouse.moved {
            self.move_theme_gallery(gallery.row_at_thumb(mouse.y.saturating_sub(grab)), sh);
        }
        true
    }

    fn move_theme_gallery(&mut self, row: usize, sh: &Shell) {
        if row != self.visual.gallery_row {
            self.visual.gallery_row = row;
            self.redraw_all(sh);
        }
    }

    pub(super) fn click_theme_gallery(&mut self, bounds: WindowRect, sidebar: bool, mx: usize, my: usize, sh: &Shell) {
        let gallery = ThemeGallery::new(bounds, sidebar);
        let first = self.visual.gallery_row.min(gallery.max_row());
        if gallery.max_row() != 0 && gallery.scroll_track().contains(mx, my) {
            let thumb = gallery.scroll_thumb(first);
            if thumb.contains(mx, my) {
                self.visual.gallery_grab = Some(my - thumb.y);
            } else {
                self.move_theme_gallery(gallery.row_at_thumb(my.saturating_sub(thumb.h / 2)), sh);
            }
            return;
        }
        for visible_row in 0..gallery.visible_rows() {
            let presets = gallery_presets(first + visible_row);
            if let Some((_, preset)) = presets.iter().enumerate()
                .find(|(i, _)| gallery.card(*i, visible_row).contains(mx, my))
            {
                if self.apply_visual_theme(&preset.theme) {
                    self.save_theme_to_disk();
                }
                self.redraw_all(sh);
                return;
            }
        }
        if first == 0 {
            for i in 0..self.visual.slots.len() {
                if gallery.save(i, self.visual.slots[i].is_some()).contains(mx, my) {
                    self.visual.slots[i] = Some(self.current_theme());
                    self.save_theme_to_disk();
                    self.show_toast("Temas", &format!("Tema {} salvo no perfil.", i + 1));
                    self.redraw_all(sh);
                    return;
                }
                if gallery.card(i + 1, 0).contains(mx, my) {
                    if let Some(theme) = self.visual.slots[i].clone() {
                        if self.apply_visual_theme(&theme) {
                            self.save_theme_to_disk();
                        } else {
                            self.show_toast("Temas", "Arquivo do papel de parede indisponível.");
                        }
                    }
                    self.redraw_all(sh);
                    return;
                }
            }
        }
        if let Some(i) = (0..THEME_SHORTCUTS.len()).find(|&i| gallery.shortcut(i).contains(mx, my)) {
            self.visual.page = match i {
                0 => AppearancePage::Wallpapers,
                1 => AppearancePage::Glass,
                2 => AppearancePage::Options,
                _ => {
                    self.activate_screensaver(sh);
                    return;
                }
            };
            self.redraw_all(sh);
        }
    }

    pub(super) fn click_visual_settings(
        &mut self, x: usize, y: usize, w: usize, mx: usize, my: usize, sh: &Shell,
    ) {
        let l = Settings { x, y, w };
        for i in 0..7 {
            if !l.option(i).contains(mx, my) {
                continue;
            }
            match i {
                0 => {
                    self.visual.interval = (self.visual.interval + 1) % 4;
                    self.visual.next_slide = 0;
                }
                1 => {
                    self.visual.slide_vista = !self.visual.slide_vista;
                    self.visual.next_slide = 0;
                }
                2 => {
                    self.visual.text = (self.visual.text + 1) % 3;
                    self.font.set_ui_growth(self.visual.text);
                }
                3 => self.visual.contrast = !self.visual.contrast,
                4 => self.visual.reduce_motion = !self.visual.reduce_motion,
                5 => self.visual.sounds = (self.visual.sounds + 1) % 3,
                _ => {
                    self.ui_scale_pct = match self.ui_scale_pct {
                        100 => 125,
                        125 => 150,
                        150 => 200,
                        _ => 100,
                    };
                }
            }
            self.save_theme_to_disk();
            self.redraw_all(sh);
            return;
        }
    }

    pub fn tick_visual_settings(&mut self, sec: u64, sh: &Shell) {
        let interval = INTERVALS[self.visual.interval as usize];
        if interval == 0 || self.screen_mode != ScreenMode::Desktop {
            return;
        }
        if self.visual.next_slide == 0 {
            self.visual.next_slide = sec + interval;
        } else if sec >= self.visual.next_slide {
            self.visual.next_slide = sec + interval;
            let (first, count) = if self.visual.slide_vista {
                (8, 7)
            } else {
                (0, 8)
            };
            let next = if (first..first + count).contains(&self.active_wallpaper) {
                first + (self.active_wallpaper - first + 1) % count
            } else {
                first
            };
            if self.apply_wallpaper_preset_buf(next) {
                self.begin_scene_transition(None, 28);
                self.custom_wallpaper = None;
                self.save_theme_to_disk();
                self.redraw_all(sh);
            }
        }
    }

    pub(super) fn arrange_icons(&mut self) {
        let (w, h, _) = self.icon_metrics();
        let rows = (self.bar_y.saturating_sub(20) / h).max(1);
        for i in 0..self.icon_positions.len() {
            self.move_desktop_icon(i, 10 + (i / rows) * w, 12 + (i % rows) * h);
        }
        let base = self.icon_positions.len();
        for (i, (_, _, x, y)) in self.aero.custom_icons.iter_mut().enumerate() {
            *x = (10 + ((i + base) / rows) * w).min(self.width.saturating_sub(self.sidebar_w + w));
            *y = (12 + ((i + base) % rows) * h).min(self.bar_y.saturating_sub(h));
        }
    }

    pub(super) fn select_workspace(&mut self, target: u8, sh: &Shell) {
        self.visual.overview = false;
        if target != self.active_workspace {
            self.dismiss_peek();
            self.begin_scene_transition(Some(target > self.active_workspace), 15);
            self.active_workspace = target;
        }
        self.redraw_all(sh);
    }
    fn begin_scene_transition(&mut self, slide: Option<bool>, duration: u64) {
        let len = self.width * self.bar_y;
        self.visual.previous.clear();
        self.visual.transition = None;
        if !self.visual.reduce_motion && self.visual.previous.try_reserve_exact(len).is_ok() {
            self.visual
                .previous
                .extend_from_slice(&self.back_buf[..len]);
            self.visual.transition = Some(Switch {
                started: idt::ticks(),
                slide,
                duration,
            });
        }
    }

    pub(super) fn advance_workspace(&mut self) -> bool {
        let Some(s) = self.visual.transition else {
            return false;
        };
        if self.visual.reduce_motion
            || self.screen_mode != ScreenMode::Desktop
            || idt::ticks().saturating_sub(s.started) >= s.duration
        {
            self.visual.transition = None;
            self.visual.previous.clear();
            self.visual.previous.shrink_to_fit();
        }
        true
    }
    pub(super) fn draw_workspace_slide(&mut self) {
        let Some(s) = self.visual.transition else {
            return;
        };
        let elapsed = idt::ticks().saturating_sub(s.started).min(s.duration);
        let a = (255 * elapsed / s.duration) as u8;
        let dist = 36 * usize::from(a) / 255;
        if self.visual.previous.len() != self.width * self.bar_y {
            return;
        }
        for y in 0..self.bar_y {
            let row = y * self.width;
            for x in 0..self.width {
                let old_x = match s.slide {
                    Some(true) => (x + dist).min(self.width - 1),
                    Some(false) => x.saturating_sub(dist),
                    None => x,
                };
                let old = self.visual.previous[row + old_x];
                let current = self.back_buf[row + x];
                self.back_buf[row + x] = gfx::blend_u32(
                    old,
                    (current >> 16) as u8,
                    (current >> 8) as u8,
                    current as u8,
                    a,
                );
            }
        }
    }
    fn workspace_tiles(&self, i: usize) -> WindowRect {
        let w = (self.width.saturating_sub(32) / 4).min(190);
        let total = w * 4 + 18;
        WindowRect {
            x: (self.width - total) / 2 + i * (w + 6),
            y: self.bar_y.saturating_sub(155),
            w,
            h: 138,
        }
    }
    pub(super) fn draw_workspace_overview(&mut self) {
        if !self.visual.overview {
            return;
        }
        let ids = self.taskbar_order.clone();
        let modern = self.is_hyper() || self.is_aurora();
        let pal = self.ui_palette();
        for i in 0..4 {
            let r = self.workspace_tiles(i);
            if modern {
                let rad = if self.is_hyper() { 14 } else { 8 };
                let border = if self.active_workspace as usize == i { pal.accent } else { pal.border };
                self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, border, 240, rad);
                self.fill_aurora_round_rect(r.x + 2, r.y + 2, r.w - 4, r.h - 4, pal.surface, 238, rad.saturating_sub(2));
            } else {
                self.fill_rect(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    if self.active_workspace as usize == i {
                        (103, 199, 255)
                    } else {
                        (159, 196, 225)
                    },
                );
                self.fill_vgrad(
                    r.x + 1,
                    r.y + 1,
                    r.w - 2,
                    r.h - 2,
                    (47, 81, 114),
                    (18, 37, 60),
                );
            }
            self.draw_text_shadow_bold(
                r.x + 9,
                r.y + 7,
                &format!("Área {}", i + 1),
                12,
                (250, 253, 255),
                r.w - 18,
            );
            let bg = WindowRect {
                x: r.x + 7,
                y: r.y + 27,
                w: r.w - 14,
                h: r.h - 35,
            };
            for y in 0..bg.h {
                for x in 0..bg.w {
                    self.back_buf[(bg.y + y) * self.width + bg.x + x] =
                        self.bg_buf[y * self.bar_y / bg.h * self.width + x * self.width / bg.w];
                }
            }
            for id in ids.iter().copied() {
                if self.win_workspace[id.index()] as usize != i || self.minimized[id.index()] {
                    continue;
                }
                let win = self.rects[id.index()];
                let r = WindowRect {
                    x: bg.x + win.x * bg.w / self.width,
                    y: bg.y + win.y * bg.h / self.bar_y,
                    w: (win.w * bg.w / self.width).max(1),
                    h: (win.h * bg.h / self.bar_y).max(1),
                };
                self.blit_preview(id, r, 255);
            }
        }
    }
    pub fn dismiss_workspace_overview(&mut self, sh: &Shell) -> bool {
        if !self.visual.overview {
            return false;
        }
        self.visual.overview = false;
        self.redraw_all(sh);
        true
    }

    pub fn show_workspace_overview(&mut self, sh: &Shell) {
        self.visual.overview = true;
        self.redraw_all(sh);
    }

    pub(super) fn click_workspace_overview(&mut self, x: usize, y: usize, sh: &Shell) -> bool {
        if !self.visual.overview {
            return false;
        }
        if let Some(i) = (0..4).find(|&i| self.workspace_tiles(i).contains(x, y)) {
            let tile = self.workspace_tiles(i);
            let canvas = WindowRect { x: tile.x + 7, y: tile.y + 27, w: tile.w - 14, h: tile.h - 35 };
            let mut picked = None;
            for &id in self.taskbar_order.iter().rev() {
                if self.win_workspace[id.index()] as usize != i || self.minimized[id.index()] { continue; }
                let win = self.rects[id.index()];
                let preview = WindowRect {
                    x: canvas.x + win.x * canvas.w / self.width.max(1),
                    y: canvas.y + win.y * canvas.h / self.bar_y.max(1),
                    w: (win.w * canvas.w / self.width.max(1)).max(1),
                    h: (win.h * canvas.h / self.bar_y.max(1)).max(1),
                };
                if preview.contains(x, y) { picked = Some(id); break; }
            }
            self.select_workspace(i as u8, sh);
            if let Some(id) = picked { self.open_or_focus(id, sh); }
            return true;
        }
        self.visual.overview = false;
        self.redraw_all(sh);
        false
    }
}
