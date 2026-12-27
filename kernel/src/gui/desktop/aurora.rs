//! Aurora (KDE Plasma / Breeze-inspired) shell state and shared UI palette.

use super::Desktop;
use crate::shell::Shell;

/// Active desktop shell experience chosen in OOBE or Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DesktopShell {
    /// Classic Windows Vista-inspired Aero shell with glass frames and sidebar gadgets.
    #[default]
    Aero,
    /// Modern KDE Plasma-inspired Aurora shell (no sidebar, Plasma panel, Kickoff & Breeze).
    Aurora,
    /// Ultra-light Material You / Googlebook OS-inspired Hyper shell (top status bar, dock, widgets & app drawer).
    Hyper,
}

impl DesktopShell {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Aero => "aero",
            Self::Aurora => "aurora",
            Self::Hyper => "hyper",
        }
    }

    pub fn parse(raw: &str) -> Self {
        let t = raw.trim();
        if t.eq_ignore_ascii_case("aurora") {
            Self::Aurora
        } else if t.eq_ignore_ascii_case("hyper") {
            Self::Hyper
        } else {
            Self::Aero
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Aero => "Aero",
            Self::Aurora => "Aurora",
            Self::Hyper => "Hyper",
        }
    }

    pub const fn is_aurora(self) -> bool {
        matches!(self, Self::Aurora)
    }

    pub const fn is_hyper(self) -> bool {
        matches!(self, Self::Hyper)
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Aero => Self::Aurora,
            Self::Aurora => Self::Hyper,
            Self::Hyper => Self::Aero,
        }
    }
}

/// Shared surface and accent colors used by Aurora (Breeze) and Aero components.
/// Fields marked `dead_code` are staged for Phases 2–4 (panel, Kickoff, Dolphin & native apps).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiPalette {
    pub window_bg: (u8, u8, u8),
    pub surface: (u8, u8, u8),
    pub surface_alt: (u8, u8, u8),
    pub header: (u8, u8, u8),
    pub sidebar: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub border_focus: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub accent_hover: (u8, u8, u8),
    pub accent_soft: (u8, u8, u8),
    pub text: (u8, u8, u8),
    pub text_muted: (u8, u8, u8),
    pub danger: (u8, u8, u8),
    pub success: (u8, u8, u8),
    pub panel_bg: (u8, u8, u8),
    pub panel_alpha: u8,
}

#[allow(dead_code)]
impl UiPalette {
    /// Foreground color for buttons filled with the current accent.
    pub fn text_on_accent(self) -> (u8, u8, u8) {
        self.text_on(self.accent)
    }

    pub fn text_on(self, background: (u8, u8, u8)) -> (u8, u8, u8) {
        let (r, g, b) = background;
        let luminance = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
        if luminance >= 154 { (24, 28, 32) } else { (255, 255, 255) }
    }

    /// Subtle surface tint for hover and selected-row backgrounds.
    pub fn surface_hover(self) -> (u8, u8, u8) {
        let (r, g, b) = self.window_bg;
        let luminance = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
        crate::gui::gfx::lerp_rgb(self.surface, self.accent, if luminance < 96 { 28 } else { 20 })
    }

    pub const fn selection(self) -> (u8, u8, u8) { self.accent_soft }
    pub const fn divider(self) -> (u8, u8, u8) { self.border }

    /// KDE Plasma Breeze Light / Breeze Dark palette.
    pub const fn aurora(dark: bool) -> Self {
        if dark {
            Self {
                window_bg: (31, 35, 39),     // #1F2327 canvas
                surface: (42, 47, 52),       // #2A2F34 cards and inputs
                surface_alt: (55, 61, 67),   // #373D43 raised rows
                header: (48, 54, 60),        // #30363C title and toolbar
                sidebar: (25, 29, 33),       // #191D21 navigation rail
                border: (70, 78, 86),        // #464E56 separation
                border_focus: (61, 174, 233),// #3DAEE9
                accent: (61, 174, 233),      // #3DAEE9 Breeze Blue
                accent_hover: (82, 190, 244),
                accent_soft: (41, 80, 107),
                text: (239, 240, 241),       // #EFF0F1
                text_muted: (184, 192, 200), // brighter secondary text on dark surfaces
                danger: (218, 68, 83),       // #DA4453
                success: (39, 174, 96),      // #27AE60
                panel_bg: (23, 27, 31),      // #171B1F
                panel_alpha: 232,
            }
        } else {
            Self {
                window_bg: (239, 240, 241),  // #EFF0F1
                surface: (252, 252, 252),    // #FCFCFC
                surface_alt: (245, 246, 247),
                header: (222, 224, 226),     // #DEE0E2
                sidebar: (243, 244, 245),    // #F3F4F5
                border: (189, 195, 199),     // #BDC3C7
                border_focus: (61, 174, 233),// #3DAEE9
                accent: (61, 174, 233),      // #3DAEE9 Breeze Blue
                accent_hover: (41, 152, 212),
                accent_soft: (211, 236, 249),
                text: (35, 38, 41),          // #232629
                text_muted: (92, 105, 118),  // stronger contrast for small secondary text
                danger: (218, 68, 83),       // #DA4453
                success: (39, 174, 96),      // #27AE60
                panel_bg: (239, 240, 241),
                panel_alpha: 238,
            }
        }
    }

    /// Googlebook OS / Material You inspired Hyper palette (ultra-clean, high contrast, zero blur overhead).
    pub const fn hyper(dark: bool) -> Self {
        if dark {
            Self {
                window_bg: (20, 21, 30),      // #14151E deep obsidian
                surface: (30, 32, 44),        // #1E202C card surface
                surface_alt: (42, 45, 62),    // #2A2D3E pill / raised
                header: (24, 26, 36),         // #181A24 header
                sidebar: (20, 21, 30),
                border: (56, 60, 82),         // #383C52 subtle hairline
                border_focus: (158, 178, 255),// #9EB2FF Material lavender-blue
                accent: (158, 178, 255),      // #9EB2FF
                accent_hover: (186, 200, 255),
                accent_soft: (56, 68, 112),   // #384470 active pill
                text: (238, 240, 248),        // #EEF0F8
                text_muted: (162, 168, 192),  // #A2A8C0
                danger: (242, 112, 122),
                success: (102, 214, 152),
                panel_bg: (22, 24, 34),       // #161822 dock/topbar
                panel_alpha: 238,
            }
        } else {
            Self {
                window_bg: (240, 242, 249),   // #F0F2F9 soft lavender-white
                surface: (255, 255, 255),
                surface_alt: (228, 232, 245),
                header: (232, 235, 246),
                sidebar: (240, 242, 249),
                border: (202, 208, 226),
                border_focus: (72, 102, 222),
                accent: (72, 102, 222),
                accent_hover: (92, 120, 238),
                accent_soft: (216, 224, 252),
                text: (26, 29, 42),
                text_muted: (92, 98, 122),
                danger: (218, 68, 83),
                success: (38, 166, 98),
                panel_bg: (28, 30, 42),       // Dock stays sleek dark even in light mode
                panel_alpha: 232,
            }
        }
    }

    /// Classic Aero palette baseline for shared widgets.
    pub const fn aero(dark: bool) -> Self {
        if dark {
            Self {
                window_bg: (28, 32, 42),
                surface: (36, 42, 54),
                surface_alt: (44, 52, 66),
                header: (24, 34, 50),
                sidebar: (26, 32, 44),
                border: (76, 92, 118),
                border_focus: (120, 178, 255),
                accent: (74, 138, 226),
                accent_hover: (104, 162, 242),
                accent_soft: (46, 74, 118),
                text: (238, 242, 248),
                text_muted: (166, 178, 196),
                danger: (212, 64, 56),
                success: (56, 168, 92),
                panel_bg: (14, 22, 36),
                panel_alpha: 196,
            }
        } else {
            Self {
                window_bg: (240, 244, 249),
                surface: (255, 255, 255),
                surface_alt: (234, 242, 250),
                header: (212, 228, 244),
                sidebar: (238, 244, 252),
                border: (168, 188, 212),
                border_focus: (72, 142, 224),
                accent: (48, 122, 208),
                accent_hover: (72, 146, 232),
                accent_soft: (204, 226, 250),
                text: (22, 34, 48),
                text_muted: (92, 108, 126),
                danger: (206, 56, 48),
                success: (42, 148, 76),
                panel_bg: (18, 28, 44),
                panel_alpha: 190,
            }
        }
    }
}

/// Selectable accent colors for the Aurora (KDE Plasma) shell.
/// Tuple: (label, accent, hover, soft_bg).
pub const AURORA_ACCENTS: [(&str, (u8, u8, u8), (u8, u8, u8), (u8, u8, u8)); 4] = [
    ("Breeze Azul", (61, 174, 233), (92, 194, 246), (41, 80, 107)),
    ("Aurora Roxo", (155, 89, 182), (182, 122, 208), (74, 48, 92)),
    ("Verde Esmeralda", (39, 174, 96), (72, 202, 126), (30, 78, 56)),
    ("Laranja Sunset", (243, 156, 18), (250, 182, 68), (94, 68, 28)),
];

/// Shared spacing scale for Aurora shell surfaces and controls.
/// Values stay in framebuffer pixels so small screens can use the same rhythm.
pub(super) mod metrics {
    pub const SPACE_1: usize = 4;
    pub const SPACE_2: usize = 8;
    pub const SPACE_3: usize = 12;
    pub const SPACE_4: usize = 16;
    pub const COLUMN_GAP: usize = SPACE_2;
    pub const SURFACE_RADIUS: i32 = 8;
    pub const CONTROL_RADIUS: i32 = 6;
    pub const BORDER_WIDTH: usize = 1;
    pub const ICON_TASKBAR: usize = 20;
    pub const FONT_CAPTION: u16 = 11;
    pub const FONT_SMALL: u16 = 12;
    pub const FONT_BODY: u16 = 13;
    pub const FONT_TITLE: u16 = 14;
    pub const FONT_TINY: u16 = 11;
}

/// Procedural KDE Plasma / Breeze-inspired flowing Aurora wallpaper.
#[allow(dead_code)]
#[inline]
pub fn aurora_wallpaper_pixel(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8) {
    let w = w.max(1);
    let h = h.max(1);
    let nx = (x.min(w - 1) as u32 * 1024) / w as u32;
    let ny = (y.min(h - 1) as u32 * 1024) / h as u32;
    let gradient = ((nx * 92 + ny * 118) / 1024).min(210);
    let mut color = crate::gui::gfx::lerp_rgb((10, 18, 36), (18, 42, 74), gradient);

    // Broad, luminous overlapping light fields inspired by KDE Plasma 6 Next
    let glow = |cx: u32, cy: u32, radius: u32, strength: u32| {
        let dx = nx.abs_diff(cx);
        let dy = ny.abs_diff(cy);
        let distance = dx + (dy * 3) / 4;
        if distance >= radius { 0 } else {
            let falloff = radius - distance;
            (falloff * falloff * strength) / (radius * radius)
        }
    };
    color = crate::gui::gfx::lerp_rgb(color, (34, 138, 198), glow(740, 380, 740, 148));
    color = crate::gui::gfx::lerp_rgb(color, (112, 78, 186), glow(320, 680, 580, 108));
    color = crate::gui::gfx::lerp_rgb(color, (32, 172, 162), glow(940, 820, 520, 88));

    // Flowing bowed aurora ribbons with richer luminous peaks
    let centered_x = nx as i32 - 512;
    let bow = (centered_x * centered_x / 7200) as u32;
    let ribbon_y = 630i32 - (nx as i32 * 9 / 16) + bow as i32;
    let ribbon_dist = (ny as i32 - ribbon_y).unsigned_abs();
    if ribbon_dist < 156 {
        let falloff = 156 - ribbon_dist;
        let intensity = falloff * falloff * 142 / (156 * 156);
        color = crate::gui::gfx::lerp_rgb(color, (72, 206, 242), intensity);
    }
    let second_y = ribbon_y + 112;
    let second_dist = (ny as i32 - second_y).unsigned_abs();
    if second_dist < 108 {
        let falloff = 108 - second_dist;
        let intensity = falloff * falloff * 82 / (108 * 108);
        color = crate::gui::gfx::lerp_rgb(color, (148, 112, 218), intensity);
    }

    // Gentle edge shading keeps desktop labels crisp across the whole wallpaper.
    let edge = nx.min(1024 - nx).min(ny.min(1024 - ny));
    let shade = if edge < 150 { (150 - edge) * 32 / 150 } else { 0 };
    crate::gui::gfx::lerp_rgb(color, (6, 10, 22), shade)
}

/// 8 Material You dynamic presets for the Hyper (Googlebook OS) shell (#71).
/// Tuple: (label, accent, hover, soft_dark, bg_top, bg_bot, ribbon_a, ribbon_b, ribbon_c).
pub const HYPER_THEMES: [(
    &str,
    (u8, u8, u8),
    (u8, u8, u8),
    (u8, u8, u8),
    (u8, u8, u8),
    (u8, u8, u8),
    (u8, u8, u8),
    (u8, u8, u8),
    (u8, u8, u8),
); 8] = [
    ("Prismático", (158, 178, 255), (186, 200, 255), (56, 68, 112), (8, 12, 28), (18, 26, 56), (36, 92, 232), (38, 198, 218), (244, 152, 62)),
    ("Oceano", (120, 224, 240), (156, 236, 248), (34, 82, 102), (6, 16, 26), (12, 42, 64), (16, 98, 152), (32, 198, 214), (96, 236, 198)),
    ("Lavanda", (198, 164, 255), (218, 192, 255), (72, 50, 116), (14, 10, 28), (36, 20, 62), (96, 56, 206), (168, 92, 236), (236, 118, 192)),
    ("Sunset", (255, 182, 132), (255, 206, 168), (102, 58, 42), (18, 10, 22), (48, 20, 32), (168, 56, 78), (238, 116, 58), (252, 196, 76)),
    ("Esmeralda", (102, 224, 162), (138, 238, 188), (28, 78, 58), (6, 18, 14), (14, 42, 32), (18, 122, 86), (42, 198, 142), (148, 236, 182)),
    ("Grafite", (184, 196, 216), (208, 218, 234), (58, 64, 78), (12, 14, 18), (28, 32, 40), (62, 72, 92), (112, 126, 152), (168, 180, 202)),
    ("Aurora", (92, 214, 242), (132, 228, 248), (36, 76, 102), (8, 14, 30), (20, 28, 60), (42, 148, 212), (118, 88, 212), (62, 224, 196)),
    ("Âmbar", (252, 204, 112), (255, 220, 152), (96, 72, 34), (18, 14, 8), (42, 30, 16), (176, 98, 28), (236, 162, 48), (254, 222, 118)),
];

/// Procedural Googlebook OS-inspired Hyper wallpaper with dynamic Material You theme variant.
#[inline]
pub fn hyper_wallpaper_pixel_variant(x: usize, y: usize, w: usize, h: usize, variant: usize) -> (u8, u8, u8) {
    let (_, _, _, _, bg_top, bg_bot, rib_a, rib_b, rib_c) = HYPER_THEMES[variant % HYPER_THEMES.len()];
    let w = w.max(1);
    let h = h.max(1);
    let nx = (x.min(w - 1) as u32 * 1024) / w as u32;
    let ny = (y.min(h - 1) as u32 * 1024) / h as u32;
    let mut color = crate::gui::gfx::lerp_rgb(bg_top, bg_bot, (nx * 40 + ny * 90) / 1024);

    // Sweeping prismatic beam inspired by Googlebook OS: wide luminous diagonal arc
    let curve = ((ny as i32 - 512) * (ny as i32 - 512)) / 2200;
    let beam_center = 690i32 - (ny as i32 * 310 / 1024) + curve;
    let dx = nx as i32 - beam_center;
    let width = 165 + (ny as i32 * 290 / 1024);
    if dx.abs() < width {
        let t = ((dx + width) * 255 / (width * 2).max(1)).clamp(0, 255) as u32;
        let prism = if t < 128 {
            crate::gui::gfx::lerp_rgb(rib_a, rib_b, t * 255 / 128)
        } else {
            crate::gui::gfx::lerp_rgb(rib_b, rib_c, (t - 128) * 255 / 128)
        };
        let dist = dx.unsigned_abs() as u32;
        let edge_fade = (width as u32 - dist) * 255 / (width as u32).max(1);
        let vert_fade = (1024 - ny / 5).min(1024);
        let strength = (edge_fade * edge_fade / 255) * vert_fade / 1024 * 242 / 255;
        color = crate::gui::gfx::lerp_rgb(color, prism, strength.min(245));
    }

    // Secondary soft warm/blue rim glow for depth behind the drawer
    let s_center = 310i32 + (ny as i32 * 180 / 1024);
    let sdx = (nx as i32 - s_center).unsigned_abs();
    if sdx < 190 {
        let fade = (190 - sdx) * 48 / 190;
        color = crate::gui::gfx::lerp_rgb(color, rib_a, fade);
    }

    // Subtle soft glow behind left widget column tinted by theme
    let gdx = nx.abs_diff(180);
    let gdy = ny.abs_diff(340);
    let gd = gdx + gdy;
    if gd < 420 {
        let k = (420 - gd) * 42 / 420;
        color = crate::gui::gfx::lerp_rgb(color, rib_a, k);
    }

    let edge = nx.min(1024 - nx).min(ny.min(1024 - ny));
    if edge < 140 {
        let shade = (140 - edge) * 34 / 140;
        color = crate::gui::gfx::lerp_rgb(color, (4, 6, 16), shade);
    }

    // #74: Lightweight 4x4 Bayer ordered dithering to eliminate smooth gradient banding
    const BAYER4: [i16; 16] = [
        -3, 1, -2, 2,
        3, -1, 4, 0,
        -2, 2, -3, 1,
        4, 0, 3, -1,
    ];
    let d = BAYER4[(y & 3) * 4 + (x & 3)] / 2;
    (
        (color.0 as i16 + d).clamp(0, 255) as u8,
        (color.1 as i16 + d).clamp(0, 255) as u8,
        (color.2 as i16 + d).clamp(0, 255) as u8,
    )
}

/// Procedural Googlebook OS-inspired Hyper wallpaper (default Prismático variant).
#[allow(dead_code)]
#[inline]
pub fn hyper_wallpaper_pixel(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8) {
    hyper_wallpaper_pixel_variant(x, y, w, h, 0)
}

impl Desktop {
    /// Apply the default wallpaper matching the active shell (Vista Aurora, KDE Plasma Aurora, or Hyper).
    pub(super) fn apply_shell_default_wallpaper(&mut self) {
        let (w, h) = (self.width, self.height);
        if self.is_hyper() {
            let variant = self.aurora_accent % HYPER_THEMES.len();
            // #75: Time-of-day modulation using RTC hour (subtle deeper calm tint at night)
            let hour = crate::drivers::rtc::read_datetime().hour;
            let night_shade = if hour >= 20 || hour < 6 { 56u32 } else if hour >= 18 || hour < 8 { 24 } else { 0 };
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let mut rgb = hyper_wallpaper_pixel_variant(x, y, w, h, variant);
                    if night_shade > 0 {
                        rgb = crate::gui::gfx::lerp_rgb(rgb, (4, 6, 16), night_shade);
                    }
                    self.bg_buf[row + x] = super::pack_rgb24(rgb.0, rgb.1, rgb.2);
                }
            }
            self.wallpaper_tint = HYPER_THEMES[variant].1;
        } else if self.is_aurora() {
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let (r, g, b) = aurora_wallpaper_pixel(x, y, w, h);
                    self.bg_buf[row + x] = super::pack_rgb24(r, g, b);
                }
            }
            self.wallpaper_tint = (61, 174, 233);
        } else {
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let (r, g, b) = crate::gui::gfx::vista_aurora_pixel(x, y, w, h);
                    self.bg_buf[row + x] = super::pack_rgb24(r, g, b);
                }
            }
            self.sample_wallpaper_color();
        }
    }

    pub fn is_aurora(&self) -> bool {
        self.desktop_shell.is_aurora()
    }

    pub fn is_hyper(&self) -> bool {
        self.desktop_shell.is_hyper()
    }

    pub(super) fn ui_palette(&self) -> UiPalette {
        if self.desktop_shell.is_hyper() {
            let mut pal = UiPalette::hyper(self.dark_theme);
            let (_, acc, hov, soft_dark, ..) = HYPER_THEMES[self.aurora_accent % HYPER_THEMES.len()];
            pal.accent = acc;
            pal.accent_hover = hov;
            pal.border_focus = acc;
            if self.dark_theme {
                pal.accent_soft = soft_dark;
            } else {
                // #73: Dedicated soft pastel light-mode tints per theme (never harsh white)
                pal.window_bg = crate::gui::gfx::lerp_rgb((236, 238, 244), acc, 16);
                pal.surface = crate::gui::gfx::lerp_rgb((248, 249, 252), acc, 8);
                pal.header = crate::gui::gfx::lerp_rgb((228, 232, 242), acc, 22);
                pal.accent_soft = crate::gui::gfx::lerp_rgb((252, 252, 255), acc, 68);
            }
            // #78: High-contrast Hyper mode (razor-sharp borders & pure foreground text)
            if self.visual.contrast {
                if self.dark_theme {
                    pal.text = (255, 255, 255);
                    pal.text_muted = (224, 228, 236);
                    pal.border = (214, 220, 236);
                    pal.border_focus = (255, 255, 255);
                } else {
                    pal.text = (0, 0, 0);
                    pal.text_muted = (32, 36, 48);
                    pal.border = (24, 28, 40);
                    pal.border_focus = (0, 0, 0);
                }
            }
            pal
        } else if self.desktop_shell.is_aurora() {
            let mut pal = UiPalette::aurora(self.dark_theme);
            let (_, acc, hov, soft_dark) = AURORA_ACCENTS[self.aurora_accent % AURORA_ACCENTS.len()];
            pal.accent = acc;
            pal.accent_hover = hov;
            pal.border_focus = acc;
            pal.accent_soft = if self.dark_theme {
                soft_dark
            } else {
                crate::gui::gfx::lerp_rgb((255, 255, 255), acc, 54)
            };
            pal
        } else {
            UiPalette::aero(self.dark_theme)
        }
    }

    /// Keep sidebar hidden in Aurora, Hyper, and Tablet Mode; show it in Aero desktop mode.
    pub(super) fn sync_sidebar_width(&mut self) {
        self.sidebar_w = if self.tablet_mode || self.desktop_shell.is_aurora() || self.desktop_shell.is_hyper() {
            0
        } else if self.width >= 900 {
            152
        } else {
            0
        };
    }

    pub fn set_desktop_shell(&mut self, shell: DesktopShell, sh: &Shell) {
        self.desktop_shell = shell;
        self.session_config.desktop_shell = shell;
        self.menu_open = false;
        self.power_options = false;
        self.hyper_quick_open = false;
        self.hyper_notif_open = false;
        if shell.is_hyper() || shell.is_aurora() {
            self.dark_theme = true;
        }
        self.context_menu = None;
        self.tray_popup = None;
        self.sync_sidebar_width();
        if self.custom_wallpaper.is_none() && self.active_wallpaper == 0 {
            self.apply_shell_default_wallpaper();
        }
        self.save_theme_to_disk();
        self.save_oobe_shell_pref();
        self.redraw_all(sh);
    }
}
