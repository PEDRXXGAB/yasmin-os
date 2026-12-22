use super::{Desktop, KeyEvent, TrayPopup};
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
const INK: (u8, u8, u8) = (20, 35, 49);
const BLUE: (u8, u8, u8) = (0, 80, 159);
const LINE: (u8, u8, u8) = (188, 202, 215);
const PLANS: [&str; 3] = ["Economia de energia", "Equilibrado", "Alto desempenho"];

#[derive(Default)]
pub(super) struct Controls {
    pub expanded: bool,
    dragging: bool,
}
impl Desktop {
    pub(super) fn tray_glass(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let white = WHITE;
        self.blur_rect(x, y, w, h, self.aero.blur);
        let tint = self.glass_tint_colors().0;
        for j in 0..h {
            for i in 0..w {
                let d = i.min(j).min(w - 1 - i).min(h - 1 - j);
                if d > 6 {
                    continue;
                }
                let cov = gfx::rrect_coverage(i as i32, j as i32, w as i32, h as i32, 7, 7);
                let (c, a) = match d {
                    0 | 6 => ((34, 54, 75), 204u32),
                    1 | 5 => (white, 189),
                    _ => (
                        gfx::lerp_rgb(tint, white, if j < 100 { 110 } else { 42 }),
                        self.glass_alpha(133) as u32,
                    ),
                };
                self.blend_px(x + i, y + j, c.0, c.1, c.2, (cov as u32 * a / 255) as u8);
            }
        }
        self.fill_rect(x + 7, y + 7, w - 14, h - 14, white);
    }

    fn tray_footer(&mut self, x: usize, y: usize, w: usize, h: usize, text: &str) {
        let f = y + h - 43;
        self.fill_rect(x + 7, f, w - 14, 1, LINE);
        self.fill_vgrad(x + 7, f + 1, w - 14, 35, (250, 252, 255), (226, 239, 251));
        let tw = self.font.measure_width(text, 13);
        self.draw_text_aa(x + (w - tw) / 2, f + 10, text, 13, BLUE, tw + 1);
    }
    pub(super) fn draw_power(&mut self, x: usize, y: usize, w: usize, h: usize) {
        self.tray_glass(x, y, w, h);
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
        self.draw_text_bold(x + 81, y + 23, &caption, 16, INK, 206);
        self.draw_text_aa(x + 81, y + 46, detail, 13, (65, 81, 95), 210);
        // Battery shell, terminals and the measured charge.
        let (a, b) = (x + 32, y + 21);
        self.fill_vgrad(a + 9, b - 4, 13, 5, (197, 209, 215), (68, 76, 85));
        self.fill_rect(a, b, 31, 45, (53, 66, 73));
        self.fill_vgrad(a + 1, b + 1, 29, 43, (213, 223, 229), (123, 136, 142));
        self.fill_rect(a + 3, b + 3, 25, 39, (32, 49, 52));
        if let Some(p) = charge {
            let n = (p as usize * 37 + 50) / 100;
            let (top, bot) = if p <= 15 {
                ((253, 144, 61), (202, 42, 21))
            } else {
                ((168, 244, 67), (34, 140, 22))
            };
            if n > 0 {
                self.fill_vgrad(a + 4, b + 41 - n, 23, n, top, bot);
            }
        } else {
            self.draw_text_bold(a + 11, b + 11, "?", 18, WHITE, 14);
        }
        self.fill_rect_alpha(a + 5, b + 2, 6, 41, WHITE, 80);
        self.fill_rect_alpha(a + 12, b + 2, 2, 41, WHITE, 45);
        self.fill_rect(x + 7, y + 80, w - 14, 1, LINE);
        self.draw_text_aa(
            x + 21,
            y + 92,
            "Selecione um plano de energia",
            13,
            BLUE,
            w - 40,
        );
        for (i, label) in PLANS.iter().enumerate() {
            let selected = self.power_mode == i as u8;
            let cy = y + 118 + i * 34;
            let hovered = !selected && self.cursor_x >= x + 16 && self.cursor_x < x + w - 16 && self.cursor_y >= cy && self.cursor_y < cy + 31;
            if selected || hovered {
                gfx::draw_vista_selection_pill(
                    self.back_buf,
                    self.width,
                    self.height,
                    x + 16,
                    cy,
                    w - 32,
                    31,
                    selected,
                );
            }
            for j in -7i32..=7 {
                for k in -7i32..=7 {
                    let d = j * j + k * k;
                    if d <= 42 {
                        let color = if d <= 10 && selected {
                            (24, 131, 216)
                        } else if d >= 30 {
                            (98, 117, 135)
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
            self.draw_text_core(x + 60, cy + 8, label, 13, selected, INK, 255, w - 82);
        }
        if self.controls.expanded {
            self.fill_rect(x + 18, y + 229, w - 36, 1, LINE);
            self.draw_text_aa(x + 23, y + 242, "Animações do Yasmin OS", 13, BLUE, w - 40);
            self.draw_text_aa(
                x + 23,
                y + 266,
                [
                    "Economia  •  até 25 quadros/s",
                    "Equilibrado  •  até 50 quadros/s",
                    "Alto desempenho  •  até 100 quadros/s",
                ][self.power_mode as usize],
                12,
                INK,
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
        let color = if light { WHITE } else { (43, 88, 136) };
        let s = scale;
        self.fill_vgrad(
            x,
            y + 5 * s,
            4 * s,
            6 * s,
            color,
            if light { (168, 198, 225) } else { (20, 46, 78) },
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
        let cx = x + 48;
        let v = audio::volume() as usize;
        let muted = audio::is_muted();
        self.speaker(cx - 15, y + 14, 2, false);
        let label = if muted { format!("Mudo") } else { format!("{}%", v) };
        let lbl_col = if muted { (194, 38, 32) } else { INK };
        let tw = self.font.measure_width(&label, 13);
        self.draw_text_aa(cx - tw / 2, y + 49, &label, 13, lbl_col, 50);
        self.fill_rect(cx - 4, y + 73, 8, 136, (127, 145, 159));
        self.fill_rect(cx - 3, y + 74, 6, 134, (233, 239, 244));
        for j in 0..=10 {
            let tick = if j % 5 == 0 { 9 } else { 5 };
            self.fill_rect(cx - 10 - tick, y + 76 + j * 13, tick, 1, (120, 135, 146));
        }
        let level = (v * 130 + 50) / 100;
        let thumb = y + 206 - level;
        if level > 0 && !muted {
            self.fill_vgrad(cx - 2, thumb, 4, level, (157, 232, 78), (53, 156, 31));
        }
        self.fill_rect(cx - 12, thumb - 6, 24, 13, (46, 93, 132));
        self.fill_vgrad(cx - 11, thumb - 5, 22, 11, (251, 254, 255), (97, 179, 239));
        self.fill_rect(cx - 10, thumb, 20, 1, (64, 150, 208));
        for j in 0..3 {
            self.fill_rect(cx - 3 + j * 3, thumb - 2, 1, 5, (56, 105, 143));
        }
        let mute_hov = self.cursor_x >= cx - 17 && self.cursor_x < cx + 17 && self.cursor_y >= y + 216 && self.cursor_y < y + 244;
        if muted || mute_hov {
            gfx::draw_vista_selection_pill(
                self.back_buf,
                self.width,
                self.height,
                cx - 17,
                y + 216,
                34,
                28,
                muted,
            );
        }
        self.speaker(cx - 7, y + 222, 1, false);
        if self.controls.expanded {
            self.fill_rect(x + 92, y + 18, 1, 217, LINE);
            self.draw_text_aa(x + 110, y + 22, "Alto-falantes", 15, BLUE, 170);
            self.draw_text_aa(x + 110, y + 47, audio::device_name(), 12, INK, w - 123);
            self.draw_text_aa(
                x + 110,
                y + 75,
                if muted {
                    "Som desativado"
                } else {
                    "Som ativado"
                },
                13,
                INK,
                166,
            );
            gfx::draw_vista_selection_pill(
                self.back_buf,
                self.width,
                self.height,
                x + 109,
                y + 100,
                w - 130,
                30,
                false,
            );
            self.draw_text_aa(
                x + 127,
                y + 108,
                if muted {
                    "Ative o som para testar"
                } else {
                    "Testar som"
                },
                12,
                if muted { (88, 103, 120) } else { BLUE },
                147,
            );
            self.fill_rect(x + 108, y + 148, w - 128, 1, LINE);
            self.draw_text_aa(x + 110, y + 164, "Microfone", 14, BLUE, 164);
            let off = audio::is_mic_muted();
            gfx::draw_vista_selection_pill(
                self.back_buf,
                self.width,
                self.height,
                x + 109,
                y + 191,
                w - 130,
                31,
                off,
            );
            self.draw_text_aa(
                x + 122,
                y + 199,
                if off {
                    "Ativar microfone"
                } else {
                    "Silenciar microfone"
                },
                13,
                INK,
                156,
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
        let pct = ((y + 206).saturating_sub(my).min(130) * 100 + 65) / 130;
        if pct != audio::volume() as usize || (pct > 0 && audio::is_muted()) {
            audio::set_volume(pct as u8);
            self.redraw_all(sh);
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
        self.redraw_all(sh);
    }
    pub(super) fn av_key(&mut self, key: KeyEvent, sh: &Shell) -> bool {
        let volume = self.tray_popup == Some(TrayPopup::Audio);
        if !volume && self.tray_popup != Some(TrayPopup::Battery) {
            return false;
        }
        match key {
            KeyEvent::Escape => self.tray_popup = None,
            KeyEvent::Up | KeyEvent::Down if volume => {
                self.volume_step(matches!(key, KeyEvent::Up), sh);
                return true;
            }
            KeyEvent::Char(' ') if volume => audio::toggle_mute(),
            KeyEvent::Up | KeyEvent::Down => {
                self.power_mode =
                    (self.power_mode + if matches!(key, KeyEvent::Up) { 2 } else { 1 }) % 3;
                self.save_theme_to_disk();
            }
            KeyEvent::Enter => self.controls.expanded = !self.controls.expanded,
            _ => {
                self.tray_popup = None;
                self.redraw_all(sh);
                return false;
            }
        }
        self.redraw_all(sh);
        true
    }
    pub(super) fn av_click(&mut self, kind: TrayPopup, x: usize, y: usize, my: usize, sh: &Shell) {
        let (_, _, w, h) = self.tray_popup_rect(kind);
        if (h - 43..h - 7).contains(&y) {
            self.controls.expanded = !self.controls.expanded;
        } else if kind == TrayPopup::Battery {
            if (118..220).contains(&y) && (16..w - 16).contains(&x) {
                self.power_mode = ((y - 118) / 34) as u8;
                self.save_theme_to_disk();
            }
        } else if (22..75).contains(&x) && (67..215).contains(&y) {
            self.controls.dragging = true;
            self.set_slider(my, sh);
            return;
        } else if (28..68).contains(&x) && (216..245).contains(&y) {
            audio::toggle_mute();
        } else if self.controls.expanded && (109..w - 21).contains(&x) {
            if (191..222).contains(&y) {
                audio::toggle_mic_mute();
            }
            if (100..130).contains(&y) && !audio::is_muted() {
                self.system_sound(audio::SystemSound::Start);
            }
        }
        self.redraw_all(sh);
    }
}
