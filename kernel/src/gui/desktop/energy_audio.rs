use super::{Desktop, KeyEvent, TrayPopup, WindowRect};
use crate::{
    drivers::{
        audio,
        mouse::MouseSnapshot,
        wifi::{Battery, State},
    },
    gui::gfx,
    shell::Shell,
};
use alloc::format;
const WHITE: (u8, u8, u8) = (255, 255, 255);
const PLANS: [&str; 3] = ["Economia de energia", "Equilibrado", "Alto desempenho"];
const MUTE_BUTTON: WindowRect = WindowRect { x: 24, y: 214, w: 48, h: 30 };
const SLIDER_HIT: WindowRect = WindowRect { x: 22, y: 67, w: 53, h: 148 };
const SLIDER_TOP_Y: usize = 76;
const SLIDER_SPAN: usize = 130;

#[derive(PartialEq, Eq)]
enum AvTarget {
    PowerPlan(usize),
    Mute,
    Slider,
    Footer,
    TestSound,
    MicMute,
}

fn power_plan_rect(width: usize, index: usize) -> WindowRect {
    WindowRect { x: 16, y: 118 + index * 34, w: width.saturating_sub(32), h: 31 }
}

fn footer_rect(width: usize, height: usize) -> WindowRect {
    WindowRect { x: 7, y: height.saturating_sub(43), w: width.saturating_sub(14), h: 36 }
}

fn test_sound_rect(width: usize) -> WindowRect {
    WindowRect { x: 109, y: 100, w: width.saturating_sub(130), h: 30 }
}

fn mic_mute_rect(width: usize) -> WindowRect {
    WindowRect { x: 109, y: 191, w: width.saturating_sub(130), h: 31 }
}

fn av_target_at(kind: TrayPopup, width: usize, height: usize, expanded: bool, x: usize, y: usize) -> Option<AvTarget> {
    if footer_rect(width, height).contains(x, y) {
        return Some(AvTarget::Footer);
    }
    match kind {
        TrayPopup::Battery => (0..PLANS.len())
            .find(|&i| power_plan_rect(width, i).contains(x, y))
            .map(AvTarget::PowerPlan),
        TrayPopup::Audio => {
            if MUTE_BUTTON.contains(x, y) {
                Some(AvTarget::Mute)
            } else if SLIDER_HIT.contains(x, y) {
                Some(AvTarget::Slider)
            } else if expanded && test_sound_rect(width).contains(x, y) {
                Some(AvTarget::TestSound)
            } else if expanded && mic_mute_rect(width).contains(x, y) {
                Some(AvTarget::MicMute)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn av_palette(dark: bool) -> ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
    if dark {
        // (surface, ink, accent_purple, muted_text, divider)
        ((24, 26, 36), (238, 240, 250), (168, 130, 255), (164, 168, 192), (62, 64, 88))
    } else {
        ((248, 249, 252), (24, 26, 38), (104, 56, 212), (84, 86, 108), (204, 206, 222))
    }
}

#[derive(Default)]
pub(super) struct Controls {
    pub expanded: bool,
    dragging: bool,
}
impl Desktop {
    pub(super) fn av_hover_changed(&self, old_x: usize, old_y: usize) -> bool {
        let Some(kind @ (TrayPopup::Audio | TrayPopup::Battery)) = self.tray_popup else {
            return false;
        };
        let (x, y, w, h) = self.tray_popup_rect(kind);
        let expanded = self.controls.expanded;
        let target = |mx: usize, my: usize| {
            av_target_at(kind, w, h, expanded, mx.checked_sub(x)?, my.checked_sub(y)?)
        };
        target(old_x, old_y) != target(self.cursor_x, self.cursor_y)
    }

    fn av_local_hover(&self, x: usize, y: usize, rect: WindowRect) -> bool {
        match (self.cursor_x.checked_sub(x), self.cursor_y.checked_sub(y)) {
            (Some(mx), Some(my)) => rect.contains(mx, my),
            _ => false,
        }
    }

    pub(super) fn tray_glass(&mut self, x: usize, y: usize, w: usize, h: usize) {
        if self.is_aurora() {
            let pal = self.ui_palette();
            self.fill_rect(x, y, w, h, pal.border);
            self.fill_rect(x, y, w, 2, pal.accent);
            self.fill_rect(x + 1, y + 2, w.saturating_sub(2), h.saturating_sub(3), pal.window_bg);
            return;
        }
        let dark = self.dark_theme;
        let (surface, _, _, _, _) = av_palette(dark);
        self.blur_frame_strips(x, y, w, h, 7, self.aero.blur);
        let tint = self.glass_tint_colors().0;
        let rim = if dark { (112, 92, 168) } else { (42, 46, 72) };
        let sheen = if dark { (194, 178, 232) } else { WHITE };
        for j in 0..h {
            for i in 0..w {
                let d = i.min(j).min(w - 1 - i).min(h - 1 - j);
                if d > 6 {
                    continue;
                }
                let cov = gfx::rrect_coverage(i as i32, j as i32, w as i32, h as i32, 7, 7);
                let (c, a) = match d {
                    0 | 6 => (rim, 212u32),
                    1 | 5 => (sheen, if dark { 112 } else { 196 }),
                    _ => (
                        gfx::lerp_rgb(tint, sheen, if j < 100 { 96 } else { 38 }),
                        self.glass_alpha(if dark { 155 } else { 138 }) as u32,
                    ),
                };
                self.blend_px(x + i, y + j, c.0, c.1, c.2, (cov as u32 * a / 255) as u8);
            }
        }
        self.fill_rect(x + 7, y + 7, w - 14, h - 14, surface);
        // DWM specular inner rim for crisp Vista depth (Aero #10)
        self.fill_rect_alpha(x + 7, y + 7, w - 14, 1, WHITE, if dark { 42 } else { 190 });
        self.fill_rect_alpha(x + 7, y + 7, 1, h - 14, WHITE, if dark { 28 } else { 150 });
        self.fill_rect_alpha(x + w - 8, y + 7, 1, h - 14, rim, if dark { 75 } else { 60 });
    }

    fn tray_footer(&mut self, x: usize, y: usize, w: usize, h: usize, text: &str) {
        let dark = self.dark_theme;
        let (_, _, accent, _, line) = av_palette(dark);
        let fr = footer_rect(w, h);
        let hovered = self.av_local_hover(x, y, fr);
        self.fill_rect(x + fr.x, y + fr.y, fr.w, 1, line);
        let (top, bot) = if dark {
            if hovered { ((58, 44, 98), (42, 32, 74)) } else { ((32, 34, 48), (24, 26, 38)) }
        } else if hovered {
            ((238, 232, 255), (218, 206, 248))
        } else {
            ((248, 248, 253), (232, 232, 244))
        };
        self.fill_vgrad(x + fr.x, y + fr.y + 1, fr.w, fr.h.saturating_sub(1), top, bot);
        let tw = self.font.measure_width(text, 13);
        self.draw_text_bold(x + (w.saturating_sub(tw)) / 2, y + fr.y + 10, text, 13, accent, tw + 2);
    }
    pub(super) fn redraw_av_popup_interior(&mut self) -> bool {
        let Some(kind @ (TrayPopup::Audio | TrayPopup::Battery)) = self.tray_popup else {
            return false;
        };
        let (x, y, w, h) = self.tray_popup_rect(kind);
        if w <= 14 || h <= 14 {
            return false;
        }
        let (surface, _, _, _, _) = av_palette(self.dark_theme);
        self.fill_rect(x + 7, y + 7, w - 14, h - 14, surface);
        match kind {
            TrayPopup::Battery => self.draw_power_body(x, y, w, h),
            TrayPopup::Audio => self.draw_volume_body(x, y, w, h),
            _ => return false,
        }
        self.present_rect(x + 7, y + 7, w - 14, h - 14);
        true
    }

    pub(super) fn draw_power(&mut self, x: usize, y: usize, w: usize, h: usize) {
        self.tray_glass(x, y, w, h);
        self.draw_power_body(x, y, w, h);
    }

    fn draw_power_body(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let dark = self.dark_theme;
        let (_, ink, accent, muted_fg, line) = av_palette(dark);
        let radio = &self.network.radio;
        let (charge, caption, detail) = match radio.battery {
            Battery::Reading { percent, source } => (
                Some(percent),
                format!("{}% de carga", percent),
                match source {
                    0 => "Usando a bateria",
                    1 => "Conectado à tomada",
                    2 => "Conectado, carregando",
                    _ => "Fonte de energia desconhecida",
                },
            ),
            Battery::Absent => (None, format!("Sem bateria"), "Nenhuma bateria detectada"),
            Battery::Unknown => (
                None,
                format!("Bateria"),
                if radio.state == State::Loading {
                    "Consultando carga…"
                } else {
                    "Leitura indisponível"
                },
            ),
        };
        self.draw_text_bold(x + 81, y + 21, &caption, 16, ink, w.saturating_sub(96));
        self.draw_text_aa(x + 81, y + 45, detail, 12, muted_fg, w.saturating_sub(96));
        let plan_badge = format!("Plano: {}", PLANS[self.power_mode as usize]);
        self.draw_text_aa(x + 81, y + 61, &plan_badge, 10, accent, w.saturating_sub(96));

        // Battery shell, terminals and the measured charge.
        let (a, b) = (x + 32, y + 21);
        self.fill_vgrad(a + 9, b - 4, 13, 5, (197, 209, 215), (68, 76, 85));
        self.fill_rect(a, b, 31, 45, (53, 60, 74));
        self.fill_vgrad(a + 1, b + 1, 29, 43, (213, 221, 232), (123, 132, 148));
        self.fill_rect(a + 3, b + 3, 25, 39, (28, 32, 46));
        if let Some(p) = charge {
            let n = (p as usize * 37 + 50) / 100;
            let (top, bot) = if p <= 15 {
                ((253, 144, 61), (202, 42, 21))
            } else {
                ((168, 132, 255), (104, 56, 212))
            };
            if n > 0 {
                self.fill_vgrad(a + 4, b + 41 - n, 23, n, top, bot);
            }
        } else {
            self.draw_text_bold(a + 10, b + 11, "?", 18, WHITE, 14);
        }
        self.fill_rect_alpha(a + 5, b + 2, 6, 41, WHITE, 72);
        self.fill_rect_alpha(a + 12, b + 2, 2, 41, WHITE, 40);
        self.fill_rect(x + 7, y + 82, w - 14, 1, line);
        self.draw_text_bold(
            x + 21,
            y + 93,
            "Selecione um plano de energia",
            12,
            accent,
            w - 40,
        );
        for (i, label) in PLANS.iter().enumerate() {
            let selected = self.power_mode == i as u8;
            let row = power_plan_rect(w, i);
            let cy = y + row.y;
            let hovered = self.av_local_hover(x, y, row);
            if selected || hovered {
                gfx::draw_yasmin_pill(
                    self.back_buf,
                    self.width,
                    self.height,
                    x + row.x,
                    cy,
                    row.w,
                    row.h,
                    selected,
                    hovered,
                    dark,
                );
            }
            for j in -7i32..=7 {
                for k in -7i32..=7 {
                    let d = j * j + k * k;
                    if d <= 42 {
                        let color = if d <= 10 && selected {
                            accent
                        } else if d >= 30 {
                            if selected { accent } else { muted_fg }
                        } else if dark {
                            (34, 36, 50)
                        } else {
                            WHITE
                        };
                        self.fill_rect(
                            x + 34 + (k + 7) as usize,
                            cy + 8 + (j + 7) as usize,
                            1,
                            1,
                            color,
                        );
                    }
                }
            }
            let text_max = row.w.saturating_sub(if selected { 86 } else { 48 });
            self.draw_text_core(x + 56, cy + 8, label, 12, selected, ink, 255, text_max);
            if selected {
                self.draw_text_bold(x + row.x + row.w.saturating_sub(42), cy + 9, "ATIVO", 10, accent, 38);
            }
        }
        if self.controls.expanded {
            self.fill_rect(x + 18, y + 229, w - 36, 1, line);
            self.draw_text_bold(x + 23, y + 242, "Taxa de atualização do desktop", 12, accent, w - 40);
            self.draw_text_aa(
                x + 23,
                y + 266,
                [
                    "Economia  •  até 25 quadros/s",
                    "Equilibrado  •  até 50 quadros/s",
                    "Alto desempenho  •  até 100 quadros/s",
                ][self.power_mode as usize],
                12,
                ink,
                w - 38,
            );
        }
        self.tray_footer(
            x,
            y,
            w,
            h,
            if self.controls.expanded {
                "Ocultar detalhes"
            } else {
                "Detalhes do plano"
            },
        );
    }
    pub(super) fn speaker(&mut self, x: usize, y: usize, scale: usize, light: bool) {
        let color = if light {
            WHITE
        } else if self.dark_theme {
            (204, 184, 255)
        } else {
            (62, 42, 124)
        };
        let s = scale;
        self.fill_vgrad(
            x,
            y + 5 * s,
            4 * s,
            6 * s,
            color,
            if light { (194, 178, 240) } else if self.dark_theme { (128, 92, 224) } else { (34, 24, 72) },
        );
        for j in 0..5 {
            self.fill_rect(x + (3 + j) * s, y + (5 - j) * s, s, (6 + j * 2) * s, color);
        }
        self.fill_rect_alpha(x + 6 * s, y + 3 * s, s, 10 * s, WHITE, 110);
        if audio::is_muted() || audio::volume() == 0 {
            for j in 0..6 {
                for dx in [j, 5 - j] {
                    self.fill_rect(x + (9 + dx) * s, y + (5 + j) * s, s + 1, s, (232, 57, 36));
                }
            }
        } else {
            let waves = if audio::volume() > 50 { 2 } else { 1 };
            for n in 0..waves {
                for j in 0..(4 + n * 2) {
                    let dx = 10 + 3 * n - (j * j / (5 + n));
                    for dy in [7 - j, 8 + j] {
                        self.fill_rect(x + dx * s, y + dy * s, s, s, color);
                    }
                }
            }
        }
    }
    pub(super) fn draw_volume(&mut self, x: usize, y: usize, w: usize, h: usize) {
        self.tray_glass(x, y, w, h);
        self.draw_volume_body(x, y, w, h);
    }

    fn draw_volume_body(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let dark = self.dark_theme;
        let (_, ink, accent, muted_fg, line) = av_palette(dark);
        let cx = x + 48;
        let v = audio::volume() as usize;
        let muted = audio::is_muted();
        self.speaker(cx - 15, y + 14, 2, false);
        let label = if muted { format!("Mudo") } else { format!("{}%", v) };
        let lbl_col = if muted { (216, 62, 56) } else { ink };
        let tw = self.font.measure_width_ex(&label, 14, true);
        self.draw_text_bold(cx - tw / 2, y + 48, &label, 14, lbl_col, 62);

        let track_edge = if dark { (86, 88, 116) } else { (148, 150, 174) };
        let track_bg = if dark { (40, 42, 60) } else { (228, 228, 240) };
        let slider_hov = self.av_local_hover(x, y, SLIDER_HIT);
        self.fill_rect(cx - 4, y + 73, 8, 136, track_edge);
        self.fill_rect(cx - 3, y + 74, 6, 134, track_bg);
        for j in 0..=10 {
            let tick = if j % 5 == 0 { 9 } else { 5 };
            self.fill_rect(cx - 10 - tick, y + SLIDER_TOP_Y + j * 13, tick, 1, muted_fg);
        }
        let level = (v * SLIDER_SPAN + 50) / 100;
        let thumb = y + SLIDER_TOP_Y + SLIDER_SPAN - level;
        if level > 0 && !muted {
            self.fill_vgrad(cx - 2, thumb, 4, level, (168, 132, 255), (104, 56, 212));
        }
        let thumb_border = if slider_hov || self.controls.dragging { accent } else { (86, 62, 158) };
        let thumb_top = if slider_hov || self.controls.dragging { (236, 226, 255) } else { (252, 250, 255) };
        let thumb_bot = if slider_hov || self.controls.dragging { (172, 142, 248) } else { (168, 144, 226) };
        self.fill_rect(cx - 13, thumb - 6, 26, 13, thumb_border);
        self.fill_vgrad(cx - 12, thumb - 5, 24, 11, thumb_top, thumb_bot);
        self.fill_rect(cx - 10, thumb, 20, 1, accent);
        for j in 0..3 {
            self.fill_rect(cx - 3 + j * 3, thumb - 2, 1, 5, (72, 52, 138));
        }
        let mute = WindowRect {
            x: x + MUTE_BUTTON.x,
            y: y + MUTE_BUTTON.y,
            ..MUTE_BUTTON
        };
        let mute_hov = self.av_local_hover(x, y, MUTE_BUTTON);
        gfx::draw_yasmin_pill(
            self.back_buf,
            self.width,
            self.height,
            mute.x,
            mute.y,
            mute.w,
            mute.h,
            muted,
            mute_hov,
            dark,
        );
        self.speaker(cx - 8, mute.y + 7, 1, false);
        if self.controls.expanded {
            self.fill_rect(x + 92, y + 18, 1, 217, line);
            self.draw_text_bold(x + 110, y + 22, "Alto-falantes", 14, accent, 170);
            self.draw_text_aa(x + 110, y + 46, audio::device_name(), 12, ink, w - 123);
            self.draw_text_bold(
                x + 110,
                y + 74,
                if muted {
                    "Som desativado [Mudo]"
                } else {
                    "Som ativado"
                },
                12,
                if muted { (216, 62, 56) } else { ink },
                w - 123,
            );
            let ts_r = test_sound_rect(w);
            let ts_hov = self.av_local_hover(x, y, ts_r);
            gfx::draw_yasmin_pill(
                self.back_buf,
                self.width,
                self.height,
                x + ts_r.x,
                y + ts_r.y,
                ts_r.w,
                ts_r.h,
                false,
                ts_hov && !muted,
                dark,
            );
            self.draw_text_aa(
                x + ts_r.x + 14,
                y + ts_r.y + 8,
                if muted {
                    "Ative o som para testar"
                } else {
                    "Testar som"
                },
                12,
                if muted { muted_fg } else { accent },
                ts_r.w.saturating_sub(20),
            );
            self.fill_rect(x + 108, y + 148, w - 128, 1, line);
            self.draw_text_bold(x + 110, y + 164, "Microfone", 14, accent, 164);
            let off = audio::is_mic_muted();
            let mm_r = mic_mute_rect(w);
            let mm_hov = self.av_local_hover(x, y, mm_r);
            gfx::draw_yasmin_pill(
                self.back_buf,
                self.width,
                self.height,
                x + mm_r.x,
                y + mm_r.y,
                mm_r.w,
                mm_r.h,
                off,
                mm_hov,
                dark,
            );
            self.draw_text_aa(
                x + mm_r.x + 12,
                y + mm_r.y + 8,
                if off {
                    "Ativar microfone"
                } else {
                    "Silenciar microfone"
                },
                12,
                ink,
                mm_r.w.saturating_sub(18),
            );
        }
        self.tray_footer(
            x,
            y,
            w,
            h,
            if self.controls.expanded {
                "Voltar ao volume"
            } else {
                "Mixer"
            },
        );
    }
    fn set_slider(&mut self, my: usize, sh: &Shell) {
        let (_, y, _, _) = self.tray_popup_rect(TrayPopup::Audio);
        let pct = ((y + SLIDER_TOP_Y + SLIDER_SPAN).saturating_sub(my).min(SLIDER_SPAN) * 100 + SLIDER_SPAN / 2) / SLIDER_SPAN;
        if pct != audio::volume() as usize || (pct > 0 && audio::is_muted()) {
            audio::set_volume(pct as u8);
            if self.redraw_av_popup_interior() {
                self.redraw_taskbar_only();
            } else {
                self.redraw_all(sh);
            }
        }
    }
    pub fn volume_drag(&mut self, ms: &MouseSnapshot, sh: &Shell) -> bool {
        if !self.controls.dragging {
            return false;
        }
        if self.tray_popup != Some(TrayPopup::Audio) || !ms.left_down || ms.left_released {
            self.controls.dragging = false;
            self.save_theme_to_disk();
            return ms.left_released;
        }
        self.set_slider(ms.y, sh);
        true
    }
    pub(super) fn volume_step(&mut self, up: bool, sh: &Shell) {
        let v = audio::volume();
        audio::set_volume(if up {
            v.saturating_add(2)
        } else {
            v.saturating_sub(2)
        });
        self.save_theme_to_disk();
        if self.redraw_av_popup_interior() {
            self.redraw_taskbar_only();
        } else {
            self.redraw_all(sh);
        }
    }
    pub(super) fn av_key(&mut self, key: KeyEvent, sh: &Shell) -> bool {
        let Some(kind @ (TrayPopup::Audio | TrayPopup::Battery)) = self.tray_popup else {
            return false;
        };
        let volume = kind == TrayPopup::Audio;
        let old_rect = self.tray_popup_rect(kind);
        match key {
            KeyEvent::Escape => {
                self.tray_popup = None;
                self.redraw_tray_transition(Some(old_rect), None, sh);
                return true;
            }
            KeyEvent::Up | KeyEvent::Down if volume => {
                self.volume_step(matches!(key, KeyEvent::Up), sh);
                return true;
            }
            KeyEvent::Char(' ') if volume => {
                audio::toggle_mute();
                if self.redraw_av_popup_interior() {
                    self.redraw_taskbar_only();
                } else {
                    self.redraw_all(sh);
                }
                return true;
            }
            KeyEvent::Up | KeyEvent::Down => {
                self.power_mode =
                    (self.power_mode + if matches!(key, KeyEvent::Up) { 2 } else { 1 }) % 3;
                self.save_theme_to_disk();
                if !self.redraw_av_popup_interior() {
                    self.redraw_all(sh);
                }
                return true;
            }
            KeyEvent::Enter => {
                self.controls.expanded = !self.controls.expanded;
                let new_rect = self.tray_popup_rect(kind);
                self.redraw_tray_transition(Some(old_rect), Some(new_rect), sh);
                return true;
            }
            _ => {
                self.tray_popup = None;
                self.redraw_tray_transition(Some(old_rect), None, sh);
                return false;
            }
        }
    }
    pub(super) fn av_click(&mut self, kind: TrayPopup, x: usize, y: usize, my: usize, sh: &Shell) {
        let old_rect = self.tray_popup_rect(kind);
        let (_, _, w, h) = old_rect;
        let Some(target) = av_target_at(kind, w, h, self.controls.expanded, x, y) else {
            return;
        };
        match target {
            AvTarget::Footer => {
                self.controls.expanded = !self.controls.expanded;
                let new_rect = self.tray_popup_rect(kind);
                self.redraw_tray_transition(Some(old_rect), Some(new_rect), sh);
                return;
            }
            AvTarget::PowerPlan(i) => {
                self.power_mode = i as u8;
                self.save_theme_to_disk();
            }
            AvTarget::Mute => {
                audio::toggle_mute();
                if self.redraw_av_popup_interior() {
                    self.redraw_taskbar_only();
                } else {
                    self.redraw_all(sh);
                }
                return;
            }
            AvTarget::Slider => {
                self.controls.dragging = true;
                self.set_slider(my, sh);
                return;
            }
            AvTarget::MicMute => audio::toggle_mic_mute(),
            AvTarget::TestSound => {
                if !audio::is_muted() {
                    self.system_sound(audio::SystemSound::Start);
                }
                return;
            }
        }
        if !self.redraw_av_popup_interior() {
            self.redraw_all(sh);
        }
    }
}
