//! Profile-level appearance options, saved themes and workspace switching.
use super::{Desktop, ScreenMode, WindowRect};
use crate::{
    arch::idt,
    gui::{gfx, qoi::Placement},
    shell::Shell,
};
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;

const INTERVALS: [u64; 4] = [0, 30, 60, 300];
const THEME_NAMES: [&str; 3] = ["Aurora Yasmin", "Vista Azul", "Noite Grafite"];

#[derive(Clone)]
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
}
const PRESETS: [Theme; 3] = [
    Theme {
        wallpaper: 0,
        custom: None,
        placement: Placement::Fill,
        tint: 1,
        auto: true,
        transparency: 100,
        blur: 5,
        sounds: 0,
        dark: false,
    },
    Theme {
        wallpaper: 8,
        custom: None,
        placement: Placement::Fill,
        tint: 0,
        auto: false,
        transparency: 94,
        blur: 5,
        sounds: 1,
        dark: false,
    },
    Theme {
        wallpaper: 7,
        custom: None,
        placement: Placement::Fill,
        tint: 3,
        auto: false,
        transparency: 80,
        blur: 7,
        sounds: 2,
        dark: true,
    },
];

#[derive(Clone, Copy)]
struct Switch {
    started: u64,
    slide: Option<bool>,
    duration: u64,
}

pub(super) struct Visual {
    pub(super) themes_open: bool,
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
            themes_open: false,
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
                    u8::from(t.dark),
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
                self.slots[i] = Some(Theme {
                    wallpaper: id,
                    placement,
                    tint: n().min(4),
                    auto: n() != 0,
                    transparency: n().min(100) as u32,
                    blur: n().min(10),
                    sounds: n().min(2) as u8,
                    dark: n() != 0,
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
    fn theme(&self, i: usize) -> WindowRect {
        let w = (self.w - 42) / 3;
        WindowRect {
            x: self.x + 15 + i * (w + 6),
            y: self.y + 103,
            w,
            h: 34,
        }
    }
    fn slot(&self, i: usize, save: bool) -> WindowRect {
        let r = self.theme(i);
        WindowRect {
            x: r.x + if save { r.w / 2 + 2 } else { 0 },
            y: self.y + 168,
            w: r.w / 2 - 2,
            h: 29,
        }
    }
    fn option(&self, i: usize) -> WindowRect {
        let w = (self.w - 42) / 2;
        WindowRect {
            x: self.x + 15 + i % 2 * (w + 12),
            y: self.y + 227 + i / 2 * 30,
            w,
            h: 27,
        }
    }
}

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
        self.notepad.dark_mode = t.dark;
        self.visual.next_slide = 0;
        true
    }

    pub(super) fn draw_visual_settings(&mut self, x: usize, y: usize, w: usize) {
        let l = Settings { x, y, w };
        let ink = if self.dark_theme { (186, 156, 255) } else { (96, 52, 198) };
        let sep = if self.dark_theme { (62, 64, 88) } else { (206, 208, 224) };
        self.draw_text_bold(x + 15, y + 80, "Temas prontos", 14, ink, w - 30);
        self.fill_rect(x + 15, y + 99, w.saturating_sub(30), 1, sep);
        for (i, label) in THEME_NAMES.iter().enumerate() {
            self.gallery_button(l.theme(i), label, false);
        }
        self.draw_text_bold(x + 15, y + 145, "Meus temas", 14, ink, w - 30);
        self.fill_rect(x + 15, y + 164, w.saturating_sub(30), 1, sep);
        for i in 0..3 {
            self.gallery_button(
                l.slot(i, false),
                &format!("Tema {}", i + 1),
                self.visual.slots[i].is_some(),
            );
            self.gallery_button(l.slot(i, true), "Salvar", false);
        }
        self.draw_text_bold(
            x + 15,
            y + 212,
            "Apresentação e acessibilidade",
            14,
            ink,
            w - 30,
        );
        self.fill_rect(x + 15, y + 231, w.saturating_sub(30), 1, sep);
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

    pub(super) fn click_visual_settings(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        mx: usize,
        my: usize,
        sh: &Shell,
    ) {
        let l = Settings { x, y, w };
        for (i, t) in PRESETS.iter().enumerate() {
            if l.theme(i).contains(mx, my) {
                self.apply_visual_theme(t);
                self.save_theme_to_disk();
                self.redraw_all(sh);
                return;
            }
        }
        for i in 0..3 {
            if l.slot(i, false).contains(mx, my) {
                if let Some(t) = self.visual.slots[i].clone() {
                    if self.apply_visual_theme(&t) {
                        self.save_theme_to_disk();
                    } else {
                        self.show_toast("Temas", "Arquivo do papel de parede indisponível.");
                    }
                }
                self.redraw_all(sh);
                return;
            }
            if l.slot(i, true).contains(mx, my) {
                self.visual.slots[i] = Some(self.current_theme());
                self.save_theme_to_disk();
                self.show_toast("Temas", &format!("Tema {} salvo no perfil.", i + 1));
                self.redraw_all(sh);
                return;
            }
        }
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
        for i in 0..4 {
            let r = self.workspace_tiles(i);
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

    pub(super) fn click_workspace_overview(&mut self, x: usize, y: usize, sh: &Shell) -> bool {
        if !self.visual.overview {
            return false;
        }
        if let Some(i) = (0..4).find(|&i| self.workspace_tiles(i).contains(x, y)) {
            self.select_workspace(i as u8, sh);
            return true;
        }
        self.visual.overview = false;
        self.redraw_all(sh);
        false
    }
}
