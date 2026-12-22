use super::{Desktop, KeyEvent, WindowId, WindowRect, clock_vec};
use crate::{
    arch::{cpu_meter, idt},
    drivers::{mouse::MouseSnapshot, rtc},
    gui::{gfx, qoi},
    memory::pmm,
    shell::Shell,
};
use alloc::{borrow::ToOwned, format, string::String};

const NAMES: [&str; 6] = [
    "Relógio",
    "Clima",
    "Calendário",
    "Fotos",
    "Notas",
    "CPU e RAM",
];
const HEIGHT: [usize; 6] = [136, 70, 148, 104, 121, 100];
const GALLERY_H: usize = 396;
const WHITE: (u8, u8, u8) = (255, 255, 255);
const INK: (u8, u8, u8) = (18, 37, 51);

pub(super) struct Sidebar {
    pub(super) mask: u8,
    pub(super) note: String,
    pub(super) gallery: bool,
    hover: Option<usize>,
    selected: Option<usize>,
    pub(super) floating: [Option<(usize, usize)>; 6],
    drag: Option<(usize, usize, usize, usize, usize)>,
    editing: bool,
    query: String,
    page: usize,
    slide: usize,
    last_clock_sec: u8,
    last_cal_key: (u16, u8, u8),
    last_slide_idx: usize,
    last_meter: (u8, u8),
    meter_skip: bool,
}
impl Default for Sidebar {
    fn default() -> Self {
        Self {
            mask: 63,
            note: String::new(),
            gallery: false,
            hover: None,
            selected: None,
            floating: [None; 6],
            drag: None,
            editing: false,
            query: String::new(),
            page: 0,
            slide: 0,
            last_clock_sec: u8::MAX,
            last_cal_key: (0, 0, 0),
            last_slide_idx: usize::MAX,
            last_meter: (u8::MAX, u8::MAX),
            meter_skip: false,
        }
    }
}

impl Desktop {
    fn face(t: &crate::gui::theme::ThemeAssets, i: usize, slide: usize) -> &qoi::RgbaImage {
        match i {
            0 => &t.clock_face,
            1 => &t.weather,
            2 => &t.calendar_bg,
            3 => {
                if (idt::ticks() / 1500) as usize % 2 == slide {
                    &t.palm
                } else {
                    &t.sunset
                }
            }
            4 => &t.note,
            _ => &t.meter_bg,
        }
    }
    fn sidebar_layout(&self) -> ([Option<usize>; 6], usize) {
        let mut positions = [None; 6];
        let mut page = 0;
        let mut y = 40;
        for (i, h) in HEIGHT.iter().enumerate() {
            if self.sidebar.mask & (1 << i) == 0 || self.sidebar.floating[i].is_some() {
                continue;
            }
            if y + h > self.bar_y && y > 40 {
                page += 1;
                y = 40;
            }
            if self.sidebar.page == page {
                positions[i] = Some(y);
            }
            y += h + 7;
        }
        (positions, page)
    }
    fn sidebar_glass(&mut self, y: usize, h: usize) {
        let x = self.width - self.sidebar_w;
        self.restore_wallpaper_rect(x, y, self.sidebar_w, h);
        for u in 0..self.sidebar_w {
            let alpha = (12 + u * u * 103 / (self.sidebar_w * self.sidebar_w)) as u8;
            self.fill_rect_alpha(x + u, y, 1, h, (2, 19, 30), alpha);
        }
        self.fill_rect_alpha(x, y, 1, h, (7, 30, 47), 45);
        self.fill_rect_alpha(x + 1, y, 1, h, WHITE, 26);
    }
    pub(super) fn draw_sidebar_full(&mut self) {
        if self.sidebar_w == 0 {
            return;
        }
        self.sidebar_glass(0, self.bar_y);
        let (positions, last) = self.sidebar_layout();
        let x = self.width - 89;
        let pill_hov = self.cursor_x >= x && self.cursor_x < x + 79 && self.cursor_y >= 10 && self.cursor_y < 32;
        let pill_bg = if pill_hov { (24, 62, 98) } else { (7, 24, 40) };
        for j in 0..22i32 {
            for k in 0..79i32 {
                let outer = gfx::rrect_coverage(k, j, 79, 22, 10, 10);
                let inner = gfx::rrect_coverage(k - 1, j - 1, 77, 20, 9, 9);
                let a = outer.saturating_sub(inner);
                self.fill_rect_alpha(x + k as usize, 10 + j as usize, 1, 1, WHITE, if pill_hov { a / 2 } else { a / 3 });
                self.fill_rect_alpha(
                    x + k as usize,
                    10 + j as usize,
                    1,
                    1,
                    pill_bg,
                    inner / 2,
                );
            }
        }
        self.fill_rect_alpha(x + 29, 13, 1, 16, WHITE, 64);
        self.fill_rect_alpha(x + 11, 20, 9, 2, WHITE, 214);
        self.fill_rect_alpha(x + 15, 17, 2, 8, WHITE, 214);
        for k in 0..5 {
            self.fill_rect_alpha(
                x + 41 + k,
                21 - k,
                1,
                2 * k + 1,
                WHITE,
                if self.sidebar.page > 0 { 220 } else { 56 },
            );
            self.fill_rect_alpha(
                x + 68 - k,
                21 - k,
                1,
                2 * k + 1,
                WHITE,
                if self.sidebar.page < last { 220 } else { 56 },
            );
        }
        for (i, y) in positions.into_iter().enumerate() {
            if let Some(y) = y {
                self.draw_gadget(i, y);
            }
        }
        self.sync_gadget_snapshot();
    }

    fn current_ram_pct() -> u8 {
        pmm::current_stats().map_or(0, |s| {
            let tot = s.total_usable_bytes.max(1);
            ((s.allocated_by_kernel_bytes.saturating_mul(100)) / tot).min(100) as u8
        })
    }

    fn sync_gadget_snapshot(&mut self) {
        let dt = rtc::read_datetime();
        self.sidebar.last_clock_sec = dt.second;
        self.sidebar.last_cal_key = (dt.year, dt.month, dt.day);
        self.sidebar.last_slide_idx = (idt::ticks() / 1500) as usize % 2;
        self.sidebar.last_meter = (cpu_meter::current_percent(), Self::current_ram_pct());
    }

    fn compute_gadget_changes(&mut self, active_mask: u8) -> [bool; 6] {
        let mut changed = [false; 6];
        let need_rtc = (active_mask & ((1 << 0) | (1 << 2))) != 0;
        if need_rtc {
            let dt = rtc::read_datetime();
            if (active_mask & (1 << 0)) != 0 && dt.second != self.sidebar.last_clock_sec {
                self.sidebar.last_clock_sec = dt.second;
                changed[0] = true;
            }
            if (active_mask & (1 << 2)) != 0 {
                let cal_key = (dt.year, dt.month, dt.day);
                if cal_key != self.sidebar.last_cal_key {
                    self.sidebar.last_cal_key = cal_key;
                    changed[2] = true;
                }
            }
        }
        if (active_mask & (1 << 3)) != 0 {
            let slide_idx = (idt::ticks() / 1500) as usize % 2;
            if slide_idx != self.sidebar.last_slide_idx {
                self.sidebar.last_slide_idx = slide_idx;
                changed[3] = true;
            }
        }
        if (active_mask & (1 << 5)) != 0 {
            let throttle_meter = self.power_mode == 0 && {
                self.sidebar.meter_skip = !self.sidebar.meter_skip;
                self.sidebar.meter_skip
            };
            if !throttle_meter {
                let meter = (cpu_meter::current_percent(), Self::current_ram_pct());
                if meter != self.sidebar.last_meter {
                    self.sidebar.last_meter = meter;
                    changed[5] = true;
                }
            }
        }
        changed
    }

    pub fn tick_floating_gadgets(&mut self, sh: &Shell) {
        if self.tablet_mode
            || self.screen_mode != super::ScreenMode::Desktop
            || self.screensaver_active
            || self.has_maximized_window()
        {
            return;
        }
        let mut float_mask = 0u8;
        for i in [0, 2, 3, 5] {
            if self.sidebar.floating[i].is_some() && self.sidebar.mask & (1 << i) != 0 {
                float_mask |= 1 << i;
            }
        }
        if float_mask == 0 {
            return;
        }
        let changed = self.compute_gadget_changes(float_mask);
        let mut bx0 = self.width;
        let mut by0 = self.bar_y;
        let mut bx1 = 0usize;
        let mut by1 = 0usize;
        for i in [0, 2, 3, 5] {
            if !changed[i] || (self.sidebar.mask & (1 << i)) == 0 {
                continue;
            }
            if let Some((fx, fy)) = self.sidebar.floating[i] {
                bx0 = bx0.min(fx.saturating_sub(4));
                by0 = by0.min(fy.saturating_sub(4));
                bx1 = bx1.max((fx + 140).min(self.width));
                by1 = by1.max((fy + HEIGHT[i] + 4).min(self.bar_y));
            }
        }
        if bx1 > bx0 && by1 > by0 {
            crate::perf::inc_floating_tick_redraw();
            self.redraw_region(bx0, by0, bx1 - bx0, by1 - by0, sh);
        }
    }

    pub(super) fn tick_sidebar(&mut self) {
        if self.tablet_mode
            || self.sidebar_w == 0
            || self.screensaver_active
            || self.context_menu.is_some()
            || self.peek_is_showing()
            || self.dialog.is_some()
            || self.alt_tab.is_some()
            || self.picker.is_some()
        {
            return;
        }
        let positions = self.sidebar_layout().0;
        let mut docked_mask = 0u8;
        for i in [0, 2, 3, 5] {
            if positions[i].is_some() {
                docked_mask |= 1 << i;
            }
        }
        if docked_mask == 0 {
            return;
        }
        let changed = self.compute_gadget_changes(docked_mask);
        let x = self.width - self.sidebar_w;
        for (i, y) in positions.into_iter().enumerate() {
            let Some(y) = y else {
                continue;
            };
            if i == 1
                || i == 4
                || !changed[i]
                || (self.toast.is_some() && y + HEIGHT[i] + 100 > self.bar_y)
            {
                continue;
            }
            let h = HEIGHT[i];
            if self.is_rect_covered_by_window(WindowRect {
                x,
                y,
                w: self.sidebar_w,
                h,
            }) {
                continue;
            }
            self.sidebar_glass(y, h);
            self.draw_gadget(i, y);
            crate::perf::inc_sidebar_gadget_draw();
            self.present_rect(x, y, self.sidebar_w, h);
        }
    }
    fn hand(&mut self, x: usize, y: usize, step: usize, len: i32, thick: i32, color: (u8, u8, u8)) {
        let (dx, dy) = clock_vec(step);
        for k in 0..thick {
            let a = x as i32
                + if dx.abs() < dy.abs() {
                    k - thick / 2
                } else {
                    0
                };
            let b = y as i32
                + if dx.abs() >= dy.abs() {
                    k - thick / 2
                } else {
                    0
                };
            gfx::draw_line_buf(
                self.back_buf,
                self.width,
                self.height,
                a - dx * 6 / 100,
                b - dy * 6 / 100,
                a + dx * len / 100,
                b + dy * len / 100,
                color,
                250,
            );
        }
        self.fill_rect(x - 2, y - 2, 5, 5, (24, 24, 24));
        self.fill_rect(x - 1, y - 1, 2, 2, (197, 200, 202));
    }
    fn gadget_center(
        &mut self,
        x: usize,
        y: usize,
        t: &str,
        size: u16,
        bold: bool,
        c: (u8, u8, u8),
    ) {
        let width = self.font.measure_width_ex(t, size, bold).min(124);
        self.draw_text_core(
            x.saturating_sub(width / 2),
            y,
            t,
            size,
            bold,
            c,
            255,
            width + 2,
        );
    }
    fn draw_gadget(&mut self, i: usize, y: usize) {
        let x = self.width - self.sidebar_w / 2 - 68;
        self.draw_gadget_at(i, x, y);
    }

    fn draw_gadget_at(&mut self, i: usize, x: usize, y: usize) {
        let (gw, gh) = {
            let img = Self::face(&self.theme, i, self.sidebar.slide);
            (img.width, img.height)
        };
        let hovered = self.cursor_x >= x && self.cursor_x < x + gw && self.cursor_y >= y && self.cursor_y < y + gh;
        if hovered {
            self.fill_rect_alpha(x.saturating_sub(2), y.saturating_sub(2), gw + 4, gh + 4, (168, 130, 255), 88);
        }
        let img = Self::face(&self.theme, i, self.sidebar.slide);
        qoi::blit_rgba(
            self.back_buf,
            self.width,
            self.height,
            img,
            x as i32,
            y as i32,
        );
        let cx = x + 68;
        match i {
            0 => {
                let dt = rtc::read_datetime();
                let m = dt.minute as usize;
                self.hand(
                    cx,
                    y + 67,
                    dt.hour as usize % 12 * 5 + m / 12,
                    31,
                    4,
                    (12, 14, 16),
                );
                self.hand(cx, y + 67, m, 49, 2, (14, 16, 17));
                self.hand(cx, y + 67, dt.second as usize, 52, 1, (175, 40, 23));
                self.fill_rect(cx.saturating_sub(2), y + 65, 5, 5, (112, 64, 216));
            }
            1 => {
                let city = if self.weather_city == "Sao_Paulo" {
                    String::from("São Paulo")
                } else {
                    self.weather_city.replace('_', " ")
                };
                let temp = self
                    .weather_text
                    .split_whitespace()
                    .last()
                    .filter(|s| s.contains('°'))
                    .unwrap_or("—")
                    .trim_start_matches('+')
                    .trim_end_matches('C')
                    .to_owned();
                let tw = self.font.measure_width(&temp, 23).min(100);
                self.draw_text_shadow_bold(x + 120 - tw, y + 6, &temp, 23, WHITE, 104);
                self.gadget_center(cx, y + 44, &city, 13, true, INK);
                if temp == "—" {
                    self.draw_text_aa(x + 70, y + 26, "Atualizar", 11, INK, 56);
                }
            }
            2 => {
                let dt = rtc::read_datetime();
                let month = [
                    "janeiro",
                    "fevereiro",
                    "março",
                    "abril",
                    "maio",
                    "junho",
                    "julho",
                    "agosto",
                    "setembro",
                    "outubro",
                    "novembro",
                    "dezembro",
                ][dt.month.clamp(1, 12) as usize - 1];
                self.gadget_center(
                    cx,
                    y + 25,
                    &format!("{} {}", month, dt.year),
                    12,
                    true,
                    WHITE,
                );
                self.gadget_center(cx, y + 40, &format!("{}", dt.day), 76, false, WHITE);
                self.gadget_center(
                    cx,
                    y + 118,
                    rtc::weekday_pt(dt.year, dt.month, dt.day),
                    12,
                    true,
                    WHITE,
                );
            }
            3 => {}
            4 => {
                let mut text = self.sidebar.note.clone();
                if self.sidebar.editing {
                    text.push('|');
                } else if text.is_empty() {
                    text.push_str("Clique para anotar");
                }
                for (j, line) in text.lines().take(6).enumerate() {
                    self.draw_text_aa(x + 15, y + 15 + j * 15, line, 12, (62, 47, 21), 108);
                }
            }
            _ => {
                let cpu = cpu_meter::current_percent() as usize;
                let ram = pmm::current_stats().map_or(0, |m| {
                    m.allocated_by_kernel_bytes * 100 / m.total_usable_bytes.max(1)
                }) as usize;
                for (a, b, n, len, label) in [(101, 31, ram, 18, "RAM"), (45, 54, cpu, 31, "CPU")] {
                    self.hand(
                        x + a,
                        y + b,
                        40 + n.min(100) * 40 / 100,
                        len,
                        2,
                        (194, 35, 9),
                    );
                    self.gadget_center(x + a, y + b + 5, label, 9, true, INK);
                    let val_col = if n >= 85 { (194, 35, 9) } else if n >= 60 { (96, 52, 198) } else { INK };
                    self.gadget_center(
                        x + a,
                        y + b + if label == "RAM" { 13 } else { 16 },
                        &format!("{}%", n),
                        9,
                        true,
                        val_col,
                    );
                }
            }
        }
    }

    pub(super) fn draw_floating_gadgets(&mut self) {
        for (i, position) in self.sidebar.floating.into_iter().enumerate() {
            if let Some((x, y)) = position {
                if self.sidebar.mask & (1 << i) != 0 {
                    self.draw_gadget_at(i, x, y);
                }
            }
        }
    }

    fn gadget_drag_mouse(&mut self, ms: &MouseSnapshot, sh: &Shell) -> bool {
        if let Some((i, grab_x, grab_y, start_x, start_y)) = self.sidebar.drag {
            if ms.x.abs_diff(start_x) + ms.y.abs_diff(start_y) >= 5
                || self.sidebar.floating[i].is_some()
            {
                self.sidebar.floating[i] = Some((
                    ms.x.saturating_sub(grab_x).min(self.width.saturating_sub(136)),
                    ms.y.saturating_sub(grab_y).min(self.bar_y.saturating_sub(HEIGHT[i])),
                ));
            }
            if ms.left_released {
                self.sidebar.drag = None;
                if self.sidebar_w != 0 && ms.x >= self.width - self.sidebar_w {
                    self.sidebar.floating[i] = None;
                    self.sidebar.page = self.sidebar.page.min(self.sidebar_layout().1);
                }
                if ms.x.abs_diff(start_x) + ms.y.abs_diff(start_y) < 5 {
                    self.activate_gadget(i, sh);
                } else {
                    self.save_theme_to_disk();
                }
            }
            if ms.moved || ms.left_released {
                self.redraw_all(sh);
            }
            return true;
        }
        if !ms.left_pressed || ms.y >= self.bar_y || self.context_menu.is_some()
            || self.menu_open || self.dialog.is_some() || self.alt_tab.is_some()
            || self.tray_popup.is_some() || self.flip3d.is_some() || self.picker.is_some()
            || self.is_rect_covered_by_window(WindowRect { x: ms.x, y: ms.y, w: 1, h: 1 })
        {
            return false;
        }
        let dock = self.sidebar_layout().0;
        for i in (0..6).rev() {
            if self.sidebar.mask & (1 << i) == 0 {
                continue;
            }
            let position = self.sidebar.floating[i].or_else(|| {
                dock[i].filter(|_| self.sidebar_w >= 136)
                    .map(|y| (self.width - self.sidebar_w / 2 - 68, y))
            });
            let Some((x, y)) = position else { continue };
            if (WindowRect { x, y, w: 136, h: HEIGHT[i] }).contains(ms.x, ms.y) {
                self.sidebar.drag = Some((i, ms.x - x, ms.y - y, ms.x, ms.y));
                return true;
            }
        }
        false
    }

    fn gallery_pos(&self) -> (usize, usize) {
        (
            self.width.saturating_sub(self.sidebar_w + 652) / 2,
            self.bar_y.saturating_sub(GALLERY_H) / 3,
        )
    }
    fn matches_gadget(&self, i: usize) -> bool {
        let fold = |s: &str| s.to_lowercase().replace('ó', "o").replace('á', "a");
        fold(NAMES[i]).contains(&fold(&self.sidebar.query))
    }
    pub(super) fn draw_gallery(&mut self) {
        if !self.sidebar.gallery {
            return;
        }
        let (x, y) = self.gallery_pos();
        let (w, h) = (652, GALLERY_H);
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
        self.blur_rect(x, y, w, h, 12);
        for j in 0..h {
            for k in 0..w {
                let cov = gfx::rrect_coverage(k as i32, j as i32, w as i32, h as i32, 8, 7);
                let d = j.min(k).min(h - j - 1).min(w - k - 1);
                let (c, a) = match d {
                    0 => (INK, 224),
                    1 => (WHITE, 208),
                    _ if j < 67 => ((179, 221, 248), 146),
                    _ if j >= GALLERY_H - 44 => ((172, 214, 236), 152),
                    _ => (WHITE, 156),
                };
                self.blend_px(x + k, y + j, c.0, c.1, c.2, (a * cov as usize / 255) as u8);
            }
        }
        self.draw_vista_caption_btn(x + w - 53, y + 1, 45, 19, true, true);
        self.gadget_center(x + w - 31, y + 1, "×", 17, true, WHITE);
        self.draw_text_aero_title(x + 14, y + 7, "Galeria de Gadgets", 13, 240);
        self.draw_text_aa(x + 19, y + 38, "Página 1 de 1", 12, INK, 135);
        self.fill_rect(x + 432, y + 32, 205, 24, (86, 120, 144));
        self.fill_rect_alpha(x + 433, y + 33, 203, 22, WHITE, 244);
        let query = self.sidebar.query.clone();
        self.draw_text_aa(
            x + 439,
            y + 37,
            if query.is_empty() {
                "Pesquisar gadgets"
            } else {
                &query
            },
            12,
            (63, 83, 104),
            172,
        );
        if !query.is_empty() {
            self.draw_text_bold(x + 618, y + 36, "×", 14, INK, 16);
        } else {
            for j in 0i32..13 {
                for k in 0i32..13 {
                    if (18..=30).contains(&((j - 6).pow(2) + (k - 6).pow(2))) {
                        self.fill_rect(
                            x + 618 + k as usize,
                            y + 35 + j as usize,
                            1,
                            1,
                            (29, 91, 140),
                        );
                    }
                }
            }
            for k in 0..6 {
                self.fill_rect(x + 615 + k, y + 49 - k, 3, 2, (29, 91, 140));
            }
        }
        for j in [66, 200, GALLERY_H - 45] {
            self.fill_rect_alpha(x + 2, y + j, w - 4, 1, INK, 92);
            self.fill_rect_alpha(x + 2, y + j + 1, w - 4, 1, WHITE, 184);
        }
        let mut n = 0;
        for (i, name) in NAMES.iter().enumerate() {
            if !self.matches_gadget(i) {
                continue;
            }
            let a = x + 14 + n * 104;
            n += 1;
            let active = self.sidebar.mask & (1 << i) != 0;
            if self.sidebar.hover == Some(i) || self.sidebar.selected == Some(i) {
                gfx::draw_vista_selection_pill(
                    self.back_buf,
                    self.width,
                    self.height,
                    a,
                    y + 76,
                    99,
                    115,
                    self.sidebar.selected == Some(i),
                );
            }
            qoi::blit_fit(
                self.back_buf,
                self.width,
                self.height,
                Self::face(&self.theme, i, self.sidebar.slide),
                a + 15,
                y + 81,
                69,
                66,
            );
            if i == 0 {
                self.hand(a + 49, y + 113, 51, 12, 2, INK);
                self.hand(a + 49, y + 113, 10, 21, 1, INK);
            }
            if i == 5 {
                self.hand(a + 65, y + 104, 8, 9, 1, (188, 34, 12));
                self.hand(a + 37, y + 116, 53, 14, 2, (188, 34, 12));
            }
            if i == 2 {
                self.gadget_center(
                    a + 49,
                    y + 101,
                    &format!("{}", rtc::read_datetime().day),
                    25,
                    false,
                    WHITE,
                );
            }
            self.gadget_center(a + 49, y + 150, name, 12, false, INK);
            self.gadget_center(
                a + 49,
                y + 170,
                if active { "Ativo" } else { "Disponível" },
                11,
                false,
                (0, 72, 140),
            );
        }
        if n == 0 {
            self.draw_text_aa(x + 23, y + 113, "Nenhum gadget encontrado.", 13, INK, 350);
        }
        if let Some(i) = self.sidebar.selected {
            self.draw_gadget_at(i, x + 28, y + 205);
            self.draw_text_bold(x + 183, y + 226, NAMES[i], 17, INK, 420);
            self.draw_text_aa(x + 183, y + 252, "Prévia do gadget", 13, INK, 420);
            let label = if self.sidebar.mask & (1 << i) == 0 { "Adicionar" } else { "Remover" };
            self.gallery_button(WindowRect { x: x + 19, y: y + 359, w: 118, h: 28 }, label, true);
        } else {
            self.draw_text_aa(x + 19, y + 225, "Selecione um gadget para ver a prévia.", 13, INK, 482);
        }
        self.draw_text_bold(x + 507, y + 366, "Restaurar padrão", 12, (0, 57, 109), 137);
    }

    pub fn gallery_mouse(&mut self, ms: &MouseSnapshot, sh: &Shell) -> bool {
        if self.screen_mode != super::ScreenMode::Desktop {
            return false;
        }
        if !self.sidebar.gallery {
            return self.gadget_drag_mouse(ms, sh);
        }
        let (x, y) = self.gallery_pos();
        let a = ms.x.wrapping_sub(x);
        let b = ms.y.wrapping_sub(y);
        let hovered = if (76..191).contains(&b) && (14..638).contains(&a) {
            (0..6)
                .filter(|&i| self.matches_gadget(i))
                .nth((a - 14) / 104)
        } else {
            None
        };
        if self.sidebar.hover != hovered {
            self.sidebar.hover = hovered;
            self.redraw_all(sh);
        }
        if ms.left_pressed || ms.right_pressed {
            if ms.right_pressed || a >= 652 || b >= GALLERY_H || (a >= 599 && b <= 22) {
                self.sidebar.gallery = false;
            } else if a >= 612 && (32..56).contains(&b) {
                self.sidebar.query.clear();
            } else if a >= 499 && b >= GALLERY_H - 44 {
                self.sidebar.mask = 63;
                self.sidebar.floating = [None; 6];
                self.sidebar.page = 0;
                self.save_theme_to_disk();
            } else if (19..137).contains(&a) && (359..387).contains(&b) {
                self.toggle_selected_gadget();
            } else if let Some(i) = hovered {
                self.sidebar.selected = Some(i);
            }
            self.redraw_all(sh);
        }
        true
    }
    fn toggle_selected_gadget(&mut self) {
        let Some(i) = self.sidebar.selected else { return };
        self.sidebar.mask ^= 1 << i;
        self.sidebar.floating[i] = None;
        if self.sidebar.mask & (1 << i) != 0 && self.sidebar_layout().0[i].is_none() {
            self.sidebar.page = (0..=self.sidebar_layout().1)
                .find(|&page| {
                    self.sidebar.page = page;
                    self.sidebar_layout().0[i].is_some()
                })
                .unwrap_or(0);
        }
        self.sidebar.page = self.sidebar.page.min(self.sidebar_layout().1);
        self.save_theme_to_disk();
    }

    pub fn sidebar_key(&mut self, key: KeyEvent, sh: &Shell) -> bool {
        if !self.sidebar.gallery && !self.sidebar.editing {
            return false;
        }
        if self.sidebar.gallery {
            match key {
                KeyEvent::Char(_) if self.sidebar.query.len() >= 21 => {}
                KeyEvent::Escape => self.sidebar.gallery = false,
                KeyEvent::Enter => self.toggle_selected_gadget(),
                KeyEvent::Char(c) if !c.is_control() && self.sidebar.query.len() < 21 => {
                    self.sidebar.query.push(c)
                }
                KeyEvent::Backspace => {
                    self.sidebar.query.pop();
                }
                _ => {
                    self.sidebar.gallery = false;
                    self.redraw_all(sh);
                    return false;
                }
            }
        } else {
            match key {
                KeyEvent::Escape => self.finish_note(),
                KeyEvent::Backspace => {
                    self.sidebar.note.pop();
                }
                KeyEvent::Enter => {
                    if self.sidebar.note.matches('\n').count() < 5 {
                        self.sidebar.note.push('\n');
                    }
                }
                KeyEvent::Char(c) if !c.is_control() => {
                    let line = self.sidebar.note.rsplit('\n').next().unwrap_or("");
                    if self.font.measure_width(&format!("{}{}|", line, c), 12) > 106 {
                        if self.sidebar.note.matches('\n').count() >= 5 {
                            return true;
                        }
                        self.sidebar.note.push('\n');
                    }
                    self.sidebar.note.push(c);
                }
                _ => {
                    self.finish_note();
                    self.redraw_all(sh);
                    return false;
                }
            }
        }
        self.redraw_all(sh);
        true
    }
    pub fn finish_note(&mut self) {
        if self.sidebar.editing {
            self.sidebar.editing = false;
            self.save_theme_to_disk();
        }
    }
    fn activate_gadget(&mut self, i: usize, sh: &Shell) {
        match i {
            0 => self.open_or_focus(WindowId::ClockApp, sh),
            1 => self.refresh_weather(),
            2 => self.open_or_focus(WindowId::CalendarApp, sh),
            3 => self.sidebar.slide ^= 1,
            4 => self.sidebar.editing = true,
            _ => self.open_or_focus(WindowId::TaskManager, sh),
        }
    }

    pub(super) fn click_sidebar(&mut self, mx: usize, my: usize, sh: &Shell) -> bool {
        if self.sidebar_w == 0
            || mx < self.width - self.sidebar_w
            || my >= self.bar_y
            || self.has_maximized_window()
            || self.z_order.iter().any(|&id| {
                !self.minimized[id.index()]
                    && self.win_workspace[id.index()] == self.active_workspace
                    && self.rects[id.index()].contains(mx, my)
            })
        {
            return false;
        }
        let (positions, last) = self.sidebar_layout();
        if my < 36 && mx >= self.width - 89 {
            match self.width - mx {
                1..=24 => self.sidebar.page = (self.sidebar.page + 1).min(last),
                25..=59 => self.sidebar.page = self.sidebar.page.saturating_sub(1),
                _ => {
                    self.sidebar.query.clear();
                    self.sidebar.hover = None;
                    self.sidebar.selected = None;
                    self.sidebar.gallery = true;
                }
            }
        } else if let Some(i) = positions
            .iter()
            .enumerate()
            .position(|(i, y)| y.is_some_and(|a| (a..a + HEIGHT[i]).contains(&my)))
        {
            self.activate_gadget(i, sh);
        }
        self.redraw_all(sh);
        true
    }
}
