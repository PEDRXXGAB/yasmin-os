mod dialog;
use crate::drivers::rtc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;
use limine::framebuffer::Framebuffer;

use crate::drivers::{ahci, pci};
use crate::fs::fat32::{self, DirEntry};
use crate::gui::font::ArialFont;
use crate::drivers::keyboard::KeyEvent;
use crate::memory::pmm;
use crate::serial::StackStr;
use crate::shell::Shell;
use crate::subsystems::{linux, windows::{self, WinMessageBox}};

const CURSOR_W: usize = 12;
const CURSOR_H: usize = 19;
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
    b"......#@@#..",
    b".......##...",
];

const SIN15: [i32; 16] = [0, 10, 21, 31, 41, 50, 59, 67, 74, 81, 87, 91, 95, 98, 99, 100];

const DESKTOP_ICONS: [&str; 4] = [
    "Computador",
    "Boas-Vindas",
    "Console",
    "Leiame.txt",
];

const START_LEFT_ITEMS: [&str; 5] = [
    "Central de Boas-Vindas",
    "Explorador (C:\\)",
    "Bloco de Notas",
    "Prompt de Comando",
    "Leiame.txt",
];

const START_RIGHT_ITEMS: [&str; 5] = [
    "Pedro",
    "Computador",
    "Documentos",
    "Painel de Controle",
    "Prompt C:\\",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowId {
    Explorer = 0,
    SysMonitor = 1,
    Notepad = 2,
    Console = 3,
}

impl WindowId {
    fn index(self) -> usize {
        self as usize
    }

    fn taskbar_label(self) -> &'static str {
        match self {
            Self::Explorer => "Computador",
            Self::SysMonitor => "Boas-Vindas",
            Self::Notepad => "Bloco de Notas",
            Self::Console => "Prompt C:\\",
        }
    }
}

#[derive(Clone, Copy)]
pub struct WindowRect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl WindowRect {
    fn contains(&self, px: usize, py: usize) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

pub struct ExplorerState {
    pub cwd_path: String,
    pub cwd_cluster: u32,
    pub entries: Vec<DirEntry>,
}

impl ExplorerState {
    fn new() -> Self {
        let root = fat32::root_cluster();
        let entries = fat32::list_dir(root).unwrap_or_default();
        Self {
            cwd_path: String::from("C:\\"),
            cwd_cluster: root,
            entries,
        }
    }

    pub fn refresh(&mut self) {
        self.entries = fat32::list_dir(self.cwd_cluster).unwrap_or_default();
    }

    pub fn go_up(&mut self) {
        let root = fat32::root_cluster();
        if self.cwd_cluster == root {
            return;
        }
        if let Some(parent) = fat32::find_entry(self.cwd_cluster, "..") {
            self.cwd_cluster = parent.first_cluster;
            if self.cwd_cluster == root {
                self.cwd_path = String::from("C:\\");
            } else if let Some(pos) = self.cwd_path.trim_end_matches('\\').rfind('\\') {
                self.cwd_path = format!("{}\\", &self.cwd_path[..pos]);
            } else {
                self.cwd_path = String::from("C:\\");
            }
        } else {
            self.cwd_cluster = root;
            self.cwd_path = String::from("C:\\");
        }
        self.refresh();
    }

    pub fn enter_dir(&mut self, entry: &DirEntry) {
        if entry.name == ".." {
            self.go_up();
            return;
        }
        self.cwd_cluster = entry.first_cluster;
        if self.cwd_path == "C:\\" {
            self.cwd_path = format!("C:\\{}", entry.name);
        } else {
            self.cwd_path = format!("{}\\{}", self.cwd_path, entry.name);
        }
        self.refresh();
    }
}

const NOTEPAD_TABS: [(&str, usize, usize); 5] = [
    ("Arquivo", 4, 64),
    ("Editar", 68, 54),
    ("Formatar", 122, 72),
    ("Exibir", 194, 54),
    ("Ajuda", 248, 54),
];

pub struct NotepadState {
    pub filename: String,
    pub lines: Vec<String>,
    pub open_menu: Option<usize>,
    pub font_size: u16,
    pub dark_mode: bool,
    pub show_statusbar: bool,
    pub status_msg: String,
    pub saved_doc: Option<(String, Vec<String>)>,
}

impl NotepadState {
    fn new() -> Self {
        let mut n = Self {
            filename: String::from("LEIAME.TXT"),
            lines: Vec::new(),
            open_menu: None,
            font_size: 15,
            dark_mode: false,
            show_statusbar: true,
            status_msg: String::from("Clique e digite para editar"),
            saved_doc: None,
        };
        n.open_from_root("LEIAME.TXT");
        n
    }

    pub fn menu_items(tab: usize) -> &'static [&'static str] {
        match tab {
            0 => &["Novo (NOTA.TXT)", "Abrir Leiame.txt", "Salvar no Disco C:\\", "Abrir NOTA.TXT", "Fechar"],
            1 => &["Inserir Data (2026)", "Inserir Assinatura", "Nova linha", "Limpar tudo"],
            2 => &["Fonte Pequena (13px)", "Fonte Normal (15px)", "Fonte Grande (19px)"],
            3 => &["Alternar Tema Claro/Escuro", "Mostrar/Ocultar Status"],
            4 => &["Sobre o Bloco de Notas"],
            _ => &[],
        }
    }

    pub fn load_file(&mut self, name: &str, bytes: &[u8]) {
        self.filename = name.to_string();
        self.open_menu = None;
        self.lines.clear();
        if let Ok(txt) = core::str::from_utf8(bytes) {
            for line in txt.split('\n').take(40) {
                self.lines.push(line.trim_end_matches('\r').to_string());
            }
        } else {
            self.lines.push(format!("Arquivo binário ({} bytes)", bytes.len()));
        }
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.status_msg = String::from("Editável pelo teclado");
    }

    pub fn open_from_root(&mut self, name: &str) {
        let root = fat32::root_cluster();
        if let Some(entry) = fat32::find_entry(root, name) {
            if let Ok(bytes) = fat32::read_file(&entry, 8192) {
                self.load_file(&entry.name, &bytes);
                return;
            }
        }
        self.filename = name.to_string();
        self.lines.clear();
        self.lines.push(String::new());
    }

    pub fn handle_key(&mut self, ev: KeyEvent) -> bool {
        self.open_menu = None;
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        match ev {
            KeyEvent::Char(ch) => {
                let last = self.lines.last_mut().unwrap();
                if last.len() >= 68 {
                    let mut nl = String::new();
                    nl.push(ch);
                    self.lines.push(nl);
                } else {
                    last.push(ch);
                }
                self.status_msg = String::from("Modificado (use Arquivo > Salvar)");
                true
            }
            KeyEvent::Backspace => {
                if let Some(last) = self.lines.last_mut() {
                    if last.pop().is_some() {
                        self.status_msg = String::from("Modificado");
                        return true;
                    }
                }
                if self.lines.len() > 1 {
                    self.lines.pop();
                    self.status_msg = String::from("Modificado");
                    return true;
                }
                false
            }
            KeyEvent::Enter => {
                if self.lines.len() < 80 {
                    self.lines.push(String::new());
                    self.status_msg = String::from("Modificado");
                    return true;
                }
                false
            }
        }
    }

    pub fn total_chars(&self) -> usize {
        self.lines.iter().map(|l| l.len()).sum()
    }
}

pub enum ClickAction {
    None,
    StartDrag(WindowId, usize, usize),
    Reboot,
}

pub struct Desktop {
    fb_addr: *mut u8,
    pub width: usize,
    pub height: usize,
    fb_pitch: usize,
    r_shift: u8,
    g_shift: u8,
    b_shift: u8,
    fast_bgrx: bool,

    // Double-Buffer em RAM + Wallpaper em cache + Scratch do Blur Real!
    back_buf: &'static mut [u32],
    bg_buf: &'static mut [u32],
    blur_tmp: Vec<u32>,
    font: ArialFont,

    pub bar_h: usize,
    pub bar_y: usize,
    sidebar_w: usize,

    pub cpu_brand: String,
    pub rects: [WindowRect; 4],
    saved_rects: [WindowRect; 4],
    minimized: [bool; 4],
    maximized: [bool; 4],
    pub z_order: Vec<WindowId>,

    pub explorer: ExplorerState,
    pub notepad: NotepadState,
    pub dialog: Option<WinMessageBox>,

    pub menu_open: bool,
    pub menu_hover: Option<(bool, usize)>,
    menu_x: usize,
    menu_y: usize,
    menu_w: usize,
    menu_h: usize,

    cursor_x: usize,
    cursor_y: usize,
    last_uptime: u64,
}

fn alloc_pixel_buffer(pixels: usize) -> Option<&'static mut [u32]> {
    let bytes = pixels * 4;
    let pages = bytes.div_ceil(4096);
    let mut guard = pmm::PMM.lock();
    let pmm = guard.as_mut()?;
    let phys = pmm.alloc_contiguous(pages)?;
    let virt = pmm.phys_to_virt(phys) as *mut u32;
    Some(unsafe { core::slice::from_raw_parts_mut(virt, pixels) })
}

impl Desktop {
    pub fn from_limine(fb: &Framebuffer, cpu_brand: &str) -> Option<Self> {
        if fb.bpp != 32 || fb.width == 0 || fb.height == 0 {
            return None;
        }
        let w = fb.width as usize;
        let h = fb.height as usize;
        let pixels = w * h;

        let font = ArialFont::new()?;
        let back_buf = alloc_pixel_buffer(pixels)?;
        let bg_buf = alloc_pixel_buffer(pixels)?;

        // Pre-renderiza o papel de parede Windows Vista Aurora 1 unica vez em RAM!
        for y in 0..h {
            let row_off = y * w;
            for x in 0..w {
                let (r, g, b) = wallpaper_color(x, y, w, h);
                bg_buf[row_off + x] = pack_rgb24(r, g, b);
            }
        }

        let bar_h = 38usize.min(h / 6);
        let bar_y = h - bar_h;
        let sidebar_w = if w >= 900 { 154 } else { 0 };
        let work_w = w.saturating_sub(sidebar_w);

        let wel_w = 680usize.min(work_w.saturating_sub(136));
        let wel_h = 460usize.min(bar_y.saturating_sub(56));
        let exp_w = 610usize.min(work_w.saturating_sub(140));
        let exp_h = 400usize.min(bar_y.saturating_sub(64));
        let pad_w = 540usize.min(work_w.saturating_sub(150));
        let pad_h = 330usize.min(bar_y.saturating_sub(76));
        let con_w = 660usize.min(work_w.saturating_sub(136));
        let con_h = 410usize.min(bar_y.saturating_sub(64));

        let rects = [
            WindowRect { x: 155usize.min(work_w.saturating_sub(exp_w)), y: 60, w: exp_w, h: exp_h },
            WindowRect {
                x: (122 + work_w.saturating_sub(122 + wel_w) / 2).min(work_w.saturating_sub(wel_w)),
                y: (bar_y.saturating_sub(wel_h) / 2).max(20),
                w: wel_w,
                h: wel_h,
            },
            WindowRect { x: 235usize.min(work_w.saturating_sub(pad_w)), y: 108, w: pad_w, h: pad_h },
            WindowRect { x: 180usize.min(work_w.saturating_sub(con_w)), y: 80, w: con_w, h: con_h },
        ];

        let menu_w = 394usize.min(w.saturating_sub(16));
        let menu_h = 356usize.min(bar_y.saturating_sub(28));
        let menu_x = 4usize;
        let menu_y = bar_y.saturating_sub(menu_h + 2);

        let mut z_order = Vec::new();
        z_order.push(WindowId::SysMonitor);

        let fast_bgrx = fb.red_mask_shift == 16 && fb.green_mask_shift == 8 && fb.blue_mask_shift == 0;

        Some(Self {
            fb_addr: fb.address() as *mut u8,
            width: w,
            height: h,
            fb_pitch: fb.pitch as usize,
            r_shift: fb.red_mask_shift,
            g_shift: fb.green_mask_shift,
            b_shift: fb.blue_mask_shift,
            fast_bgrx,
            back_buf,
            bg_buf,
            blur_tmp: vec![0u32; w.max(h)],
            font,
            bar_h,
            bar_y,
            sidebar_w,
            cpu_brand: cpu_brand.to_string(),
            rects,
            saved_rects: rects,
            minimized: [false; 4],
            maximized: [false; 4],
            z_order,
            explorer: ExplorerState::new(),
            notepad: NotepadState::new(),
            dialog: None,
            menu_open: false,
            menu_hover: None,
            menu_x,
            menu_y,
            menu_w,
            menu_h,
            cursor_x: w / 2,
            cursor_y: h / 2,
            last_uptime: 0,
        })
    }

    pub fn console_max_lines(&self) -> usize {
        let r = self.rects[WindowId::Console.index()];
        let term_h = r.h.saturating_sub(36 + 18);
        (term_h.saturating_sub(24) / 18).saturating_sub(1).max(6)
    }

    fn top_visible_window(&self) -> Option<WindowId> {
        self.z_order
            .iter()
            .rev()
            .copied()
            .find(|id| !self.minimized[id.index()])
    }

    pub fn is_console_active(&self) -> bool {
        self.top_visible_window() == Some(WindowId::Console)
    }

    pub fn is_notepad_active(&self) -> bool {
        self.top_visible_window() == Some(WindowId::Notepad)
    }

    pub fn handle_notepad_key(&mut self, ev: KeyEvent) -> bool {
        self.notepad.handle_key(ev)
    }

    pub fn redraw_notepad_only(&mut self) {
        if !self.is_notepad_active() {
            return;
        }
        let r = self.rects[WindowId::Notepad.index()];
        self.draw_notepad_content(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39));
        if self.menu_open {
            self.draw_start_menu_inner();
        }
        self.present_rect(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39));
    }

    // ---- PRIMITIVAS DE COMPOSICAO EM RAM (ULTRARRAPIDAS, ZERO LEITURA VRAM!) ----

    #[inline]
    fn put_px(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        if x < self.width && y < self.height {
            self.back_buf[y * self.width + x] = pack_rgb24(r, g, b);
        }
    }

    #[inline]
    fn blend_px(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8, alpha: u8) {
        if x < self.width && y < self.height {
            let idx = y * self.width + x;
            self.back_buf[idx] = blend_u32(self.back_buf[idx], r, g, b, alpha);
        }
    }

    fn fill_rect(&mut self, x0: usize, y0: usize, rw: usize, rh: usize, c: (u8, u8, u8)) {
        let raw = pack_rgb24(c.0, c.1, c.2);
        let xe = (x0 + rw).min(self.width);
        let ye = (y0 + rh).min(self.height);
        for y in y0..ye {
            let row = y * self.width;
            self.back_buf[row + x0..row + xe].fill(raw);
        }
    }

    fn fill_rect_alpha(&mut self, x0: usize, y0: usize, rw: usize, rh: usize, c: (u8, u8, u8), alpha: u8) {
        let xe = (x0 + rw).min(self.width);
        let ye = (y0 + rh).min(self.height);
        for y in y0..ye {
            let row = y * self.width;
            for x in x0..xe {
                self.back_buf[row + x] = blend_u32(self.back_buf[row + x], c.0, c.1, c.2, alpha);
            }
        }
    }

    fn fill_vgrad(&mut self, x0: usize, y0: usize, rw: usize, rh: usize, top: (u8, u8, u8), bot: (u8, u8, u8)) {
        if rw == 0 || rh == 0 {
            return;
        }
        let xe = (x0 + rw).min(self.width);
        let ye = (y0 + rh).min(self.height);
        let denom = (rh.saturating_sub(1)).max(1) as u32;
        for y in y0..ye {
            let t = ((y - y0) as u32 * 255) / denom;
            let inv = 255 - t;
            let r = ((top.0 as u32 * inv + bot.0 as u32 * t) / 255) as u8;
            let g = ((top.1 as u32 * inv + bot.1 as u32 * t) / 255) as u8;
            let b = ((top.2 as u32 * inv + bot.2 as u32 * t) / 255) as u8;
            let raw = pack_rgb24(r, g, b);
            let row = y * self.width;
            self.back_buf[row + x0..row + xe].fill(raw);
        }
    }

    /// DESFOQUE REAL DE VIDRO WINDOWS VISTA AERO (2-pass separable box blur em O(N)!)
    fn blur_rect(&mut self, x0: usize, y0: usize, rw: usize, rh: usize, radius: usize) {
        let x1 = (x0 + rw).min(self.width);
        let y1 = (y0 + rh).min(self.height);
        if x1 <= x0 + 2 || y1 <= y0 + 2 || radius == 0 {
            return;
        }
        let w = self.width;
        let win = (radius * 2 + 1) as u32;

        for _pass in 0..2 {
            // Passada Horizontal
            for y in y0..y1 {
                let row = y * w;
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                for k in 0..=(radius * 2) {
                    let sx = (x0 + k).saturating_sub(radius).clamp(x0, x1 - 1);
                    let p = self.back_buf[row + sx];
                    sr += (p >> 16) & 0xFF;
                    sg += (p >> 8) & 0xFF;
                    sb += p & 0xFF;
                }
                for x in x0..x1 {
                    self.blur_tmp[x - x0] = pack_rgb24((sr / win) as u8, (sg / win) as u8, (sb / win) as u8);
                    let sub_x = x.saturating_sub(radius).max(x0);
                    let add_x = (x + radius + 1).min(x1 - 1);
                    let p_sub = self.back_buf[row + sub_x];
                    let p_add = self.back_buf[row + add_x];
                    sr = sr + ((p_add >> 16) & 0xFF) - ((p_sub >> 16) & 0xFF);
                    sg = sg + ((p_add >> 8) & 0xFF) - ((p_sub >> 8) & 0xFF);
                    sb = sb + (p_add & 0xFF) - (p_sub & 0xFF);
                }
                self.back_buf[row + x0..row + x1].copy_from_slice(&self.blur_tmp[0..(x1 - x0)]);
            }

            // Passada Vertical
            for x in x0..x1 {
                let mut sr = 0u32;
                let mut sg = 0u32;
                let mut sb = 0u32;
                for k in 0..=(radius * 2) {
                    let sy = (y0 + k).saturating_sub(radius).clamp(y0, y1 - 1);
                    let p = self.back_buf[sy * w + x];
                    sr += (p >> 16) & 0xFF;
                    sg += (p >> 8) & 0xFF;
                    sb += p & 0xFF;
                }
                for y in y0..y1 {
                    self.blur_tmp[y - y0] = pack_rgb24((sr / win) as u8, (sg / win) as u8, (sb / win) as u8);
                    let sub_y = y.saturating_sub(radius).max(y0);
                    let add_y = (y + radius + 1).min(y1 - 1);
                    let p_sub = self.back_buf[sub_y * w + x];
                    let p_add = self.back_buf[add_y * w + x];
                    sr = sr + ((p_add >> 16) & 0xFF) - ((p_sub >> 16) & 0xFF);
                    sg = sg + ((p_add >> 8) & 0xFF) - ((p_sub >> 8) & 0xFF);
                    sb = sb + (p_add & 0xFF) - (p_sub & 0xFF);
                }
                for y in y0..y1 {
                    self.back_buf[y * w + x] = self.blur_tmp[y - y0];
                }
            }
        }
    }

    /// Renderizacao de texto Arial TrueType com Anti-Aliasing suave!
    fn draw_text_aa(&mut self, x: usize, y: usize, text: &str, px: u16, color: (u8, u8, u8), max_w: usize) {
        let mut pen_x = x as i32;
        let max_x = (x + max_w).min(self.width) as i32;
        let top_y = y as i32;
        let w = self.width;
        let h = self.height;

        for ch in text.chars() {
            let g = self.font.get_glyph(ch, px);
            if pen_x + g.advance > max_x && pen_x > x as i32 {
                break;
            }
            for gy in 0..g.height {
                let py = top_y + g.min_y + gy as i32;
                if py < 0 || py >= h as i32 {
                    continue;
                }
                let row = (py as usize) * w;
                let g_row = gy * g.width;
                for gx in 0..g.width {
                    let a = g.alpha[g_row + gx];
                    if a == 0 {
                        continue;
                    }
                    let px_i = pen_x + g.min_x + gx as i32;
                    if px_i >= 0 && px_i < max_x {
                        let idx = row + px_i as usize;
                        self.back_buf[idx] = blend_u32(self.back_buf[idx], color.0, color.1, color.2, a);
                    }
                }
            }
            pen_x += g.advance;
        }
    }

    fn draw_text_alpha(&mut self, x: usize, y: usize, text: &str, px: u16, color: (u8, u8, u8), opacity: u8, max_w: usize) {
        let mut pen_x = x as i32;
        let max_x = (x + max_w).min(self.width) as i32;
        let top_y = y as i32;
        let w = self.width;
        let h = self.height;
        let op = opacity as u32;

        for ch in text.chars() {
            let g = self.font.get_glyph(ch, px);
            if pen_x + g.advance > max_x && pen_x > x as i32 {
                break;
            }
            for gy in 0..g.height {
                let py = top_y + g.min_y + gy as i32;
                if py < 0 || py >= h as i32 {
                    continue;
                }
                let row = (py as usize) * w;
                let g_row = gy * g.width;
                for gx in 0..g.width {
                    let raw_a = g.alpha[g_row + gx] as u32;
                    if raw_a == 0 {
                        continue;
                    }
                    let a = ((raw_a * op) / 255) as u8;
                    if a == 0 {
                        continue;
                    }
                    let px_i = pen_x + g.min_x + gx as i32;
                    if px_i >= 0 && px_i < max_x {
                        let idx = row + px_i as usize;
                        self.back_buf[idx] = blend_u32(self.back_buf[idx], color.0, color.1, color.2, a);
                    }
                }
            }
            pen_x += g.advance;
        }
    }

    fn draw_text_shadow(&mut self, x: usize, y: usize, text: &str, px: u16, color: (u8, u8, u8), max_w: usize) {
        self.draw_text_alpha(x + 1, y + 1, text, px, (0, 0, 0), 175, max_w);
        self.draw_text_aa(x, y, text, px, color, max_w);
    }

    /// Halo branco luminoso oficial das barras de titulo do Windows Vista Aero!
    fn draw_text_aero_title(&mut self, x: usize, y: usize, text: &str, px: u16, max_w: usize) {
        self.draw_text_alpha(x.saturating_sub(1), y, text, px, (255, 255, 255), 115, max_w);
        self.draw_text_alpha(x + 1, y, text, px, (255, 255, 255), 115, max_w);
        self.draw_text_alpha(x, y.saturating_sub(1), text, px, (255, 255, 255), 115, max_w);
        self.draw_text_alpha(x, y + 1, text, px, (255, 255, 255), 115, max_w);
        self.draw_text_aa(x, y, text, px, (14, 24, 34), max_w);
    }

    fn draw_line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: (u8, u8, u8)) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            if x0 >= 0 && y0 >= 0 {
                self.put_px(x0 as usize, y0 as usize, c.0, c.1, c.2);
            }
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    // ---- COPIA RAPIDA DO BACKBUFFER RAM -> VRAM + CURSOR ZERO-FLICKER ----

    fn present_rect(&self, x0: usize, y0: usize, rw: usize, rh: usize) {
        let x1 = (x0 + rw).min(self.width);
        let y1 = (y0 + rh).min(self.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let count = x1 - x0;

        if self.fast_bgrx {
            for y in y0..y1 {
                unsafe {
                    let src = self.back_buf.as_ptr().add(y * self.width + x0);
                    let dst = self.fb_addr.add(y * self.fb_pitch + x0 * 4) as *mut u32;
                    core::ptr::copy_nonoverlapping(src, dst, count);
                }
            }
        } else {
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = self.back_buf[y * self.width + x];
                    let packed = (((p >> 16) & 0xFF) << self.r_shift)
                        | (((p >> 8) & 0xFF) << self.g_shift)
                        | ((p & 0xFF) << self.b_shift);
                    unsafe {
                        (self.fb_addr.add(y * self.fb_pitch + x * 4) as *mut u32).write_volatile(packed);
                    }
                }
            }
        }

        if rects_overlap(x0, y0, x1 - x0, y1 - y0, self.cursor_x, self.cursor_y, CURSOR_W, CURSOR_H) {
            self.draw_cursor_direct();
        }
    }

    fn draw_cursor_direct(&self) {
        for row in 0..CURSOR_H {
            let py = self.cursor_y + row;
            if py >= self.height {
                break;
            }
            for col in 0..CURSOR_W {
                let px = self.cursor_x + col;
                if px >= self.width {
                    break;
                }
                let color = match CURSOR_SHAPE[row][col] {
                    b'#' => Some((10u8, 18u8, 28u8)),
                    b'@' => Some((252u8, 254u8, 255u8)),
                    _ => None,
                };
                if let Some((r, g, b)) = color {
                    let packed = ((r as u32) << self.r_shift)
                        | ((g as u32) << self.g_shift)
                        | ((b as u32) << self.b_shift);
                    unsafe {
                        (self.fb_addr.add(py * self.fb_pitch + px * 4) as *mut u32).write_volatile(packed);
                    }
                }
            }
        }
    }

    pub fn move_cursor(&mut self, new_x: usize, new_y: usize) {
        let old_x = self.cursor_x;
        let old_y = self.cursor_y;
        self.cursor_x = new_x.min(self.width.saturating_sub(1));
        self.cursor_y = new_y.min(self.height.saturating_sub(1));
        // Restaura somente o retangulo 12x19 antigo direto do Backbuffer RAM (0 leituras da VRAM!)
        self.present_rect(old_x, old_y, CURSOR_W, CURSOR_H);
        self.draw_cursor_direct();
    }

    // ---- LOGO OFICIAL YASMIN OS (ESPIRAL ROXO/ROSA/LILAS) ----

    fn draw_yasmin_logo(&mut self, cx: i32, cy: i32, radius: i32, glass_orb: bool) {
        let r2 = radius * radius;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let d2 = dx * dx + dy * dy;
                if d2 > r2 {
                    continue;
                }
                let px = cx + dx;
                let py = cy + dy;
                if px < 0 || py < 0 || px >= self.width as i32 || py >= self.height as i32 {
                    continue;
                }

                let dist = isqrt(d2);
                let rn = (dist * 100) / radius.max(1);
                let ang = atan2_256(dy, dx);
                let swirl = ang.wrapping_add(((rn * 78) / 100) as u8);

                let mut color = if rn >= 91 && glass_orb {
                    if dy < 0 { (222, 232, 248) } else { (62, 36, 102) }
                } else if rn < 34 {
                    if glass_orb { (46, 18, 82) } else { (250, 245, 255) }
                } else if (150..248).contains(&swirl) && rn >= 44 {
                    if rn > 72 { (246, 118, 196) } else { (255, 152, 214) }
                } else if (68..178).contains(&swirl) && rn < 78 {
                    if rn < 56 { (182, 134, 252) } else { (152, 98, 238) }
                } else if rn > 74 {
                    (74, 18, 134)
                } else {
                    (122, 46, 192)
                };

                if glass_orb && dy < -(radius / 7) && rn < 88 {
                    color = blend_rgb(color, (255, 248, 255), 86);
                } else if glass_orb && rn >= 84 && rn < 91 {
                    color = blend_rgb(color, (200, 140, 255), 74);
                }

                // Borda externa suavizada (anti-aliasing no circulo)
                let edge_alpha = if rn >= 96 { 150u8 } else { 255u8 };
                self.blend_px(px as usize, py as usize, color.0, color.1, color.2, edge_alpha);
            }
        }
    }

    // ---- RESTAURACAO INSTANTANEA DO WALLPAPER EM CACHE ----

    fn restore_wallpaper_rect(&mut self, x0: usize, y0: usize, rw: usize, rh: usize) {
        let x1 = (x0 + rw).min(self.width);
        let y1 = (y0 + rh).min(self.height);
        for y in y0..y1 {
            let row = y * self.width;
            self.back_buf[row + x0..row + x1].copy_from_slice(&self.bg_buf[row + x0..row + x1]);
        }
    }

    // ---- ICONES DA AREA DE TRABALHO ----

    fn icon_rect(idx: usize) -> WindowRect {
        WindowRect { x: 12, y: 16 + idx * 92, w: 96, h: 82 }
    }

    fn draw_desktop_icons(&mut self) {
        for (i, label) in DESKTOP_ICONS.iter().enumerate() {
            let r = Self::icon_rect(i);
            let ix = r.x + 28;
            let iy = r.y + 6;

            match i {
                0 => {
                    self.fill_rect(ix, iy, 40, 28, (24, 44, 66));
                    self.fill_vgrad(ix + 2, iy + 2, 36, 22, (108, 212, 250), (24, 122, 192));
                    self.fill_rect(ix + 16, iy + 28, 8, 6, (186, 204, 220));
                    self.fill_rect(ix + 9, iy + 34, 22, 4, (226, 238, 248));
                }
                1 => {
                    self.draw_yasmin_logo((ix + 20) as i32, (iy + 19) as i32, 19, true);
                }
                2 => {
                    self.fill_rect(ix, iy + 2, 40, 34, (148, 202, 232));
                    self.fill_vgrad(ix + 2, iy + 4, 36, 7, (78, 162, 214), (30, 96, 148));
                    self.fill_rect(ix + 2, iy + 11, 36, 23, (12, 22, 34));
                    self.draw_text_aa(ix + 6, iy + 13, ">_", 16, (98, 255, 158), 30);
                }
                _ => {
                    self.fill_rect(ix + 4, iy, 32, 38, (124, 158, 184));
                    self.fill_vgrad(ix + 6, iy + 2, 28, 34, (252, 254, 255), (228, 238, 246));
                    self.fill_rect(ix + 24, iy + 2, 10, 10, (192, 214, 232));
                    self.fill_rect(ix + 10, iy + 14, 18, 2, (58, 126, 178));
                    self.fill_rect(ix + 10, iy + 20, 16, 2, (95, 148, 188));
                    self.fill_rect(ix + 10, iy + 26, 12, 2, (95, 148, 188));
                }
            }

            let tw = self.font.measure_width(label, 13);
            let tx = r.x + r.w.saturating_sub(tw) / 2;
            self.draw_text_shadow(tx, r.y + 48, label, 13, (250, 253, 255), r.w);
        }
    }

    // ---- WINDOWS VISTA SIDEBAR & GADGETS COM VIDRO FOSCO REAL ----

    fn clock_rect(&self) -> WindowRect {
        let sx = self.width.saturating_sub(self.sidebar_w);
        WindowRect { x: sx + 22, y: 16, w: 110, h: 110 }
    }

    fn is_rect_covered_by_window(&self, target: WindowRect) -> bool {
        for &id in &self.z_order {
            if self.minimized[id.index()] {
                continue;
            }
            let wr = self.rects[id.index()];
            if rects_overlap(target.x, target.y, target.w, target.h, wr.x, wr.y, wr.w + 12, wr.h + 12) {
                return true;
            }
        }
        false
    }

    fn draw_sidebar_full(&mut self) {
        if self.sidebar_w == 0 {
            return;
        }
        let sx = self.width - self.sidebar_w;

        // Vidro fosco real da Vista Sidebar
        self.blur_rect(sx, 0, self.sidebar_w, self.bar_y, 5);
        self.fill_rect_alpha(sx, 0, self.sidebar_w, self.bar_y, (10, 26, 38), 64);
        self.fill_rect_alpha(sx, 0, 1, self.bar_y, (220, 245, 255), 115);

        // 1. Relogio Analogico Vista
        self.draw_analog_clock_gadget(self.last_uptime);

        // 2. Calendario Laranja Vista (Dezembro 2026 / 08)
        let cal_x = sx + 22;
        let cal_y = 142usize;
        let cal_w = 110usize;
        let cal_h = 112usize;
        if cal_y + cal_h < self.bar_y {
            self.fill_rect_alpha(cal_x + 4, cal_y + 4, cal_w, cal_h, (0, 0, 0), 85);
            self.fill_rect(cal_x, cal_y, cal_w, cal_h, (132, 52, 16));
            self.fill_vgrad(cal_x + 1, cal_y + 1, cal_w - 2, 26, (248, 144, 56), (202, 82, 20));
            let dt = rtc::read_datetime();
            let mut my_hdr = StackStr::<16>::new();
            let _ = write!(my_hdr, "{} {}", rtc::month_short(dt.month), dt.year);
            let mut day_str = StackStr::<8>::new();
            let _ = write!(day_str, "{:02}", dt.day);
            let wd = rtc::weekday_pt(dt.year, dt.month, dt.day);
            let hw = self.font.measure_width(my_hdr.as_str(), 14);
            self.draw_text_shadow(cal_x + cal_w.saturating_sub(hw) / 2, cal_y + 6, my_hdr.as_str(), 14, (255, 250, 240), 100);
            self.fill_vgrad(cal_x + 1, cal_y + 27, cal_w - 2, cal_h - 28, (242, 118, 42), (210, 80, 18));
            let dw = self.font.measure_width(day_str.as_str(), 42);
            self.draw_text_shadow(cal_x + cal_w.saturating_sub(dw) / 2, cal_y + 34, day_str.as_str(), 42, (255, 255, 255), 80);
            let wdw = self.font.measure_width(wd, 13);
            self.draw_text_shadow(cal_x + cal_w.saturating_sub(wdw) / 2, cal_y + 84, wd, 13, (255, 242, 224), 104);
        }

        // 3. Medidor de Desempenho Vista
        let ram_x = sx + 14;
        let ram_y = 270usize;
        let ram_w = 126usize;
        let ram_h = 84usize;
        if ram_y + ram_h < self.bar_y {
            self.fill_rect_alpha(ram_x + 4, ram_y + 4, ram_w, ram_h, (0, 0, 0), 75);
            self.fill_rect(ram_x, ram_y, ram_w, ram_h, (125, 182, 214));
            self.fill_vgrad(ram_x + 1, ram_y + 1, ram_w - 2, ram_h - 2, (24, 52, 74), (10, 26, 38));
            self.draw_text_aa(ram_x + 10, ram_y + 8, "Desempenho", 14, (160, 235, 255), 110);
            let mb = pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / (1024 * 1024));
            let mut s = StackStr::<24>::new();
            let _ = write!(s, "RAM: {} MB", mb.max(1));
            self.draw_text_aa(ram_x + 10, ram_y + 28, s.as_str(), 13, (128, 255, 168), 110);
            self.fill_rect(ram_x + 10, ram_y + 47, ram_w - 20, 12, (62, 98, 122));
            self.fill_rect(ram_x + 11, ram_y + 48, ram_w - 22, 10, (8, 18, 28));
            self.fill_vgrad(ram_x + 11, ram_y + 48, 16, 10, (132, 245, 150), (34, 178, 68));
            self.draw_text_aa(ram_x + 10, ram_y + 64, "CPU: HLT Idle", 12, (195, 224, 240), 110);
        }

        // 4. Nota Adesiva Vista
        let note_x = sx + 18;
        let note_y = 370usize;
        let note_w = 118usize;
        let note_h = 92usize;
        if note_y + note_h < self.bar_y {
            self.fill_rect_alpha(note_x + 4, note_y + 4, note_w, note_h, (0, 0, 0), 75);
            self.fill_vgrad(note_x, note_y, note_w, note_h, (252, 240, 152), (242, 222, 108));
            self.fill_rect(note_x, note_y, note_w, 16, (234, 210, 88));
            self.draw_text_aa(note_x + 10, note_y + 22, "Yasmin OS", 14, (64, 52, 18), 100);
            self.draw_text_aa(note_x + 10, note_y + 40, "Rust AMD64", 13, (82, 68, 24), 100);
            self.draw_text_aa(note_x + 10, note_y + 56, "Aero Vista Real", 13, (82, 68, 24), 100);
            self.draw_text_aa(note_x + 10, note_y + 72, "Ultra Otimizado", 12, (28, 108, 46), 100);
        }
    }

    fn draw_analog_clock_gadget(&mut self, uptime_secs: u64) {
        if self.sidebar_w == 0 {
            return;
        }
        let cr = self.clock_rect();
        let cx = (cr.x + cr.w / 2) as i32;
        let cy = (cr.y + cr.h / 2) as i32;
        let radius = 49i32;

        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let d2 = dx * dx + dy * dy;
                if d2 > radius * radius {
                    continue;
                }
                let px = (cx + dx) as usize;
                let py = (cy + dy) as usize;
                let dist = isqrt(d2);
                let c = if dist >= radius - 2 {
                    (36, 48, 62)
                } else if dist >= radius - 6 {
                    if dy < 0 { (232, 240, 248) } else { (136, 150, 164) }
                } else if dy < -(radius / 4) {
                    (252, 254, 255)
                } else {
                    (234, 241, 248)
                };
                let alpha = if dist >= radius - 1 { 170 } else { 255 };
                self.blend_px(px, py, c.0, c.1, c.2, alpha);
            }
        }

        for h in 0..12 {
            let (vx, vy) = clock_vec(h * 5);
            let x0 = cx + (vx * 35) / 100;
            let y0 = cy + (vy * 35) / 100;
            let x1 = cx + (vx * 41) / 100;
            let y1 = cy + (vy * 41) / 100;
            self.draw_line(x0, y0, x1, y1, (44, 58, 72));
        }

        let _ = uptime_secs;
        let dt = rtc::read_datetime();
        let sec_step = (dt.second as usize) % 60;
        let min_step = (dt.minute as usize) % 60;
        let hr_step = ((dt.hour as usize) % 12) * 5 + (min_step / 12);

        let (hx, hy) = clock_vec(hr_step);
        self.draw_line(cx, cy, cx + (hx * 22) / 100, cy + (hy * 22) / 100, (22, 32, 44));
        self.draw_line(cx + 1, cy, cx + 1 + (hx * 22) / 100, cy + (hy * 22) / 100, (22, 32, 44));

        let (mx, my) = clock_vec(min_step);
        self.draw_line(cx, cy, cx + (mx * 33) / 100, cy + (my * 33) / 100, (32, 44, 58));

        let (sx, sy) = clock_vec(sec_step);
        self.draw_line(cx, cy, cx + (sx * 37) / 100, cy + (sy * 37) / 100, (218, 42, 38));

        self.fill_rect((cx - 2) as usize, (cy - 2) as usize, 5, 5, (38, 50, 64));
    }

    // ---- JANELAS WINDOWS VISTA AERO GLASS COM DESFOQUE REAL ----

    fn draw_window(&mut self, id: WindowId, sh: &Shell) {
        if self.minimized[id.index()] {
            return;
        }
        let r = self.rects[id.index()];
        let is_active = self.top_visible_window() == Some(id);
        let title_h = 31usize;
        let border = 8usize;

        // 1. Sombra difusa multicamada estilo Windows Vista Aero
        for layer in (1..=6).rev() {
            let alpha = if is_active { (22 - layer * 2) as u8 } else { (12 - layer) as u8 };
            self.fill_rect_alpha(
                r.x.saturating_sub(layer / 2),
                r.y + layer,
                r.w + layer,
                r.h + layer,
                (0, 0, 0),
                alpha,
            );
        }

        // 2. DESFOQUE REAL (Blur) nas 4 faixas de vidro da moldura Aero!
        let blur_rad = 5usize;
        self.blur_rect(r.x, r.y, r.w, title_h, blur_rad);
        self.blur_rect(r.x, r.y + title_h, border, r.h.saturating_sub(title_h), blur_rad);
        self.blur_rect(r.x + r.w.saturating_sub(border), r.y + title_h, border, r.h.saturating_sub(title_h), blur_rad);
        self.blur_rect(r.x, r.y + r.h.saturating_sub(border), r.w, border, blur_rad);

        // 3. Tinta de vidro + reflexos diagonais brilhantes + cantos arredondados
        let base_alpha = if is_active { 108u8 } else { 78u8 };
        let shine_alpha = if is_active { 165u8 } else { 104u8 };
        let tint = if is_active { (168, 218, 246) } else { (192, 214, 230) };

        for y in r.y..(r.y + r.h).min(self.bar_y) {
            let ly = y - r.y;
            let in_center_y = ly >= title_h && ly < r.h.saturating_sub(border);
            for x in r.x..(r.x + r.w).min(self.width) {
                let lx = x - r.x;
                if in_center_y && lx >= border && lx < r.w.saturating_sub(border) {
                    continue; // O centro sera preenchido pelo corpo da janela
                }

                // Cantos superiores arredondados suaves (raio 5px)
                let cut_tl = (ly == 0 && lx < 5)
                    || (ly == 1 && lx < 3)
                    || (ly == 2 && lx < 2)
                    || (ly == 3 && lx < 1)
                    || (ly == 4 && lx < 1);
                let rx = r.w - 1 - lx;
                let cut_tr = (ly == 0 && rx < 5)
                    || (ly == 1 && rx < 3)
                    || (ly == 2 && rx < 2)
                    || (ly == 3 && rx < 1)
                    || (ly == 4 && rx < 1);
                if cut_tl || cut_tr {
                    continue;
                }

                let outer = lx == 0
                    || rx == 0
                    || ly == 0
                    || ly == r.h - 1
                    || (ly == 1 && (lx == 3 || rx == 3))
                    || (ly == 2 && (lx == 2 || rx == 2))
                    || (ly == 3 && (lx == 1 || rx == 1));
                let inner = lx == 1 || rx == 1 || ly == 1 || ly == r.h - 2;

                if outer {
                    self.blend_px(x, y, 16, 36, 54, 228);
                } else if inner {
                    self.blend_px(x, y, 248, 253, 255, if is_active { 210 } else { 145 });
                } else {
                    let diag = lx + ly * 2;
                    let a = if (diag > 55 && diag < 135) || (diag > 235 && diag < 305) {
                        shine_alpha
                    } else if ly < title_h / 2 {
                        base_alpha.saturating_add(24)
                    } else {
                        base_alpha
                    };
                    self.blend_px(x, y, tint.0, tint.1, tint.2, a);
                }
            }
        }

        // 4. Botoes oficiais agrupados do Windows Vista Aero: [ — ] [ □ ] [ × ]
        let by = r.y + 1;
        let bh = 20usize;
        let close_w = 42usize;
        let cap_w = 27usize;
        let close_x = r.x + r.w - border - close_w;
        let max_x = close_x - cap_w - 1;
        let min_x = max_x - cap_w - 1;

        self.draw_vista_caption_btn(min_x, by, cap_w, bh, false, is_active);
        self.fill_rect(min_x + 9, by + 13, 9, 2, (250, 254, 255));

        self.draw_vista_caption_btn(max_x, by, cap_w, bh, false, is_active);
        self.fill_rect(max_x + 8, by + 5, 11, 10, (250, 254, 255));
        self.fill_rect(max_x + 10, by + 8, 7, 5, (72, 128, 166));

        self.draw_vista_caption_btn(close_x, by, close_w, bh, true, is_active);
        self.draw_text_aa(close_x + 16, by + 2, "x", 15, (255, 255, 255), 16);

        // 5. Titulo em Arial com halo branco Aero Vista!
        let title_str = match id {
            WindowId::Explorer => format!("Computador - {}", self.explorer.cwd_path),
            WindowId::SysMonitor => String::from("Central de Boas-Vindas - Yasmin OS"),
            WindowId::Notepad => format!("{} - Bloco de Notas", self.notepad.filename),
            WindowId::Console => String::from("Prompt de Comando (C:\\)"),
        };
        self.draw_text_aero_title(r.x + 14, r.y + 8, &title_str, 14, r.w.saturating_sub(132));

        // 6. Corpo interno com borda dupla de vidro
        let bx = r.x + border;
        let bby = r.y + title_h;
        let bw = r.w.saturating_sub(border * 2);
        let bbh = r.h.saturating_sub(title_h + border);

        self.fill_rect(bx, bby, bw, bbh, (86, 124, 152));
        self.fill_rect(bx + 1, bby + 1, bw.saturating_sub(2), bbh.saturating_sub(2), (255, 255, 255));

        match id {
            WindowId::Explorer => self.draw_explorer_content(bx, bby, bw, bbh),
            WindowId::SysMonitor => self.draw_welcome_center_content(bx, bby, bw, bbh),
            WindowId::Notepad => self.draw_notepad_content(bx, bby, bw, bbh),
            WindowId::Console => self.draw_console_inner(bx, bby, bw, bbh, sh),
        }
    }

    fn draw_vista_caption_btn(&mut self, x0: usize, y0: usize, bw: usize, bh: usize, is_close: bool, active: bool) {
        for y in y0..(y0 + bh) {
            let top = y < y0 + bh / 2;
            for x in x0..(x0 + bw) {
                let edge = x == x0 || x == x0 + bw - 1 || y == y0 + bh - 1;
                if edge {
                    self.blend_px(x, y, 26, 48, 68, 220);
                } else {
                    let c = if is_close {
                        if top {
                            if active { (246, 148, 134) } else { (194, 134, 128) }
                        } else if active {
                            (198, 44, 34)
                        } else {
                            (152, 76, 74)
                        }
                    } else if top {
                        if active { (192, 224, 246) } else { (168, 192, 210) }
                    } else if active {
                        (92, 144, 182)
                    } else {
                        (104, 128, 148)
                    };
                    self.blend_px(x, y, c.0, c.1, c.2, 218);
                }
            }
        }
    }

    // ---- CENTRAL DE BOAS-VINDAS (ESTILO WINDOWS VISTA ULTIMATE) ----

    fn draw_welcome_center_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Barra de endereco superior estilo Vista
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 34, (236, 246, 254), (210, 228, 244));
        self.fill_rect(bx + 1, by + 35, bw.saturating_sub(2), 1, (164, 194, 216));

        // Botoes circulares de navegacao Vista
        self.fill_vgrad(bx + 8, by + 6, 24, 22, (112, 192, 242), (38, 114, 178));
        self.draw_text_aa(bx + 15, by + 9, "<", 15, (255, 255, 255), 14);
        self.fill_vgrad(bx + 35, by + 6, 24, 22, (158, 202, 232), (96, 146, 186));
        self.draw_text_aa(bx + 43, by + 9, ">", 15, (238, 248, 255), 14);

        // Barra de Breadcrumb
        let bc_w = bw.saturating_sub(212);
        self.fill_rect(bx + 66, by + 6, bc_w, 22, (148, 178, 202));
        self.fill_rect(bx + 67, by + 7, bc_w.saturating_sub(2), 20, (252, 254, 255));
        self.draw_text_aa(bx + 76, by + 10, "Painel de Controle  >  Central de Boas-Vindas", 13, (26, 62, 94), bc_w.saturating_sub(14));

        // Caixa Pesquisar
        let sx = bx + 72 + bc_w;
        let sw = bw.saturating_sub(80 + bc_w);
        self.fill_rect(sx, by + 6, sw, 22, (148, 178, 202));
        self.fill_rect(sx + 1, by + 7, sw.saturating_sub(2), 20, (255, 255, 255));
        self.draw_text_aa(sx + 8, by + 10, "Pesquisar", 13, (128, 148, 166), sw.saturating_sub(14));

        // Banner verde-esmeralda classico do Windows Vista Welcome Center!
        let ban_y = by + 36;
        let ban_h = 122usize;
        for y in ban_y..(ban_y + ban_h) {
            let ty = ((y - ban_y) * 255) / ban_h.max(1);
            for x in (bx + 1)..(bx + bw - 1) {
                let tx = ((x - bx) * 255) / bw.max(1);
                let r = (22 + (tx * 38) / 255) as u8;
                let g = (104 + (tx * 72) / 255 - (ty * 14) / 255) as u8;
                let b = (118 - (tx * 24) / 255 + (ty * 8) / 255) as u8;
                self.put_px(x, y, r, g, b);
            }
        }
        // Marca d'agua elegante "welcome" em Arial suave (igual as fotos!)
        self.draw_text_alpha(bx + bw.saturating_sub(186), ban_y + ban_h - 46, "welcome", 44, (230, 255, 238), 72, 180);

        // Logo oficial espiral roxo do Yasmin OS no banner
        self.draw_yasmin_logo((bx + 54) as i32, (ban_y + 61) as i32, 36, false);

        self.draw_text_shadow(bx + 104, ban_y + 14, "Yasmin OS Ultimate v0.7", 22, (252, 255, 254), bw.saturating_sub(120));
        let cpu = self.cpu_brand.clone();
        self.draw_text_shadow(bx + 104, ban_y + 44, &cpu, 14, (230, 252, 246), bw.saturating_sub(120));

        if let Some(m) = pmm::current_stats() {
            let mut rl = StackStr::<64>::new();
            let _ = write!(
                rl,
                "Memória RAM: {} MB total  |  Em uso pelo Yasmin OS: {} MB",
                m.total_usable_bytes / (1024 * 1024),
                (m.allocated_by_kernel_bytes / (1024 * 1024)).max(1)
            );
            self.draw_text_shadow(bx + 104, ban_y + 64, rl.as_str(), 14, (224, 254, 238), bw.saturating_sub(120));
        }

        let mut dl = StackStr::<64>::new();
        match ahci::active_port() {
            Some(p) => {
                let vol = fat32::volume_label().unwrap_or_else(|| "FAT32".to_string());
                let _ = write!(dl, "Disco SATA AHCI: Porta {}  |  Unidade C:\\ ({})", p, vol);
            }
            None => { let _ = write!(dl, "Vídeo: {}x{} 32-bit UEFI GOP", self.width, self.height); }
        }
        self.draw_text_shadow(bx + 104, ban_y + 84, dl.as_str(), 14, (220, 248, 244), bw.saturating_sub(120));
        self.draw_text_aa(bx + 104, ban_y + 103, "Kernel Híbrido AMD64 em Rust  •  Heap ativo", 12, (206, 242, 236), bw.saturating_sub(120));

        // Secao 1: Acoes rapidas clicaveis
        let sec_y = ban_y + ban_h + 14;
        self.draw_text_aa(bx + 18, sec_y, "1. Começar a usar o Yasmin OS", 15, (24, 96, 154), bw.saturating_sub(36));
        self.fill_rect(bx + 18, sec_y + 20, bw.saturating_sub(36), 1, (206, 222, 236));

        let cards = [
            ("Explorador C:\\", "Navegar no SSD SATA"),
            ("Prompt de Comando", "Executar comandos"),
            ("Ler Leiame.txt", "Notas do sistema"),
        ];
        let cw = (bw.saturating_sub(52)) / 3;
        let cy = sec_y + 28;
        for (i, (t, sub)) in cards.iter().enumerate() {
            let cx = bx + 18 + i * (cw + 8);
            self.fill_rect(cx, cy, cw, 52, (186, 212, 232));
            self.fill_vgrad(cx + 1, cy + 1, cw.saturating_sub(2), 50, (250, 253, 255), (234, 245, 254));
            self.draw_text_aa(cx + 10, cy + 8, t, 14, (18, 72, 122), cw.saturating_sub(16));
            self.draw_text_aa(cx + 10, cy + 28, sub, 12, (78, 102, 122), cw.saturating_sub(16));
        }

        // Secao 2: Hardware PCI real
        let sec2_y = cy + 64;
        self.draw_text_aa(bx + 18, sec2_y, "2. Hardware PCI detectado neste computador", 15, (24, 96, 154), bw.saturating_sub(36));
        self.fill_rect(bx + 18, sec2_y + 20, bw.saturating_sub(36), 1, (206, 222, 236));

        let devs = pci::devices_snapshot();
        let max_rows = (by + bh).saturating_sub(sec2_y + 30) / 18;
        for (i, d) in devs.iter().take(max_rows).enumerate() {
            let mut pl = StackStr::<64>::new();
            let _ = write!(
                pl,
                "{:02X}:{:02X}.{}   {}  •  {}  ({:04X}:{:04X})",
                d.bus, d.dev, d.func, d.vendor_name(), d.class_name(), d.vendor_id, d.device_id
            );
            self.draw_text_aa(bx + 20, sec2_y + 26 + i * 18, pl.as_str(), 13, (36, 56, 74), bw.saturating_sub(36));
        }
    }

    // ---- EXPLORADOR DE ARQUIVOS WINDOWS VISTA (C:\) ----

    fn draw_explorer_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Barra de endereco superior
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 36, (236, 246, 254), (210, 228, 244));

        // Botao Voltar azul brilhante estilo Vista
        let back_x = bx + 8;
        let back_y = by + 6;
        self.fill_rect(back_x, back_y, 38, 24, (36, 106, 166));
        self.fill_vgrad(back_x + 1, back_y + 1, 36, 22, (112, 192, 242), (38, 118, 180));
        self.draw_text_aa(back_x + 11, back_y + 4, "<-", 15, (255, 255, 255), 24);

        let path_x = bx + 54;
        let path_w = bw.saturating_sub(64);
        self.fill_rect(path_x, back_y, path_w, 24, (148, 178, 202));
        self.fill_rect(path_x + 1, back_y + 1, path_w.saturating_sub(2), 22, (255, 255, 255));
        let path = self.explorer.cwd_path.clone();
        self.draw_text_aa(path_x + 10, back_y + 5, &path, 14, (18, 58, 92), path_w.saturating_sub(18));

        // Barra de comandos verde-petroleo caracteristica do Windows Vista Explorer (foto 4!)
        self.fill_vgrad(bx + 1, by + 37, bw.saturating_sub(2), 26, (58, 128, 146), (24, 88, 106));
        self.draw_text_shadow(bx + 14, by + 43, "Organizar      Exibir      Propriedades do Sistema", 13, (242, 252, 255), bw.saturating_sub(24));

        // Lista clicavel de pastas e arquivos reais
        let list_y = by + 70;
        let row_h = 30usize;
        let max_rows = bh.saturating_sub(96) / row_h;

        let entries = self.explorer.entries.clone();
        if entries.is_empty() {
            self.draw_text_aa(bx + 18, list_y + 10, "Pasta vazia ou unidade C:\\ não montada.", 14, (108, 126, 142), bw.saturating_sub(30));
        } else {
            for (i, e) in entries.iter().take(max_rows).enumerate() {
                let ry = list_y + i * row_h;
                if i % 2 == 1 {
                    self.fill_rect(bx + 6, ry, bw.saturating_sub(12), row_h - 2, (240, 247, 253));
                }
                if e.is_dir {
                    self.draw_mini_folder(bx + 14, ry + 6);
                    self.draw_text_aa(bx + 42, ry + 7, &e.name, 15, (18, 62, 108), bw.saturating_sub(140));
                    self.draw_text_aa(bx + bw.saturating_sub(92), ry + 8, "Pasta", 13, (104, 130, 152), 80);
                } else if e.name.ends_with(".ELF") || e.name.ends_with(".elf") {
                    self.draw_yasmin_logo((bx + 23) as i32, (ry + 14) as i32, 9, false);
                    self.draw_text_aa(bx + 42, ry + 7, &e.name, 15, (112, 28, 168), bw.saturating_sub(160));
                    self.draw_text_aa(bx + bw.saturating_sub(118), ry + 8, "App Linux ELF", 13, (124, 42, 184), 110);
                } else if e.name.ends_with(".EXE") || e.name.ends_with(".exe") {
                    self.fill_rect(bx + 14, ry + 6, 18, 16, (28, 92, 168));
                    self.fill_vgrad(bx + 15, ry + 7, 16, 5, (112, 198, 252), (42, 132, 206));
                    self.fill_rect(bx + 15, ry + 12, 16, 9, (238, 248, 255));
                    self.draw_text_aa(bx + 42, ry + 7, &e.name, 15, (18, 86, 168), bw.saturating_sub(160));
                    self.draw_text_aa(bx + bw.saturating_sub(132), ry + 8, "App Windows EXE", 13, (22, 98, 178), 124);
                } else {
                    self.draw_mini_file(bx + 14, ry + 6);
                    self.draw_text_aa(bx + 42, ry + 7, &e.name, 15, (24, 38, 52), bw.saturating_sub(140));
                    let mut sz = StackStr::<24>::new();
                    let _ = write!(sz, "{} bytes", e.size);
                    self.draw_text_aa(bx + bw.saturating_sub(98), ry + 8, sz.as_str(), 13, (36, 118, 76), 88);
                }
            }
        }

        // Painel de detalhes inferior estilo Vista
        let foot_y = by + bh.saturating_sub(26);
        self.fill_vgrad(bx + 1, foot_y, bw.saturating_sub(2), 25, (238, 247, 253), (218, 234, 246));
        let vol = fat32::volume_label().unwrap_or_else(|| "Nenhum".to_string());
        let mut foot = StackStr::<64>::new();
        let _ = write!(foot, "{} itens   •   Volume: {}   (clique para abrir)", entries.len(), vol);
        self.draw_text_aa(bx + 14, foot_y + 6, foot.as_str(), 13, (34, 72, 104), bw.saturating_sub(24));
    }

    fn draw_mini_folder(&mut self, x: usize, y: usize) {
        self.fill_rect(x, y + 2, 8, 3, (235, 185, 55));
        self.fill_vgrad(x, y + 4, 19, 13, (255, 226, 118), (228, 174, 42));
        self.fill_rect(x, y + 16, 19, 1, (176, 128, 26));
    }

    fn draw_mini_file(&mut self, x: usize, y: usize) {
        self.fill_rect(x + 2, y + 1, 14, 16, (134, 162, 188));
        self.fill_rect(x + 3, y + 2, 12, 14, (250, 253, 255));
        self.fill_rect(x + 5, y + 6, 8, 2, (88, 148, 200));
        self.fill_rect(x + 5, y + 10, 6, 2, (124, 174, 214));
    }

    fn draw_notepad_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Barra de menus clicavel
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 24, (244, 248, 252), (224, 234, 244));
        for (i, &(label, tx, tw)) in NOTEPAD_TABS.iter().enumerate() {
            if self.notepad.open_menu == Some(i) {
                self.fill_rect(bx + tx, by + 2, tw, 22, (124, 184, 232));
                self.fill_vgrad(bx + tx + 1, by + 3, tw.saturating_sub(2), 20, (226, 244, 255), (186, 224, 250));
            }
            self.draw_text_aa(bx + tx + 8, by + 5, label, 13, (24, 44, 66), tw);
        }
        self.fill_rect(bx + 1, by + 25, bw.saturating_sub(2), 1, (186, 204, 220));

        // Area de papel (tema claro ou noturno!)
        let status_h = if self.notepad.show_statusbar { 24 } else { 0 };
        let paper_y = by + 26;
        let paper_h = bh.saturating_sub(27 + status_h);
        let bg_col = if self.notepad.dark_mode { (18, 26, 36) } else { (255, 255, 255) };
        let fg_col = if self.notepad.dark_mode { (232, 244, 252) } else { (20, 32, 44) };
        self.fill_rect(bx + 1, paper_y, bw.saturating_sub(2), paper_h, bg_col);

        let fsz = self.notepad.font_size;
        let line_h = (fsz as usize) + 6;
        let max_rows = paper_h.saturating_sub(14) / line_h.max(12);
        let lines = self.notepad.lines.clone();
        let total = lines.len();
        let start = total.saturating_sub(max_rows);
        let active = self.is_notepad_active();

        for (row_idx, line) in lines.iter().skip(start).take(max_rows).enumerate() {
            let y = paper_y + 8 + row_idx * line_h;
            let is_last = start + row_idx + 1 == total;
            if is_last && active {
                let with_caret = format!("{}|", line);
                self.draw_text_aa(bx + 12, y, &with_caret, fsz, fg_col, bw.saturating_sub(24));
            } else {
                self.draw_text_aa(bx + 12, y, line, fsz, fg_col, bw.saturating_sub(24));
            }
        }

        // Barra de status inferior
        if self.notepad.show_statusbar {
            let sy = by + bh.saturating_sub(status_h + 1);
            self.fill_rect(bx + 1, sy, bw.saturating_sub(2), 1, (192, 208, 222));
            self.fill_vgrad(bx + 1, sy + 1, bw.saturating_sub(2), status_h.saturating_sub(1), (242, 247, 252), (224, 234, 244));
            let mut st = StackStr::<96>::new();
            let _ = write!(
                st,
                "Linhas: {}  |  Chars: {}  |  Arial {}px  |  {}",
                self.notepad.lines.len(),
                self.notepad.total_chars(),
                fsz,
                self.notepad.status_msg
            );
            self.draw_text_aa(bx + 10, sy + 5, st.as_str(), 12, (42, 68, 92), bw.saturating_sub(18));
        }

        // Menu suspenso aberto sobre o texto!
        if let Some(tab) = self.notepad.open_menu {
            let items = NotepadState::menu_items(tab);
            let dx = bx + NOTEPAD_TABS[tab].1;
            let dy = by + 25;
            let dw = 196usize.min(bw.saturating_sub(NOTEPAD_TABS[tab].1 + 4));
            let dh = items.len() * 26 + 8;
            self.fill_rect_alpha(dx + 3, dy + 3, dw, dh, (0, 0, 0), 75);
            self.fill_rect(dx, dy, dw, dh, (132, 162, 188));
            self.fill_rect(dx + 1, dy + 1, dw.saturating_sub(2), dh.saturating_sub(2), (248, 251, 255));
            self.fill_rect(dx + 1, dy + 1, 22, dh.saturating_sub(2), (232, 241, 249));
            for (i, item) in items.iter().enumerate() {
                self.draw_text_aa(dx + 28, dy + 8 + i * 26, item, 13, (22, 42, 64), dw.saturating_sub(34));
            }
        }
    }

    fn draw_console_inner(&mut self, bx: usize, by: usize, bw: usize, bh: usize, sh: &Shell) {
        let tx = bx + 2;
        let ty = by + 2;
        let tw = bw.saturating_sub(4);
        let th = bh.saturating_sub(4);

        self.fill_rect(tx, ty, tw, th, (10, 18, 28));

        let mut cy = ty + 10;
        for line in &sh.lines {
            let color = if line.starts_with("C:\\") {
                (118, 232, 255)
            } else if line.starts_with("COMANDO DESCONHECIDO") || line.starts_with("ERRO") {
                (255, 128, 118)
            } else {
                (224, 244, 238)
            };
            self.draw_text_aa(tx + 10, cy, line, 14, color, tw.saturating_sub(20));
            cy += 18;
            if cy + 18 >= ty + th - 8 {
                break;
            }
        }

        let pfx = sh.prompt_prefix();
        let mut prompt = StackStr::<64>::new();
        let _ = write!(prompt, "{}{}_", pfx, sh.input);
        self.draw_text_aa(tx + 10, cy, prompt.as_str(), 14, (112, 255, 165), tw.saturating_sub(20));
    }

    pub fn redraw_console_only(&mut self, sh: &Shell) {
        if !self.is_console_active() {
            return;
        }
        let r = self.rects[WindowId::Console.index()];
        self.draw_console_inner(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39), sh);
        if self.menu_open {
            self.draw_start_menu_inner();
        }
        self.present_rect(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39));
    }

    // ---- BARRA DE TAREFAS PRETA BRILHANTE VISTA + ORB ROXO ESPIRAL ----

    fn draw_taskbar_glass(&mut self, x0: usize, x1: usize) {
        let xe = x1.min(self.width);
        self.restore_wallpaper_rect(x0, self.bar_y, xe.saturating_sub(x0), self.bar_h);
        self.blur_rect(x0, self.bar_y, xe.saturating_sub(x0), self.bar_h, 4);
        for y in self.bar_y..self.height {
            let ly = y - self.bar_y;
            for x in x0..xe {
                if ly == 0 {
                    self.blend_px(x, y, 8, 14, 20, 242);
                } else if ly == 1 {
                    self.blend_px(x, y, 224, 242, 255, 130);
                } else if ly < self.bar_h / 2 {
                    self.blend_px(x, y, 30, 44, 56, 208);
                } else {
                    self.blend_px(x, y, 6, 10, 16, 236);
                }
            }
        }
    }

    fn taskbar_button_rect(&self, idx: usize) -> WindowRect {
        let max_area = self.width.saturating_sub(390);
        let btn_w = (max_area / 4).clamp(108, 162);
        WindowRect {
            x: 112 + idx * (btn_w + 5),
            y: self.bar_y + 5,
            w: btn_w,
            h: self.bar_h.saturating_sub(10),
        }
    }

    fn draw_taskbar_full(&mut self) {
        self.draw_taskbar_glass(0, self.width);

        // Quick Launch ao lado do Orb
        self.fill_vgrad(58, self.bar_y + 10, 18, 15, (112, 212, 250), (26, 118, 186));
        self.fill_rect(84, self.bar_y + 10, 18, 15, (18, 30, 42));
        self.draw_text_aa(86, self.bar_y + 10, ">_", 12, (98, 255, 158), 16);

        let active = self.top_visible_window();
        let open_list = self.z_order.clone();
        for (i, id) in open_list.iter().enumerate() {
            let br = self.taskbar_button_rect(i);
            let is_act = active == Some(*id);
            let is_min = self.minimized[id.index()];
            for y in br.y..(br.y + br.h) {
                let top = y < br.y + br.h / 2;
                for x in br.x..(br.x + br.w) {
                    let edge = x == br.x || x == br.x + br.w - 1 || y == br.y || y == br.y + br.h - 1;
                    if edge {
                        self.blend_px(x, y, 182, 230, 252, if is_act { 205 } else { 95 });
                    } else if is_act {
                        let c = if top { (88, 152, 192) } else { (24, 78, 114) };
                        self.blend_px(x, y, c.0, c.1, c.2, 215);
                    } else if is_min {
                        let c = if top { (28, 42, 54) } else { (10, 18, 26) };
                        self.blend_px(x, y, c.0, c.1, c.2, 205);
                    } else {
                        let c = if top { (48, 72, 92) } else { (16, 30, 42) };
                        self.blend_px(x, y, c.0, c.1, c.2, 205);
                    }
                }
            }
            self.draw_text_shadow(br.x + 10, br.y + 6, id.taskbar_label(), 13, (246, 252, 255), br.w.saturating_sub(14));
        }

        // Botao Iniciar Orb saltado acima da barra com o LOGO ROXO DO YASMIN OS!
        let orb_cy = (self.bar_y + self.bar_h / 2).saturating_sub(3) as i32;
        self.draw_yasmin_logo(26, orb_cy, 20, true);

        let kb = pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
        self.draw_taskbar_tray_inner(self.last_uptime, kb);
    }

    fn draw_taskbar_tray_inner(&mut self, uptime_secs: u64, used_kb: u64) {
        self.last_uptime = uptime_secs;
        let dt = rtc::read_datetime();
        let mb = (used_kb / 1024).max(1);
        let mut tray = StackStr::<32>::new();
        let _ = write!(tray, "{} MB  |  {:02}:{:02}", mb, dt.hour, dt.minute);
        let s = tray.as_str();

        let tray_w = 178usize.min(self.width / 2);
        let x0 = self.width.saturating_sub(tray_w);
        self.restore_wallpaper_rect(x0, self.bar_y, tray_w, self.bar_h);
        self.blur_rect(x0, self.bar_y, tray_w, self.bar_h, 4);
        for y in self.bar_y..self.height {
            let ly = y - self.bar_y;
            for x in x0..self.width {
                if x == x0 {
                    self.blend_px(x, y, 160, 212, 240, 120);
                } else if ly == 0 {
                    self.blend_px(x, y, 8, 16, 24, 240);
                } else if ly < self.bar_h / 2 {
                    self.blend_px(x, y, 42, 86, 112, 210);
                } else {
                    self.blend_px(x, y, 14, 44, 66, 232);
                }
            }
        }

        let tw = self.font.measure_width(s, 14);
        let text_x = self.width.saturating_sub(tw + 16);
        self.draw_text_shadow(text_x, self.bar_y + 11, s, 14, (240, 252, 255), tray_w);
    }

    pub fn draw_taskbar_tray(&mut self, uptime_secs: u64, used_kb: u64) {
        self.draw_taskbar_tray_inner(uptime_secs, used_kb);
        let tray_w = 178usize.min(self.width / 2);
        self.present_rect(self.width.saturating_sub(tray_w), self.bar_y, tray_w, self.bar_h);

        let cr = self.clock_rect();
        if self.sidebar_w > 0 && !self.is_rect_covered_by_window(cr) {
            self.draw_analog_clock_gadget(uptime_secs);
            self.present_rect(cr.x, cr.y, cr.w, cr.h);
        }
    }

    // ---- MENU INICIAR WINDOWS VISTA EM 2 COLUNAS COM VIDRO FOSCO REAL ----

    fn draw_start_menu_inner(&mut self) {
        let mx = self.menu_x;
        let my = self.menu_y;
        let mw = self.menu_w;
        let mh = self.menu_h;

        self.fill_rect_alpha(mx + 6, my + 6, mw, mh, (0, 0, 0), 95);
        self.blur_rect(mx, my, mw, mh, 6);

        for y in my..(my + mh) {
            for x in mx..(mx + mw) {
                let outer = x == mx || x == mx + mw - 1 || y == my || y == my + mh - 1;
                let inner = x == mx + 1 || x == mx + mw - 2 || y == my + 1 || y == my + mh - 2;
                if outer {
                    self.blend_px(x, y, 8, 16, 24, 244);
                } else if inner {
                    self.blend_px(x, y, 224, 244, 255, 185);
                } else {
                    self.blend_px(x, y, 16, 30, 42, 212);
                }
            }
        }

        // Coluna esquerda BRANCA
        let lx = mx + 8;
        let ly = my + 10;
        let lw = (mw * 56) / 100;
        let lh = mh - 54;
        self.fill_rect(lx, ly, lw, lh, (132, 160, 182));
        self.fill_rect(lx + 1, ly + 1, lw - 2, lh - 2, (254, 255, 255));

        for (i, label) in START_LEFT_ITEMS.iter().enumerate() {
            let iy = ly + 8 + i * 44;
            let hovered = self.menu_hover == Some((false, i));
            if hovered {
                self.fill_rect(lx + 4, iy, lw - 8, 38, (124, 192, 240));
                self.fill_vgrad(lx + 5, iy + 1, lw - 10, 36, (232, 246, 255), (196, 228, 252));
            }
            match i {
                0 => self.draw_yasmin_logo((lx + 21) as i32, (iy + 19) as i32, 12, false),
                1 => self.draw_mini_folder(lx + 12, iy + 11),
                2 | 4 => self.draw_mini_file(lx + 12, iy + 11),
                _ => {
                    self.fill_rect(lx + 12, iy + 11, 18, 16, (16, 28, 42));
                    self.draw_text_aa(lx + 14, iy + 11, ">_", 12, (98, 255, 158), 16);
                }
            }
            self.draw_text_aa(lx + 40, iy + 11, label, 14, (18, 38, 60), lw.saturating_sub(48));
        }

        let ap_y = ly + lh - 28;
        self.fill_rect(lx + 10, ap_y - 4, lw - 20, 1, (214, 226, 236));
        self.draw_text_aa(lx + 16, ap_y + 4, "▸  Todos os Programas", 13, (22, 68, 110), lw - 24);

        // Barra branca "Iniciar Pesquisa"
        let sr_y = my + mh - 36;
        self.fill_rect(lx, sr_y, lw, 26, (118, 152, 178));
        self.fill_rect(lx + 1, sr_y + 1, lw - 2, 24, (255, 255, 255));
        self.draw_text_aa(lx + 10, sr_y + 6, "Iniciar Pesquisa...", 13, (124, 144, 164), lw - 18);

        // Coluna direita VIDRO ESCURO + AVATAR FLUTUANTE COM LOGO ROXO!
        let rx = lx + lw + 6;
        let rw = mw.saturating_sub(lw + 22);

        let av_x = rx + rw.saturating_sub(52) / 2;
        let av_y = my.saturating_sub(20);
        self.fill_rect_alpha(av_x + 3, av_y + 3, 52, 52, (0, 0, 0), 95);
        self.fill_rect(av_x, av_y, 52, 52, (214, 238, 252));
        self.fill_rect(av_x + 2, av_y + 2, 48, 48, (22, 36, 52));
        self.draw_yasmin_logo((av_x + 26) as i32, (av_y + 26) as i32, 20, false);

        for (i, label) in START_RIGHT_ITEMS.iter().enumerate() {
            let iy = my + 44 + i * 40;
            let hovered = self.menu_hover == Some((true, i));
            if hovered {
                self.fill_rect(rx, iy, rw, 32, (132, 198, 236));
                self.fill_vgrad(rx + 1, iy + 1, rw.saturating_sub(2), 30, (66, 124, 162), (28, 74, 108));
            }
            self.draw_text_shadow(rx + 10, iy + 8, label, 14, (244, 250, 255), rw.saturating_sub(14));
        }

        // Botao Reiniciar estilo Windows Vista
        let pwr_y = my + mh - 36;
        let pwr_hover = self.menu_hover == Some((true, 99));
        self.fill_rect(rx, pwr_y, rw, 26, if pwr_hover { (252, 182, 172) } else { (132, 158, 178) });
        let top_c = if pwr_hover { (232, 96, 82) } else { (172, 62, 52) };
        let bot_c = if pwr_hover { (186, 42, 34) } else { (114, 32, 28) };
        self.fill_vgrad(rx + 1, pwr_y + 1, rw.saturating_sub(2), 24, top_c, bot_c);
        self.draw_text_shadow(rx + 18, pwr_y + 6, "Reiniciar PC", 13, (255, 250, 250), rw.saturating_sub(20));
    }

    // ---- COMPOSICAO DA CENA INTEIRA SEM PISCADAS ----

    pub fn redraw_all(&mut self, sh: &Shell) {
        self.restore_wallpaper_rect(0, 0, self.width, self.bar_y);
        self.draw_desktop_icons();
        self.draw_sidebar_full();

        let order = self.z_order.clone();
        for id in order {
            self.draw_window(id, sh);
        }

        self.draw_taskbar_full();
        if self.menu_open {
            self.draw_start_menu_inner();
        }
        self.draw_dialog_box();
        self.present_rect(0, 0, self.width, self.height);
    }

    pub fn open_or_focus(&mut self, id: WindowId, sh: &Shell) {
        self.minimized[id.index()] = false;
        self.z_order.retain(|&w| w != id);
        self.z_order.push(id);
        self.redraw_all(sh);
    }

    pub fn close_window(&mut self, id: WindowId, sh: &Shell) {
        self.minimized[id.index()] = false;
        self.maximized[id.index()] = false;
        self.z_order.retain(|&w| w != id);
        self.redraw_all(sh);
    }

    fn toggle_maximize(&mut self, id: WindowId, sh: &Shell) {
        let idx = id.index();
        if self.maximized[idx] {
            self.rects[idx] = self.saved_rects[idx];
            self.maximized[idx] = false;
        } else {
            self.saved_rects[idx] = self.rects[idx];
            let work_w = self.width.saturating_sub(self.sidebar_w);
            self.rects[idx] = WindowRect {
                x: 4,
                y: 4,
                w: work_w.saturating_sub(8),
                h: self.bar_y.saturating_sub(8),
            };
            self.maximized[idx] = true;
        }
        self.redraw_all(sh);
    }

    pub fn move_window(&mut self, id: WindowId, new_x: usize, new_y: usize, sh: &Shell) {
        let idx = id.index();
        if self.maximized[idx] {
            return;
        }
        let old = self.rects[idx];
        let cx = new_x.min(self.width.saturating_sub(old.w));
        let cy = new_y.min(self.bar_y.saturating_sub(old.h));
        if cx == old.x && cy == old.y {
            return;
        }

        self.rects[idx].x = cx;
        self.rects[idx].y = cy;

        // Com Backbuffer em RAM + Wallpaper em cache, recompoem a cena inteira com blur real SEM piscar!
        let ux0 = old.x.min(cx).saturating_sub(8);
        let uy0 = old.y.min(cy).saturating_sub(8);
        let ux1 = (old.x + old.w + 14).max(cx + old.w + 14).min(self.width);
        let uy1 = (old.y + old.h + 14).max(cy + old.h + 14).min(self.bar_y);

        self.restore_wallpaper_rect(ux0, uy0, ux1.saturating_sub(ux0), uy1.saturating_sub(uy0));
        if ux0 < 120 {
            self.draw_desktop_icons();
        }
        if self.sidebar_w > 0 && ux1 >= self.width.saturating_sub(self.sidebar_w) {
            self.draw_sidebar_full();
        }
        let order = self.z_order.clone();
        for wid in order {
            if !self.minimized[wid.index()] {
                let wr = self.rects[wid.index()];
                if wid == id || rects_overlap(ux0, uy0, ux1 - ux0, uy1 - uy0, wr.x, wr.y, wr.w + 14, wr.h + 14) {
                    self.draw_window(wid, sh);
                }
            }
        }
        if self.menu_open {
            self.draw_start_menu_inner();
        }
        // Copia 1 unica vez o retangulo unido do Backbuffer para a VRAM (zero flicker!)
        self.present_rect(ux0, uy0, ux1.saturating_sub(ux0), uy1.saturating_sub(uy0));
    }

    fn hit_start_menu(&self, mx: usize, my: usize) -> Option<(bool, usize)> {
        if !self.menu_open {
            return None;
        }
        let lx = self.menu_x + 8;
        let ly = self.menu_y + 10;
        let lw = (self.menu_w * 56) / 100;
        let rx = lx + lw + 6;
        let rw = self.menu_w.saturating_sub(lw + 22);

        if mx >= lx + 4 && mx < lx + lw - 4 && my >= ly + 8 {
            let idx = (my - (ly + 8)) / 44;
            if idx < START_LEFT_ITEMS.len() {
                return Some((false, idx));
            }
        }
        let pwr_y = self.menu_y + self.menu_h - 36;
        if mx >= rx && mx < rx + rw && my >= pwr_y && my < pwr_y + 26 {
            return Some((true, 99));
        }
        if mx >= rx && mx < rx + rw && my >= self.menu_y + 44 {
            let idx = (my - (self.menu_y + 44)) / 40;
            if idx < START_RIGHT_ITEMS.len() {
                return Some((true, idx));
            }
        }
        None
    }

    pub fn handle_hover(&mut self, mx: usize, my: usize) {
        if self.menu_open {
            let hover = self.hit_start_menu(mx, my);
            if hover != self.menu_hover {
                self.menu_hover = hover;
                self.draw_start_menu_inner();
                let my0 = self.menu_y.saturating_sub(24);
                self.present_rect(self.menu_x, my0, self.menu_w + 10, self.menu_h + 30);
            }
        }
    }

    pub fn handle_left_click(&mut self, mx: usize, my: usize, sh: &mut Shell) -> ClickAction {
        if self.dialog.is_some() {
            if self.handle_dialog_click(mx, my) {
                self.redraw_all(sh);
            }
            return ClickAction::None;
        }
        // 1. Botao Iniciar (Orb roxo saltado)
        if mx <= 50 && my >= self.bar_y.saturating_sub(6) {
            self.menu_open = !self.menu_open;
            self.menu_hover = None;
            self.redraw_all(sh);
            return ClickAction::None;
        }

        // 2. Menu Iniciar em 2 colunas
        if self.menu_open {
            if let Some((is_right, item)) = self.hit_start_menu(mx, my) {
                self.menu_open = false;
                self.menu_hover = None;
                if is_right {
                    match item {
                        0 | 3 => self.open_or_focus(WindowId::SysMonitor, sh),
                        1 | 2 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                        4 => self.open_or_focus(WindowId::Console, sh),
                        99 => return ClickAction::Reboot,
                        _ => {}
                    }
                } else {
                    match item {
                        0 => self.open_or_focus(WindowId::SysMonitor, sh),
                        1 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                        2 => self.open_or_focus(WindowId::Notepad, sh),
                        3 => self.open_or_focus(WindowId::Console, sh),
                        4 => {
                            self.notepad.open_from_root("LEIAME.TXT");
                            self.open_or_focus(WindowId::Notepad, sh);
                        }
                        _ => {}
                    }
                }
                return ClickAction::None;
            }
            self.menu_open = false;
            self.menu_hover = None;
            self.redraw_all(sh);
        }

        // 3. Barra de Tarefas
        if my >= self.bar_y {
            if mx >= 56 && mx <= 78 {
                self.explorer.refresh();
                self.open_or_focus(WindowId::Explorer, sh);
                return ClickAction::None;
            }
            if mx >= 82 && mx <= 104 {
                self.open_or_focus(WindowId::Console, sh);
                return ClickAction::None;
            }
            let open_list = self.z_order.clone();
            for (i, id) in open_list.iter().enumerate() {
                if self.taskbar_button_rect(i).contains(mx, my) {
                    self.open_or_focus(*id, sh);
                    return ClickAction::None;
                }
            }
            return ClickAction::None;
        }

        // 4. Janelas abertas (frente -> tras)
        let rev_order: Vec<WindowId> = self.z_order.iter().rev().copied().collect();
        for id in rev_order {
            if self.minimized[id.index()] {
                continue;
            }
            let r = self.rects[id.index()];
            if !r.contains(mx, my) {
                continue;
            }

            if self.top_visible_window() != Some(id) {
                self.open_or_focus(id, sh);
            }

            let border = 8usize;
            let by = r.y + 1;
            let bh = 20usize;
            let close_w = 42usize;
            let cap_w = 27usize;
            let close_x = r.x + r.w - border - close_w;
            let max_x = close_x - cap_w - 1;
            let min_x = max_x - cap_w - 1;

            if my >= by && my < by + bh {
                if mx >= close_x && mx < close_x + close_w {
                    self.close_window(id, sh);
                    return ClickAction::None;
                }
                if mx >= max_x && mx < max_x + cap_w {
                    self.toggle_maximize(id, sh);
                    return ClickAction::None;
                }
                if mx >= min_x && mx < min_x + cap_w {
                    self.minimized[id.index()] = true;
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
            }

            if my < r.y + 31 {
                return ClickAction::StartDrag(id, mx - r.x, my - r.y);
            }

            // Cliques nas abas e menus suspensos do Bloco de Notas
            if id == WindowId::Notepad {
                let bx = r.x + border;
                let bby = r.y + 31;
                let bw = r.w.saturating_sub(border * 2);

                // 1. Clique dentro de um menu suspenso aberto
                if let Some(tab) = self.notepad.open_menu {
                    let items = NotepadState::menu_items(tab);
                    let dx = bx + NOTEPAD_TABS[tab].1;
                    let dy = bby + 25;
                    let dw = 196usize.min(bw.saturating_sub(NOTEPAD_TABS[tab].1 + 4));
                    let dh = items.len() * 26 + 8;
                    if mx >= dx && mx < dx + dw && my >= dy && my < dy + dh {
                        let idx = (my.saturating_sub(dy + 4)) / 26;
                        self.notepad.open_menu = None;
                        match (tab, idx) {
                            // Arquivo
                            (0, 0) => {
                                self.notepad.filename = String::from("NOTA.TXT");
                                self.notepad.lines.clear();
                                self.notepad.lines.push(String::new());
                                self.notepad.status_msg = String::from("Novo documento criado");
                            }
                            (0, 1) => self.notepad.open_from_root("LEIAME.TXT"),
                            (0, 2) => {
                                let content = self.notepad.lines.join("\n");
                                let fname = self.notepad.filename.clone();
                                match fat32::save_file(fat32::root_cluster(), &fname, content.as_bytes()) {
                                    Ok(saved_name) => {
                                        self.notepad.filename = saved_name.clone();
                                        self.notepad.status_msg = format!("Salvo em C:\\{}!", saved_name);
                                        self.explorer.refresh();
                                    }
                                    Err(e) => {
                                        self.notepad.status_msg = format!("Erro ao salvar: {}", e);
                                    }
                                }
                            }
                            (0, 3) => {
                                self.notepad.open_from_root("NOTA.TXT");
                                self.notepad.status_msg = String::from("NOTA.TXT aberto do disco!");
                            }
                            (0, 4) => {
                                self.close_window(WindowId::Notepad, sh);
                                return ClickAction::None;
                            }
                            // Editar
                            (1, 0) => {
                                if self.notepad.lines.is_empty() { self.notepad.lines.push(String::new()); }
                                self.notepad.lines.last_mut().unwrap().push_str("08/12/2026");
                                self.notepad.status_msg = String::from("Data inserida");
                            }
                            (1, 1) => {
                                self.notepad.lines.push(String::from("-- Escrito no Yasmin OS v0.5 (Rust AMD64)"));
                                self.notepad.status_msg = String::from("Assinatura inserida");
                            }
                            (1, 2) => {
                                self.notepad.lines.push(String::new());
                            }
                            (1, 3) => {
                                self.notepad.lines.clear();
                                self.notepad.lines.push(String::new());
                                self.notepad.status_msg = String::from("Texto limpo");
                            }
                            // Formatar
                            (2, 0) => { self.notepad.font_size = 13; self.notepad.status_msg = String::from("Fonte 13px"); }
                            (2, 1) => { self.notepad.font_size = 15; self.notepad.status_msg = String::from("Fonte 15px"); }
                            (2, 2) => { self.notepad.font_size = 19; self.notepad.status_msg = String::from("Fonte 19px"); }
                            // Exibir
                            (3, 0) => {
                                self.notepad.dark_mode = !self.notepad.dark_mode;
                                self.notepad.status_msg = String::from(if self.notepad.dark_mode { "Tema escuro" } else { "Tema claro" });
                            }
                            (3, 1) => { self.notepad.show_statusbar = !self.notepad.show_statusbar; }
                            // Ajuda
                            (4, 0) => {
                                self.notepad.lines.push(String::from("Bloco de Notas Aero - Yasmin OS v0.5 (GPLv3)"));
                                self.notepad.status_msg = String::from("Yasmin OS v0.5");
                            }
                            _ => {}
                        }
                        self.redraw_all(sh);
                        return ClickAction::None;
                    }
                }

                // 2. Clique em uma das 5 abas (Arquivo, Editar, Formatar, Exibir, Ajuda)
                if my >= bby && my < bby + 25 {
                    for (i, &(_, tx, tw)) in NOTEPAD_TABS.iter().enumerate() {
                        if mx >= bx + tx && mx < bx + tx + tw {
                            self.notepad.open_menu = if self.notepad.open_menu == Some(i) { None } else { Some(i) };
                            self.redraw_all(sh);
                            return ClickAction::None;
                        }
                    }
                }

                // Clicou no papel -> fecha dropdown e foca para digitar
                if self.notepad.open_menu.is_some() {
                    self.notepad.open_menu = None;
                    self.redraw_all(sh);
                }
            }

            // Cliques no Explorador C:\
            if id == WindowId::Explorer {
                let bx = r.x + border;
                let bby = r.y + 31;
                let bw = r.w.saturating_sub(border * 2);
                let bbh = r.h.saturating_sub(31 + border);

                if mx >= bx + 8 && mx < bx + 46 && my >= bby + 6 && my < bby + 30 {
                    self.explorer.go_up();
                    self.redraw_all(sh);
                    return ClickAction::None;
                }

                let list_y = bby + 70;
                if my >= list_y && my < bby + bbh.saturating_sub(28) && mx >= bx + 6 && mx < bx + bw - 6 {
                    let idx = (my - list_y) / 30;
                    if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                        if entry.is_dir {
                            self.explorer.enter_dir(&entry);
                            self.redraw_all(sh);
                        } else if entry.name.ends_with(".ELF") || entry.name.ends_with(".elf") {
                            if let Ok(bytes) = fat32::read_file(&entry, 256 * 1024) {
                                match linux::run_elf(&entry.name, &bytes) {
                                    Ok(res) => {
                                        let report = linux::format_exec_report(&entry.name, &res);
                                        self.notepad.load_file(&format!("{} (Linux Ring 3)", entry.name), report.as_bytes());
                                    }
                                    Err(e) => {
                                        let msg = format!("Erro ao executar ELF64: {}", e);
                                        self.notepad.load_file(&entry.name, msg.as_bytes());
                                    }
                                }
                                self.open_or_focus(WindowId::Notepad, sh);
                            }
                        } else if entry.name.ends_with(".EXE") || entry.name.ends_with(".exe") {
                            if let Ok(bytes) = fat32::read_file(&entry, 256 * 1024) {
                                match windows::run_pe(&entry.name, &bytes) {
                                    Ok(res) => {
                                        if let Some(mb) = res.message_box {
                                            self.dialog = Some(mb);
                                            self.redraw_all(sh);
                                            return ClickAction::None;
                                        }
                                        let report = windows::format_exec_report(&entry.name, &res);
                                        self.notepad.load_file(&format!("{} (Windows Ring 3)", entry.name), report.as_bytes());
                                    }
                                    Err(e) => {
                                        let msg = format!("Erro ao executar PE64: {}", e);
                                        self.notepad.load_file(&entry.name, msg.as_bytes());
                                    }
                                }
                                self.open_or_focus(WindowId::Notepad, sh);
                            }
                        } else if let Ok(bytes) = fat32::read_file(&entry, 8192) {
                            self.notepad.load_file(&entry.name, &bytes);
                            self.open_or_focus(WindowId::Notepad, sh);
                        }
                    }
                }
            }

            // Cliques nos 3 cards da Central de Boas-Vindas
            if id == WindowId::SysMonitor {
                let bx = r.x + border;
                let bby = r.y + 31;
                let bw = r.w.saturating_sub(border * 2);
                let cy = bby + 36 + 122 + 14 + 28;
                let cw = (bw.saturating_sub(52)) / 3;
                if my >= cy && my < cy + 52 {
                    for i in 0..3 {
                        let cx = bx + 18 + i * (cw + 8);
                        if mx >= cx && mx < cx + cw {
                            match i {
                                0 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                                1 => self.open_or_focus(WindowId::Console, sh),
                                _ => {
                                    self.notepad.open_from_root("LEIAME.TXT");
                                    self.open_or_focus(WindowId::Notepad, sh);
                                }
                            }
                            return ClickAction::None;
                        }
                    }
                }
            }

            return ClickAction::None;
        }

        // 5. Icones da Area de Trabalho
        for i in 0..DESKTOP_ICONS.len() {
            if Self::icon_rect(i).contains(mx, my) {
                match i {
                    0 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                    1 => self.open_or_focus(WindowId::SysMonitor, sh),
                    2 => self.open_or_focus(WindowId::Console, sh),
                    3 => {
                        self.notepad.open_from_root("LEIAME.TXT");
                        self.open_or_focus(WindowId::Notepad, sh);
                    }
                    _ => {}
                }
                return ClickAction::None;
            }
        }

        ClickAction::None
    }
}

// ---- AUXILIARES RAPIDOS DE COR E GEOMETRIA ----

#[inline]
fn pack_rgb24(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
fn blend_u32(dst: u32, r: u8, g: u8, b: u8, alpha: u8) -> u32 {
    if alpha == 255 {
        return pack_rgb24(r, g, b);
    }
    let a = alpha as u32;
    let inv = 255 - a;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let nr = (r as u32 * a + dr * inv) / 255;
    let ng = (g as u32 * a + dg * inv) / 255;
    let nb = (b as u32 * a + db * inv) / 255;
    (nr << 16) | (ng << 8) | nb
}

#[inline]
fn blend_rgb(bg: (u8, u8, u8), fg: (u8, u8, u8), alpha: u8) -> (u8, u8, u8) {
    let a = alpha as u32;
    let inv = 255 - a;
    (
        ((fg.0 as u32 * a + bg.0 as u32 * inv) / 255) as u8,
        ((fg.1 as u32 * a + bg.1 as u32 * inv) / 255) as u8,
        ((fg.2 as u32 * a + bg.2 as u32 * inv) / 255) as u8,
    )
}

fn isqrt(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

fn atan2_256(dy: i32, dx: i32) -> u8 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    let oct = if ax >= ay {
        (ay * 32) / ax.max(1)
    } else {
        64 - (ax * 32) / ay.max(1)
    };
    let ang = match (dx >= 0, dy >= 0) {
        (true, true) => oct,
        (false, true) => 128 - oct,
        (false, false) => 128 + oct,
        (true, false) => (256 - oct) & 255,
    };
    ang as u8
}

fn clock_vec(step60: usize) -> (i32, i32) {
    let s = step60 % 60;
    if s < 15 {
        (SIN15[s], -SIN15[15 - s])
    } else if s < 30 {
        (SIN15[30 - s], SIN15[s - 15])
    } else if s < 45 {
        (-SIN15[s - 30], SIN15[45 - s])
    } else {
        (-SIN15[60 - s], -SIN15[s - 45])
    }
}

#[inline]
fn rects_overlap(ax: usize, ay: usize, aw: usize, ah: usize, bx: usize, by: usize, bw: usize, bh: usize) -> bool {
    ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
}

#[inline]
fn wallpaper_color(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8) {
    let tx = (x * 255) / w.max(1);
    let ty = (y * 255) / h.max(1);

    let mut r = (6 + (ty * 24) / 255) as i32;
    let mut g = (48 + (ty * 86) / 255 + ((255 - tx) * 28) / 255) as i32;
    let mut b = (78 + (tx * 66) / 255 + (ty * 20) / 255) as i32;

    let gold_center = (h * 84) / 100 - ((x * h) / (w.max(1) * 3));
    let d_gold = y.abs_diff(gold_center);
    let band_gold = (h / 3).max(1);
    if d_gold < band_gold {
        let g1 = ((band_gold - d_gold) * 255) / band_gold;
        let g2 = (g1 * g1) / 255;
        let left_bias = 255usize.saturating_sub((tx * 65) / 100);
        r += ((g2 * left_bias * 138) / (255 * 255)) as i32;
        g += ((g2 * left_bias * 124) / (255 * 255)) as i32;
        b -= ((g2 * left_bias * 34) / (255 * 255)) as i32;
    }

    let ray_center = (h * 58) / 100 - ((x * h) / (w.max(1) * 2)) + (h / 5);
    let d_ray = y.abs_diff(ray_center);
    let band_ray = (h / 5).max(1);
    if d_ray < band_ray {
        let g1 = ((band_ray - d_ray) * 255) / band_ray;
        let g2 = (g1 * g1) / 255;
        r += ((g2 * 38) / 255) as i32;
        g += ((g2 * 105) / 255) as i32;
        b += ((g2 * 98) / 255) as i32;
    }

    let ray2_center = (h * 34) / 100 + ((x * h) / (w.max(1) * 4));
    let d_ray2 = y.abs_diff(ray2_center);
    let band_ray2 = (h / 10).max(1);
    if d_ray2 < band_ray2 {
        let g1 = ((band_ray2 - d_ray2) * 255) / band_ray2;
        let g2 = (g1 * g1) / 255;
        r += ((g2 * 24) / 255) as i32;
        g += ((g2 * 64) / 255) as i32;
        b += ((g2 * 68) / 255) as i32;
    }

    (r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8)
}
