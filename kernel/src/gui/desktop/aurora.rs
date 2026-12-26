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
                window_bg: (35, 38, 41),     // #232629
                surface: (42, 46, 50),       // #2A2E32
                surface_alt: (49, 54, 59),   // #31363B
                header: (49, 54, 59),        // #31363B
                sidebar: (30, 34, 38),       // #1E2226
                border: (66, 72, 78),        // #42484E
                border_focus: (61, 174, 233),// #3DAEE9
                accent: (61, 174, 233),      // #3DAEE9 Breeze Blue
                accent_hover: (82, 190, 244),
                accent_soft: (41, 80, 107),
                text: (239, 240, 241),       // #EFF0F1
                text_muted: (161, 169, 177), // #A1A9B1
                danger: (218, 68, 83),       // #DA4453
                success: (39, 174, 96),      // #27AE60
                panel_bg: (27, 30, 34),      // #1B1E22
                panel_alpha: 218,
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
                text_muted: (112, 125, 138), // #707D8A
                danger: (218, 68, 83),       // #DA4453
                success: (39, 174, 96),      // #27AE60
                panel_bg: (239, 240, 241),
                panel_alpha: 224,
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

/// Procedural KDE Plasma / Breeze-inspired geometric Aurora wallpaper.
#[allow(dead_code)]
pub fn aurora_wallpaper_pixel(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8) {
    let w = w.max(1);
    let h = h.max(1);
    let tx = (x * 255 / w) as u32;
    let ty = (y * 255 / h) as u32;
    // Deep slate-blue base -> cyan-blue lower-right glow
    let base = crate::gui::gfx::lerp_rgb((18, 28, 52), (32, 86, 138), (tx * 2 + ty * 3) / 5);
    // Diagonal Breeze ribbon band 1
    let diag1 = (x as i32 * 3 - y as i32 * 4).abs();
    let rib1 = if diag1 < 220 {
        ((220 - diag1) as u32 * 62) / 220
    } else {
        0
    };
    let c1 = crate::gui::gfx::lerp_rgb(base, (61, 174, 233), rib1);
    // Subtle violet geometric prism glow from upper-right
    let diag2 = ((w as i32 - x as i32) * 2 + y as i32 * 3) - (w as i32);
    let rib2 = if diag2.abs() < 260 {
        ((260 - diag2.abs()) as u32 * 44) / 260
    } else {
        0
    };
    crate::gui::gfx::lerp_rgb(c1, (128, 86, 204), rib2)
}

impl Desktop {
    /// Apply the default wallpaper matching the active shell (Vista Aurora vs KDE Plasma Aurora).
    pub(super) fn apply_shell_default_wallpaper(&mut self) {
        let (w, h) = (self.width, self.height);
        if self.is_aurora() {
            let w_i = w as i32;
            let w_max = w.max(1);
            let h_max = h.max(1);
            for y in 0..h {
                let row = y * w;
                let ty = (y * 255 / h_max) as u32;
                let y_i = y as i32;
                let y4 = y_i * 4;
                let y3_minus_w = y_i * 3 - w_i;
                for x in 0..w {
                    let tx = (x * 255 / w_max) as u32;
                    let base = crate::gui::gfx::lerp_rgb((18, 28, 52), (32, 86, 138), (tx * 2 + ty * 3) / 5);
                    let diag1 = (x as i32 * 3 - y4).abs();
                    let c1 = if diag1 < 220 {
                        crate::gui::gfx::lerp_rgb(base, (61, 174, 233), ((220 - diag1) as u32 * 62) / 220)
                    } else {
                        base
                    };
                    let diag2 = ((w_i - x as i32) * 2 + y3_minus_w).abs();
                    let (r, g, b) = if diag2 < 260 {
                        crate::gui::gfx::lerp_rgb(c1, (128, 86, 204), ((260 - diag2) as u32 * 44) / 260)
                    } else {
                        c1
                    };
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
