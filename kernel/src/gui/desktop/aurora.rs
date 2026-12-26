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
}

impl DesktopShell {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Aero => "aero",
            Self::Aurora => "aurora",
        }
    }

    pub fn parse(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("aurora") {
            Self::Aurora
        } else {
            Self::Aero
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Aero => "Aero",
            Self::Aurora => "Aurora",
        }
    }

    pub const fn is_aurora(self) -> bool {
        matches!(self, Self::Aurora)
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
    let mut color = crate::gui::gfx::lerp_rgb((11, 17, 35), (25, 43, 72), gradient);

    // Broad, overlapping light fields add depth without making the icon area noisy.
    let glow = |cx: u32, cy: u32, radius: u32, strength: u32| {
        let dx = nx.abs_diff(cx);
        let dy = ny.abs_diff(cy);
        let distance = dx + (dy * 3) / 4;
        if distance >= radius { 0 } else {
            let falloff = radius - distance;
            (falloff * falloff * strength) / (radius * radius)
        }
    };
    color = crate::gui::gfx::lerp_rgb(color, (30, 111, 161), glow(760, 430, 760, 112));
    color = crate::gui::gfx::lerp_rgb(color, (87, 68, 151), glow(360, 690, 590, 78));
    color = crate::gui::gfx::lerp_rgb(color, (36, 137, 133), glow(950, 880, 470, 54));

    // Two soft, bowed ribbons create an aurora flow instead of hard diagonal stripes.
    let centered_x = nx as i32 - 512;
    let bow = (centered_x * centered_x / 8192) as u32;
    let ribbon_y = 650i32 - (nx as i32 * 9 / 16) + bow as i32;
    let ribbon_dist = (ny as i32 - ribbon_y).unsigned_abs();
    if ribbon_dist < 142 {
        let falloff = 142 - ribbon_dist;
        let intensity = falloff * falloff * 92 / (142 * 142);
        color = crate::gui::gfx::lerp_rgb(color, (92, 193, 225), intensity);
    }
    let second_y = ribbon_y + 116;
    let second_dist = (ny as i32 - second_y).unsigned_abs();
    if second_dist < 92 {
        let falloff = 92 - second_dist;
        let intensity = falloff * falloff * 47 / (92 * 92);
        color = crate::gui::gfx::lerp_rgb(color, (126, 105, 192), intensity);
    }

    // Gentle edge shading keeps desktop labels readable across the whole wallpaper.
    let edge = nx.min(1024 - nx).min(ny.min(1024 - ny));
    let shade = if edge < 150 { (150 - edge) * 30 / 150 } else { 0 };
    crate::gui::gfx::lerp_rgb(color, (7, 11, 24), shade)
}

impl Desktop {
    /// Apply the default wallpaper matching the active shell (Vista Aurora vs KDE Plasma Aurora).
    pub(super) fn apply_shell_default_wallpaper(&mut self) {
        let (w, h) = (self.width, self.height);
        if self.is_aurora() {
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

    pub(super) fn ui_palette(&self) -> UiPalette {
        if self.desktop_shell.is_aurora() {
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

    /// Keep sidebar hidden in Aurora shell and in Tablet Mode; show it in Aero desktop mode.
    pub(super) fn sync_sidebar_width(&mut self) {
        self.sidebar_w = if self.tablet_mode || self.desktop_shell.is_aurora() {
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
