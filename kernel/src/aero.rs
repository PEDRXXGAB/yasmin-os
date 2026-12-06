use alloc::string::String;
use core::fmt::Write;
use limine::framebuffer::Framebuffer;

use crate::memory::pmm::MemoryStats;
use crate::serial::StackStr;

const CURSOR_W: usize = 12;
const CURSOR_H: usize = 18;
const CURSOR_SHAPE: [&[u8; CURSOR_W]; CURSOR_H] = [
    b"#...........",
    b"##..........",
    b"#@#.........",
    b"#@@#........",
    b"#@@@#.......",
    b"#@@@@#......",
    b"#@@@@@#.....",
    b"#@@@@@@#....",
    b"#@@@@@@@#...",
    b"#@@@@@@@@#..",
    b"#@@@@@@@@@#.",
    b"#@@@@@#####.",
    b"#@@#@@#.....",
    b"#@#.#@@#....",
    b"##..#@@#....",
    b".....#@@#...",
    b".....#@@#...",
    b"......##....",
];

const MENU_ITEMS: [&str; 4] = [
    "CONSOLE C:\\",
    "DISPOSITIVOS PCI",
    "USO DE MEMORIA",
    "REINICIAR PC",
];

pub struct Screen {
    addr: *mut u8,
    pub width: usize,
    pub height: usize,
    pitch: usize,
    r_shift: u8,
    g_shift: u8,
    b_shift: u8,

    // Barra de tarefas
    pub bar_h: usize,
    pub bar_y: usize,

    // Janela principal movivel
    pub win_visible: bool,
    pub win_x: usize,
    pub win_y: usize,
    pub win_w: usize,
    pub win_h: usize,

    // Menu Iniciar Vista
    pub menu_open: bool,
    pub menu_hover: Option<usize>,
    menu_x: usize,
    menu_y: usize,
    menu_w: usize,
    menu_h: usize,

    // Cursor de 864 bytes (Zero-Flicker Dirty Patch)
    cursor_visible: bool,
    cursor_x: usize,
    cursor_y: usize,
    cursor_saved: [u32; CURSOR_W * CURSOR_H],
}

impl Screen {
    pub fn from_limine(fb: &Framebuffer) -> Option<Self> {
        if fb.bpp != 32 || fb.width == 0 || fb.height == 0 {
            return None;
        }
        let w = fb.width as usize;
        let h = fb.height as usize;
        let bar_h = 44usize.min(h / 6);
        let bar_y = h - bar_h;

        let win_w = 780usize.min(w.saturating_sub(40));
        let win_h = 450usize.min(h.saturating_sub(bar_h + 48));
        let win_x = (w - win_w) / 2;
        let win_y = (h.saturating_sub(bar_h) - win_h) / 2;

        let menu_w = 276usize;
        let menu_h = 232usize;
        let menu_x = 6usize;
        let menu_y = bar_y.saturating_sub(menu_h + 4);

        Some(Self {
            addr: fb.address() as *mut u8,
            width: w,
            height: h,
            pitch: fb.pitch as usize,
            r_shift: fb.red_mask_shift,
            g_shift: fb.green_mask_shift,
            b_shift: fb.blue_mask_shift,
            bar_h,
            bar_y,
            win_visible: true,
            win_x,
            win_y,
            win_w,
            win_h,
            menu_open: false,
            menu_hover: None,
            menu_x,
            menu_y,
            menu_w,
            menu_h,
            cursor_visible: false,
            cursor_x: w / 2,
            cursor_y: h / 2,
            cursor_saved: [0; CURSOR_W * CURSOR_H],
        })
    }

    fn term_rect(&self) -> (usize, usize, usize, usize) {
        let border = 8usize;
        let title_h = 34usize;
        let header_h = 56usize;
        let tx = self.win_x + border + 10;
        let ty = self.win_y + title_h + header_h;
        let tw = self.win_w.saturating_sub(border * 2 + 20);
        let th = self.win_h.saturating_sub(title_h + header_h + border + 10);
        (tx, ty, tw, th)
    }

    pub fn max_terminal_lines(&self) -> usize {
        let (_, _, _, th) = self.term_rect();
        (th.saturating_sub(24) / 18).saturating_sub(1).max(6)
    }

    #[inline]
    fn pack_rgb(&self, r: u8, g: u8, b: u8) -> u32 {
        ((r as u32) << self.r_shift) | ((g as u32) << self.g_shift) | ((b as u32) << self.b_shift)
    }

    #[inline]
    fn write_raw(&mut self, x: usize, y: usize, raw: u32) {
        if x >= self.width || y >= self.height {
            return;
        }
        let offset = y * self.pitch + x * 4;
        unsafe {
            (self.addr.add(offset) as *mut u32).write_volatile(raw);
        }
    }

    #[inline]
    fn read_raw(&self, x: usize, y: usize) -> u32 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        let offset = y * self.pitch + x * 4;
        unsafe { (self.addr.add(offset) as *const u32).read_volatile() }
    }

    #[inline]
    pub fn put_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        let raw = self.pack_rgb(r, g, b);
        self.write_raw(x, y, raw);
    }

    #[inline]
    fn put_blended_over_bg(&mut self, x: usize, y: usize, fg: (u8, u8, u8), alpha: u8) {
        let bg = wallpaper_color(x, y, self.width, self.height);
        let (r, g, b) = blend(bg, fg, alpha);
        self.put_pixel(x, y, r, g, b);
    }

    // ---- CURSOR ZERO-FLICKER (864 BYTES) ----

    pub fn hide_cursor(&mut self) {
        if !self.cursor_visible {
            return;
        }
        for row in 0..CURSOR_H {
            for col in 0..CURSOR_W {
                let px = self.cursor_x + col;
                let py = self.cursor_y + row;
                if px < self.width && py < self.height {
                    let raw = self.cursor_saved[row * CURSOR_W + col];
                    self.write_raw(px, py, raw);
                }
            }
        }
        self.cursor_visible = false;
    }

    pub fn show_cursor(&mut self) {
        if self.cursor_visible {
            return;
        }
        for row in 0..CURSOR_H {
            for col in 0..CURSOR_W {
                let px = self.cursor_x + col;
                let py = self.cursor_y + row;
                if px < self.width && py < self.height {
                    self.cursor_saved[row * CURSOR_W + col] = self.read_raw(px, py);
                    match CURSOR_SHAPE[row][col] {
                        b'#' => self.put_pixel(px, py, 10, 24, 38),
                        b'@' => self.put_pixel(px, py, 248, 253, 255),
                        _ => {}
                    }
                }
            }
        }
        self.cursor_visible = true;
    }

    pub fn move_cursor(&mut self, new_x: usize, new_y: usize) {
        self.hide_cursor();
        self.cursor_x = new_x.min(self.width.saturating_sub(1));
        self.cursor_y = new_y.min(self.height.saturating_sub(1));
        self.show_cursor();
    }

    // ---- HIT TESTING (CLIQUES DO MOUSE) ----

    pub fn hit_orb(&self, mx: usize, my: usize) -> bool {
        mx <= 52 && my >= self.bar_y
    }

    pub fn hit_close_button(&self, mx: usize, my: usize) -> bool {
        if !self.win_visible {
            return false;
        }
        let btn_w = 40usize;
        let btn_h = 20usize;
        let btn_x = self.win_x + self.win_w - 8 - btn_w;
        let btn_y = self.win_y + 4;
        mx >= btn_x && mx < btn_x + btn_w && my >= btn_y && my < btn_y + btn_h
    }

    pub fn hit_title_bar(&self, mx: usize, my: usize) -> bool {
        if !self.win_visible {
            return false;
        }
        mx >= self.win_x
            && mx < self.win_x + self.win_w
            && my >= self.win_y
            && my < self.win_y + 34
            && !self.hit_close_button(mx, my)
    }

    pub fn in_start_menu(&self, mx: usize, my: usize) -> bool {
        self.menu_open
            && mx >= self.menu_x
            && mx < self.menu_x + self.menu_w
            && my >= self.menu_y
            && my < self.menu_y + self.menu_h
    }

    pub fn hit_start_menu_item(&self, mx: usize, my: usize) -> Option<usize> {
        if !self.in_start_menu(mx, my) {
            return None;
        }
        let list_x = self.menu_x + 12;
        let list_w = self.menu_w - 24;
        let list_y = self.menu_y + 48;
        if mx < list_x || mx >= list_x + list_w || my < list_y {
            return None;
        }
        let idx = (my - list_y) / 42;
        if idx < MENU_ITEMS.len() {
            Some(idx)
        } else {
            None
        }
    }

    // ---- RENDERIZACAO OTIMIZADA POR REGIOES ----

    fn restore_wallpaper_rect(&mut self, x0: usize, y0: usize, rw: usize, rh: usize) {
        let xe = (x0 + rw).min(self.width);
        let ye = (y0 + rh).min(self.bar_y);
        for y in y0..ye {
            for x in x0..xe {
                let (r, g, b) = wallpaper_color(x, y, self.width, self.height);
                self.put_pixel(x, y, r, g, b);
            }
        }
    }

    fn draw_taskbar_slice(&mut self, x_start: usize, x_end: usize) {
        let bar_h = self.bar_h;
        let bar_y = self.bar_y;
        let xe = x_end.min(self.width);
        for y in bar_y..self.height {
            let local_y = y - bar_y;
            for x in x_start..xe {
                if local_y == 0 {
                    self.put_blended_over_bg(x, y, (8, 18, 28), 220);
                } else if local_y == 1 {
                    self.put_blended_over_bg(x, y, (220, 245, 255), 140);
                } else if local_y < bar_h / 2 {
                    self.put_blended_over_bg(x, y, (45, 95, 125), 175);
                } else {
                    self.put_blended_over_bg(x, y, (8, 22, 34), 210);
                }
            }
        }
    }

    pub fn draw_desktop_frame(
        &mut self,
        cpu_brand: &str,
        mem: Option<MemoryStats>,
        lines: &[String],
        prompt_prefix: &str,
        input: &str,
    ) {
        self.hide_cursor();
        self.restore_wallpaper_rect(0, 0, self.width, self.bar_y);
        self.draw_taskbar_full();

        if self.win_visible {
            self.draw_window_body(cpu_brand, mem);
            self.draw_terminal_inner(lines, prompt_prefix, input);
        }
        if self.menu_open {
            self.draw_start_menu_inner();
        }
        self.show_cursor();
    }

    fn draw_taskbar_full(&mut self) {
        self.draw_taskbar_slice(0, self.width);

        // Botao Iniciar Orb estilo Vista
        let orb_r = 16i32;
        let orb_cx = 26i32;
        let orb_cy = (self.bar_y + self.bar_h / 2) as i32;
        for dy in -orb_r..=orb_r {
            for dx in -orb_r..=orb_r {
                let d2 = dx * dx + dy * dy;
                if d2 <= orb_r * orb_r {
                    let px = (orb_cx + dx) as usize;
                    let py = (orb_cy + dy) as usize;
                    if d2 >= (orb_r - 2) * (orb_r - 2) {
                        self.put_pixel(px, py, 165, 240, 255);
                    } else if dy < 0 {
                        self.put_pixel(px, py, 82, 210, 238);
                    } else {
                        self.put_pixel(px, py, 18, 128, 168);
                    }
                }
            }
        }
        self.draw_text(58, self.bar_y + 16, "YASMIN OS V0.3B", 2, (235, 248, 255));
    }

    fn draw_window_body(&mut self, cpu_brand: &str, mem: Option<MemoryStats>) {
        let win_x = self.win_x;
        let win_y = self.win_y;
        let win_w = self.win_w;
        let win_h = self.win_h;
        let title_h = 34usize;
        let border = 8usize;

        // Sombra suave
        for y in (win_y + 8)..(win_y + win_h + 10).min(self.bar_y) {
            for x in (win_x + 8)..(win_x + win_w + 10).min(self.width) {
                self.put_blended_over_bg(x, y, (0, 0, 0), 95);
            }
        }

        // Moldura Aero Glass
        for y in win_y..(win_y + win_h).min(self.bar_y) {
            for x in win_x..(win_x + win_w).min(self.width) {
                let on_outer = x == win_x || x == win_x + win_w - 1 || y == win_y || y == win_y + win_h - 1;
                let on_inner = x == win_x + 1 || x == win_x + win_w - 2 || y == win_y + 1 || y == win_y + win_h - 2;
                if on_outer {
                    self.put_blended_over_bg(x, y, (12, 34, 52), 230);
                } else if on_inner {
                    self.put_blended_over_bg(x, y, (230, 248, 255), 180);
                } else {
                    let diag = (x - win_x) + (y - win_y) * 2;
                    let shine = if (diag > 90 && diag < 170) || (diag > 290 && diag < 360) {
                        130u8
                    } else {
                        85u8
                    };
                    self.put_blended_over_bg(x, y, (175, 225, 248), shine);
                }
            }
        }

        // Botao X vermelho
        let btn_w = 40usize;
        let btn_h = 20usize;
        let btn_x = win_x + win_w - border - btn_w;
        let btn_y = win_y + 4;
        for y in btn_y..(btn_y + btn_h) {
            for x in btn_x..(btn_x + btn_w) {
                let color = if y < btn_y + btn_h / 2 { (235, 115, 105) } else { (195, 45, 38) };
                self.put_blended_over_bg(x, y, color, 220);
            }
        }
        self.draw_text(btn_x + 16, btn_y + 6, "X", 1, (255, 255, 255));
        self.draw_text(win_x + 14, win_y + 11, "YASMIN OS - CONSOLE AEROLITE (C:\\)", 2, (245, 252, 255));

        // Corpo da janela
        let body_x = win_x + border;
        let body_y = win_y + title_h;
        let body_w = win_w.saturating_sub(border * 2);
        let body_h = win_h.saturating_sub(title_h + border);

        for y in body_y..(body_y + body_h).min(self.bar_y) {
            for x in body_x..(body_x + body_w).min(self.width) {
                let edge = x == body_x || x == body_x + body_w - 1 || y == body_y || y == body_y + body_h - 1;
                if edge {
                    self.put_pixel(x, y, 130, 165, 190);
                } else {
                    self.put_pixel(x, y, 236, 245, 251);
                }
            }
        }

        let mut line1 = StackStr::<64>::new();
        let _ = write!(line1, "CPU: {}", cpu_brand);
        self.draw_text(body_x + 12, body_y + 10, line1.as_str(), 2, (14, 72, 108));

        let mut line2 = StackStr::<64>::new();
        if let Some(m) = mem {
            let _ = write!(
                line2,
                "RAM: {} MB LIVRE / {} MB | VIDEO: {}X{}",
                m.free_bytes / (1024 * 1024),
                m.total_usable_bytes / (1024 * 1024),
                self.width,
                self.height
            );
        } else {
            let _ = write!(line2, "VIDEO: {}X{} 32-BIT UEFI GOP", self.width, self.height);
        }
        self.draw_text(body_x + 12, body_y + 32, line2.as_str(), 2, (20, 118, 72));
    }

    fn draw_terminal_inner(&mut self, lines: &[String], prompt_prefix: &str, input: &str) {
        let (tx, ty, tw, th) = self.term_rect();
        for y in ty..(ty + th).min(self.bar_y) {
            for x in tx..(tx + tw).min(self.width) {
                let border = x == tx || x == tx + tw - 1 || y == ty || y == ty + th - 1;
                if border {
                    self.put_pixel(x, y, 52, 115, 148);
                } else {
                    self.put_pixel(x, y, 10, 24, 36);
                }
            }
        }

        let max_chars = tw.saturating_sub(24) / 12;
        let mut cy = ty + 12;

        for line in lines {
            let slice = if line.len() > max_chars { &line[..max_chars] } else { line.as_str() };
            let color = if slice.starts_with("C:\\") {
                (120, 235, 255)
            } else if slice.starts_with("COMANDO DESCONHECIDO") {
                (255, 130, 120)
            } else {
                (215, 242, 235)
            };
            self.draw_text(tx + 12, cy, slice, 2, color);
            cy += 18;
            if cy + 18 >= ty + th - 10 {
                break;
            }
        }

        let mut prompt = StackStr::<64>::new();
        let _ = write!(prompt, "{}{}_", prompt_prefix, input);
        let pstr = prompt.as_str();
        let pslice = if pstr.len() > max_chars { &pstr[..max_chars] } else { pstr };
        self.draw_text(tx + 12, cy, pslice, 2, (110, 255, 165));
    }

    fn draw_start_menu_inner(&mut self) {
        let mx = self.menu_x;
        let my = self.menu_y;
        let mw = self.menu_w;
        let mh = self.menu_h;

        // Moldura Aero Glass escura estilo Windows Vista Start Menu
        for y in my..(my + mh) {
            for x in mx..(mx + mw) {
                let outer = x == mx || x == mx + mw - 1 || y == my || y == my + mh - 1;
                let inner = x == mx + 1 || x == mx + mw - 2 || y == my + 1 || y == my + mh - 2;
                if outer {
                    self.put_blended_over_bg(x, y, (8, 22, 34), 240);
                } else if inner {
                    self.put_blended_over_bg(x, y, (215, 245, 255), 180);
                } else {
                    self.put_blended_over_bg(x, y, (14, 42, 62), 215);
                }
            }
        }

        self.draw_text(mx + 16, my + 16, "YASMIN OS - MENU", 2, (185, 242, 255));

        // Botoes clicaveis
        let list_x = mx + 12;
        let list_w = mw - 24;
        for (i, label) in MENU_ITEMS.iter().enumerate() {
            let iy = my + 48 + i * 42;
            let ih = 34usize;
            let hovered = self.menu_hover == Some(i);
            let is_reboot = i == 3;

            for y in iy..(iy + ih) {
                for x in list_x..(list_x + list_w) {
                    let edge = x == list_x || x == list_x + list_w - 1 || y == iy || y == iy + ih - 1;
                    if edge {
                        if hovered {
                            self.put_pixel(x, y, 160, 235, 255);
                        } else {
                            self.put_pixel(x, y, 70, 120, 150);
                        }
                    } else if hovered {
                        let c = if is_reboot { (195, 62, 55) } else { (48, 148, 192) };
                        self.put_pixel(x, y, c.0, c.1, c.2);
                    } else {
                        let c = if is_reboot { (92, 32, 34) } else { (236, 246, 252) };
                        self.put_pixel(x, y, c.0, c.1, c.2);
                    }
                }
            }

            let txt_color = if hovered || is_reboot { (248, 252, 255) } else { (16, 52, 78) };
            self.draw_text(list_x + 12, iy + 11, label, 2, txt_color);
        }
    }

    pub fn draw_terminal(&mut self, lines: &[String], prompt_prefix: &str, input: &str) {
        if !self.win_visible {
            return;
        }
        self.hide_cursor();
        self.draw_terminal_inner(lines, prompt_prefix, input);
        if self.menu_open {
            self.draw_start_menu_inner();
        }
        self.show_cursor();
    }

    pub fn draw_taskbar_tray(&mut self, uptime_secs: u64, used_kb: u64) {
        self.hide_cursor();
        let mins = uptime_secs / 60;
        let secs = uptime_secs % 60;

        let mut tray = StackStr::<40>::new();
        let _ = write!(tray, "RAM: {} KB | {:02}:{:02}", used_kb, mins, secs);
        let s = tray.as_str();

        let tray_w = 340usize.min(self.width / 2);
        let x0 = self.width.saturating_sub(tray_w);
        self.draw_taskbar_slice(x0, self.width);

        let text_x = self.width.saturating_sub(s.len() * 12 + 16);
        self.draw_text(text_x, self.bar_y + 16, s, 2, (205, 248, 228));
        self.show_cursor();
    }

    /// Move a janela com Dirty Rectangle (restaura o papel de parede antigo sem redesenhar a tela toda!)
    pub fn move_window(
        &mut self,
        new_x: usize,
        new_y: usize,
        cpu_brand: &str,
        mem: Option<MemoryStats>,
        lines: &[String],
        prompt_prefix: &str,
        input: &str,
    ) {
        let clamped_x = new_x.min(self.width.saturating_sub(self.win_w));
        let clamped_y = new_y.min(self.bar_y.saturating_sub(self.win_h));
        if clamped_x == self.win_x && clamped_y == self.win_y {
            return;
        }

        let old_x = self.win_x;
        let old_y = self.win_y;
        self.win_x = clamped_x;
        self.win_y = clamped_y;

        self.hide_cursor();
        self.restore_wallpaper_rect(old_x, old_y, self.win_w + 12, self.win_h + 12);
        if self.win_visible {
            self.draw_window_body(cpu_brand, mem);
            self.draw_terminal_inner(lines, prompt_prefix, input);
        }
        if self.menu_open {
            self.draw_start_menu_inner();
        }
        self.show_cursor();
    }

    pub fn set_window_visible(
        &mut self,
        visible: bool,
        cpu_brand: &str,
        mem: Option<MemoryStats>,
        lines: &[String],
        prompt_prefix: &str,
        input: &str,
    ) {
        if self.win_visible == visible {
            return;
        }
        self.win_visible = visible;
        self.hide_cursor();
        if visible {
            self.draw_window_body(cpu_brand, mem);
            self.draw_terminal_inner(lines, prompt_prefix, input);
        } else {
            self.restore_wallpaper_rect(self.win_x, self.win_y, self.win_w + 12, self.win_h + 12);
        }
        if self.menu_open {
            self.draw_start_menu_inner();
        }
        self.show_cursor();
    }

    pub fn set_start_menu(
        &mut self,
        open: bool,
        hover: Option<usize>,
        cpu_brand: &str,
        mem: Option<MemoryStats>,
        lines: &[String],
        prompt_prefix: &str,
        input: &str,
    ) {
        if self.menu_open == open && self.menu_hover == hover {
            return;
        }
        let was_open = self.menu_open;
        self.menu_open = open;
        self.menu_hover = hover;

        self.hide_cursor();
        if open {
            self.draw_start_menu_inner();
        } else if was_open {
            self.restore_wallpaper_rect(self.menu_x, self.menu_y, self.menu_w, self.menu_h);
            if self.win_visible {
                self.draw_window_body(cpu_brand, mem);
                self.draw_terminal_inner(lines, prompt_prefix, input);
            }
        }
        self.show_cursor();
    }

    pub fn draw_text(&mut self, x: usize, y: usize, text: &str, scale: usize, color: (u8, u8, u8)) {
        let mut cx = x;
        for ch in text.chars() {
            let bitmap = glyph(ch.to_ascii_uppercase());
            for (row, &bits) in bitmap.iter().enumerate() {
                for col in 0..5 {
                    if (bits & (1 << (4 - col))) != 0 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                self.put_pixel(
                                    cx + col * scale + sx,
                                    y + row * scale + sy,
                                    color.0,
                                    color.1,
                                    color.2,
                                );
                            }
                        }
                    }
                }
            }
            cx += 6 * scale;
        }
    }
}

#[inline]
fn blend(bg: (u8, u8, u8), fg: (u8, u8, u8), alpha: u8) -> (u8, u8, u8) {
    let a = alpha as u32;
    let inv = 255 - a;
    let r = (fg.0 as u32 * a + bg.0 as u32 * inv) / 255;
    let g = (fg.1 as u32 * a + bg.1 as u32 * inv) / 255;
    let b = (fg.2 as u32 * a + bg.2 as u32 * inv) / 255;
    (r as u8, g as u8, b as u8)
}

#[inline]
fn wallpaper_color(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8) {
    let t_y = (y * 255) / h.max(1);
    let t_x = (x * 255) / w.max(1);

    let mut r = (4 + (t_y * 12) / 255) as i32;
    let mut g = (30 + (t_y * 65) / 255) as i32;
    let mut b = (58 + (t_y * 85) / 255) as i32;

    let wave_center = (h * 45) / 100 + ((x * h) / (w.max(1) * 3)) - (h / 6);
    let dist = y.abs_diff(wave_center);
    let band = (h / 4).max(1);
    if dist < band {
        let glow = ((band - dist) * 255) / band;
        let glow2 = (glow * glow) / 255;
        r += ((glow2 * 16) / 255) as i32;
        g += ((glow2 * (80 + (t_x * 45) / 255)) / 255) as i32;
        b += ((glow2 * (95 - (t_x * 35) / 255)) / 255) as i32;
    }

    (r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8)
}

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        ';' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x08],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '\\' => [0x10, 0x08, 0x08, 0x04, 0x02, 0x02, 0x01],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        _   => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}
