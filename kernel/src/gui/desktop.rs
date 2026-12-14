mod app_window;
mod chrome;
mod dialog;
mod extras;
mod files;
mod overlay;
mod panels;
mod session;
mod shell_ui;
mod v3;
mod v4;
mod v6;
mod v7;
mod v8;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;
use limine::framebuffer::Framebuffer;

use self::overlay::{AltTabState, ContextMenuState};
pub use self::panels::TrayPopup;
pub use self::session::{InstalledApp, ScreenMode, SnapZone};
use crate::arch::{acpi, smp};
use crate::drivers::{ahci, keyboard::KeyEvent, pci, rtc};
use crate::fs::fat32::{self, DirEntry};
use crate::gui::app_host::{self, AppEvent, MAX_APP_WINDOWS};
use crate::gui::font::ArialFont;
use crate::gui::gfx;
use crate::gui::qoi;
use crate::gui::theme::{self, ThemeAssets};
pub(super) use crate::gui::gfx::{blend_u32, pack_rgb24};
use crate::memory::pmm;
use crate::serial::StackStr;
use crate::shell::Shell;
use crate::subsystems::windows::WinMessageBox;

const CURSOR_W: usize = 12;
const CURSOR_H: usize = 19;
const CURSOR_SHAPE: [&[u8; CURSOR_W]; CURSOR_H] = [
    b"#...........", b"##..........", b"#@#.........", b"#@@#........",
    b"#@@@#.......", b"#@@@@#......", b"#@@@@@#.....", b"#@@@@@@#....",
    b"#@@@@@@@#...", b"#@@@@@@@@#..", b"#@@@@@@@@@#.", b"#@@@@@#####.",
    b"#@@#@@#.....", b"#@#.#@@#....", b"##..#@@#....", b".....#@@#...",
    b".....#@@#...", b"......#@@#..", b".......##...",
];

const SIN15: [i32; 16] = [0, 10, 21, 31, 41, 50, 59, 67, 74, 81, 87, 91, 95, 98, 99, 100];

pub(super) const DESKTOP_ICONS: [&str; 6] = [
    "Computador",
    "Boas-Vindas",
    "Yasmin Explorer",
    "Calc Windows",
    "Console",
    "Lixeira",
];

pub(super) const START_LEFT_ITEMS: [&str; 5] = [
    "Boas-Vindas",
    "Yasmin Explorer",
    "Explorador (C:\\)",
    "Calc Windows",
    "Prompt de Comando",
];

pub(super) const START_RIGHT_ITEMS: [&str; 5] = [
    "Pedro",
    "Computador",
    "Personalizar",
    "Painel de Controle",
    "Flip 3D (Win+Tab)",
];

const NOTEPAD_TABS: [(&str, usize, usize); 5] = [
    ("Arquivo", 4, 64),
    ("Editar", 68, 54),
    ("Formatar", 122, 72),
    ("Exibir", 194, 54),
    ("Ajuda", 248, 54),
];

const FAVORITE_LINKS: [&str; 6] = [
    "Disco Local (C:)",
    "Linux (.ELF)",
    "Windows (.EXE)",
    "Yasmin (Mídia)",
    "Lixeira",
    "Pendrive (D:)",
];

pub const TOTAL_WINDOW_SLOTS: usize = 24 + MAX_APP_WINDOWS;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowId {
    Explorer,
    SysMonitor,
    Notepad,
    Console,
    Personalize,
    PhotoViewer,
    ControlPanel,
    Updater,
    Store,
    Osk,
    TaskManager,
    MediaPlayer,
    CalcSheet,
    DiskManager,
    WordPad,
    Assistant,
    Firewall,
    CodeEditor,
    ClockApp,
    WeiBench,
    RegEdit,
    MailApp,
    VaultApp,
    HexView,
    App(usize),
}

impl WindowId {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Explorer => 0,
            Self::SysMonitor => 1,
            Self::Notepad => 2,
            Self::Console => 3,
            Self::Personalize => 4,
            Self::PhotoViewer => 5,
            Self::ControlPanel => 6,
            Self::Updater => 7,
            Self::Store => 8,
            Self::Osk => 9,
            Self::TaskManager => 10,
            Self::MediaPlayer => 11,
            Self::CalcSheet => 12,
            Self::DiskManager => 13,
            Self::WordPad => 14,
            Self::Assistant => 15,
            Self::Firewall => 16,
            Self::CodeEditor => 17,
            Self::ClockApp => 18,
            Self::WeiBench => 19,
            Self::RegEdit => 20,
            Self::MailApp => 21,
            Self::VaultApp => 22,
            Self::HexView => 23,
            Self::App(slot) => 24 + slot.min(MAX_APP_WINDOWS - 1),
        }
    }

    pub(super) fn taskbar_label(self) -> String {
        match self {
            Self::Explorer => String::from("Computador"),
            Self::SysMonitor => String::from("Boas-Vindas"),
            Self::Notepad => String::from("Bloco de Notas"),
            Self::Console => String::from("Prompt C:\\"),
            Self::Personalize => String::from("Personalizar"),
            Self::PhotoViewer => String::from("Galeria de Fotos"),
            Self::ControlPanel => String::from("Painel de Controle"),
            Self::Updater => String::from("Yasmin Update"),
            Self::Store => String::from("Yasmin Store"),
            Self::Osk => String::from("Teclado Virtual"),
            Self::TaskManager => String::from("Gerenciador de Tarefas"),
            Self::MediaPlayer => String::from("Media Player 11"),
            Self::CalcSheet => String::from("Yasmin Calc"),
            Self::DiskManager => String::from("Discos GPT"),
            Self::WordPad => String::from("Yasmin WordPad"),
            Self::Assistant => String::from("Yasmin AI"),
            Self::Firewall => String::from("Firewall"),
            Self::CodeEditor => String::from("Yasmin Code"),
            Self::ClockApp => String::from("Relogio"),
            Self::WeiBench => String::from("Experiencia Vista"),
            Self::RegEdit => String::from("RegEdit"),
            Self::MailApp => String::from("Yasmin Mail"),
            Self::VaultApp => String::from("Yasmin Vault"),
            Self::HexView => String::from("HexView"),
            Self::App(slot) => app_host::slot_title_and_kind(slot).0,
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

#[derive(Clone)]
pub struct ExplorerState {
    pub cwd_path: String,
    pub cwd_cluster: u32,
    pub entries: Vec<DirEntry>,
    pub scroll_offset: usize,
}

impl ExplorerState {
    fn new() -> Self {
        let root = fat32::root_cluster();
        Self {
            cwd_path: String::from("C:\\"),
            cwd_cluster: root,
            entries: fat32::list_dir(root).unwrap_or_default(),
            scroll_offset: 0,
        }
    }

    pub fn refresh(&mut self) {
        if self.cwd_path.starts_with("D:"){self.entries.clear();return;}
        self.entries = fat32::list_dir(self.cwd_cluster).unwrap_or_default();
        self.scroll_offset = 0;
    }

    pub fn open_recycle_bin(&mut self) {
        let root = fat32::root_cluster();
        if fat32::find_entry(root, "RECYCLE").is_none() {
            let _ = fat32::create_dir(root, "RECYCLE");
        }
        self.open_root_subdir("RECYCLE");
    }

    pub fn go_root(&mut self) {
        self.cwd_cluster = fat32::root_cluster();
        self.cwd_path = String::from("C:\\");
        self.refresh();
    }

    pub fn open_root_subdir(&mut self, name: &str) {
        let root = fat32::root_cluster();
        if let Some(e) = fat32::find_entry(root, name) {
            if e.is_dir {
                self.cwd_cluster = e.first_cluster;
                self.cwd_path = format!("C:\\{}", e.name);
                self.refresh();
                return;
            }
        }
        self.go_root();
    }

    pub fn go_up(&mut self) {
        let root = fat32::root_cluster();
        if self.cwd_cluster == root { return; }
        if let Some(parent) = fat32::find_entry(self.cwd_cluster, "..") {
            self.cwd_cluster = parent.first_cluster;
            if self.cwd_cluster == root {
                self.cwd_path = String::from("C:\\");
            } else if let Some(pos) = self.cwd_path.trim_end_matches('\\').rfind('\\') {
                self.cwd_path = String::from(&self.cwd_path[..pos]);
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

pub struct NotepadState {
    pub filename: String,
    pub lines: Vec<String>,
    pub open_menu: Option<usize>,
    pub font_size: u16,
    pub dark_mode: bool,
    pub code_mode: bool,
    pub show_statusbar: bool,
    pub status_msg: String,
}

impl NotepadState {
    fn new() -> Self {
        let mut n = Self {
            filename: String::from("LEIAME.TXT"),
            lines: Vec::new(),
            open_menu: None,
            font_size: 14,
            dark_mode: false,
            code_mode: true,
            show_statusbar: true,
            status_msg: String::from("Digite para editar"),
        };
        n.open_from_root("LEIAME.TXT");
        n
    }

    pub fn menu_items(tab: usize) -> &'static [&'static str] {
        match tab {
            0 => &["Novo (NOTA.TXT)", "Abrir...", "Salvar como...", "Abrir NOTA.TXT", "Fechar"],
            1 => &["Inserir Data Atual", "Inserir Assinatura", "Nova linha", "Limpar tudo"],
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
            for line in txt.split('\n') {
                self.lines.push(line.trim_end_matches('\r').to_string());
            }
        } else {
            self.lines.push(format!("Arquivo binário ({} bytes)", bytes.len()));
        }
        if self.lines.is_empty() { self.lines.push(String::new()); }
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
        if self.lines.is_empty() { self.lines.push(String::new()); }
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
                self.status_msg = String::from("Modificado (Arquivo > Salvar)");
                true
            }
            KeyEvent::Backspace => {
                if let Some(last) = self.lines.last_mut() {
                    if last.pop().is_some() { self.status_msg = String::from("Modificado"); return true; }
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
            _ => false,
        }
    }

    pub fn total_chars(&self) -> usize {
        self.lines.iter().map(|l| l.len()).sum()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    Right,
    Bottom,
    BottomRight,
    Left,
    BottomLeft,
}

pub enum ClickAction {
    None,
    StartDrag(WindowId, usize, usize),
    StartResize(WindowId, ResizeEdge, usize, usize, WindowRect),
    Reboot,
    Shutdown,
    RunApp { name: String, bytes: Vec<u8>, is_windows: bool },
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

    pub(super) back_buf: &'static mut [u32],
    pub(super) bg_buf: &'static mut [u32],
    blur_tmp: Vec<u32>,
    pub(super) font: ArialFont,
    pub(super) theme: ThemeAssets,

    pub bar_h: usize,
    pub bar_y: usize,
    pub(super) sidebar_w: usize,

    pub cpu_brand: String,
    pub rects: [WindowRect; TOTAL_WINDOW_SLOTS],
    pub(super) saved_rects: [WindowRect; TOTAL_WINDOW_SLOTS],
    pub(super) minimized: [bool; TOTAL_WINDOW_SLOTS],
    pub(super) maximized: [bool; TOTAL_WINDOW_SLOTS],
    pub(super) win_anim: [u8; TOTAL_WINDOW_SLOTS],
    pub z_order: Vec<WindowId>,

    pub explorer: ExplorerState,
    pub notepad: NotepadState,
    pub dialog: Option<WinMessageBox>,
    pub context_menu: Option<ContextMenuState>,
    pub alt_tab: Option<AltTabState>,
    pub flip3d: Option<AltTabState>,
    pub active_wallpaper: usize,
    pub photo_name: String,
    pub photo_img: Option<qoi::RgbaImage>,
    pub screen_mode: ScreenMode,
    pub snap_preview: Option<SnapZone>,
    pub all_programs_open: bool,
    pub installed_apps: Vec<InstalledApp>,
    pub user_name: String,
    pub user_pass: String,
    pub login_input: String,
    pub login_error: bool,
    pub oobe_step: usize,
    pub oobe_focus_pass: bool,
    pub oobe_abnt2: bool,
    pub oobe_status: String,
    explorer_tabs:Vec<ExplorerState>,
    terminal_tabs:Vec<Shell>,
    explorer_tab:usize,
    terminal_tab:usize,
    picker:Option<files::Picker>,
    copy_job:Option<fat32::CopyJob>,
    custom_wallpaper:Option<String>,
    wordpad_path:String,
    pub file_clipboard: Option<(u32,DirEntry)>,
    draft_dirty: bool,
    draft_checked: bool,
    undo_trash: Option<String>,
    pub boot_count: usize,
    pub tray_popup: Option<TrayPopup>,
    pub start_search: String,
    pub update_repo: String,
    pub update_status: String,
    pub update_progress: u8,
    pub glass_tint: usize,
    pub taskbar_hover: Option<usize>,
    pub toast: Option<(String, String, u64)>,
    pub screensaver_active: bool,
    pub last_activity_sec: u64,
    pub icon_positions: [(usize, usize); 6],
    pub agenda_note: String,
    snipping: bool,
    snip_anchor: Option<(usize,usize)>,
    snip_end: (usize,usize),
    cpu_sample: Vec<(u64,u64,u64)>,
    cpu_sample_tick: u64,
    cpu_sort: bool,
    task_display: Vec<(u64,String)>,
    store_selection: usize,
    store_page: usize,
    pub taskmgr_tab: usize,
    pub cpu_history: [u8; 32],
    pub media_playing: bool,
    pub media_video_mode: bool,
    pub media_track: String,
    pub wordpad_lines: Vec<String>,
    pub wordpad_color: u8,
    pub active_workspace: u8,
    pub win_workspace: [u8; TOTAL_WINDOW_SLOTS],
    pub assist_input: String,
    pub assist_reply: String,
    pub code_filename: String,
    pub code_text: String,
    pub code_output: String,
    pub sw_running: bool,
    pub sw_start_ticks: u64,
    pub sw_accum_ticks: u64,
    pub timer_running: bool,
    pub timer_preset_secs: u64,
    pub timer_target_ticks: u64,
    pub weather_city: String,
    pub weather_text: String,
    pub wei_scores: [u8; 4],
    pub reg_entries: Vec<String>,
    pub mail_folder: usize,
    pub mail_sent_count: usize,
    pub mail_draft: String,
    pub vault_unlocked: bool,
    pub hex_sample_idx: usize,
    pub hex_filename: String,
    pub hex_bytes: Vec<u8>,
    pub power_mode: u8, // 0=Economia, 1=Moderado, 2=Alto Desempenho
    pub wifi_selected: usize,
    pub wifi_pass: String,
    pub wifi_connected: Option<String>,
    pub hotspot_on: bool,
    pub bt_enabled: bool,
    pub bt_connected: Option<String>,
    pub notif_history: Vec<(String, String)>,
    pub dark_theme: bool,
    calc_path: String,
    pub calc_cells: Vec<String>,
    pub calc_sel: (usize, usize),

    pub menu_open: bool,
    pub menu_hover: Option<(bool, usize)>,
    pub hover_icon: Option<usize>,
    pub(super) menu_x: usize,
    pub(super) menu_y: usize,
    pub(super) menu_w: usize,
    pub(super) menu_h: usize,

    cursor_x: usize,
    cursor_y: usize,
}

fn alloc_pixel_buffer(pixels: usize) -> Option<&'static mut [u32]> {
    let pages = (pixels * 4).div_ceil(4096);
    let mut guard = pmm::PMM.lock();
    let pmm = guard.as_mut()?;
    let phys = pmm.alloc_contiguous(pages)?;
    let virt = pmm.phys_to_virt(phys) as *mut u32;
    Some(unsafe { core::slice::from_raw_parts_mut(virt, pixels) })
}

impl Desktop {
    pub fn from_limine(fb: &Framebuffer, cpu_brand: &str) -> Option<Self> {
        if fb.bpp != 32 || fb.width == 0 || fb.height == 0 { return None; }
        let w = fb.width as usize;
        let h = fb.height as usize;
        let pixels = w * h;

        let font = ArialFont::new()?;
        let back_buf = alloc_pixel_buffer(pixels)?;
        let bg_buf = alloc_pixel_buffer(pixels)?;

        let theme = ThemeAssets::load()?;
        if !qoi::decode_wallpaper_direct(theme::WALLPAPER_QOI, bg_buf, w, h) {
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let (r, g, b) = gfx::vista_aurora_pixel(x, y, w, h);
                    bg_buf[row + x] = pack_rgb24(r, g, b);
                }
            }
        }

        let bar_h = 32usize;
        let bar_y = h - bar_h;
        let sidebar_w = if w >= 900 { 152 } else { 0 };
        let work_w = w.saturating_sub(sidebar_w);

        let wel_w = 690usize.min(work_w.saturating_sub(118));
        let wel_h = 472usize.min(bar_y.saturating_sub(48));
        let exp_w = 650usize.min(work_w.saturating_sub(124));
        let exp_h = 420usize.min(bar_y.saturating_sub(56));
        let pad_w = 570usize.min(work_w.saturating_sub(130));
        let pad_h = 370usize.min(bar_y.saturating_sub(68));
        let con_w = 660usize.min(work_w.saturating_sub(124));
        let con_h = 410usize.min(bar_y.saturating_sub(62));

        let mut rects = [WindowRect { x: 240, y: 84, w: 340, h: 380 }; TOTAL_WINDOW_SLOTS];
        rects[0] = WindowRect { x: 136usize.min(work_w.saturating_sub(exp_w)), y: 54, w: exp_w, h: exp_h };
        rects[1] = WindowRect {
            x: (108 + work_w.saturating_sub(108 + wel_w) / 2).min(work_w.saturating_sub(wel_w)),
            y: (bar_y.saturating_sub(wel_h) / 2).max(18),
            w: wel_w, h: wel_h,
        };
        rects[2] = WindowRect { x: 210usize.min(work_w.saturating_sub(pad_w)), y: 88, w: pad_w, h: pad_h };
        rects[3] = WindowRect { x: 170usize.min(work_w.saturating_sub(con_w)), y: 74, w: con_w, h: con_h };
        let per_w = 560usize.min(work_w.saturating_sub(124));
        let per_h = 372usize.min(bar_y.saturating_sub(62));
        rects[4] = WindowRect { x: 185usize.min(work_w.saturating_sub(per_w)), y: 66, w: per_w, h: per_h };
        let pho_w = 600usize.min(work_w.saturating_sub(120));
        let pho_h = 410usize.min(bar_y.saturating_sub(58));
        rects[5] = WindowRect { x: 165usize.min(work_w.saturating_sub(pho_w)), y: 58, w: pho_w, h: pho_h };
        let cp_w = 560usize.min(work_w.saturating_sub(120));
        let cp_h = 370usize.min(bar_y.saturating_sub(62));
        rects[6] = WindowRect { x: 195usize.min(work_w.saturating_sub(cp_w)), y: 68, w: cp_w, h: cp_h };
        let up_w = 540usize.min(work_w.saturating_sub(120));
        let up_h = 320usize.min(bar_y.saturating_sub(72));
        rects[7] = WindowRect { x: 215usize.min(work_w.saturating_sub(up_w)), y: 88, w: up_w, h: up_h };
        let st_w = 580usize.min(work_w.saturating_sub(120));
        let st_h = 382usize.min(bar_y.saturating_sub(56));
        rects[8] = WindowRect { x: 176usize.min(work_w.saturating_sub(st_w)), y: 62, w: st_w, h: st_h };
        let osk_w = 492usize.min(work_w.saturating_sub(120));
        let osk_h = 264usize.min(bar_y.saturating_sub(72));
        rects[9] = WindowRect { x: 240usize.min(work_w.saturating_sub(osk_w)), y: bar_y.saturating_sub(osk_h + 24), w: osk_w, h: osk_h };
        let tm_w = 548usize.min(work_w.saturating_sub(120));
        let tm_h = 344usize.min(bar_y.saturating_sub(64));
        rects[10] = WindowRect { x: 184usize.min(work_w.saturating_sub(tm_w)), y: 68, w: tm_w, h: tm_h };
        let mp_w = 506usize.min(work_w.saturating_sub(120));
        let mp_h = 336usize.min(bar_y.saturating_sub(68));
        rects[11] = WindowRect { x: 212usize.min(work_w.saturating_sub(mp_w)), y: 78, w: mp_w, h: mp_h };
        let cs_w = 572usize.min(work_w.saturating_sub(120));
        let cs_h = 352usize.min(bar_y.saturating_sub(64));
        rects[12] = WindowRect { x: 168usize.min(work_w.saturating_sub(cs_w)), y: 66, w: cs_w, h: cs_h };
        let dm_w = 540usize.min(work_w.saturating_sub(120));
        let dm_h = 340usize.min(bar_y.saturating_sub(68));
        rects[13] = WindowRect { x: 204usize.min(work_w.saturating_sub(dm_w)), y: 82, w: dm_w, h: dm_h };
        let wp_w = 560usize.min(work_w.saturating_sub(120));
        let wp_h = 360usize.min(bar_y.saturating_sub(64));
        rects[14] = WindowRect { x: 186usize.min(work_w.saturating_sub(wp_w)), y: 70, w: wp_w, h: wp_h };
        let ai_w = 512usize.min(work_w.saturating_sub(120));
        let ai_h = 326usize.min(bar_y.saturating_sub(68));
        rects[15] = WindowRect { x: 210usize.min(work_w.saturating_sub(ai_w)), y: 74, w: ai_w, h: ai_h };
        let fw_w = 532usize.min(work_w.saturating_sub(120));
        let fw_h = 318usize.min(bar_y.saturating_sub(68));
        rects[16] = WindowRect { x: 196usize.min(work_w.saturating_sub(fw_w)), y: 82, w: fw_w, h: fw_h };
        let ce_w = 576usize.min(work_w.saturating_sub(110));
        let ce_h = 368usize.min(bar_y.saturating_sub(64));
        rects[17] = WindowRect { x: 148usize.min(work_w.saturating_sub(ce_w)), y: 58, w: ce_w, h: ce_h };
        let cl_w = 436usize.min(work_w.saturating_sub(120));
        let cl_h = 328usize.min(bar_y.saturating_sub(68));
        rects[18] = WindowRect { x: 256usize.min(work_w.saturating_sub(cl_w)), y: 92, w: cl_w, h: cl_h };
        let wei_w = 548usize.min(work_w.saturating_sub(110));
        let wei_h = 340usize.min(bar_y.saturating_sub(64));
        rects[19] = WindowRect { x: 140usize.min(work_w.saturating_sub(wei_w)), y: 54, w: wei_w, h: wei_h };
        let reg_w = 540usize.min(work_w.saturating_sub(110));
        let reg_h = 336usize.min(bar_y.saturating_sub(64));
        rects[20] = WindowRect { x: 224usize.min(work_w.saturating_sub(reg_w)), y: 84, w: reg_w, h: reg_h };
        let mail_w = 524usize.min(work_w.saturating_sub(110));
        let mail_h = 312usize.min(bar_y.saturating_sub(68));
        rects[21] = WindowRect { x: 186usize.min(work_w.saturating_sub(mail_w)), y: 74, w: mail_w, h: mail_h };
        let vlt_w = 468usize.min(work_w.saturating_sub(120));
        let vlt_h = 304usize.min(bar_y.saturating_sub(68));
        rects[22] = WindowRect { x: 244usize.min(work_w.saturating_sub(vlt_w)), y: 90, w: vlt_w, h: vlt_h };
        let hex_w = 512usize.min(work_w.saturating_sub(110));
        let hex_h = 326usize.min(bar_y.saturating_sub(68));
        rects[23] = WindowRect { x: 196usize.min(work_w.saturating_sub(hex_w)), y: 72, w: hex_w, h: hex_h };

        let menu_w = 398usize.min(w.saturating_sub(16));
        let menu_h = 368usize.min(bar_y.saturating_sub(28));

        let mut z_order = Vec::new();
        z_order.push(WindowId::SysMonitor);

        let mut desktop = Self {
            fb_addr: fb.address() as *mut u8,
            width: w, height: h,
            fb_pitch: fb.pitch as usize,
            r_shift: fb.red_mask_shift, g_shift: fb.green_mask_shift, b_shift: fb.blue_mask_shift,
            fast_bgrx: fb.red_mask_shift == 16 && fb.green_mask_shift == 8 && fb.blue_mask_shift == 0,
            back_buf, bg_buf,
            blur_tmp: vec![0u32; w.max(h)],
            font, theme, bar_h, bar_y, sidebar_w,
            cpu_brand: cpu_brand.to_string(),
            rects, saved_rects: rects,
            minimized: [false; TOTAL_WINDOW_SLOTS], maximized: [false; TOTAL_WINDOW_SLOTS],
            win_anim: [255u8; TOTAL_WINDOW_SLOTS],
            z_order,
            explorer: ExplorerState::new(),
            notepad: NotepadState::new(),
            dialog: None,
            context_menu: None,
            alt_tab: None,
            flip3d: None,
            active_wallpaper: 0,
            photo_name: String::new(),
            photo_img: None,
            screen_mode: ScreenMode::Desktop,
            snap_preview: None,
            all_programs_open: false,
            installed_apps: Vec::new(),
            user_name: String::from("Pedro"),
            user_pass: String::new(),
            login_input: String::new(),
            login_error: false,
            oobe_step: 0,
            oobe_focus_pass: false,
            oobe_abnt2: true,
            oobe_status: String::new(),
            explorer_tabs:Vec::new(),terminal_tabs:Vec::new(), explorer_tab:0,terminal_tab:0,
            copy_job:None,picker:None,custom_wallpaper:None,wordpad_path:"C:/YASMIN/DOCUMENTO.MD".into(),
            file_clipboard: None,
            draft_dirty: false,
            draft_checked: false,
            undo_trash: None,
            boot_count: 1,
            tray_popup: None,
            start_search: String::new(),
            update_repo: String::from("pedrxxgab/yasmin-os"),
            update_status: String::from("Clique abaixo para verificar novas versões no GitHub."),
            update_progress: 0,
            glass_tint: 0,
            taskbar_hover: None,
            toast: None,
            screensaver_active: false,
            last_activity_sec: 0,
            icon_positions: [(10, 12), (10, 96), (10, 180), (10, 264), (10, 348), (10, 432)],
            agenda_note: String::from("Lembrete: Yasmin OS v2.1 pronto!"),
            snipping:false, snip_anchor:None, snip_end:(0,0),
            cpu_sample:Vec::new(), cpu_sample_tick:0, cpu_sort:false, task_display:Vec::new(),
            store_selection:0,
            store_page: 0,
            taskmgr_tab: 0,
            cpu_history: [6, 12, 18, 9, 14, 22, 16, 11, 8, 15, 20, 12, 7, 10, 14, 19, 13, 9, 11, 16, 24, 18, 12, 8, 10, 15, 11, 9, 13, 17, 12, 8],
            media_playing: false,
            media_video_mode: false,
            media_track: String::from("C:\\YASMIN\\VISTA.WAV"),
            wordpad_lines: vec![
                String::from("# Yasmin OS v5.0 — Documento Rich Text"),
                String::from("**Bem-vindo ao Yasmin WordPad!"),
                String::from("Digite aqui ou clique em '+ Título H1', 'Negrito' e 'Salvar .MD'."),
            ],
            wordpad_color: 0,
            active_workspace: 0,
            win_workspace: [0u8; TOTAL_WINDOW_SLOTS],
            assist_input: String::new(),
            assist_reply: String::from("Olá! Como posso ajudar no Yasmin OS v7.0 hoje?"),
            code_filename: String::from("C:/YASMIN/DEMO.BAS"),
            code_text: String::from("REM Yasmin Code IDE v7.0\nPRINT \"=== Ola do Yasmin Code! ===\"\nLET S = 0\nFOR I = 1 TO 5\nLET S = S + I\nNEXT\nPRINT S\nBEEP 780 50"),
            code_output: String::from("Clique em '> Executar' para rodar Yasmin BASIC ou .BAT!"),
            sw_running: false,
            sw_start_ticks: 0,
            sw_accum_ticks: 0,
            timer_running: false,
            timer_preset_secs: 30,
            timer_target_ticks: 0,
            weather_city: String::from("Sao_Paulo"),
            weather_text: String::from("24 C • Ensolarado"),
            wei_scores: [64, 68, 62, 59],
            reg_entries: Vec::new(),
            mail_folder: 0,
            mail_sent_count: 0,
            mail_draft: String::from("Yasmin OS v8.0 rodando liso com /dev/fb0 Linux e Aero Vista!"),
            vault_unlocked: false,
            hex_sample_idx: 0,
            hex_filename: String::from("C:\\LINUX\\LINUXRL.ELF"),
            hex_bytes: Vec::new(),
            power_mode: 1,
            wifi_selected: 0,
            wifi_pass: String::new(),
            wifi_connected: None,
            hotspot_on: false,
            bt_enabled: true,
            bt_connected: None,
            notif_history: Vec::new(),
            dark_theme: false,
            calc_path: "C:/YASMIN/PLANILHA.CSV".into(),
            calc_cells: v4::default_calc_cells(),
            calc_sel: (3, 5),
            menu_open: false, menu_hover: None, hover_icon: None,
            menu_x: 4, menu_y: bar_y.saturating_sub(menu_h + 1), menu_w, menu_h,
            cursor_x: w / 2, cursor_y: h / 2,
        };
        desktop.load_oobe_and_apps_from_disk();
        desktop.load_saved_theme_from_disk();
        desktop.load_agenda_note();
        Some(desktop)
    }

    pub fn console_max_lines(&self) -> usize {
        let r = self.rects[WindowId::Console.index()];
        let term_h = r.h.saturating_sub(54);
        (term_h.saturating_sub(24) / 18).saturating_sub(1).max(6)
    }

    pub(crate) fn top_visible_window(&self) -> Option<WindowId> {
        self.z_order.iter().rev().copied().find(|id| !self.minimized[id.index()])
    }

    pub fn is_console_active(&self) -> bool { self.dialog.is_none() && self.top_visible_window() == Some(WindowId::Console) }
    pub fn is_notepad_active(&self) -> bool { self.dialog.is_none() && self.top_visible_window() == Some(WindowId::Notepad) }
    pub fn active_app_slot(&self) -> Option<usize> {
        if self.dialog.is_some() {
            return None;
        }
        match self.top_visible_window() {
            Some(WindowId::App(slot)) => Some(slot),
            _ => None,
        }
    }
    pub fn handle_notepad_key(&mut self, ev: KeyEvent) -> bool { self.notepad.handle_key(ev) }

    pub fn redraw_notepad_only(&mut self) {
        if !self.is_notepad_active() { return; }
        let r = self.rects[WindowId::Notepad.index()];
        self.draw_notepad_content(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39));
        if self.menu_open { self.draw_start_menu_inner(); }
        self.present_rect(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39));
    }

    pub fn redraw_console_only(&mut self, sh: &Shell) {
        if !self.is_console_active() { return; }
        let r = self.rects[WindowId::Console.index()];
        self.draw_console_inner(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39), sh);
        if self.menu_open { self.draw_start_menu_inner(); }
        self.present_rect(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39));
    }

    // ---- PRIMITIVAS DE BACKBUFFER + BLUR + TEXTO ARIAL (REGULAR & NEGRITO) ----

    #[inline]
    pub(super) fn put_px(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        if x < self.width && y < self.height { self.back_buf[y * self.width + x] = pack_rgb24(r, g, b); }
    }

    #[inline]
    pub(super) fn blend_px(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8, alpha: u8) {
        if x < self.width && y < self.height && alpha > 0 {
            let idx = y * self.width + x;
            self.back_buf[idx] = blend_u32(self.back_buf[idx], r, g, b, alpha);
        }
    }

    pub(super) fn fill_rect(&mut self, x0: usize, y0: usize, rw: usize, rh: usize, c: (u8, u8, u8)) {
        let raw = pack_rgb24(c.0, c.1, c.2);
        let xe = (x0 + rw).min(self.width);
        let ye = (y0 + rh).min(self.height);
        for y in y0..ye {
            let row = y * self.width;
            self.back_buf[row + x0..row + xe].fill(raw);
        }
    }

    pub(super) fn fill_rect_alpha(&mut self, x0: usize, y0: usize, rw: usize, rh: usize, c: (u8, u8, u8), alpha: u8) {
        let xe = (x0 + rw).min(self.width);
        let ye = (y0 + rh).min(self.height);
        for y in y0..ye {
            let row = y * self.width;
            for x in x0..xe {
                self.back_buf[row + x] = blend_u32(self.back_buf[row + x], c.0, c.1, c.2, alpha);
            }
        }
    }

    pub(super) fn fill_vgrad(&mut self, x0: usize, y0: usize, rw: usize, rh: usize, top: (u8, u8, u8), bot: (u8, u8, u8)) {
        if rw == 0 || rh == 0 { return; }
        let xe = (x0 + rw).min(self.width);
        let ye = (y0 + rh).min(self.height);
        let denom = (rh.saturating_sub(1)).max(1) as u32;
        for y in y0..ye {
            let c = gfx::lerp_rgb(top, bot, ((y - y0) as u32 * 255) / denom);
            let raw = pack_rgb24(c.0, c.1, c.2);
            let row = y * self.width;
            self.back_buf[row + x0..row + xe].fill(raw);
        }
    }

    pub(super) fn restore_wallpaper_rect(&mut self, x0: usize, y0: usize, rw: usize, rh: usize) {
        let x1 = (x0 + rw).min(self.width);
        let y1 = (y0 + rh).min(self.height);
        for y in y0..y1 {
            let row = y * self.width;
            self.back_buf[row + x0..row + x1].copy_from_slice(&self.bg_buf[row + x0..row + x1]);
        }
    }

    pub(super) fn blur_rect(&mut self, x0: usize, y0: usize, rw: usize, rh: usize, radius: usize) {
        let x1 = (x0 + rw).min(self.width);
        let y1 = (y0 + rh).min(self.height);
        if x1 <= x0 + 2 || y1 <= y0 + 2 || radius == 0 { return; }
        let w = self.width;
        let win = (radius * 2 + 1) as u32;

        let passes = if radius <= 5 { 1 } else { 2 };
        for _ in 0..passes {
            for y in y0..y1 {
                let row = y * w;
                let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
                for k in 0..=(radius * 2) {
                    let p = self.back_buf[row + (x0 + k).saturating_sub(radius).clamp(x0, x1 - 1)];
                    sr += (p >> 16) & 0xFF; sg += (p >> 8) & 0xFF; sb += p & 0xFF;
                }
                for x in x0..x1 {
                    self.blur_tmp[x - x0] = pack_rgb24((sr / win) as u8, (sg / win) as u8, (sb / win) as u8);
                    let p_sub = self.back_buf[row + x.saturating_sub(radius).max(x0)];
                    let p_add = self.back_buf[row + (x + radius + 1).min(x1 - 1)];
                    sr = sr + ((p_add >> 16) & 0xFF) - ((p_sub >> 16) & 0xFF);
                    sg = sg + ((p_add >> 8) & 0xFF) - ((p_sub >> 8) & 0xFF);
                    sb = sb + (p_add & 0xFF) - (p_sub & 0xFF);
                }
                self.back_buf[row + x0..row + x1].copy_from_slice(&self.blur_tmp[0..(x1 - x0)]);
            }
            for x in x0..x1 {
                let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
                for k in 0..=(radius * 2) {
                    let p = self.back_buf[(y0 + k).saturating_sub(radius).clamp(y0, y1 - 1) * w + x];
                    sr += (p >> 16) & 0xFF; sg += (p >> 8) & 0xFF; sb += p & 0xFF;
                }
                for y in y0..y1 {
                    self.blur_tmp[y - y0] = pack_rgb24((sr / win) as u8, (sg / win) as u8, (sb / win) as u8);
                    let p_sub = self.back_buf[y.saturating_sub(radius).max(y0) * w + x];
                    let p_add = self.back_buf[(y + radius + 1).min(y1 - 1) * w + x];
                    sr = sr + ((p_add >> 16) & 0xFF) - ((p_sub >> 16) & 0xFF);
                    sg = sg + ((p_add >> 8) & 0xFF) - ((p_sub >> 8) & 0xFF);
                    sb = sb + (p_add & 0xFF) - (p_sub & 0xFF);
                }
                for y in y0..y1 { self.back_buf[y * w + x] = self.blur_tmp[y - y0]; }
            }
        }
    }

    fn draw_text_core(&mut self, x: usize, y: usize, text: &str, px: u16, bold: bool, color: (u8, u8, u8), opacity: u8, max_w: usize) {
        let mut pen_x = x as i32;
        let max_x = (x + max_w).min(self.width) as i32;
        let top_y = y as i32;
        let (w, h, op) = (self.width, self.height, opacity as u32);

        for ch in text.chars() {
            let g = self.font.get_glyph_ex(ch, px, bold);
            if pen_x + g.advance > max_x && pen_x > x as i32 { break; }
            for gy in 0..g.height {
                let py = top_y + g.min_y + gy as i32;
                if py < 0 || py >= h as i32 { continue; }
                let row = (py as usize) * w;
                let g_row = gy * g.width;
                for gx in 0..g.width {
                    let raw_a = g.alpha[g_row + gx] as u32;
                    if raw_a == 0 { continue; }
                    let a = ((raw_a * op) / 255) as u8;
                    if a == 0 { continue; }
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

    pub(super) fn draw_text_aa(&mut self, x: usize, y: usize, text: &str, px: u16, color: (u8, u8, u8), max_w: usize) {
        self.draw_text_core(x, y, text, px, false, color, 255, max_w);
    }

    pub(super) fn draw_text_bold(&mut self, x: usize, y: usize, text: &str, px: u16, color: (u8, u8, u8), max_w: usize) {
        self.draw_text_core(x, y, text, px, true, color, 255, max_w);
    }

    pub(super) fn draw_text_alpha(&mut self, x: usize, y: usize, text: &str, px: u16, color: (u8, u8, u8), opacity: u8, max_w: usize) {
        self.draw_text_core(x, y, text, px, false, color, opacity, max_w);
    }

    pub(super) fn draw_text_shadow(&mut self, x: usize, y: usize, text: &str, px: u16, color: (u8, u8, u8), max_w: usize) {
        self.draw_text_core(x + 1, y + 1, text, px, false, (0, 0, 0), 175, max_w);
        self.draw_text_core(x, y, text, px, false, color, 255, max_w);
    }

    pub(super) fn draw_text_shadow_bold(&mut self, x: usize, y: usize, text: &str, px: u16, color: (u8, u8, u8), max_w: usize) {
        self.draw_text_core(x + 1, y + 1, text, px, true, (0, 0, 0), 175, max_w);
        self.draw_text_core(x, y, text, px, true, color, 255, max_w);
    }

    /// Halo radial branco luminoso oficial das barras de titulo do Windows Vista Aero!
    pub(super) fn draw_text_aero_title(&mut self, x: usize, y: usize, text: &str, px: u16, max_w: usize) {
        for &(dx, dy, op) in &[(-2i32, 0i32, 65u8), (2, 0, 65), (0, -2, 65), (0, 2, 65), (-1, -1, 105), (1, -1, 105), (-1, 1, 105), (1, 1, 105), (-1, 0, 140), (1, 0, 140)] {
            let tx = (x as i32 + dx).max(0) as usize;
            let ty = (y as i32 + dy).max(0) as usize;
            self.draw_text_core(tx, ty, text, px, false, (255, 255, 255), op, max_w);
        }
        self.draw_text_core(x, y, text, px, false, (12, 20, 30), 255, max_w);
    }

    // ---- PRESENT RAPIDO RAM -> VRAM + CURSOR ----

    pub(super) fn present_rect(&self, x0: usize, y0: usize, rw: usize, rh: usize) {
        let x1 = (x0 + rw).min(self.width);
        let y1 = (y0 + rh).min(self.height);
        if x1 <= x0 || y1 <= y0 { return; }
        let count = x1 - x0;
        if self.fast_bgrx {
            for y in y0..y1 {
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        self.back_buf.as_ptr().add(y * self.width + x0),
                        self.fb_addr.add(y * self.fb_pitch + x0 * 4) as *mut u32,
                        count,
                    );
                }
            }
        } else {
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = self.back_buf[y * self.width + x];
                    let packed = (((p >> 16) & 0xFF) << self.r_shift)
                        | (((p >> 8) & 0xFF) << self.g_shift)
                        | ((p & 0xFF) << self.b_shift);
                    unsafe { (self.fb_addr.add(y * self.fb_pitch + x * 4) as *mut u32).write_volatile(packed); }
                }
            }
        }
        if rects_overlap(x0, y0, count, y1 - y0, self.cursor_x, self.cursor_y, CURSOR_W, CURSOR_H) {
            self.draw_cursor_direct();
        }
    }

    fn draw_cursor_direct(&self) {
        for row in 0..CURSOR_H {
            let py = self.cursor_y + row;
            if py >= self.height { break; }
            for col in 0..CURSOR_W {
                let px = self.cursor_x + col;
                if px >= self.width { break; }
                let color = match CURSOR_SHAPE[row][col] {
                    b'#' => Some((10u8, 18u8, 28u8)),
                    b'@' => Some((252u8, 254u8, 255u8)),
                    _ => None,
                };
                if let Some((r, g, b)) = color {
                    let packed = ((r as u32) << self.r_shift) | ((g as u32) << self.g_shift) | ((b as u32) << self.b_shift);
                    unsafe { (self.fb_addr.add(py * self.fb_pitch + px * 4) as *mut u32).write_volatile(packed); }
                }
            }
        }
    }

    pub fn move_cursor(&mut self, new_x: usize, new_y: usize) {
        let (old_x, old_y) = (self.cursor_x, self.cursor_y);
        self.cursor_x = new_x.min(self.width.saturating_sub(1));
        self.cursor_y = new_y.min(self.height.saturating_sub(1));
        self.present_rect(old_x, old_y, CURSOR_W, CURSOR_H);
        self.draw_cursor_direct();
    }

    pub(super) fn is_rect_covered_by_window(&self, target: WindowRect) -> bool {
        self.z_order.iter().any(|&id| {
            !self.minimized[id.index()] && {
                let wr = self.rects[id.index()];
                rects_overlap(target.x, target.y, target.w, target.h, wr.x, wr.y, wr.w + 12, wr.h + 12)
            }
        })
    }

    // ---- CONTEUDO INTERNO DAS JANELAS (WELCOME CENTER, EXPLORER COM PAINEL ESQUERDO, NOTEPAD, CONSOLE) ----

    pub(super) fn draw_welcome_center_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Banner verde-esmeralda classico do Windows Vista Welcome Center!
        let ban_y = by + 1;
        let ban_h = 122usize;
        for y in ban_y..(ban_y + ban_h) {
            let ty = ((y - ban_y) * 255) / ban_h.max(1);
            for x in (bx + 1)..(bx + bw - 1) {
                let tx = ((x - bx) * 255) / bw.max(1);
                let mut r = 20 + (tx * 42) / 255;
                let mut g = 96 + (tx * 78) / 255 - (ty * 12) / 255;
                let mut b = 114 - (tx * 28) / 255 + (ty * 6) / 255;
                if y < ban_y + 38 { r += 8; g += 14; b += 12; }
                self.put_px(x, y, r.min(255) as u8, g.min(255) as u8, b.min(255) as u8);
            }
        }
        self.draw_text_alpha(bx + bw.saturating_sub(186), ban_y + ban_h - 48, "welcome", 44, (235, 255, 242), 78, 180);
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.computer, (bx + 16) as i32, (ban_y + 34) as i32);
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_orb, (bx + 62) as i32, (ban_y + 42) as i32);

        self.draw_text_shadow_bold(bx + 116, ban_y + 14, "Yasmin OS Ultimate v1.5", 20, (254, 255, 254), bw.saturating_sub(128));
        let ac = acpi::info();
        let cpu_full = format!("{}  ({}/{} núcleos SMP • ACPI {})", self.cpu_brand, smp::online_cpus(), smp::total_cpus(), ac.oem_id);
        self.draw_text_shadow(bx + 116, ban_y + 42, &cpu_full, 13, (230, 252, 246), bw.saturating_sub(128));

        if let Some(m) = pmm::current_stats() {
            let mut rl = StackStr::<64>::new();
            let _ = write!(
                rl,
                "Memória RAM: {} MB total   •   Em uso pelo sistema: {} MB",
                m.total_usable_bytes / (1024 * 1024),
                (m.allocated_by_kernel_bytes / (1024 * 1024)).max(1)
            );
            self.draw_text_shadow(bx + 116, ban_y + 62, rl.as_str(), 13, (224, 254, 238), bw.saturating_sub(128));
        }

        let mut dl = StackStr::<64>::new();
        match ahci::active_port() {
            Some(p) => {
                let vol = fat32::volume_label().unwrap_or_else(|| "FAT32".to_string());
                let _ = write!(dl, "Armazenamento: SATA AHCI Porta {} (C:\\ {}) • Leitura/Escrita", p, vol);
            }
            None => { let _ = write!(dl, "Vídeo: {}x{} 32-bit UEFI GOP", self.width, self.height); }
        }
        self.draw_text_shadow(bx + 116, ban_y + 82, dl.as_str(), 13, (218, 248, 244), bw.saturating_sub(128));
        self.draw_text_aa(bx + 116, ban_y + 101, "Kernel Híbrido Preemptivo • TLS 1.3 + WS2_32 • Boot UEFI GPT", 12, (206, 242, 236), bw.saturating_sub(128));

        let sec_y = ban_y + ban_h + 14;
        self.draw_text_bold(bx + 18, sec_y, "1. Começar a usar o Yasmin OS", 13, (24, 96, 154), bw.saturating_sub(36));
        self.fill_rect(bx + 18, sec_y + 18, bw.saturating_sub(36), 1, (206, 222, 236));

        let cards = [
            ("Explorador C:\\", "Apps Linux & Windows (.EXE)"),
            ("Yasmin Explorer", "Navegador Web Ring 3"),
            ("Personalizar", "Wallpaper & Cores Aero"),
        ];
        let cw = (bw.saturating_sub(52)) / 3;
        let cy = sec_y + 26;
        for (i, (t, sub)) in cards.iter().enumerate() {
            let cx = bx + 18 + i * (cw + 8);
            self.fill_rect(cx, cy, cw, 56, (226, 238, 248));
            self.fill_rect(cx + 1, cy + 1, cw.saturating_sub(2), 54, (252, 254, 255));
            match i {
                0 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.drive, (cx + 8) as i32, (cy + 6) as i32),
                1 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.browser, (cx + 8) as i32, (cy + 5) as i32),
                _ => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control, (cx + 8) as i32, (cy + 5) as i32),
            }
            self.draw_text_bold(cx + 58, cy + 12, t, 13, (18, 72, 122), cw.saturating_sub(64));
            self.draw_text_aa(cx + 58, cy + 30, sub, 11, (78, 102, 122), cw.saturating_sub(64));
        }

        let sec2_y = cy + 66;
        self.draw_text_bold(bx + 18, sec2_y, "2. Hardware PCI detectado neste computador", 13, (24, 96, 154), bw.saturating_sub(36));
        self.fill_rect(bx + 18, sec2_y + 18, bw.saturating_sub(36), 1, (206, 222, 236));

        let devs = pci::devices_snapshot();
        let max_rows = (by + bh).saturating_sub(sec2_y + 26) / 17;
        for (i, d) in devs.iter().take(max_rows).enumerate() {
            let mut pl = StackStr::<64>::new();
            let _ = write!(pl, "{:02X}:{:02X}.{}   {}  •  {}  ({:04X}:{:04X})", d.bus, d.dev, d.func, d.vendor_name(), d.class_name(), d.vendor_id, d.device_id);
            self.draw_text_aa(bx + 20, sec2_y + 24 + i * 17, pl.as_str(), 12, (36, 56, 74), bw.saturating_sub(36));
        }
    }

    pub(super) fn draw_explorer_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Barra de comandos verde-petroleo Vista com botoes REAIS e clicaveis!
        self.draw_vista_command_bar(bx, by, bw, "");
        let cmd_btns = ["+ Nova Pasta", "Atualizar", "Lixeira", "Pendrive (D:)", "Verificar Disco"];
        let mut cx = bx + 10;
        for b in cmd_btns {
            let bw_b = self.font.measure_width(b, 11) + 18;
            if cx + bw_b < bx + bw - 26 {
                self.fill_rect_alpha(cx, by + 3, bw_b, 20, (255, 255, 255), 34);
                self.draw_text_shadow(cx + 9, by + 6, b, 11, (248, 253, 255), bw_b - 8);
            }
            cx += bw_b + 6;
        }

        let content_y = by + 29;
        let foot_h = 28usize;
        let content_h = bh.saturating_sub(29 + foot_h);

        // Painel Esquerdo classico do Windows Vista ("Links Favoritos" + Pendrive D:)
        let nav_w = 142usize.min(bw / 3);
        self.fill_vgrad(bx + 1, content_y, nav_w, content_h, (242, 248, 254), (228, 240, 252));
        self.fill_rect(bx + 1 + nav_w, content_y, 1, content_h, (198, 216, 232));
        self.draw_text_bold(bx + 12, content_y + 8, "Links Favoritos", 12, (32, 92, 146), nav_w.saturating_sub(16));

        for (i, label) in FAVORITE_LINKS.iter().enumerate() {
            let fy = content_y + 28 + i * 26;
            let active = (i == 0 && self.explorer.cwd_path == "C:\\")
                || (i == 1 && self.explorer.cwd_path.contains("LINUX"))
                || (i == 2 && self.explorer.cwd_path.contains("WINDOWS"))
                || (i == 3 && self.explorer.cwd_path.contains("YASMIN"))
                || (i == 4 && self.explorer.cwd_path.contains("RECYCLE"));
            if active {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, bx + 4, fy, nav_w.saturating_sub(8), 24, true);
            }
            qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, (bx + 10) as i32, (fy + 2) as i32);
            self.draw_text_aa(bx + 34, fy + 6, label, 11, (20, 48, 78), nav_w.saturating_sub(38));
        }

        // Lista de pastas e arquivos a direita
        let list_x = bx + nav_w + 8;
        let list_w = bw.saturating_sub(nav_w + 14);
        let list_y = content_y + 6;
        let row_h = 28usize;
        let max_rows = content_h.saturating_sub(10) / row_h;
        let entries = self.explorer.entries.clone();

        if self.explorer.cwd_path.starts_with("D:") {self.draw_text_aa(list_x+8,list_y+10,&crate::fs::extra_fs::drive_d_summary(),12,(38,76,111),list_w);}
        else if entries.is_empty() {
            self.draw_text_aa(list_x + 10, list_y + 12, "Pasta vazia ou unidade C:\\ não montada.", 13, (108, 126, 142), list_w);
        } else {
            for (i, e) in entries.iter().skip(self.explorer.scroll_offset).take(max_rows).enumerate() {
                let ry = list_y + i * row_h;
                if i % 2 == 1 {
                    self.fill_rect(list_x, ry, list_w, row_h - 2, (244, 249, 254));
                }
                if e.is_dir {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, (list_x + 8) as i32, (ry + 4) as i32);
                    self.draw_text_aa(list_x + 34, ry + 7, &e.name, 13, (18, 58, 104), list_w.saturating_sub(110));
                    self.draw_text_aa(list_x + list_w.saturating_sub(68), ry + 7, "Pasta", 12, (104, 130, 152), 62);
                } else if e.name.ends_with(".ELF") || e.name.ends_with(".elf") {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, (list_x + 9) as i32, (ry + 5) as i32);
                    self.draw_text_bold(list_x + 34, ry + 7, &e.name, 13, (108, 26, 162), list_w.saturating_sub(124));
                    self.draw_text_aa(list_x + list_w.saturating_sub(104), ry + 7, "App Linux ELF", 12, (124, 42, 184), 98);
                } else if e.name.ends_with(".EXE") || e.name.ends_with(".exe") {
                    self.fill_rect(list_x + 8, ry + 5, 18, 16, (28, 92, 168));
                    self.fill_vgrad(list_x + 9, ry + 6, 16, 5, (124, 206, 254), (42, 132, 206));
                    self.fill_rect(list_x + 9, ry + 11, 16, 9, (240, 249, 255));
                    self.draw_text_bold(list_x + 34, ry + 7, &e.name, 13, (18, 82, 164), list_w.saturating_sub(130));
                    self.draw_text_aa(list_x + list_w.saturating_sub(116), ry + 7, "App Windows EXE", 12, (22, 98, 178), 112);
                } else {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, (list_x + 8) as i32, (ry + 4) as i32);
                    let label = if self.explorer.cwd_path.eq_ignore_ascii_case("C:\\RECYCLE") { crate::fs::recycle::label(e) } else { e.name.clone() };
                    self.draw_text_aa(list_x + 34, ry + 7, &label, 13, (24, 38, 52), list_w.saturating_sub(110));
                    let mut sz = StackStr::<24>::new();
                    let _ = write!(sz, "{} bytes", e.size);
                    self.draw_text_aa(list_x + list_w.saturating_sub(82), ry + 7, sz.as_str(), 12, (36, 118, 76), 76);
                }
            }
        }

        // Painel de Detalhes azul-claro brilhante na base (marca registrada do Vista!)
        let foot_y = by + bh.saturating_sub(foot_h);
        self.fill_rect(bx + 1, foot_y, bw.saturating_sub(2), 1, (178, 208, 228));
        self.fill_vgrad(bx + 1, foot_y + 1, bw.saturating_sub(2), foot_h - 2, (238, 248, 254), (208, 232, 248));
        let vol = fat32::volume_label().unwrap_or_else(|| "Nenhum".to_string());
        let mut foot = StackStr::<64>::new();
        let _ = write!(foot, "{} itens   •   Volume: {}   (clique para abrir ou executar)", entries.len(), vol);
        self.draw_text_aa(bx + 14, foot_y + 8, foot.as_str(), 12, (32, 72, 108), bw.saturating_sub(24));
    }

    pub(super) fn draw_notepad_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 24, (246, 250, 254), (222, 232, 242));
        for (i, &(label, tx, tw)) in NOTEPAD_TABS.iter().enumerate() {
            if self.notepad.open_menu == Some(i) {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, bx + tx, by + 2, tw, 21, true);
            }
            self.draw_text_aa(bx + tx + 8, by + 5, label, 13, (22, 42, 64), tw);
        }
        self.fill_rect(bx + 1, by + 25, bw.saturating_sub(2), 1, (186, 204, 220));

        let status_h = if self.notepad.show_statusbar { 24 } else { 0 };
        let paper_y = by + 26;
        let paper_h = bh.saturating_sub(27 + status_h);
        let (bg_col, fg_col) = if self.notepad.dark_mode { ((18, 26, 36), (232, 244, 252)) } else { ((255, 255, 255), (20, 32, 44)) };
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
            let text_x = if self.notepad.code_mode {
                let mut lno = StackStr::<8>::new();
                let _ = write!(lno, "{:>2} |", start + row_idx + 1);
                self.draw_text_aa(bx + 8, y, lno.as_str(), fsz.saturating_sub(2), (112, 138, 166), 34);
                bx + 44
            } else {
                bx + 12
            };
            let line_col = if self.notepad.code_mode {
                let t = line.trim_start();
                if t.starts_with("//") || t.starts_with("#") || t.starts_with("REM ") {
                    (46, 146, 78)
                } else if t.starts_with("fn ") || t.starts_with("pub ") || t.starts_with("int ") || t.starts_with("struct ") || t.starts_with("return") || t.starts_with("if ") {
                    if self.notepad.dark_mode { (114, 198, 255) } else { (24, 92, 178) }
                } else {
                    fg_col
                }
            } else {
                fg_col
            };
            let max_w = bw.saturating_sub((text_x - bx) + 12);
            if start + row_idx + 1 == total && active {
                let with_caret = format!("{}|", line);
                self.draw_text_aa(text_x, y, &with_caret, fsz, line_col, max_w);
            } else {
                self.draw_text_aa(text_x, y, line, fsz, line_col, max_w);
            }
        }

        if self.notepad.show_statusbar {
            let sy = by + bh.saturating_sub(status_h + 1);
            self.fill_rect(bx + 1, sy, bw.saturating_sub(2), 1, (192, 208, 222));
            self.fill_vgrad(bx + 1, sy + 1, bw.saturating_sub(2), status_h.saturating_sub(1), (242, 247, 252), (224, 234, 244));
            let mut st = StackStr::<96>::new();
            let _ = write!(st, "Linhas: {}  |  Chars: {}  |  Arial {}px  |  {}", self.notepad.lines.len(), self.notepad.total_chars(), fsz, self.notepad.status_msg);
            self.draw_text_aa(bx + 10, sy + 5, st.as_str(), 12, (42, 68, 92), bw.saturating_sub(18));
        }

        if let Some(tab) = self.notepad.open_menu {
            let items = NotepadState::menu_items(tab);
            let dx = bx + NOTEPAD_TABS[tab].1;
            let dy = by + 25;
            let dw = 204usize.min(bw.saturating_sub(NOTEPAD_TABS[tab].1 + 4));
            let dh = items.len() * 26 + 8;
            gfx::draw_soft_shadow(self.back_buf, self.width, self.height, dx as i32, dy as i32, dw as i32, dh as i32, self.bar_y, false);
            self.fill_rect(dx, dy, dw, dh, (132, 162, 188));
            self.fill_rect(dx + 1, dy + 1, dw.saturating_sub(2), dh.saturating_sub(2), (248, 251, 255));
            self.fill_rect(dx + 1, dy + 1, 22, dh.saturating_sub(2), (232, 241, 249));
            for (i, item) in items.iter().enumerate() {
                self.draw_text_aa(dx + 28, dy + 8 + i * 26, item, 13, (22, 42, 64), dw.saturating_sub(34));
            }
        }
    }

    pub(super) fn draw_console_inner(&mut self, bx: usize, by: usize, bw: usize, bh: usize, sh: &Shell) {
        let (tx, ty, tw, th) = (bx + 2, by + 2, bw.saturating_sub(4), bh.saturating_sub(4));
        self.fill_rect(tx, ty, tw, th, (10, 18, 28));
        let mut cy = ty + 10;
        for line in &sh.lines {
            let color = if line.starts_with("C:\\") { (118, 232, 255) } else if line.starts_with("Comando desconhecido") || line.starts_with("ERRO") { (255, 128, 118) } else { (224, 244, 238) };
            self.draw_text_aa(tx + 10, cy, line, 13, color, tw.saturating_sub(20));
            cy += 18;
            if cy + 18 >= ty + th - 8 { break; }
        }
        let mut prompt = StackStr::<64>::new();
        let _ = write!(prompt, "{}{}_", sh.prompt_prefix(), sh.input);
        self.draw_text_aa(tx + 10, cy, prompt.as_str(), 13, (112, 255, 165), tw.saturating_sub(20));
    }

    // ---- COMPOSICAO, TRAY AO VIVO, MOVIMENTACAO, HOVER & CLIQUES ----

    pub(super) fn has_maximized_window(&self) -> bool {
        self.z_order.iter().any(|&id| !self.minimized[id.index()] && self.maximized[id.index()])
    }

    pub fn draw_taskbar_tray(&mut self, uptime_secs: u64, used_kb: u64) {
        if self.screen_mode != ScreenMode::Desktop {
            return;
        }
        // Atualiza historico de CPU para o Gerenciador de Tarefas
        let cur_cpu = crate::arch::cpu_meter::sample_percent();
        self.cpu_history.copy_within(1.., 0);
        self.cpu_history[31] = cur_cpu;
        self.draw_taskbar_tray_inner(uptime_secs, used_kb);
        let tray_w = 172usize.min(self.width / 2);
        self.present_rect(self.width.saturating_sub(tray_w), self.bar_y, tray_w, self.bar_h);

        if self.has_maximized_window() {
            return;
        }
        let cr = self.clock_rect();
        if self.sidebar_w > 0 && !self.is_rect_covered_by_window(cr) {
            self.draw_analog_clock_gadget(uptime_secs);
            self.present_rect(cr.x, cr.y, cr.w, cr.h);
        }
        let pr = self.perf_rect();
        if self.sidebar_w > 0 && !self.is_rect_covered_by_window(pr) {
            self.draw_perf_gadget();
            self.present_rect(pr.x, pr.y, pr.w + 4, pr.h + 4);
        }
    }

    pub fn redraw_all(&mut self, sh: &Shell) {
        if self.screensaver_active {
            self.draw_screensaver();
            self.present_rect(0, 0, self.width, self.height);
            return;
        }
        if self.screen_mode == ScreenMode::Oobe {
            self.draw_oobe_screen();
            self.present_rect(0, 0, self.width, self.height);
            return;
        }
        if self.screen_mode == ScreenMode::LockScreen {
            self.draw_lock_screen();
            self.present_rect(0, 0, self.width, self.height);
            return;
        }
        self.restore_wallpaper_rect(0, 0, self.width, self.bar_y);
        self.draw_desktop_icons();
        if !self.has_maximized_window() {
            self.draw_sidebar_full();
        }
        let order = self.z_order.clone();
        for id in order {
            if self.win_workspace[id.index()] == self.active_workspace {
                self.draw_window(id, sh);
            }
        }
        self.draw_snap_preview();
        self.draw_taskbar_full();
        self.draw_aero_peek();
        if self.menu_open { self.draw_start_menu_inner(); }
        self.draw_tray_popup();
        self.draw_toast();
        self.draw_context_menu();
        self.draw_alt_tab_overlay();
        self.draw_flip3d_overlay();
        self.draw_dialog_box();
        self.draw_files_overlay();
        self.draw_snip();
        self.present_rect(0, 0, self.width, self.height);
    }

    pub fn tick_animations(&mut self, sh: &Shell) -> bool {
        let mut any = false;
        for v in self.win_anim.iter_mut() {
            if *v < 255 {
                *v = v.saturating_add(44);
                any = true;
            }
        }
        if any {
            self.redraw_all(sh);
        }
        any
    }

    pub(super) fn save_theme_to_disk(&self) {
        self.save_theme_config(self.active_wallpaper, None, self.glass_tint);
    }

    fn save_theme_config(&self,preset_idx: usize, custom_name: Option<&str>, glass_tint: usize) {
        if !fat32::is_mounted() { return; }
        let Ok(dir)=self.profile_dir() else{return;};
        let custom_name=custom_name.or(self.custom_wallpaper.as_deref()).filter(|_|preset_idx==99);
        let cfg = if let Some(name) = custom_name {
            format!("[AERO]\nTEMA=WINDOWS_VISTA\nWALLPAPER={}\nGLASS={}\nCUSTOM_WP={}\n", preset_idx, glass_tint, name)
        } else {
            format!("[AERO]\nTEMA=WINDOWS_VISTA\nWALLPAPER={}\nGLASS={}\n", preset_idx, glass_tint)
        };
        let cfg=format!("{}DARK={}\nVOLUME={}\n",cfg,self.dark_theme as u8,crate::drivers::audio::volume());
        let _ = fat32::save_file_exact(dir, "CONFIG.INI", cfg.as_bytes());
    }

    fn apply_wallpaper_preset_buf(&mut self, idx: usize) {
        self.active_wallpaper = idx;
        let (w, h) = (self.width, self.height);
        if idx == 0 {
            let _ = qoi::decode_wallpaper_direct(theme::WALLPAPER_QOI, self.bg_buf, w, h);
        } else {
            for y in 0..h {
                let ty = (y * 255 / h.max(1)) as u32;
                let row = y * w;
                for x in 0..w {
                    let tx = (x * 255 / w.max(1)) as u32;
                    let mix = (tx + ty) / 2;
                    let (r, g, b) = match idx {
                        1 => gfx::lerp_rgb((58, 16, 108), (224, 92, 178), mix),
                        2 => gfx::lerp_rgb((6, 42, 92), (24, 146, 206), mix),
                        3 => gfx::lerp_rgb((8, 68, 56), (138, 198, 54), mix),
                        4 => (22, 76, 138),
                        5 => (11, 88, 92),
                        6 => (72, 24, 118),
                        _ => (28, 34, 43),
                    };
                    self.bg_buf[row + x] = pack_rgb24(r, g, b);
                }
            }
        }
    }

    fn load_saved_theme_from_disk(&mut self) {
        if !fat32::is_mounted() { return; }
        let root = fat32::root_cluster();
        let Some(ydir) = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir) else { return; };
        self.custom_wallpaper=None;self.dark_theme=false;self.glass_tint=0;crate::drivers::audio::set_volume(80);self.apply_wallpaper_preset_buf(0);
        let cfg=self.profile_dir().ok().and_then(|d|fat32::find_entry(d,"CONFIG.INI")).or_else(||if self.user_name.eq_ignore_ascii_case("Convidado"){None}else{fat32::find_entry(ydir.first_cluster,"CONFIG.INI")});
        let Some(cfg_entry)=cfg else{return;};
        let Ok(bytes) = fat32::read_file(&cfg_entry, 2048) else { return; };
        let Ok(txt) = core::str::from_utf8(&bytes) else { return; };
        let mut preset: Option<usize> = None;
        let mut custom_name: Option<&str> = None;
        for line in txt.lines() {
            let l = line.trim();
            if let Some(v)=l.strip_prefix("DARK="){self.dark_theme=v=="1";}
            if let Some(n)=l.strip_prefix("VOLUME=").and_then(|v|v.parse::<u8>().ok()){crate::drivers::audio::set_volume(n.min(100));}
            if let Some(val) = l.strip_prefix("WALLPAPER=") {
                if let Ok(n) = val.trim().parse::<usize>() {
                    preset = Some(n);
                }
            } else if let Some(val) = l.strip_prefix("GLASS=") {
                if let Ok(n) = val.trim().parse::<usize>() {
                    self.glass_tint = n % extras::GLASS_PALETTES.len();
                }
            } else if let Some(val) = l.strip_prefix("CUSTOM_WP=") {
                let v = val.trim();
                if !v.is_empty() { custom_name = Some(v); }
            }
        }
        if let Some(cname) = custom_name {
            let img_entry = fat32::find_entry(ydir.first_cluster, cname)
                .or_else(|| fat32::find_entry(root, cname));
            if let Some(e) = img_entry {
                if let Ok(ibytes) = fat32::read_file(&e, 2 * 1024 * 1024) {
                    if let Some(img) = qoi::decode_image_auto(&ibytes) {
                        qoi::fill_bg_from_image(self.bg_buf, self.width, self.height, &img);
                        self.custom_wallpaper=Some(cname.into());self.active_wallpaper = 99;
                        return;
                    }
                }
            }
        }
        if let Some(p) = preset {
            if p > 0 {
                self.apply_wallpaper_preset_buf(p);
            }
        }
    }

    pub fn apply_wallpaper_preset(&mut self, idx: usize, sh: &Shell) {
        self.apply_wallpaper_preset_buf(idx);
        self.save_theme_config(idx, None, self.glass_tint);
        self.show_toast("Papel de Parede", "Papel de parede salvo no perfil");
        self.redraw_all(sh);
    }

    pub fn save_screenshot_bmp(&mut self, sh: &Shell) {
        if !fat32::is_mounted() { return; }
        let bmp = qoi::encode_bmp_24(self.back_buf, self.width, self.height);
        let root = fat32::root_cluster();
        let dir = match fat32::find_entry(root, "YASMIN") {
            Some(d) if d.is_dir => d.first_cluster,
            _ => {
                let _ = fat32::create_dir(root, "YASMIN");
                fat32::find_entry(root, "YASMIN").map(|d| d.first_cluster).unwrap_or(root)
            }
        };
        let saved = fat32::save_file_exact(dir, "PRINT.BMP", &bmp);
        self.dialog = Some(WinMessageBox {
            title: String::from("Captura de Tela - Yasmin OS"),
            text: match saved {
                Ok(n) => format!("Captura salva em C:\\YASMIN\\{} ({} KB)!\nAbra na Galeria de Fotos pelo Explorador.", n, bmp.len() / 1024),
                Err(e) => format!("Erro ao salvar captura: {}", e),
            },
            flags: 0,
        });
        self.redraw_all(sh);
    }

    pub fn play_audio_file(&mut self, name: &str, bytes: &[u8], sh: &Shell) {
        match crate::drivers::audio::play_wav(bytes) {
            Ok(info) => {
                let bars = crate::drivers::audio::wav_waveform(bytes, &info);
                let mut wave_str = String::new();
                for &b in bars.iter().take(24) {
                    wave_str.push(if b > 65 { '#' } else if b > 35 { '=' } else { '-' });
                }
                self.dialog = Some(WinMessageBox {
                    title: format!("Yasmin Media Player - {}", name),
                    text: format!(
                        "Reproduzindo em {}\n{} Hz • {} ch • {}-bit • {} ms\nOnda: [{}]",
                        crate::drivers::audio::device_name(),
                        info.sample_rate,
                        info.channels,
                        info.bits_per_sample,
                        info.duration_ms,
                        wave_str
                    ),
                    flags: 0,
                });
            }
            Err(e) => {
                self.dialog = Some(WinMessageBox {
                    title: format!("Yasmin Media Player - {}", name),
                    text: format!("Não foi possível tocar '{}': {}", name, e),
                    flags: 0,
                });
            }
        }
        self.redraw_all(sh);
    }

    pub fn handle_scroll(&mut self, delta: i8, sh: &Shell) {
        if self.picker_scroll(delta,sh){return;}
        if self.screen_mode != ScreenMode::Desktop || delta == 0 { return; }
        if self.top_visible_window() == Some(WindowId::Explorer) {
            if delta > 0 {
                if self.explorer.scroll_offset + 1 < self.explorer.entries.len() {
                    self.explorer.scroll_offset += 1;
                    self.redraw_all(sh);
                }
            } else if self.explorer.scroll_offset > 0 {
                self.explorer.scroll_offset -= 1;
                self.redraw_all(sh);
            }
        }
    }

    pub fn handle_clipboard_copy(&mut self, sh: &Shell) {
        if self.is_notepad_active() {
            super::clipboard::set_text(&self.notepad.lines.join("\n"));
        } else if self.is_console_active() {
            super::clipboard::set_text(sh.input_str());
        } else if self.is_code_editor_active() { super::clipboard::set_text(&self.code_text);
        } else if let Some(slot)=self.active_app_slot() {
            if let Some(pid)=app_host::push_event(slot,AppEvent::KeyChar(3)) {crate::sched::wake_pid(pid);}
        }
    }

    pub fn handle_clipboard_paste(&mut self, sh: &mut Shell) {
        if self.is_code_editor_active() {
            self.handle_code_editor_key(KeyEvent::Char('\x16'), sh);
            return;
        }
        if let Some(slot) = self.active_app_slot() {
            if let Some(pid) = app_host::push_event(slot, AppEvent::KeyChar(22)) {
                crate::sched::wake_pid(pid);
            }
            return;
        }
        let clip = super::clipboard::get_text();
        if clip.is_empty() { return; }
        if self.is_notepad_active() {
            for c in clip.chars() {
                if c == '\n' {
                    let _ = self.handle_notepad_key(KeyEvent::Enter);
                } else if !c.is_control() {
                    let _ = self.handle_notepad_key(KeyEvent::Char(c));
                }
            }
            self.redraw_notepad_only();
        } else if self.is_console_active() {
            for c in clip.chars() {
                if !c.is_control() {
                    let _ = sh.handle_key(KeyEvent::Char(c));
                }
            }
            self.redraw_console_only(sh);
        }
    }

    pub fn open_photo_viewer(&mut self, name: &str, bytes: &[u8], sh: &Shell) {
        self.photo_name = String::from(name);
        self.photo_img = qoi::decode_image_auto(bytes);
        self.open_or_focus(WindowId::PhotoViewer, sh);
    }

    pub(super) fn draw_photo_viewer_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.draw_vista_command_bar(bx, by, bw, "Galeria de Fotos do Yasmin OS   •   Visualizador BMP / QOI / PPM");
        let cy = by + 30;
        let view_h = bh.saturating_sub(72);
        self.fill_rect(bx + 12, cy + 8, bw.saturating_sub(24), view_h, (24, 34, 44));
        if let Some(ref img) = self.photo_img {
            qoi::blit_fit(self.back_buf, self.width, self.height, img, bx + 16, cy + 12, bw.saturating_sub(32), view_h.saturating_sub(8));
            let info = format!("{}  ({}x{} px)", self.photo_name, img.width, img.height);
            self.draw_text_aa(bx + 16, cy + view_h + 14, &info, 12, (32, 58, 84), bw.saturating_sub(240));
        } else {
            self.draw_text_bold(bx + 32, cy + 40, "Formato de imagem não suportado ou corrompido.", 13, (255, 190, 180), bw.saturating_sub(64));
        }
        let btn_w = 196usize;
        let btn_x = bx + bw.saturating_sub(btn_w + 16);
        let btn_y = cy + view_h + 10;
        // Botoes de Filtros Rapidos na Galeria de Fotos (P&B, Sepia, Inverter)
        let f_btns = ["P&B", "Sépia", "Inverter"];
        for (fi, fb) in f_btns.iter().enumerate() {
            let fx = bx + 16 + fi * 68;
            self.fill_vgrad(fx, btn_y, 62, 24, (74, 142, 206), (36, 92, 152));
            self.draw_text_shadow(fx + 10, btn_y + 5, fb, 10, (255, 255, 255), 54);
        }
        self.fill_rect(btn_x, btn_y, btn_w, 26, (44, 114, 178));
        self.fill_vgrad(btn_x + 1, btn_y + 1, btn_w - 2, 24, (112, 188, 248), (42, 126, 204));
        self.draw_text_shadow_bold(btn_x + 14, btn_y + 6, "Definir como Papel de Parede", 11, (255, 255, 255), btn_w - 20);
    }

    pub(super) fn draw_personalize_content(&mut self, bx: usize, by: usize, bw: usize, _bh: usize) {
        self.draw_vista_command_bar(bx, by, bw, "Personalização   •   Plano de Fundo e Cores do Windows Vista");
        let cy = by + 34;
        self.draw_text_bold(bx + 18, cy + 6, "Escolha um Plano de Fundo da Área de Trabalho ou Cor Sólida:", 13, (22, 72, 122), bw.saturating_sub(36));

        let presets: [(&str, (u8, u8, u8), (u8, u8, u8)); 8] = [
            ("Yasmin OS (Padrão)", (46, 22, 74), (218, 96, 172)),
            ("Yasmin Roxo/Rosa", (68, 22, 124), (226, 98, 184)),
            ("Oceano Profundo", (8, 46, 98), (28, 152, 212)),
            ("Esmeralda 6801", (10, 74, 62), (144, 204, 58)),
            ("Azul Vista (Cor)", (22, 76, 138), (22, 76, 138)),
            ("Verde Petróleo", (11, 88, 92), (11, 88, 92)),
            ("Roxo Real (Cor)", (72, 24, 118), (72, 24, 118)),
            ("Grafite Escuro", (28, 34, 43), (28, 34, 43)),
        ];

        let cols = 4usize;
        let card_w = (bw.saturating_sub(60)) / cols;
        let card_h = 104usize;
        for (i, (label, c1, c2)) in presets.iter().enumerate() {
            let r_idx = i / cols;
            let c_idx = i % cols;
            let px = bx + 18 + c_idx * (card_w + 8);
            let py = cy + 36 + r_idx * (card_h + 14);
            let selected = self.active_wallpaper == i;
            self.fill_rect(px, py, card_w, card_h, if selected { (34, 132, 218) } else { (194, 212, 228) });
            self.fill_rect(px + 2, py + 2, card_w - 4, card_h - 4, if selected { (226, 244, 255) } else { (252, 254, 255) });
            self.fill_vgrad(px + 6, py + 6, card_w - 12, 66, *c1, *c2);
            let tw = self.font.measure_width(label, 11);
            self.draw_text_bold(px + card_w.saturating_sub(tw) / 2, py + 79, label, 11, (20, 48, 76), card_w - 8);
        }

        let foot_y = cy + 36 + 2 * (card_h + 14) + 2;
        self.draw_text_bold(bx + 18, foot_y, "Vidro Aero:", 11, (22, 72, 122), 90);
        for (gi, (gname, gc, _)) in extras::GLASS_PALETTES.iter().enumerate() {
            let gx = bx + 98 + gi * 68;
            let sel = self.glass_tint == gi;
            self.fill_rect(gx, foot_y - 3, 64, 22, if sel { (20, 96, 184) } else { (176, 196, 214) });
            self.fill_rect(gx + 2, foot_y - 1, 60, 18, *gc);
            self.draw_text_shadow(gx + 4, foot_y + 1, gname, 10, (255, 255, 255), 56);
        }
        // Botao Modo Escuro Obsidian Dark
        let dx_btn = bx + bw.saturating_sub(106);
        self.fill_rect(dx_btn, foot_y - 3, 92, 22, if self.dark_theme { (32, 148, 86) } else { (34, 48, 66) });
        self.draw_text_shadow(dx_btn + 8, foot_y + 1, if self.dark_theme { "Obsidian: ON" } else { "Obsidian Dark" }, 10, (255, 255, 255), 82);
    }

    pub fn open_or_focus(&mut self, id: WindowId, sh: &Shell) {
        let idx = id.index();
        let was_hidden = self.minimized[idx] || !self.z_order.contains(&id);
        self.minimized[idx] = false;
        self.win_workspace[idx] = self.active_workspace;
        if was_hidden {
            self.win_anim[idx] = 124;
        }
        if id != WindowId::Notepad { self.notepad.open_menu = None; }
        self.z_order.retain(|&w| w != id);
        self.z_order.push(id);
        if id == WindowId::CodeEditor && !self.draft_checked {
            self.draft_checked = true;
            if self.offer_draft(sh) {
                return;
            }
        }
        self.redraw_all(sh);
    }

    pub fn close_window(&mut self, id: WindowId, sh: &Shell) {
        self.minimized[id.index()] = false;
        self.maximized[id.index()] = false;
        if id == WindowId::Notepad { self.notepad.open_menu = None; }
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
            self.rects[idx] = WindowRect { x: 0, y: 0, w: self.width, h: self.bar_y };
            self.maximized[idx] = true;
        }
        self.redraw_all(sh);
    }

    pub fn move_window(&mut self, id: WindowId, new_x: usize, new_y: usize, sh: &Shell) {
        let idx = id.index();
        if self.maximized[idx] { return; }
        let old = self.rects[idx];
        let cx = new_x.min(self.width.saturating_sub(old.w));
        let cy = new_y.min(self.bar_y.saturating_sub(old.h));
        if cx == old.x && cy == old.y { return; }

        self.rects[idx].x = cx;
        self.rects[idx].y = cy;

        let ux0 = old.x.min(cx).saturating_sub(14);
        let uy0 = old.y.min(cy).saturating_sub(10);
        let ux1 = (old.x + old.w + 16).max(cx + old.w + 16).min(self.width);
        let uy1 = (old.y + old.h + 18).max(cy + old.h + 18).min(self.bar_y);

        self.restore_wallpaper_rect(ux0, uy0, ux1.saturating_sub(ux0), uy1.saturating_sub(uy0));
        if ux0 < 108 { self.draw_desktop_icons(); }
        if !self.has_maximized_window() && self.sidebar_w > 0 && ux1 >= self.width.saturating_sub(self.sidebar_w) { self.draw_sidebar_full(); }
        let order = self.z_order.clone();
        for wid in order {
            if !self.minimized[wid.index()] {
                let wr = self.rects[wid.index()];
                if wid == id || rects_overlap(ux0, uy0, ux1 - ux0, uy1 - uy0, wr.x.saturating_sub(12), wr.y.saturating_sub(6), wr.w + 26, wr.h + 24) {
                    self.draw_window(wid, sh);
                }
            }
        }
        if self.menu_open { self.draw_start_menu_inner(); }
        self.draw_context_menu();
        self.draw_alt_tab_overlay();
        self.draw_snap_preview();
        self.present_rect(ux0, uy0, ux1.saturating_sub(ux0), uy1.saturating_sub(uy0));
    }

    pub fn resize_window(
        &mut self,
        id: WindowId,
        edge: ResizeEdge,
        mx: usize,
        my: usize,
        start_mx: usize,
        start_my: usize,
        orig: WindowRect,
        sh: &Shell,
    ) {
        let idx = id.index();
        if self.maximized[idx] { return; }
        let old = self.rects[idx];
        let min_w = 260usize;
        let min_h = 190usize;
        let dx = mx as isize - start_mx as isize;
        let dy = my as isize - start_my as isize;

        let mut nx = orig.x as isize;
        let ny = orig.y as isize;
        let mut nw = orig.w as isize;
        let mut nh = orig.h as isize;

        match edge {
            ResizeEdge::Right => {
                nw = (orig.w as isize + dx).max(min_w as isize);
            }
            ResizeEdge::Bottom => {
                nh = (orig.h as isize + dy).max(min_h as isize);
            }
            ResizeEdge::BottomRight => {
                nw = (orig.w as isize + dx).max(min_w as isize);
                nh = (orig.h as isize + dy).max(min_h as isize);
            }
            ResizeEdge::Left => {
                let max_dx = orig.w as isize - min_w as isize;
                let clamped_dx = dx.min(max_dx).max(-(orig.x as isize));
                nx = orig.x as isize + clamped_dx;
                nw = orig.w as isize - clamped_dx;
            }
            ResizeEdge::BottomLeft => {
                let max_dx = orig.w as isize - min_w as isize;
                let clamped_dx = dx.min(max_dx).max(-(orig.x as isize));
                nx = orig.x as isize + clamped_dx;
                nw = orig.w as isize - clamped_dx;
                nh = (orig.h as isize + dy).max(min_h as isize);
            }
        }

        let fx = (nx.max(0) as usize).min(self.width.saturating_sub(min_w));
        let fy = (ny.max(0) as usize).min(self.bar_y.saturating_sub(min_h));
        let fw = (nw as usize).clamp(min_w, self.width.saturating_sub(fx));
        let fh = (nh as usize).clamp(min_h, self.bar_y.saturating_sub(fy));

        if fx == old.x && fy == old.y && fw == old.w && fh == old.h {
            return;
        }
        self.rects[idx] = WindowRect { x: fx, y: fy, w: fw, h: fh };

        let ux0 = old.x.min(fx).saturating_sub(14);
        let uy0 = old.y.min(fy).saturating_sub(10);
        let ux1 = (old.x + old.w + 16).max(fx + fw + 16).min(self.width);
        let uy1 = (old.y + old.h + 18).max(fy + fh + 18).min(self.bar_y);

        self.restore_wallpaper_rect(ux0, uy0, ux1.saturating_sub(ux0), uy1.saturating_sub(uy0));
        if ux0 < 108 { self.draw_desktop_icons(); }
        if !self.has_maximized_window() && self.sidebar_w > 0 && ux1 >= self.width.saturating_sub(self.sidebar_w) { self.draw_sidebar_full(); }
        let order = self.z_order.clone();
        for wid in order {
            if !self.minimized[wid.index()] {
                let wr = self.rects[wid.index()];
                if wid == id || rects_overlap(ux0, uy0, ux1 - ux0, uy1 - uy0, wr.x.saturating_sub(12), wr.y.saturating_sub(6), wr.w + 26, wr.h + 24) {
                    self.draw_window(wid, sh);
                }
            }
        }
        self.present_rect(ux0, uy0, ux1.saturating_sub(ux0), uy1.saturating_sub(uy0));
    }

    fn detect_resize_edge(r: WindowRect, mx: usize, my: usize) -> Option<ResizeEdge> {
        let grip = 8usize;
        let on_left = mx >= r.x && mx < r.x + grip;
        let on_right = mx >= r.x + r.w.saturating_sub(grip) && mx < r.x + r.w;
        let on_bot = my >= r.y + r.h.saturating_sub(grip) && my < r.y + r.h;
        match (on_left, on_right, on_bot) {
            (false, true, true) => Some(ResizeEdge::BottomRight),
            (true, false, true) => Some(ResizeEdge::BottomLeft),
            (false, true, false) if my >= r.y + 24 => Some(ResizeEdge::Right),
            (true, false, false) if my >= r.y + 24 => Some(ResizeEdge::Left),
            (false, false, true) => Some(ResizeEdge::Bottom),
            _ => None,
        }
    }

    pub fn handle_hover(&mut self, mx: usize, my: usize) {
        if self.screen_mode != ScreenMode::Desktop { return; }
        if let Some(ref mut cm) = self.context_menu {
            let hover = if mx >= cm.x && mx < cm.x + cm.w && my >= cm.y + 5 && my < cm.y + cm.h.saturating_sub(5) {
                let idx = (my - (cm.y + 5)) / 26;
                if idx < cm.items.len() { Some(idx) } else { None }
            } else {
                None
            };
            if hover != cm.hover {
                cm.hover = hover;
                let (cx, cy, cw, ch) = (cm.x, cm.y, cm.w, cm.h);
                self.draw_context_menu();
                self.present_rect(cx, cy, cw + 10, ch + 10);
            }
            return;
        }
        if self.menu_open {
            let hover = self.hit_start_menu(mx, my);
            if hover != self.menu_hover {
                self.menu_hover = hover;
                self.draw_start_menu_inner();
                let my0 = self.menu_y.saturating_sub(28);
                self.present_rect(self.menu_x, my0, self.menu_w + 14, self.menu_h + 36);
            }
            return;
        }
        if self.dialog.is_some() { return; }

        // Hover Aero Peek na barra de tarefas
        let mut new_tb_hover = None;
        if my >= self.bar_y {
            for i in 0..self.z_order.len() {
                if self.taskbar_button_rect(i).contains(mx, my) {
                    new_tb_hover = Some(i);
                    break;
                }
            }
        }
        if new_tb_hover != self.taskbar_hover {
            self.taskbar_hover = new_tb_hover;
            let py = self.bar_y.saturating_sub(132);
            self.restore_wallpaper_rect(0, py, self.width, 132);
            self.draw_desktop_icons();
            if !self.has_maximized_window() { self.draw_sidebar_full(); }
            self.draw_aero_peek();
            self.present_rect(0, py, self.width, 132);
        }

        // Hover azul-vidro estilo Vista nos icones da Area de Trabalho (so quando nao coberto por janela!)
        let mut new_icon = None;
        if my < self.bar_y {
            let covered = self.z_order.iter().any(|&id| !self.minimized[id.index()] && self.rects[id.index()].contains(mx, my));
            if !covered {
                for i in 0..DESKTOP_ICONS.len() {
                    if self.icon_rect(i).contains(mx, my) { new_icon = Some(i); break; }
                }
            }
        }
        if new_icon != self.hover_icon {
            self.hover_icon = new_icon;
            self.restore_wallpaper_rect(0, 0, self.width, self.bar_y);
            self.draw_desktop_icons();
            self.present_rect(0, 0, self.width, self.bar_y);
        }
    }

    pub fn handle_left_click(&mut self, mx: usize, my: usize, sh: &mut Shell) -> ClickAction {
        if self.screen_mode == ScreenMode::Oobe {
            self.handle_oobe_click(mx, my, sh);
            return ClickAction::None;
        }
        if self.screen_mode == ScreenMode::LockScreen {
            self.handle_lock_click(mx, my, sh);
            return ClickAction::None;
        }
        if self.dialog.is_some() {
            if self.handle_dialog_click(mx, my) { self.redraw_all(sh); }
            return ClickAction::None;
        }

        if self.files_click(mx,my,sh){return ClickAction::None;}
        if self.handle_flip3d_click(mx, my, sh) {
            return ClickAction::None;
        }
        if let Some(act) = self.handle_tray_popup_click(mx, my, sh) {
            return act;
        }

        if let Some(idx) = self.hit_context_menu(mx, my) {
            let action = self.context_menu.as_ref().map(|cm| cm.items[idx].action);
            self.context_menu = None;
            self.redraw_all(sh);
            if let Some(act) = action {
                return self.execute_context_action(act, sh);
            }
            return ClickAction::None;
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            self.redraw_all(sh);
        }

        // 1. Botao Iniciar (Orb roxo saltado)
        if mx <= 48 && my >= self.bar_y.saturating_sub(8) {
            self.menu_open = !self.menu_open;
            self.menu_hover = None;
            self.redraw_all(sh);
            return ClickAction::None;
        }

        // 2. Menu Iniciar 2 colunas
        if self.menu_open {
            if let Some((is_right, item)) = self.hit_start_menu(mx, my) {
                if !is_right && item == 90 {
                    self.all_programs_open = !self.all_programs_open;
                    self.menu_hover = None;
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
                self.menu_open = false;
                self.all_programs_open = false;
                self.menu_hover = None;
                if is_right {
                    match item {
                        0 => self.open_or_focus(WindowId::SysMonitor, sh),
                        1 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                        2 => self.open_or_focus(WindowId::Personalize, sh),
                        3 => self.open_or_focus(WindowId::ControlPanel, sh),
                        4 => self.step_flip3d(sh),
                        98 => self.lock_session(sh),
                        99 => return ClickAction::Shutdown,
                        _ => {}
                    }
                } else if item >= 70 {
                    let matches = self.search_start_matches();
                    if let Some((_, target)) = matches.get(item - 70) {
                        self.start_search.clear();
                        return self.launch_search_target(target, sh);
                    }
                } else if item >= 50 {
                    if let Some(app) = self.menu_apps().get(item - 50).cloned() {
                        if let Some(act) = self.try_launch_system_app(&app.exe_name) {
                            return act;
                        }
                    }
                } else {
                    match item {
                        0 => self.open_or_focus(WindowId::SysMonitor, sh),
                        1 => {
                            if let Some(act) = self.try_launch_system_app("BROWSER.ELF") {
                                return act;
                            }
                        }
                        2 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                        3 => {
                            if let Some(act) = self.try_launch_system_app("CALCWIN.EXE") {
                                return act;
                            }
                        }
                        4 => self.open_or_focus(WindowId::Console, sh),
                        _ => {}
                    }
                }
                return ClickAction::None;
            }
            self.menu_open = false;
            self.all_programs_open = false;
            self.menu_hover = None;
            self.redraw_all(sh);
        }

        // 3. Barra de Tarefas (Quick Launch + Bandeja Interativa + Botoes)
        if my >= self.bar_y {
            if self.handle_tray_icon_click(mx, sh) { return ClickAction::None; }
            if mx >= 50 && mx <= 74 { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); return ClickAction::None; }
            if mx >= 75 && mx <= 97 { self.open_or_focus(WindowId::Console, sh); return ClickAction::None; }
            if mx >= 98 && mx <= 120 {
                if let Some(act) = self.try_launch_system_app("BROWSER.ELF") { return act; }
                return ClickAction::None;
            }
            if mx >= 121 && mx <= 144 { self.step_flip3d(sh); return ClickAction::None; }
            // Seletor de Areas de Trabalho Virtuais [1][2][3][4] (antes da bandeja)
            let ws_x0 = self.width.saturating_sub(212 + 88);
            if mx >= ws_x0 && mx < ws_x0 + 84 {
                let ws = ((mx - ws_x0) / 21).min(3) as u8;
                self.active_workspace = ws;
                self.show_toast("Área de Trabalho", &format!("Desktop Virtual {} ativo", ws + 1));
                self.redraw_all(sh);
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

        // 4. Janelas abertas (Z-order frente -> tras)
        let rev_order: Vec<WindowId> = self.z_order.iter().rev().copied().collect();
        for id in rev_order {
            if self.minimized[id.index()] { continue; }
            let r = self.rects[id.index()];
            if !r.contains(mx, my) { continue; }
            if self.top_visible_window() != Some(id) { self.open_or_focus(id, sh); }

            let border = 8usize;
            let top_h = Self::window_top_chrome_h(id);
            let close_x = r.x + r.w - border - 43;
            let max_x = close_x - 27;
            let min_x = max_x - 27;

            if matches!(id,WindowId::Explorer|WindowId::Console) && my>=r.y+2 && my<r.y+24 && mx>=min_x-132 && mx<min_x {
                let key=match (mx-(min_x-132))/44{0=>KeyEvent::NewTab,1=>KeyEvent::NextTab,_=>KeyEvent::CloseTab};
                self.files_key(key,sh);return ClickAction::None;
            }
            if my >= r.y + 1 && my < r.y + 22 {
                if mx >= close_x && mx < close_x + 43 {
                    if let WindowId::App(slot) = id {
                        match app_host::request_close_slot(slot) {
                            Some(Ok(pid)) => crate::sched::wake_pid(pid),
                            Some(Err(pid)) => { let _ = crate::sched::kill_pid(pid); }
                            None => self.close_window(id, sh),
                        }
                    } else {
                        self.close_window(id, sh);
                    }
                    return ClickAction::None;
                }
                if mx >= max_x && mx < max_x + 27 { self.toggle_maximize(id, sh); return ClickAction::None; }
                if mx >= min_x && mx < min_x + 27 { self.minimized[id.index()] = true; self.redraw_all(sh); return ClickAction::None; }
            }

            // Botao circular Voltar (<) na barra de vidro estendida do Explorer!
            if id == WindowId::Explorer && my >= r.y + 31 && my < r.y + 62 && mx >= r.x + 8 && mx <= r.x + 36 {
                self.explorer.go_up();
                self.redraw_all(sh);
                return ClickAction::None;
            }

            if my < r.y + 31 {
                return ClickAction::StartDrag(id, mx - r.x, my - r.y);
            }

            if !self.maximized[id.index()] {
                if let Some(edge) = Self::detect_resize_edge(r, mx, my) {
                    return ClickAction::StartResize(id, edge, mx, my, r);
                }
            }

            // Cliques dentro da area cliente de qualquer janela grafica Ring 3 (.ELF ou .EXE)!
            if let WindowId::App(slot) = id {
                if let Some((cx, cy)) = self.app_client_hit(slot, mx, my) {
                    if let Some(pid) = app_host::push_event(slot, AppEvent::MouseDown { x: cx, y: cy }) {
                        crate::sched::wake_pid(pid);
                    }
                }
                return ClickAction::None;
            }

            // Bloco de Notas (5 abas + salvar FAT32)
            if id == WindowId::Notepad {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if let Some(tab) = self.notepad.open_menu {
                    let items = NotepadState::menu_items(tab);
                    let (dx, dy) = (bx + NOTEPAD_TABS[tab].1, bby + 25);
                    let dw = 204usize.min(bw.saturating_sub(NOTEPAD_TABS[tab].1 + 4));
                    let dh = items.len() * 26 + 8;
                    if mx >= dx && mx < dx + dw && my >= dy && my < dy + dh {
                        let idx = (my.saturating_sub(dy + 4)) / 26;
                        self.notepad.open_menu = None;
                        match (tab, idx) {
                            (0, 0) => { self.notepad.filename = String::from("NOTA.TXT"); self.notepad.lines = vec![String::new()]; self.notepad.status_msg = String::from("Novo arquivo pronto"); }
                            (0, 1) => self.open_picker(WindowId::Notepad,false,sh),
                            (0, 2) => self.open_picker(WindowId::Notepad,true,sh),
                            (0, 3) => self.notepad.open_from_root("NOTA.TXT"),
                            (0, 4) => { self.close_window(WindowId::Notepad, sh); return ClickAction::None; }
                            (1, 0) => {
                                let dt = rtc::read_datetime();
                                if self.notepad.lines.is_empty() { self.notepad.lines.push(String::new()); }
                                let _ = write!(self.notepad.lines.last_mut().unwrap(), "{:02}/{:02}/{} {:02}:{:02}", dt.day, dt.month, dt.year, dt.hour, dt.minute);
                            }
                            (1, 1) => self.notepad.lines.push(String::from("-- Yasmin OS v0.9.5 (Rust AMD64)")),
                            (1, 2) => self.notepad.lines.push(String::new()),
                            (1, 3) => { self.notepad.lines = vec![String::new()]; self.notepad.status_msg = String::from("Texto limpo"); }
                            (2, 0) => self.notepad.font_size = 13,
                            (2, 1) => self.notepad.font_size = 15,
                            (2, 2) => self.notepad.font_size = 19,
                            (3, 0) => self.notepad.dark_mode = !self.notepad.dark_mode,
                            (3, 1) => self.notepad.show_statusbar = !self.notepad.show_statusbar,
                            (4, 0) => self.notepad.lines.push(String::from("Bloco de Notas Vista Aero - Yasmin OS (GPLv3)")),
                            _ => {}
                        }
                        self.redraw_all(sh);
                        return ClickAction::None;
                    }
                }
                if my >= bby && my < bby + 25 {
                    for (i, &(_, tx, tw)) in NOTEPAD_TABS.iter().enumerate() {
                        if mx >= bx + tx && mx < bx + tx + tw {
                            self.notepad.open_menu = if self.notepad.open_menu == Some(i) { None } else { Some(i) };
                            self.redraw_all(sh);
                            return ClickAction::None;
                        }
                    }
                }
                if self.notepad.open_menu.is_some() { self.notepad.open_menu = None; self.redraw_all(sh); }
            }

            // Explorador C:\ (Barra Azul Superior + Links Favoritos + Lista de arquivos/apps)
            if id == WindowId::Explorer {
                let (bx, bby, bw, bh) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2), r.h.saturating_sub(top_h + border));
                let content_y = bby + 29;
                let nav_w = 142usize.min(bw / 3);

                // 1. Cliques nos botoes da Barra Azul Superior!
                if my >= bby && my < content_y {
                    let cmd_btns = ["+ Nova Pasta", "Atualizar", "Lixeira", "Pendrive (D:)", "Verificar Disco"];
                    let mut cx = bx + 10;
                    for (bi, b) in cmd_btns.iter().enumerate() {
                        let bw_b = self.font.measure_width(b, 11) + 18;
                        if mx >= cx && mx < cx + bw_b {
                            match bi {
                                0 if self.explorer.cwd_path.starts_with("D:")=>self.show_toast("D:","Volume sem acesso a arquivos"),
                                0 => {
                                    let fname = format!("PASTA{}", (crate::arch::idt::ticks() % 90) + 10);
                                    let _ = fat32::create_dir(self.explorer.cwd_cluster, &fname);
                                    self.explorer.refresh();
                                    self.show_toast("Explorador", &format!("Nova pasta '{}' criada!", fname));
                                }
                                1 => {
                                    self.explorer.refresh();
                                    self.show_toast("Explorador", "Lista de arquivos atualizada.");
                                }
                                2 => {
                                    self.explorer.open_recycle_bin();
                                }
                                3 => {
                                    let dinfo = crate::fs::extra_fs::drive_d_summary();
                                    self.dialog = Some(WinMessageBox {
                                        title: String::from("Unidade Removível (D:\\) - Pendrive / Disco"),
                                        text: format!("{}\n\nConecte um pendrive USB xHCI ou disco secundário ext2/exFAT para navegar em D:\\.", dinfo),
                                        flags: 0,
                                    });
                                }
                                _ => {
                                    let vol = fat32::volume_label().unwrap_or_else(|| String::from("YASMIN_C"));
                                    let items = self.explorer.entries.len();
                                    self.dialog = Some(WinMessageBox {
                                        title: String::from("Verificador de Disco (CHKDSK) - Yasmin OS"),
                                        text: format!(
                                            "Volume: C:\\ ({}) — FAT32 GPT Saudável\nArquivos na pasta atual: {}\nUnidade D:\\: {}\nNenhum erro de cluster encontrado!",
                                            vol, items, crate::fs::extra_fs::drive_d_summary()
                                        ),
                                        flags: 0,
                                    });
                                }
                            }
                            self.redraw_all(sh);
                            return ClickAction::None;
                        }
                        cx += bw_b + 6;
                    }
                    return ClickAction::None;
                }

                // 2. Links Favoritos na coluna esquerda (incluindo Lixeira e Pendrive D:)
                if mx >= bx && mx < bx + nav_w && my >= content_y + 24 {
                    let fidx = (my.saturating_sub(content_y + 28)) / 26;
                    match fidx {
                        0 => { self.explorer.go_root(); self.redraw_all(sh); return ClickAction::None; }
                        1 => { self.explorer.open_root_subdir("LINUX"); self.redraw_all(sh); return ClickAction::None; }
                        2 => { self.explorer.open_root_subdir("WINDOWS"); self.redraw_all(sh); return ClickAction::None; }
                        3 => { self.explorer.open_root_subdir("YASMIN"); self.redraw_all(sh); return ClickAction::None; }
                        4 => { self.explorer.open_recycle_bin(); self.redraw_all(sh); return ClickAction::None; }
                        5 => {self.explorer.cwd_path=String::from("D:\\");self.explorer.refresh();self.redraw_all(sh);return ClickAction::None;}
                        _ => {}
                    }
                }

                // 3. Lista de arquivos/apps na coluna direita (incluindo .ZIP!)
                let (list_x, list_y) = (bx + nav_w + 8, content_y + 6);
                if mx >= list_x && my >= list_y && my < bby + bh.saturating_sub(28) {
                    let idx = ((my - list_y) / 28) + self.explorer.scroll_offset;
                    if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                        if entry.is_dir {
                            self.explorer.enter_dir(&entry);
                            self.redraw_all(sh);
                        } else if self.explorer.cwd_path.eq_ignore_ascii_case("C:\\RECYCLE") {
                            self.restore_trash(&entry.name,sh);
                        } else if entry.name.ends_with(".ZIP") || entry.name.ends_with(".zip") {
                            if let Ok(bytes) = fat32::read_file(&entry, 2 * 1024 * 1024) {
                                let mut names = Vec::new();
                                let mut extracted = 0usize;
                                let mut off = 0usize;
                                while off + 30 < bytes.len() && &bytes[off..off + 4] == b"PK\x03\x04" {
                                    let method = u16::from_le_bytes([bytes[off+8], bytes[off+9]]);
                                    let comp_sz = u32::from_le_bytes([bytes[off+18], bytes[off+19], bytes[off+20], bytes[off+21]]) as usize;
                                    let name_len = u16::from_le_bytes([bytes[off+26], bytes[off+27]]) as usize;
                                    let extra_len = u16::from_le_bytes([bytes[off+28], bytes[off+29]]) as usize;
                                    let nstart = off + 30;
                                    let dstart = nstart + name_len + extra_len;
                                    if nstart + name_len <= bytes.len() {
                                        if let Ok(n) = core::str::from_utf8(&bytes[nstart..nstart + name_len]) {
                                            names.push(String::from(n));
                                            if !n.ends_with('/') && dstart + comp_sz <= bytes.len() {
                                                let raw = &bytes[dstart..dstart + comp_sz];
                                                let dec = if method == 0 {
                                                    Some(raw.to_vec())
                                                } else if method == 8 {
                                                    miniz_oxide::inflate::decompress_to_vec(raw).ok()
                                                } else {
                                                    None
                                                };
                                                if let Some(out_b) = dec {
                                                    let short = n.rsplit('/').next().unwrap_or(n);
                                                    if fat32::save_file_exact(self.explorer.cwd_cluster, short, &out_b).is_ok() {
                                                        extracted += 1;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    let step = 30 + name_len + extra_len + comp_sz;
                                    if step == 0 { break; }
                                    off += step;
                                }
                                self.explorer.refresh();
                                self.dialog = Some(WinMessageBox {
                                    title: format!("Yasmin ZIP (WinRAR) - {}", entry.name),
                                    text: format!(
                                        "Extraído(s) {} de {} arquivo(s) para {}!\nConteúdo: {}",
                                        extracted, names.len(), self.explorer.cwd_path, names.join(", ")
                                    ),
                                    flags: 0,
                                });
                                self.redraw_all(sh);
                            }
                        } else {
                            let path=format!("{}/{}",self.explorer.cwd_path.trim_end_matches(['\\','/']),entry.name);
                            return self.open_document(&path,&entry,sh);
                        }
                    }
                }
            }

            // Cards clicaveis na Central de Boas-Vindas
            if id == WindowId::SysMonitor {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                let cy = bby + 1 + 122 + 14 + 26;
                let cw = (bw.saturating_sub(52)) / 3;
                if my >= cy && my < cy + 56 {
                    for i in 0..3 {
                        let cx = bx + 18 + i * (cw + 8);
                        if mx >= cx && mx < cx + cw {
                            match i {
                                0 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                                1 => {
                                    if let Some(act) = self.try_launch_system_app("BROWSER.ELF") {
                                        return act;
                                    }
                                }
                                _ => self.open_or_focus(WindowId::Personalize, sh),
                            }
                            return ClickAction::None;
                        }
                    }
                }
            }

            // Cliques no Painel de Controle e Yasmin Update
            if id == WindowId::ControlPanel {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                self.handle_control_panel_click(mx, my, bx, bby, bw, sh);
                return ClickAction::None;
            }
            if id == WindowId::Updater {
                let (bx, bby) = (r.x + border, r.y + top_h);
                self.handle_updater_click(mx, my, bx, bby, sh);
                return ClickAction::None;
            }
            if id == WindowId::Store {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if let Some(act) = self.handle_store_click(mx, my, bx, bby, bw, sh) {
                    return act;
                }
                return ClickAction::None;
            }
            if id == WindowId::Osk {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                self.handle_osk_click(mx, my, bx, bby, bw, sh);
                return ClickAction::None;
            }
            if id == WindowId::TaskManager {
                let (bx, bby) = (r.x + border, r.y + top_h);
                self.handle_taskmgr_click(mx, my, bx, bby, sh);
                return ClickAction::None;
            }
            if id == WindowId::MediaPlayer {
                let (bx, bby, bh) = (r.x + border, r.y + top_h, r.h.saturating_sub(top_h + border));
                self.handle_media_player_click(mx, my, bx, bby, bh, sh);
                return ClickAction::None;
            }
            if id == WindowId::CalcSheet {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                self.handle_calc_click(mx, my, bx, bby, bw, sh);
                return ClickAction::None;
            }
            if id == WindowId::DiskManager {
                let (bx, bby) = (r.x + border, r.y + top_h);
                self.handle_disk_manager_click(mx, my, bx, bby, sh);
                return ClickAction::None;
            }
            if id == WindowId::WordPad {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                self.handle_wordpad_click(mx, my, bx, bby, bw, sh);
                return ClickAction::None;
            }
            if id == WindowId::Assistant {
                let (bx, bby, bw, bh) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2), r.h.saturating_sub(top_h + border));
                if let Some(act) = self.handle_assistant_click(mx, my, bx, bby, bw, bh, sh) {
                    return act;
                }
                return ClickAction::None;
            }
            if id == WindowId::Firewall {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                self.handle_firewall_click(mx, my, bx, bby, sh);
                let _ = bw;
                return ClickAction::None;
            }
            if id == WindowId::CodeEditor {
                let (bx, bby) = (r.x + border, r.y + top_h);
                if mx >= bx && my >= bby {
                    return self.handle_code_editor_click(mx - bx, my - bby, sh);
                }
                return ClickAction::None;
            }
            if id == WindowId::ClockApp {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby {
                    return self.handle_clock_app_click(mx - bx, my - bby, bw, sh);
                }
                return ClickAction::None;
            }
            if id == WindowId::WeiBench {
                let (bx, bby) = (r.x + border, r.y + top_h);
                if mx >= bx && my >= bby {
                    return self.handle_wei_click(mx - bx, my - bby, sh);
                }
                return ClickAction::None;
            }
            if id == WindowId::RegEdit {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby {
                    return self.handle_regedit_click(mx - bx, my - bby, bw, sh);
                }
                return ClickAction::None;
            }
            if id == WindowId::MailApp {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby {
                    return self.handle_mail_click(mx - bx, my - bby, bw, sh);
                }
                return ClickAction::None;
            }
            if id == WindowId::VaultApp {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby {
                    return self.handle_vault_click(mx - bx, my - bby, bw, sh);
                }
                return ClickAction::None;
            }
            if id == WindowId::HexView {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby {
                    return self.handle_hexview_click(mx - bx, my - bby, bw, sh);
                }
                return ClickAction::None;
            }

            // Botao "Definir como Papel de Parede" na Galeria de Fotos
            if id == WindowId::PhotoViewer {
                let (bx, bby, bw, bh) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2), r.h.saturating_sub(top_h + border));
                let cy = bby + 30;
                let view_h = bh.saturating_sub(72);
                let btn_w = 196usize;
                let btn_x = bx + bw.saturating_sub(btn_w + 16);
                let btn_y = cy + view_h + 10;
                if my >= btn_y && my < btn_y + 26 {
                    for fi in 0..3u8 {
                        let fx = bx + 16 + (fi as usize) * 68;
                        if mx >= fx && mx < fx + 62 {
                            self.apply_photo_filter(fi, sh);
                            return ClickAction::None;
                        }
                    }
                }
                if mx >= btn_x && mx < btn_x + btn_w && my >= btn_y && my < btn_y + 26 {
                    if let Some(ref img) = self.photo_img {
                        qoi::fill_bg_from_image(self.bg_buf, self.width, self.height, img);
                        self.active_wallpaper = 99;
                        self.custom_wallpaper=Some(self.photo_name.clone());
                        self.save_theme_config(99, Some(&self.photo_name), self.glass_tint);
                        self.redraw_all(sh);
                    }
                    return ClickAction::None;
                }
            }

            // Miniaturas clicaveis na janela Personalizar (Wallpaper & Cores do Vidro Aero)
            if id == WindowId::Personalize {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                let cy = bby + 34;
                let card_w = (bw.saturating_sub(60)) / 4;
                let card_h = 104usize;
                for i in 0..8 {
                    let px = bx + 18 + (i % 4) * (card_w + 8);
                    let py = cy + 36 + (i / 4) * (card_h + 14);
                    if mx >= px && mx < px + card_w && my >= py && my < py + card_h {
                        self.apply_wallpaper_preset(i, sh);
                        return ClickAction::None;
                    }
                }
                let foot_y = cy + 36 + 2 * (card_h + 14) + 2;
                if my >= foot_y.saturating_sub(4) && my < foot_y + 22 {
                    let dx_btn = bx + bw.saturating_sub(106);
                    if mx >= dx_btn && mx < dx_btn + 92 {
                        self.dark_theme = !self.dark_theme;self.save_theme_to_disk();
                        self.notepad.dark_mode = self.dark_theme;
                        self.show_toast("Tema do Sistema", if self.dark_theme { "Modo Vista Obsidian Dark ativado!" } else { "Modo Vista Claro ativado!" });
                        self.redraw_all(sh);
                        return ClickAction::None;
                    }
                    for gi in 0..extras::GLASS_PALETTES.len() {
                        let gx = bx + 98 + gi * 68;
                        if mx >= gx && mx < gx + 64 {
                            self.set_glass_tint(gi);
                            self.redraw_all(sh);
                            return ClickAction::None;
                        }
                    }
                }
            }
            return ClickAction::None;
        }

        // 5. Icones da Area de Trabalho
        for i in 0..DESKTOP_ICONS.len() {
            if self.icon_rect(i).contains(mx, my) {
                match i {
                    0 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                    1 => self.open_or_focus(WindowId::SysMonitor, sh),
                    2 => {
                        if let Some(act) = self.try_launch_system_app("BROWSER.ELF") {
                            return act;
                        }
                    }
                    3 => {
                        if let Some(act) = self.try_launch_system_app("CALCWIN.EXE") {
                            return act;
                        }
                    }
                    4 => self.open_or_focus(WindowId::Console, sh),
                    5 => {
                        self.explorer.open_recycle_bin();
                        self.open_or_focus(WindowId::Explorer, sh);
                    }
                    _ => {}
                }
                return ClickAction::None;
            }
        }
        ClickAction::None
    }
}

pub(super) fn clock_vec(step60: usize) -> (i32, i32) {
    let s = step60 % 60;
    if s < 15 { (SIN15[s], -SIN15[15 - s]) }
    else if s < 30 { (SIN15[30 - s], SIN15[s - 15]) }
    else if s < 45 { (-SIN15[s - 30], SIN15[45 - s]) }
    else { (-SIN15[60 - s], -SIN15[s - 45]) }
}

#[inline]
fn rects_overlap(ax: usize, ay: usize, aw: usize, ah: usize, bx: usize, by: usize, bw: usize, bh: usize) -> bool {
    ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
}
