use super::{ClickAction, Desktop, TrayPopup, WindowId, WindowRect};
use crate::{
    arch::idt,
    gui::{gfx, qoi},
    shell::Shell,
};
use alloc::{format, string::String, vec::Vec};

const LEFT: [(&str, &str); 10] = [
    ("Internet", "@INTERNET"),
    ("Email", "@MAIL"),
    ("Central de Boas-Vindas", "welcome"),
    ("Yasmin Media Player", "@MEDIA"),
    ("Yasmin Update", "@UPDATER"),
    ("Calculadora", "CALCWIN.EXE"),
    ("Explorador de Arquivos", "files"),
    ("Bloco de Notas", "notes"),
    ("Prompt de Comando", "@CONSOLE"),
    ("Yasmin Store", "@STORE"),
];
const RIGHT: [(&str, &str); 14] = [
    ("", "welcome"),
    ("Meus arquivos", "user"),
    ("Música", "@MEDIA"),
    ("Jogos e aplicativos", "@STORE"),
    ("Pesquisar", "search"),
    ("Computador", "files"),
    ("Rede", "network"),
    ("Bluetooth", "bluetooth"),
    ("Painel de Controle", "@CONTROLPANEL"),
    ("Personalizar", "@PERSONALIZE"),
    ("Modo Tablet", "tablet"),
    ("Alternar janelas", "flip"),
    ("Boas-Vindas", "welcome"),
    ("Prompt de Comando", "@CONSOLE"),
];

struct Menu {
    left: WindowRect,
    right: WindowRect,
    base: usize,
}
impl Menu {
    fn app(&self, i: usize) -> WindowRect {
        let r = self.left;
        let h = ((r.h - 46) / 10).min(40);
        WindowRect {
            x: r.x + 3,
            y: r.y + 4 + i * h + if i >= 2 { 7 } else { 0 },
            w: r.w - 6,
            h,
        }
    }
    fn link(&self, i: usize) -> WindowRect {
        let r = self.right;
        let h = (r.h - 56) / RIGHT.len();
        WindowRect {
            x: r.x,
            y: r.y + 38 + i * h + 6 * ((i >= 4) as usize + (i >= 8) as usize),
            w: r.w,
            h,
        }
    }
    fn button(&self, i: usize) -> WindowRect {
        let r = self.right;
        let half = (r.w - 22) / 2;
        WindowRect {
            x: r.x + i * half,
            y: self.base,
            w: if i == 2 { r.w - 2 * half } else { half },
            h: 24,
        }
    }
    fn listing(&self, i: usize) -> WindowRect {
        let r = self.left;
        WindowRect {
            x: r.x + 4,
            y: r.y + 28 + i * 27,
            w: r.w - 8,
            h: 27,
        }
    }
    fn capacity(&self) -> usize {
        (self.left.h.saturating_sub(58) / 27).min(19)
    }
    fn option(&self, i: usize) -> WindowRect {
        WindowRect {
            x: self.right.x,
            y: self.base - 82 + i * 26,
            w: self.right.w,
            h: 26,
        }
    }
}

const OPEN_TICKS:u64 = 19;

impl Desktop {
    pub(super) fn start_orb(&mut self, light:u8) {
        if self.is_aurora() {
            let pal = self.ui_palette();
            let x = 6usize;
            let y = self.bar_y + 2;
            let sz = self.bar_h.saturating_sub(4).max(22);
            let bg = if light > 0 || self.menu_open { pal.accent_soft } else { pal.panel_bg };
            self.fill_aurora_round_rect(
                x,
                y,
                sz + 12,
                sz,
                bg,
                if light > 0 || self.menu_open { 235 } else { 190 },
                super::aurora::metrics::SURFACE_RADIUS,
            );
            if light > 0 || self.menu_open {
                self.fill_aurora_round_rect(x + 7, y, sz.saturating_sub(2), 2, pal.accent, 255, 1);
            }
            // Official Yasmin OS logo inside the Aurora Breeze launcher button
            let icon_sz = sz.saturating_sub(4).max(18);
            let ix = x + (sz + 12).saturating_sub(icon_sz) / 2;
            let iy = y + sz.saturating_sub(icon_sz) / 2;
            qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_orb, ix, iy, icon_sz, icon_sz);
            return;
        }
        let x=5usize;
        let y=self.height.saturating_sub(self.theme.start_orb.height);
        if light>0 {
            // Smooth rim glow halo around the Aero orb (Aero #8)
            let (cx,cy)=(x+20,y+20);
            for py in cy.saturating_sub(28)..(cy+28).min(self.height) {
                for px in cx.saturating_sub(28)..(cx+28).min(self.width) {
                    let dist=px.abs_diff(cx).pow(2)+py.abs_diff(cy).pow(2);
                    if (220..784).contains(&dist) {
                        let alpha=(784-dist).pow(2)*usize::from(light)/1_320_000;
                        self.blend_px(px,py,124,188,255,alpha as u8);
                    }
                }
            }
        }
        qoi::blit_rgba(self.back_buf,self.width,self.height,&self.theme.start_orb,x as i32,y as i32);
        if light>0 {
            qoi::blit_rgba_opacity(self.back_buf,self.width,self.height,&self.theme.start_orb_active,x as i32,y as i32,light);
        }
    }

    pub(super) fn start_animation(&self) -> (usize,u8) {
        let elapsed=self.start_open_tick.map_or(OPEN_TICKS,|t|idt::ticks().saturating_sub(t).min(OPEN_TICKS));
        let remaining=OPEN_TICKS-elapsed;
        let eased=remaining.pow(3)*255/OPEN_TICKS.pow(3);
        ((eased as usize*13).div_ceil(255),(255-eased) as u8)
    }

    pub(super) fn advance_start_animation(&mut self)->bool {
        let Some(since)=self.start_open_tick else {return false;};
        if !self.menu_open || idt::ticks().saturating_sub(since)>=OPEN_TICKS {
            self.start_open_tick=None;
        }
        self.menu_open
    }

    fn start_layout(&self) -> Menu {
        let aurora = self.is_aurora();
        let inset = if aurora { super::aurora::metrics::SPACE_2 } else { 7 };
        let column_gap = if aurora { super::aurora::metrics::COLUMN_GAP } else { 6 };
        let right_reserve = if aurora { super::aurora::metrics::SPACE_4 + super::aurora::metrics::SPACE_1 } else { 21 };
        let left_height_reserve = if aurora { 48 } else { 47 };
        let footer_reserve = if aurora { super::aurora::metrics::SPACE_4 * 2 } else { 32 };
        let left = WindowRect {
            x: self.menu_x + inset,
            y: self.menu_y + if aurora { inset } else { 8 },
            w: self.menu_w * 61 / 100,
            h: self.menu_h.saturating_sub(left_height_reserve),
        };
        let right = WindowRect {
            x: left.x + left.w + column_gap,
            y: self.menu_y + if aurora { super::aurora::metrics::SPACE_1 } else { 0 },
            w: self.menu_w.saturating_sub(left.w + right_reserve),
            h: self.menu_h.saturating_sub(36),
        };
        Menu {
            left,
            right,
            base: self.menu_y + self.menu_h.saturating_sub(footer_reserve),
        }
    }
    pub fn dismiss_start(&mut self) {
        self.menu_open = false;
        self.start_open_tick = None;
        self.all_programs_open = false;
        self.start_rows.clear();
        self.start_offset = 0;
        self.start_selected = 0;
        self.menu_hover = None;
        self.start_search.clear();
        self.power_options = false;
        self.taskbar_hover = None;
    }
    pub(super) fn open_start(&mut self) {
        self.dismiss_start();
        self.tray_popup = None;
        self.menu_open = true;
        self.start_open_tick = (!self.visual.reduce_motion).then(idt::ticks);
    }

    pub fn toggle_start(&mut self, sh: &Shell) {
        self.hyper_quick_open = false;
        self.hyper_notif_open = false;
        if self.tablet_mode {
            let has_visible = self.z_order.iter().any(|&id| {
                !self.minimized[id.index()] && self.win_workspace[id.index()] == self.active_workspace
            });
            self.tray_popup = None;
            self.tablet.power_menu = false;
            self.tablet.start_open = if self.tablet.start_open && has_visible {
                false
            } else {
                true
            };
            self.redraw_all(sh);
            return;
        }
        if self.menu_open { self.dismiss_start(); }
        else { self.open_start(); }
        self.redraw_all(sh);
    }

    pub(super) fn refresh_start_rows(&mut self) {
        self.start_selected = 0;
        self.start_offset = 0;
        self.menu_hover = None;
        self.power_options = false;
        self.start_rows = if self.all_programs_open || !self.start_search.is_empty() {
            self.start_listing()
        } else {
            Vec::new()
        };
    }

    pub(super) fn scroll_start_rows(&mut self, delta: i8, sh: &Shell) {
        let cap = self.start_layout().capacity().max(1);
        if self.power_options || self.start_rows.len() <= cap { return; }
        let offset = self.start_offset.saturating_add_signed(delta.signum() as isize)
            .min(self.start_rows.len() - cap);
        if offset == self.start_offset { return; }
        let row = self.start_selected.saturating_sub(self.start_offset);
        self.start_offset = offset;
        self.start_selected = offset + row.min(cap - 1);
        self.menu_hover = None;
        self.redraw_all(sh);
    }

    pub(super) fn move_start_selection(&mut self, down: bool, sh: &Shell) {
        if self.start_rows.is_empty() || self.power_options { return; }
        let cap = self.start_layout().capacity().max(1);
        self.start_selected = if down {
            (self.start_selected + 1).min(self.start_rows.len() - 1)
        } else {
            self.start_selected.saturating_sub(1)
        };
        self.start_offset = self.start_offset.min(self.start_selected)
            .max((self.start_selected + 1).saturating_sub(cap));
        self.menu_hover = None;
        self.redraw_all(sh);
    }

    fn start_listing(&self) -> Vec<(String, String)> {
        if !self.start_search.is_empty() {
            return self.search_start_matches();
        }
        let mut items: Vec<_> = self
            .menu_apps()
            .into_iter()
            .map(|a| (a.name, a.exe_name))
            .collect();
        for (name, exe) in LEFT {
            if !items
                .iter()
                .any(|(_, target)| target.eq_ignore_ascii_case(exe))
            {
                items.push((name.into(), exe.into()));
            }
        }
        items
    }
    fn menu_glass(&mut self) {
        let (x, y, w, h) = (self.menu_x, self.menu_y, self.menu_w, self.menu_h);
        if w < 3 || h < 3 {
            return;
        }
        if self.is_aurora() {
            let pal = self.ui_palette();
            let radius = super::aurora::metrics::SURFACE_RADIUS as usize;
            gfx::draw_soft_shadow(
                self.back_buf,
                self.width,
                self.height,
                x as i32,
                y as i32,
                w as i32,
                h as i32,
                self.bar_y,
                true,
            );
            for j in 0..h {
                let in_corner_y = j < radius || j + radius >= h;
                if !in_corner_y && w > 2 {
                    let row_col = if j <= 2 { pal.accent } else { pal.window_bg };
                    self.blend_px(x, y + j, pal.border.0, pal.border.1, pal.border.2, 246);
                    self.fill_rect_alpha(x + 1, y + j, w - 2, 1, row_col, 246);
                    self.blend_px(x + w - 1, y + j, pal.border.0, pal.border.1, pal.border.2, 246);
                    continue;
                }
                for i in 0..w {
                    let cov = gfx::rrect_coverage(
                        i as i32,
                        j as i32,
                        w as i32,
                        h as i32,
                        radius as i32,
                        2,
                    );
                    if cov == 0 {
                        continue;
                    }
                    let is_edge = i == 0 || i == w - 1 || j == 0 || j == h - 1 || cov < 160;
                    let c = if j <= 2 {
                        pal.accent
                    } else if is_edge {
                        pal.border
                    } else {
                        pal.window_bg
                    };
                    self.blend_px(x + i, y + j, c.0, c.1, c.2, ((cov as u32 * 246) / 255) as u8);
                }
            }
            return;
        }
        gfx::draw_soft_shadow(
            self.back_buf,
            self.width,
            self.height,
            x as i32,
            y as i32,
            w as i32,
            h as i32,
            self.bar_y,
            true,
        );
        self.blur_rect(x, y, w, h, self.aero.blur);
        let (tint, _) = self.glass_tint_colors();
        for j in 0..h {
            let t = (j * 255 / h) as u32;
            let base = gfx::lerp_rgb((49, 58, 63), (3, 10, 14), t);
            let base = gfx::lerp_rgb(base, tint, if self.auto_glass { 62 } else { 26 });
            let alpha = self.glass_alpha(156 + t / 5);
            for i in 0..w {
                let cov = gfx::rrect_coverage(i as i32, j as i32, w as i32, h as i32, 7, 2);
                if cov == 0 {
                    continue;
                }
                let (c, a) = if i == 0 || i == w - 1 || j == 0 || j == h - 1 || cov < 140 {
                    ((7, 12, 15), 234)
                } else if i == 1 || i == w - 2 || j == 1 || j == h - 2 {
                    ((231, 249, 255), 86)
                } else {
                    let shine = if j < h / 4 + i / 10 { 15 } else { 0 }
                        + if (w - 30..w + 12).contains(&(i + j / 3)) {
                            9
                        } else {
                            0
                        };
                    (gfx::lerp_rgb(base, (246, 253, 255), shine), alpha)
                };
                self.blend_px(
                    x + i,
                    y + j,
                    c.0,
                    c.1,
                    c.2,
                    (a as u32 * cov as u32 / 255) as u8,
                );
            }
        }
    }
    fn start_highlight(&mut self, r: WindowRect, light: bool) {
        if self.is_aurora() {
            let pal = self.ui_palette();
            let pressed = self.aurora_control_pressed(r);
            let fill = if pressed { gfx::lerp_rgb(pal.accent_soft, pal.accent, 92) } else { pal.accent_soft };
            self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, fill, 240, 6);
            self.fill_aurora_round_rect(r.x, r.y + 5, 2, r.h.saturating_sub(10), pal.accent, 255, 1);
            return;
        }
        if light {
            gfx::draw_yasmin_pill(
                self.back_buf,
                self.width,
                self.height,
                r.x,
                r.y,
                r.w,
                r.h,
                true,
                true,
                self.dark_theme,
            );
            self.fill_rect_alpha(r.x + 2, r.y + 1, r.w.saturating_sub(4), 1, (255, 255, 255), 160);
        } else {
            self.fill_rect_alpha(r.x, r.y, r.w, r.h, (24, 18, 42), 165);
            self.fill_rect_alpha(r.x + 1, r.y + 1, r.w - 2, r.h - 2, (194, 168, 255), 115);
            self.fill_rect_alpha(r.x + 2, r.y + 2, r.w - 4, r.h - 4, (56, 38, 102), 162);
            self.fill_rect_alpha(r.x + 2, r.y + 2, r.w - 4, r.h / 2 - 2, (238, 228, 255), 42);
            self.fill_rect_alpha(r.x + 2, r.y + 4, 2, r.h.saturating_sub(8), (194, 160, 255), 235);
        }
    }
    fn start_icon(&mut self, i: usize, x: usize, y: usize, s: usize) {
        if s >= 28 {
            let x = x + (s - 28) / 2;
            let y = y + (s - 28) / 2;
            match i {
                1 => {
                    self.fill_rect(x, y + 4, 28, 21, (36, 98, 156));
                    self.fill_vgrad(x + 1, y + 5, 26, 19, (250, 255, 255), (106, 193, 255));
                    for j in 0usize..26 {
                        self.fill_rect(
                            x + 1 + j,
                            y + 16 - j.abs_diff(13) * 4 / 5,
                            1,
                            2,
                            (46, 117, 177),
                        );
                    }
                    self.fill_vgrad(x + 18, y + 14, 10, 11, (255, 233, 110), (223, 111, 6));
                    self.draw_text_bold(x + 19, y + 13, "@", 9, (255, 255, 255), 10);
                    return;
                }
                3 => {
                    self.fill_rect(x, y + 2, 28, 24, (44, 95, 141));
                    self.fill_vgrad(x + 1, y + 3, 26, 22, (142, 229, 255), (5, 95, 161));
                    for j in 0usize..24 {
                        for k in 0usize..24 {
                            let d = j.abs_diff(12).pow(2) + k.abs_diff(12).pow(2);
                            if d < 133 {
                                let c = if d >= 105 {
                                    (242, 249, 255)
                                } else {
                                    gfx::lerp_rgb((255, 221, 79), (223, 57, 7), (k * 10) as u32)
                                };
                                self.put_px(x + 2 + j, y + 2 + k, c.0, c.1, c.2);
                            }
                        }
                    }
                    for d in 0..10 {
                        self.fill_rect(
                            x + 11 + d,
                            y + 8 + d * 2 / 3,
                            1,
                            13 - 2 * (d * 2 / 3),
                            (255, 255, 255),
                        );
                    }
                    return;
                }
                5 => {
                    self.fill_vgrad(x + 3, y, 22, 28, (45, 97, 145), (8, 49, 93));
                    self.fill_vgrad(x + 5, y + 2, 18, 7, (170, 198, 159), (235, 250, 203));
                    for k in 0..12 {
                        self.fill_vgrad(
                            x + 5 + k % 4 * 5,
                            y + 11 + k / 4 * 5,
                            4,
                            4,
                            if k % 4 == 3 {
                                (255, 172, 68)
                            } else {
                                (244, 251, 255)
                            },
                            (118, 161, 199),
                        );
                    }
                    return;
                }
                _ => {}
            }
        }
        let icon = match i {
            0 => &self.theme.firefox,
            1 | 7 => &self.theme.notepad,
            2 => &self.theme.computer,
            3 => &self.theme.winapp,
            4 => &self.theme.logo_orb,
            5 => &self.theme.control,
            6 => &self.theme.folder,
            8 => &self.theme.console,
            _ => &self.theme.start_orb,
        };
        qoi::blit_fit(self.back_buf, self.width, self.height, icon, x, y, s, s);
    }
    fn menu_left(&mut self, m: &Menu) {
        let l = m.left;
        let aurora = self.is_aurora();
        let pal = self.ui_palette();
        let ink = if aurora { pal.text } else { (17, 22, 27) };
        if aurora {
            self.fill_rect(l.x, l.y, l.w, l.h, pal.border);
            self.fill_rect(l.x + 1, l.y + 1, l.w - 2, l.h - 2, pal.surface);
            self.fill_rect(l.x + 1, l.y + 1, l.w - 2, 2, pal.accent);
        } else {
            self.fill_rect(l.x, l.y + 2, l.w, l.h - 4, (97, 104, 109));
            self.fill_rect(l.x + 2, l.y, l.w - 4, l.h, (97, 104, 109));
            self.fill_rect(l.x + 1, l.y + 2, l.w - 2, l.h - 4, (255, 255, 255));
            self.fill_rect(l.x + 3, l.y + 1, l.w - 6, l.h - 2, (255, 255, 255));
        }
        if self.all_programs_open || !self.start_search.is_empty() {
            let rows = &self.start_rows;
            let title = if rows.is_empty() {
                "Nenhum resultado"
            } else if self.start_search.is_empty() {
                "Todos os Programas"
            } else {
                "Resultados da pesquisa"
            };
            let total = rows.len();
            let end = (self.start_offset + m.capacity()).min(total);
            let paged = aurora && total > m.capacity();
            self.draw_text_bold(l.x + 12, l.y + 7, title, 12, if aurora { pal.text } else { (24, 70, 116) },
                l.w.saturating_sub(if paged { 82 } else { 24 }));
            if paged {
                let position = format!("{}/{}", self.start_selected + 1, total);
                self.draw_text_aa(l.x + l.w - 65, l.y + 7, &position, 11, pal.text_muted, 60);
            }
            for index in self.start_offset..end {
                let (name, target) = &self.start_rows[index];
                let name = if aurora && target.starts_with("C:/") {
                    String::from(target.rsplit('/').next().unwrap_or(name.as_str()))
                } else {
                    name.clone()
                };
                let i = index - self.start_offset;
                let r = m.listing(i);
                if self.menu_hover == Some((false, 50 + i)) || (aurora && index == self.start_selected) {
                    self.start_highlight(r, true);
                }
                qoi::blit_fit(
                    self.back_buf,
                    self.width,
                    self.height,
                    match self.start_rows[index].1.as_str() {
                        "files" | "user" => &self.theme.folder,
                        "notes" | "@NOTEPAD" => &self.theme.notepad,
                        "@CONSOLE" => &self.theme.console_mini,
                        "@INTERNET" | "@FIREFOX" => &self.theme.browser_mini,
                        "@CONTROLPANEL" | "@PERSONALIZE" => &self.theme.control_mini,
                        path if path.starts_with("C:/") => &self.theme.file,
                        app if app.starts_with('@') => &self.theme.logo_mini,
                        _ => &self.theme.winapp_mini,
                    },
                    r.x + 6,
                    r.y + 4,
                    18,
                    18,
                );
                let is_match = !self.start_search.is_empty()
                    && name.to_lowercase().contains(&self.start_search.trim().to_lowercase());
                if is_match {
                    self.draw_text_bold(r.x + 32, r.y + 6, &name, 12, if aurora { pal.text } else { (96, 52, 198) }, r.w - 36);
                } else {
                    self.draw_text_aa(r.x + 32, r.y + 6, &name, 12, ink, r.w - 36);
                }
            }
        } else {
            for (i, (label, _)) in LEFT.iter().enumerate() {
                let r = m.app(i);
                if i == 2 {
                    self.fill_rect(l.x + 9, r.y - 4, l.w - 18, 1, if aurora { pal.border } else { (214, 218, 222) });
                }
                if self.menu_hover == Some((false, i)) {
                    self.start_highlight(r, true);
                }
                let sz = 32.min(r.h - 3);
                self.start_icon(i, r.x + 3, r.y + (r.h - sz) / 2, sz);
                let ty = r.y + r.h / 2;
                if i < 2 && r.h >= 29 {
                    self.draw_text_bold(r.x + 41, ty - 14, label, 12, ink, r.w - 46);
                    self.draw_text_aa(
                        r.x + 41,
                        ty,
                        if i == 0 {
                            if crate::subsystems::linux::is_netsurf_available() {
                                "NetSurf Browser"
                            } else {
                                "Mozilla Firefox"
                            }
                        } else {
                            "Yasmin Mail"
                        },
                        12,
                        if aurora { pal.text_muted } else { (100, 103, 106) },
                        r.w - 46,
                    );
                } else {
                    self.draw_text_aa(r.x + 41, ty - 7, label, 13, ink, r.w - 46);
                }
            }
        }
        let ap = l.y + l.h - 28;
        self.fill_rect(l.x + 9, ap - 1, l.w - 18, 1, if aurora { pal.border } else { (213, 218, 222) });
        if self.menu_hover == Some((false, 90)) {
            self.start_highlight(
                WindowRect {
                    x: l.x + 3,
                    y: ap,
                    w: l.w - 6,
                    h: 25,
                },
                true,
            );
        }
        let back = self.all_programs_open || !self.start_search.is_empty();
        for i in 0..5 {
            self.fill_rect(
                l.x + if back { 14 - i } else { 10 + i },
                ap + 9 + i,
                1,
                9 - 2 * i,
                ink,
            );
        }
        self.draw_text_bold(
            l.x + 38,
            ap + 6,
            if back { "Voltar" } else { "Todos os Programas" },
            12,
            ink,
            l.w - 48,
        );
        let y = m.base;
        let search_active = !self.start_search.is_empty();
        if aurora {
            let rim = if search_active { pal.accent } else { pal.border };
            self.fill_aurora_round_rect(l.x, y, l.w, 26, rim, 240, 6);
            self.fill_aurora_round_rect(l.x + 1, y + 1, l.w - 2, 24, pal.surface, 255, 5);
            if search_active {
                self.fill_aurora_round_rect(l.x + 2, y + 23, l.w - 4, 2, pal.accent, 255, 1);
            }
            if !search_active {
                self.draw_text_aa(
                    l.x + 10,
                    y + 6,
                    "Pesquisar apps (Kickoff)...",
                    super::aurora::metrics::FONT_SMALL,
                    pal.text_muted,
                    l.w - 32,
                );
            } else {
                self.draw_text_bold(l.x + 10, y + 6, &self.start_search.clone(), 12, pal.text, l.w - 32);
            }
            let cx = l.x + l.w - 13;
            for i in 0usize..9 {
                for j in 0usize..9 {
                    let d = i.abs_diff(4).pow(2) + j.abs_diff(4).pow(2);
                    if (9..=18).contains(&d) {
                        self.put_px(cx + i - 4, y + 6 + j, pal.accent.0, pal.accent.1, pal.accent.2);
                    }
                }
            }
            for i in 0..5 {
                self.fill_rect(cx - 4 - i, y + 13 + i, 2, 2, pal.accent);
            }
        } else {
            self.fill_rect(l.x, y, l.w, 24, if search_active { (112, 64, 216) } else { (62, 54, 88) });
            self.fill_vgrad(
                l.x + 1,
                y + 1,
                l.w - 2,
                22,
                if search_active { (238, 232, 255) } else { (232, 230, 242) },
                (255, 255, 255),
            );
            self.fill_rect(l.x + 2, y + 4, l.w - 4, 18, (255, 255, 255));
            if !search_active {
                self.draw_text_aa(
                    l.x + 7,
                    y + 5,
                    "Iniciar pesquisa",
                    12,
                    (108, 108, 124),
                    l.w - 32,
                );
            } else {
                self.draw_text_bold(
                    l.x + 7,
                    y + 5,
                    &self.start_search.clone(),
                    12,
                    ink,
                    l.w - 32,
                );
            }
            let cx = l.x + l.w - 13;
            for i in 0usize..9 {
                for j in 0usize..9 {
                    let d = i.abs_diff(4).pow(2) + j.abs_diff(4).pow(2);
                    if (9..=18).contains(&d) {
                        self.put_px(cx + i - 4, y + 6 + j, 104, 56, 212);
                    }
                }
            }
            for i in 0..5 {
                self.fill_rect(cx - 4 - i, y + 13 + i, 2, 2, (96, 52, 198));
            }
        }
    }
    fn menu_right(&mut self, m: &Menu) {
        let r = m.right;
        let aurora = self.is_aurora();
        let pal = self.ui_palette();
        if aurora {
            // Clean KDE Plasma 6 Kickoff right sidebar surface + inline circular badge
            self.fill_aurora_round_rect(r.x.saturating_sub(2), r.y + 4, r.w + 4, self.menu_h.saturating_sub(14), pal.sidebar, 210, 8);
            self.fill_rect(r.x.saturating_sub(2), r.y + 8, 1, self.menu_h.saturating_sub(22), pal.border);
            let ax = r.x + 10;
            let ay = r.y + 8;
            let badge_sz = 26usize;
            self.fill_aurora_round_rect(ax, ay, badge_sz, badge_sz, pal.accent_soft, 240, 13);
            let icon = match self.menu_hover {
                Some((true, 1)) => &self.theme.folder,
                Some((true, 5)) => &self.theme.computer,
                Some((true, 6 | 7)) => &self.theme.browser,
                Some((true, 8 | 9)) => &self.theme.control,
                _ => &self.theme.logo_orb,
            };
            qoi::blit_fit(self.back_buf, self.width, self.height, icon, ax + 3, ay + 3, badge_sz - 6, badge_sz - 6);
        } else {
            let x = r.x + (r.w - 56) / 2;
            let y = r.y - 23;
            if self.menu_hover == Some((true, 5)) {
                qoi::blit_fit(
                    self.back_buf,
                    self.width,
                    self.height,
                    &self.theme.computer,
                    x - 4,
                    y - 4,
                    64,
                    64,
                );
            } else {
                gfx::draw_soft_shadow(
                    self.back_buf,
                    self.width,
                    self.height,
                    x as i32,
                    y as i32,
                    56,
                    56,
                    self.bar_y,
                    true,
                );
                self.fill_vgrad(x, y, 56, 56, (252, 255, 255), (117, 145, 158));
                self.fill_vgrad(x + 2, y + 2, 52, 52, (129, 158, 176), (237, 249, 255));
                self.fill_vgrad(x + 4, y + 4, 48, 48, (43, 93, 134), (12, 28, 48));
                let icon = match self.menu_hover {
                    Some((true, 1)) => &self.theme.folder,
                    Some((true, 5)) => &self.theme.computer,
                    Some((true, 6 | 7)) => &self.theme.browser,
                    Some((true, 8 | 9)) => &self.theme.control,
                    _ => &self.theme.logo_orb,
                };
                qoi::blit_fit(
                    self.back_buf,
                    self.width,
                    self.height,
                    icon,
                    x + 5,
                    y + 5,
                    46,
                    46,
                );
                self.fill_rect_alpha(x + 4, y + 4, 48, 20, (255, 255, 255), 28);
            }
        }
        let user = self.user_name.clone();
        for (i, (name, _)) in RIGHT.iter().enumerate() {
            let b = m.link(i);
            if i == 4 || i == 8 {
                if aurora {
                    self.fill_rect(b.x + 6, b.y - 4, b.w - 12, 1, pal.border);
                } else {
                    self.fill_rect_alpha(b.x + 5, b.y - 4, b.w - 10, 1, (0, 0, 0), 105);
                    self.fill_rect_alpha(b.x + 5, b.y - 3, b.w - 10, 1, (223, 239, 255), 53);
                }
            }
            if self.menu_hover == Some((true, i)) {
                if aurora {
                    self.start_highlight(b, true);
                } else {
                    self.start_highlight(b, false);
                }
            }
            if aurora {
                self.draw_text_aa(
                    b.x + 9,
                    b.y + b.h.saturating_sub(14) / 2,
                    if i == 0 { &user } else { name },
                    12,
                    pal.text,
                    b.w - 13,
                );
            } else {
                self.draw_text_shadow(
                    b.x + 9,
                    b.y + b.h.saturating_sub(14) / 2,
                    if i == 0 { &user } else { name },
                    12,
                    (255, 255, 255),
                    b.w - 13,
                );
            }
        }
        let white = (248, 253, 255);
        for i in 0..3 {
            let b = m.button(i);
            let hot = self.menu_hover == Some((true, 99 - i));
            let icon_col = if aurora {
                if hot && i == 0 {
                    (255, 255, 255)
                } else {
                    pal.text
                }
            } else {
                white
            };
            if aurora {
                let bg = if hot {
                    if i == 0 {
                        pal.danger
                    } else if self.aurora_control_pressed(b) {
                        gfx::lerp_rgb(pal.accent_soft, pal.accent, 92)
                    } else {
                        pal.accent_soft
                    }
                } else {
                    pal.surface
                };
                let edge = if hot && i == 0 { pal.danger } else if hot { pal.accent } else { pal.border };
                self.fill_aurora_round_rect(b.x, b.y, b.w, b.h, edge, 235, 6);
                self.fill_aurora_round_rect(b.x + 1, b.y + 1, b.w - 2, b.h - 2, bg, 246, 5);
            } else {
                self.fill_rect_alpha(b.x, b.y, b.w, b.h, (3, 9, 14), 206);
                self.fill_rect_alpha(b.x + 1, b.y + 1, b.w - 2, b.h - 2, white, 132);
                let c = match (i, hot) {
                    (0, true) => (194, 64, 17),
                    (0, false) => (74, 55, 26),
                    (_, true) => (116, 68, 212),
                    _ => (24, 22, 36),
                };
                self.fill_rect_alpha(b.x + 2, b.y + 2, b.w - 4, b.h - 4, c, 214);
                for dy in 0..10 {
                    self.fill_rect_alpha(
                        b.x + 2,
                        b.y + 2 + dy,
                        b.w - 4,
                        1,
                        white,
                        (112 - 7 * dy) as u8,
                    );
                    self.fill_rect_alpha(b.x + 2, b.y + 12 + dy, b.w - 4, 1, white, (dy * 4) as u8);
                }
            }
            let cx = b.x + b.w / 2;
            let cy = b.y + 12;
            let white = icon_col;
            match i {
                0 => {
                    for u in 0usize..15 {
                        for v in 0usize..15 {
                            let d = u.abs_diff(7).pow(2) + v.abs_diff(7).pow(2);
                            if (23..=38).contains(&d) && (v >= 7 || u.abs_diff(7) > 2) {
                                self.fill_rect(cx + u - 7, cy + v - 7, 1, 1, white);
                            }
                        }
                    }
                    self.fill_rect(cx, cy - 7, 2, 7, white);
                }
                1 => {
                    self.fill_rect(cx - 3, cy - 6, 7, 7, white);
                    self.fill_rect(cx - 2, cy - 5, 5, 6, (54, 61, 69));
                    self.fill_vgrad(cx - 5, cy - 1, 11, 7, white, (167, 187, 198));
                    self.fill_rect(cx, cy + 1, 1, 3, (33, 47, 60));
                }
                _ => {
                    for d in 0..4 {
                        self.fill_rect(cx - 2 + d, cy - 3 + d, 1, 7 - 2 * d, white);
                    }
                }
            }
        }
        if self.power_options {
            self.fill_rect(r.x - 1, m.base - 83, r.w + 2, 80, (62, 46, 108));
            for (i, label) in ["Bloquear", "Reiniciar", "Desligar"].iter().enumerate() {
                let b = m.option(i);
                let hov = self.menu_hover == Some((true, 80 + i));
                if self.is_aurora() {
                    let pal = self.ui_palette();
                    let pressed = hov && self.aurora_control_pressed(b);
                    let fill = if pressed { gfx::lerp_rgb(pal.accent_soft, pal.accent, 92) } else if hov { pal.accent_soft } else { pal.surface };
                    self.fill_aurora_round_rect(b.x, b.y, b.w, b.h, fill, 246, 6);
                    if hov { self.fill_aurora_round_rect(b.x, b.y + 4, 2, b.h.saturating_sub(8), pal.accent, 255, 1); }
                    self.draw_text_bold(b.x + 10, b.y + 6, label, 12, pal.text, b.w - 18);
                } else {
                    self.fill_rect(b.x, b.y, b.w, b.h, if hov { (232, 222, 255) } else { (249, 248, 253) });
                    if hov { self.start_highlight(b, true); }
                    self.draw_text_bold(b.x + 10, b.y + 6, label, 12, (28, 22, 48), b.w - 18);
                }
            }
        }
    }
    fn paint_start_menu(&mut self) {
        let m = self.start_layout();
        self.menu_glass();
        self.menu_left(&m);
        self.menu_right(&m);
    }

    pub(super) fn draw_start_menu_inner(&mut self) {
        let (shift,opacity) = self.start_animation();
        if opacity == 255 {
            self.paint_start_menu();
        } else if opacity != 0 {
            // Include the account portrait and its shadow above the menu.
            // The taskbar is restored below the slide boundary at every frame.
            let left = self.menu_x.saturating_sub(12);
            let top = self.menu_y.saturating_sub(36);
            let width = (self.menu_x + self.menu_w + 12).min(self.width) - left;
            let rows = self.height - top;
            let mut backdrop = core::mem::take(&mut self.start_backdrop);
            backdrop.clear();
            for j in 0..rows {
                let offset = (top + j) * self.width + left;
                backdrop.extend_from_slice(&self.back_buf[offset..offset + width]);
            }
            self.menu_y += shift;
            self.paint_start_menu();
            self.menu_y -= shift;
            for j in 0..rows {
                let offset = (top + j) * self.width + left;
                let pixels = &mut self.back_buf[offset..offset + width];
                let background = &backdrop[j * width..(j + 1) * width];
                if top + j >= self.bar_y {
                    pixels.copy_from_slice(background);
                    continue;
                }
                for (pixel, &base) in pixels.iter_mut().zip(background) {
                    let painted = *pixel;
                    if painted != base {
                        *pixel = gfx::blend_u32(base, (painted >> 16) as u8,
                            (painted >> 8) as u8, painted as u8, opacity);
                    }
                }
            }
            self.start_backdrop = backdrop;
        }
        self.start_orb(opacity);
    }

    pub(super) fn hit_start_menu(&self, x: usize, y: usize) -> Option<(bool, usize)> {
        let (shift,opacity)=self.start_animation();
        if y>=self.bar_y || opacity<72{return None;}
        let y=y.checked_sub(shift)?;
        let m = self.start_layout();
        for i in 0..3 {
            if m.button(i).contains(x, y) {
                return Some((true, 99 - i));
            }
            if self.power_options && m.option(i).contains(x, y) {
                return Some((true, 80 + i));
            }
        }
        for i in 0..RIGHT.len() {
            if m.link(i).contains(x, y) {
                return Some((true, i));
            }
        }
        if m.left.contains(x, y) {
            if y >= m.left.y + m.left.h - 28 {
                return Some((false, 90));
            }
            if self.all_programs_open || !self.start_search.is_empty() {
                for i in 0..m.capacity() {
                    if m.listing(i).contains(x, y) && self.start_offset + i < self.start_rows.len() {
                        return Some((false, 50 + i));
                    }
                }
            } else {
                for i in 0..LEFT.len() {
                    if m.app(i).contains(x, y) {
                        return Some((false, i));
                    }
                }
            }
        }
        None
    }
    pub(super) fn start_click(&mut self, x: usize, y: usize, sh: &Shell) -> Option<ClickAction> {
        let hit = self.hit_start_menu(x, y);
        self.menu_hover = None;
        if hit == Some((true, 97)) {
            self.power_options = !self.power_options;
            self.redraw_all(sh);
            return Some(ClickAction::None);
        }
        self.power_options = false;
        let Some((right, i)) = hit else {
            if x < self.menu_x + self.menu_w && y >= self.menu_y && y < self.bar_y {
                self.redraw_all(sh);
                return Some(ClickAction::None);
            }
            self.dismiss_start();
            self.redraw_all(sh);
            return None;
        };
        if !right && i == 90 {
            self.all_programs_open = !self.all_programs_open && self.start_search.is_empty();
            self.start_search.clear();
            self.refresh_start_rows();
            self.redraw_all(sh);
            return Some(ClickAction::None);
        }
        if right && i == 4 {
            self.start_search.clear();
            self.all_programs_open = false;
            self.refresh_start_rows();
            self.redraw_all(sh);
            return Some(ClickAction::None);
        }
        let target: String = match (right, i) {
            (true, 99 | 82) => return Some(ClickAction::Shutdown),
            (true, 81) => return Some(ClickAction::Reboot),
            (true, 98 | 80) => {
                self.dismiss_start();
                self.lock_session(sh);
                return Some(ClickAction::None);
            }
            (true, i) => RIGHT[i].1.into(),
            (false, 50..) => self
                .start_rows
                .get(self.start_offset + i - 50)
                .map(|a| a.1.clone())
                .unwrap_or_default(),
            _ => LEFT[i].1.into(),
        };
        self.activate_start_target(target, sh)
    }

    pub(super) fn activate_start_target(&mut self, target: String, sh: &Shell) -> Option<ClickAction> {
        self.dismiss_start();
        match target.as_str() {
            "user" => {
                if let Ok(dir) = self.profile_dir() {
                    let user: String = self.user_name.chars().take(8).collect();
                    self.explorer.cwd_path = format!("C:\\USERS\\{}", user);
                    self.explorer.cwd_cluster = dir;
                }
                self.explorer.refresh();
                self.open_or_focus(WindowId::Explorer, sh);
            }
            "files" => {
                self.explorer.go_root();
                self.open_or_focus(WindowId::Explorer, sh);
            }
            "welcome" => self.open_or_focus(WindowId::SysMonitor, sh),
            "notes" => self.open_or_focus(WindowId::Notepad, sh),
            "tablet" => self.set_tablet_mode(true, sh),
            "flip" => self.step_flip3d(sh),
            "network" | "bluetooth" => {
                self.tray_popup = Some(if target == "network" {
                    TrayPopup::Network
                } else {
                    TrayPopup::Bluetooth
                });
                self.redraw_all(sh);
            }
            _ => {
                let action = self.launch_search_target(&target, sh);
                self.redraw_all(sh);
                return Some(action);
            }
        }
        Some(ClickAction::None)
    }
}
