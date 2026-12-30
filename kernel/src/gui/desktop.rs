mod aero;
mod app_picker;
mod aurora;
mod hyper;
mod welcome;
mod app_window;
mod chrome;
mod glass;
mod flip;
mod sidebar;
mod boot;
mod network;
mod energy_audio;
mod dialog;
mod extras;
mod peek;
mod wallpapers;
mod visual;
mod explorer;
mod files;
mod overlay;
mod panels;
mod puter_pack;
mod puter_registry;
mod tray_messages;
mod session;
mod serenity_extra;
mod serenity_pack;
mod setup;
mod shell_ui;
mod start;
mod tablet;
mod v3;
mod performance;
mod v4;
mod v6;
mod v7;
mod v8;
mod v9;
mod cocada;
mod doce;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;
use limine::framebuffer::Framebuffer;

use self::overlay::{AltTabState, ContextMenuState};
pub use self::aurora::DesktopShell;
pub use self::panels::TrayPopup;
pub use self::session::{InstalledApp, ScreenMode, SnapZone};
use crate::drivers::{keyboard::KeyEvent, rtc};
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

// Icones da Area de Trabalho em ordem alfabetica (A-Z)
pub(super) const DESKTOP_ICONS: [&str; 13] = [
    "Boas-Vindas",
    "Calc Windows",
    "Computador",
    "Console",
    "GIMP",
    "LibreOffice",
    "Lixeira",
    "Mozilla Firefox",
    "Ollama",
    "qBittorrent",
    "Thunderbird",
    "VLC Media",
    "Yasmin Explorer",
];

const NOTEPAD_TABS: [(&str, usize, usize); 5] = [
    ("Arquivo", 4, 64),
    ("Editar", 68, 54),
    ("Formatar", 122, 72),
    ("Exibir", 194, 54),
    ("Ajuda", 248, 54),
];

pub const TOTAL_WINDOW_SLOTS: usize = 37 + MAX_APP_WINDOWS;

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
    DevMgr,
    CalendarApp,
    DefragApp,
    NewsApp,
    StickyNote,
    RestoreApp,
    ResMon,
    SlidesApp,
    SchedulerApp,
    PdfReader,
    Magnifier,
    RunDialog,
    UsersApp,
    App(usize),
}

impl WindowId {
    pub fn index(self) -> usize {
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
            Self::DevMgr => 24,
            Self::CalendarApp => 25,
            Self::DefragApp => 26,
            Self::NewsApp => 27,
            Self::StickyNote => 28,
            Self::RestoreApp => 29,
            Self::ResMon => 30,
            Self::SlidesApp => 31,
            Self::SchedulerApp => 32,
            Self::PdfReader => 33,
            Self::Magnifier => 34,
            Self::RunDialog => 35,
            Self::UsersApp => 36,
            Self::App(slot) => 37 + slot.min(MAX_APP_WINDOWS - 1),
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
            Self::DevMgr => String::from("Dispositivos"),
            Self::CalendarApp => String::from("Calendario"),
            Self::DefragApp => String::from("Desfragmentador"),
            Self::NewsApp => String::from("Yasmin News"),
            Self::StickyNote => String::from("Nota Rapida"),
            Self::RestoreApp => String::from("Restauracao"),
            Self::ResMon => String::from("Recursos"),
            Self::SlidesApp => String::from("Yasmin Slides"),
            Self::SchedulerApp => String::from("Agendador"),
            Self::PdfReader => String::from("Yasmin PDF"),
            Self::Magnifier => String::from("Lupa 200%"),
            Self::RunDialog => String::from("Executar..."),
            Self::UsersApp => String::from("Contas de Usuario"),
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
    view: explorer::View,
    pub cwd_path: String,
    pub cwd_cluster: u32,
    pub entries: Vec<DirEntry>,
    pub scroll_offset: usize,
    pub custom_folder_colors: Vec<String>,
}

impl ExplorerState {
    fn new() -> Self {
        let root = fat32::root_cluster();
        let mut state=Self {
            view: explorer::View::default(),
            cwd_path: String::from("C:\\"),
            cwd_cluster: root,
            entries: Vec::new(),
            scroll_offset: 0,
            custom_folder_colors: Vec::new(),
        };
        state.refresh();
        state
    }

    pub fn refresh(&mut self) {
        self.entries = if self.cwd_path.starts_with("D:"){ Vec::new() }else{ fat32::list_dir(self.cwd_cluster).unwrap_or_default() };
        self.sync_view();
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
            self.cwd_cluster = if parent.first_cluster==0 {root}else{parent.first_cluster};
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
    Suspend,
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
    file_previews: Vec<explorer::FilePreview>,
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
    pub flip3d: Option<flip::Flip>,
    flip_surface:Option<&'static mut [u32]>,
    caption_hot: Option<(WindowId,usize)>,
    pub active_wallpaper: usize,
    wallpaper_collection: wallpapers::Collection,
    visual: visual::Visual,
    pub photo_name: String,
    pub photo_img: Option<qoi::RgbaImage>,
    pub screen_mode: ScreenMode,
    pub snap_preview: Option<SnapZone>,
    pub all_programs_open: bool,
    pub installed_apps: Vec<InstalledApp>,
    pub user_name: String,
    password_hash: String,
    local_user: String,
    pub login_input: String,
    pub login_error: bool,
    pub login_show_pw: bool,
    pub login_failures: u8,
    pub login_lockout_until: u64,
    setup: setup::Wizard,
    session_config: setup::Preferences,
    startup_pending: bool,
    explorer_tabs:Vec<ExplorerState>,
    terminal_tabs:Vec<Shell>,
    explorer_tab:usize,
    terminal_tab:usize,
    picker:Option<files::Picker>,
    copy_job:Option<fat32::CopyJob>,
    copy_minimized: bool,
    custom_wallpaper:Option<String>,
    wordpad_path:String,
    pub file_clipboard: Option<(u32,DirEntry)>,
    draft_dirty: bool,
    draft_checked: bool,
    undo_trash: Option<String>,
    pub boot_count: usize,
    pub tray_popup: Option<TrayPopup>,
    pub start_search: String,
    start_rows: Vec<(String, String)>,
    start_selected: usize,
    start_offset: usize,
    pub update_repo: String,
    pub update_status: String,
    pub update_progress: u8,
    welcome: welcome::Welcome,
    aero: aero::Aero,
    pub(super) ui_scale_pct: usize,
    pub glass_tint: usize,
    pub custom_glass_rgb: Option<(u8, u8, u8)>,
    pub hex_input: String,
    pub hex_editing: bool,
    pub hex_error: bool,
    auto_glass: bool,
    wallpaper_tint: (u8,u8,u8),
    lock_backdrop: Vec<u32>,
    lock_minute: u8,
    lock_stage: session::LockStage,
    lock_focus: u8,
    lock_guest_confirm: bool,
    lock_online: bool,
    pub taskbar_hover: Option<usize>,
    peek: peek::Peek,
    taskbar_order: Vec<WindowId>,
    taskbar_pinned: [bool; TOTAL_WINDOW_SLOTS],
    pub toast: Option<(String, String, u64)>,
    pub screensaver_active: bool,
    pub last_activity_sec: u64,
    pub icon_positions: [(usize, usize); DESKTOP_ICONS.len()],
    pub agenda_note: String,
    snipping: bool,
    snip_anchor: Option<(usize,usize)>,
    snip_end: (usize,usize),
    performance: performance::Monitor,
    store_selection: usize,
    store_page: usize,
    pub media_playing: bool,
    pub media_video_mode: bool,
    pub media_track: String,
    pub wordpad_lines: Vec<String>,
    pub wordpad_color: u8,
    pub active_workspace: u8,
    pub win_workspace: [u8; TOTAL_WINDOW_SLOTS],
    pub always_on_top: [bool; TOTAL_WINDOW_SLOTS],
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
    pub keyboard_abnt2: bool,
    pub focus_active: bool,
    pub focus_start_ticks: u64,
    pub focus_saved_dnd: bool,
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
    pub defrag_done: bool,
    pub news_items: Vec<String>,
    pub sticky_text: String,
    pub restore_status: String,
    pub slide_idx: usize,
    pub slide_theme: usize,
    pub pdf_page: usize,
    pub run_input: String,
    pub run_last: String,
    pub dnd_mode: bool,
    pub power_mode: u8, // 0=Economia, 1=Moderado, 2=Alto Desempenho
    network: network::Panel,
    sidebar: sidebar::Sidebar,
    controls: energy_audio::Controls,
    notifications: tray_messages::Messages,
    pub dark_theme: bool,
    pub display_brightness: u8,
    pub desktop_shell: DesktopShell,
    pub aurora_floating_panel: bool,
    pub aurora_accent: usize,
    pub(super) hyper_quick_open: bool,
    pub(super) hyper_widgets_hidden: bool,
    pub(super) hyper_widget_mask: u8,
    pub(super) hyper_notif_open: bool,
    pub(super) hyper_reduced_fx: bool,
    pub(super) hyper_dock_apps: [u8; 5],
    pub(super) hyper_drawer_category: u8,
    pub(super) hyper_dock_edit: bool,
    serenity_tab: Option<serenity_pack::SerenityTab>,
    serenity_space: Vec<(String, u64, bool)>,
    serenity_status: String,
    serenity_extra: serenity_extra::ExtraState,
    dev_center: puter_pack::DevCenter,
    puter_registry: puter_registry::RegistryState,
    pub tablet_mode: bool,
    pub shell_switcher_open: bool,
    pub shell_switcher_sel: usize,
    pub perf_hud_open: bool,
    app_picker: app_picker::AppPickerState,
    tablet: tablet::TabletState,
    calc_path: String,
    pub calc_cells: Vec<String>,
    pub calc_sel: (usize, usize),

    pub menu_open: bool,
    start_open_tick: Option<u64>,
    start_backdrop: Vec<u32>,
    power_options: bool,
    pub menu_hover: Option<(bool, usize)>,
    pub hover_icon: Option<usize>,
    pub(super) menu_x: usize,
    pub(super) menu_y: usize,
    pub(super) menu_w: usize,
    pub(super) menu_h: usize,

    cursor_x: usize,
    cursor_y: usize,
    pub(super) pointer_pressed: bool,
    last_tray_sig: u64,
}

fn alloc_pixel_buffer(pixels: usize) -> Option<&'static mut [u32]> {
    let bytes = pixels.checked_mul(core::mem::size_of::<u32>())?;
    let pages = bytes.checked_add(4095)? / 4096;
    if pages == 0 {
        return None;
    }
    let mut guard = pmm::PMM.lock();
    let pmm = guard.as_mut()?;
    let phys = pmm.alloc_contiguous(pages)?;
    let virt = pmm.phys_to_virt(phys) as *mut u32;
    Some(unsafe { core::slice::from_raw_parts_mut(virt, pixels) })
}

impl Desktop {
    pub fn from_limine(fb: &Framebuffer, cpu_brand: &str) -> Option<alloc::boxed::Box<Self>> {
        if fb.bpp != 32 || fb.width == 0 || fb.height == 0 { return None; }
        let w = fb.width as usize;
        let h = fb.height as usize;
        let pixels = w.checked_mul(h)?;

        let font = ArialFont::new()?;
        let back_buf = alloc_pixel_buffer(pixels)?;
        let bg_buf = alloc_pixel_buffer(pixels)?;

        let theme = ThemeAssets::load()?;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let (r, g, b) = gfx::vista_aurora_pixel(x, y, w, h);
                bg_buf[row + x] = pack_rgb24(r, g, b);
            }
        }

        let bar_h = 30usize;
        let bar_y = h - bar_h;
        let sidebar_w = if w >= 900 { 152 } else { 0 };
        let work_w = w.saturating_sub(sidebar_w);

        let wel_w = 800usize.min(work_w.saturating_sub(16));
        let wel_h = 600usize.min(bar_y.saturating_sub(36));
        let exp_w = 864usize.min(work_w.saturating_sub(24));
        let exp_h = 558usize.min(bar_y.saturating_sub(48));
        let pad_w = 570usize.min(work_w.saturating_sub(130));
        let pad_h = 370usize.min(bar_y.saturating_sub(68));
        let con_w = 660usize.min(work_w.saturating_sub(124));
        let con_h = 410usize.min(bar_y.saturating_sub(62));

        let mut rects = [WindowRect { x: 240, y: 84, w: 340, h: 380 }; TOTAL_WINDOW_SLOTS];
        rects[0] = WindowRect { x: 136usize.min(work_w.saturating_sub(exp_w)), y: 34, w: exp_w, h: exp_h };
        rects[1] = WindowRect {
            x: (w - wel_w) / 2,
            y: (bar_y.saturating_sub(wel_h) / 2).max(18),
            w: wel_w, h: wel_h,
        };
        rects[2] = WindowRect { x: 210usize.min(work_w.saturating_sub(pad_w)), y: 88, w: pad_w, h: pad_h };
        rects[3] = WindowRect { x: 170usize.min(work_w.saturating_sub(con_w)), y: 74, w: con_w, h: con_h };
        let per_w = 806usize.min(work_w.saturating_sub(32));
        let per_h = 500usize.min(bar_y.saturating_sub(32));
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
        let tm_w = 650usize.min(work_w.saturating_sub(16));
        let tm_h = 544usize.min(bar_y.saturating_sub(16));
        rects[10] = WindowRect { x: (work_w - tm_w)/2, y: (bar_y - tm_h)/2, w: tm_w, h: tm_h };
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
        let fw_w = 556usize.min(work_w.saturating_sub(110));
        let fw_h = 472usize.min(bar_y.saturating_sub(48));
        rects[16] = WindowRect { x: 196usize.min(work_w.saturating_sub(fw_w)), y: 56, w: fw_w, h: fw_h };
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
        let dm2_w = 548usize.min(work_w.saturating_sub(110));
        let dm2_h = 368usize.min(bar_y.saturating_sub(64));
        rects[24] = WindowRect { x: 148usize.min(work_w.saturating_sub(dm2_w)), y: 54, w: dm2_w, h: dm2_h };
        let cal_w = 468usize.min(work_w.saturating_sub(110));
        let cal_h = 326usize.min(bar_y.saturating_sub(68));
        rects[25] = WindowRect { x: 256usize.min(work_w.saturating_sub(cal_w)), y: 88, w: cal_w, h: cal_h };
        let dfg_w = 524usize.min(work_w.saturating_sub(110));
        let dfg_h = 336usize.min(bar_y.saturating_sub(68));
        rects[26] = WindowRect { x: 192usize.min(work_w.saturating_sub(dfg_w)), y: 74, w: dfg_w, h: dfg_h };
        rects[27] = WindowRect { x: 140, y: 54, w: 540usize.min(work_w.saturating_sub(110)), h: 332 };
        rects[28] = WindowRect { x: 760usize.min(work_w.saturating_sub(280)), y: 72, w: 268, h: 256 };
        rects[29] = WindowRect { x: 170, y: 68, w: 520usize.min(work_w.saturating_sub(110)), h: 286 };
        let rm_w = 790usize.min(work_w.saturating_sub(16));
        let rm_h = 544usize.min(bar_y.saturating_sub(16));
        rects[30] = WindowRect { x: (work_w - rm_w)/2, y: (bar_y - rm_h)/2, w: rm_w, h: rm_h };
        rects[31] = WindowRect { x: 140, y: 52, w: 580usize.min(work_w.saturating_sub(110)), h: 360 };
        rects[32] = WindowRect { x: 184, y: 76, w: 510usize.min(work_w.saturating_sub(110)), h: 296 };
        rects[33] = WindowRect { x: 164, y: 60, w: 530usize.min(work_w.saturating_sub(110)), h: 344 };
        rects[34] = WindowRect { x: 640usize.min(work_w.saturating_sub(360)), y: 40, w: 340, h: 220 };
        rects[35] = WindowRect { x: 120, y: bar_y.saturating_sub(220), w: 420, h: 192 };
        rects[36] = WindowRect { x: 180, y: 74, w: 480usize.min(work_w.saturating_sub(110)), h: 312 };

        let menu_w = 402usize.min(w.saturating_sub(12));
        let menu_h = 540usize.min(bar_y.saturating_sub(32));

        let mut z_order = Vec::new();
        z_order.push(WindowId::SysMonitor);

        let mut desktop = alloc::boxed::Box::new(Self {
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
            flip3d: None, flip_surface:None,caption_hot:None,
            active_wallpaper: 0,
            wallpaper_collection: wallpapers::Collection::default(),
            visual: visual::Visual::default(),
            photo_name: String::new(),
            photo_img: None,
            screen_mode: ScreenMode::Desktop,
            snap_preview: None,
            all_programs_open: false,
            installed_apps: Vec::new(),
            user_name: String::from("Pedro"),
            password_hash: String::new(),
            local_user: String::from("Pedro"),
            login_input: String::new(),
            login_error: false,
            login_show_pw: false,
            login_failures: 0,
            login_lockout_until: 0,
            setup: setup::Wizard::new(),
            session_config: setup::Preferences::default(),
            startup_pending: true,
            explorer_tabs:Vec::new(),terminal_tabs:Vec::new(), explorer_tab:0,terminal_tab:0,
            copy_job:None,copy_minimized:false,picker:None,custom_wallpaper:None,wordpad_path:"C:/YASMIN/DOCUMENTO.MD".into(),
            file_clipboard: None,
            draft_dirty: false,
            draft_checked: false,
            undo_trash: None,
            boot_count: 1,
            tray_popup: None,
            start_search: String::new(),
            start_rows: Vec::new(),
            start_selected: 0,
            start_offset: 0,
            update_repo: String::from("pedrxxgab/yasmin-os"),
            update_status: String::from("Clique abaixo para verificar novas versões no GitHub."),
            update_progress: 0,
            welcome: welcome::Welcome::default(),
            aero: aero::Aero::default(),
            ui_scale_pct: 100,
            file_previews: Vec::new(),
            glass_tint: 7,
            custom_glass_rgb: None,
            hex_input: String::from("#A45CF0"),
            hex_editing: false,
            hex_error: false,
            auto_glass: false,
            wallpaper_tint: (156,212,244),
            lock_backdrop: Vec::new(),
            lock_minute: u8::MAX,
            lock_stage: session::LockStage::Cover,
            lock_focus: 0,
            lock_guest_confirm: false,
            lock_online: false,
            taskbar_hover: None,
            peek: peek::Peek::default(),
            taskbar_order: Vec::new(),
            taskbar_pinned: [false; TOTAL_WINDOW_SLOTS],
            toast: None,
            screensaver_active: false,
            last_activity_sec: 0,
            icon_positions: aero::DEFAULT_ICONS,
            agenda_note: format!("Lembrete: Yasmin OS {} pronto!", crate::OS_VERSION),
            snipping:false, snip_anchor:None, snip_end:(0,0),
            performance: performance::Monitor::new(),
            store_selection:0,
            store_page: 0,
            media_playing: false,
            media_video_mode: false,
            media_track: String::from("C:\\YASMIN\\VISTA.WAV"),
            wordpad_lines: vec![
                format!("# Yasmin OS {} — Documento Rich Text", crate::OS_VERSION),
                String::from("**Bem-vindo ao Yasmin WordPad!"),
                String::from("Digite aqui ou clique em '+ Título H1', 'Negrito' e 'Salvar .MD'."),
            ],
            wordpad_color: 0,
            active_workspace: 0,
            win_workspace: [0u8; TOTAL_WINDOW_SLOTS],
            always_on_top: [false; TOTAL_WINDOW_SLOTS],
            assist_input: String::new(),
            assist_reply: format!("Olá! Como posso ajudar no Yasmin OS {} hoje?", crate::OS_VERSION),
            code_filename: String::from("C:/YASMIN/DEMO.BAS"),
            code_text: format!("REM Yasmin Code IDE {}\nPRINT \"=== Ola do Yasmin Code! ===\"\nLET S = 0\nFOR I = 1 TO 5\nLET S = S + I\nNEXT\nPRINT S\nBEEP 780 50", crate::OS_VERSION),
            code_output: String::from("Clique em '> Executar' para rodar Yasmin BASIC ou .BAT!"),
            sw_running: false,
            sw_start_ticks: 0,
            sw_accum_ticks: 0,
            timer_running: false,
            timer_preset_secs: 30,
            timer_target_ticks: 0,
            keyboard_abnt2: crate::drivers::keyboard::is_abnt2(),
            focus_active: false,
            focus_start_ticks: 0,
            focus_saved_dnd: false,
            weather_city: String::from("Sao_Paulo"),
            weather_text: String::from("Sem leitura"),
            wei_scores: [64, 68, 62, 59],
            reg_entries: Vec::new(),
            mail_folder: 0,
            mail_sent_count: 0,
            mail_draft: format!("Yasmin OS {} rodando liso com /dev/fb0 Linux e Aero Vista!", crate::OS_VERSION),
            vault_unlocked: false,
            hex_sample_idx: 0,
            hex_filename: String::from("C:\\LINUX\\LINUXRL.ELF"),
            hex_bytes: Vec::new(),
            defrag_done: false,
            news_items: Vec::new(),
            sticky_text: format!("Lembrete Yasmin OS {}:\n- Testar Xadrez & Radio AC'97\n- Testar Yasmin Slides\n- Subir no GitHub!", crate::OS_VERSION),
            restore_status: String::from("Pronto para criar ou restaurar um ponto de backup."),
            slide_idx: 0,
            slide_theme: 0,
            pdf_page: 0,
            run_input: String::new(),
            run_last: String::new(),
            dnd_mode: false,
            power_mode: 1,
            network:network::Panel::default(),
            sidebar:sidebar::Sidebar::default(),
            controls:energy_audio::Controls::default(),
            notifications: tray_messages::Messages::default(),
            dark_theme: false,
            display_brightness: 100,
            desktop_shell: DesktopShell::Aero,
            aurora_floating_panel: true,
            aurora_accent: 0,
            hyper_quick_open: false,
            hyper_widgets_hidden: false,
            hyper_widget_mask: 0x0F,
            hyper_notif_open: false,
            hyper_reduced_fx: false,
            hyper_dock_apps: [0, 1, 2, 4, 3],
            hyper_drawer_category: 0,
            hyper_dock_edit: false,
            serenity_tab: None,
            serenity_space: Vec::new(),
            serenity_status: String::new(),
            serenity_extra: serenity_extra::ExtraState::default(),
            dev_center: puter_pack::DevCenter::default(),
            puter_registry: puter_registry::RegistryState::default(),
            tablet_mode: false,
            shell_switcher_open: false,
            shell_switcher_sel: 0,
            perf_hud_open: false,
            app_picker: app_picker::AppPickerState::default(),
            tablet: tablet::TabletState::default(),
            calc_path: "C:/YASMIN/PLANILHA.CSV".into(),
            calc_cells: v4::default_calc_cells(),
            calc_sel: (3, 5),
            start_open_tick: None, start_backdrop: Vec::new(),
            power_options:false, menu_open: false, menu_hover: None, hover_icon: None,
            menu_x: 0, menu_y: bar_y.saturating_sub(menu_h), menu_w, menu_h,
            cursor_x: w / 2, cursor_y: h / 2, pointer_pressed: false,
            last_tray_sig: u64::MAX,
        });
        crate::serial_println!("[BOOT] Desktop alocado ({} bytes na heap)", core::mem::size_of::<Self>());
        desktop.load_oobe_and_apps_from_disk();
        crate::serial_println!("[BOOT] OOBE/Apps carregados");
        desktop.load_saved_theme_from_disk();
        if desktop.is_hyper() {
            desktop.dark_theme = true;
        }
        if (desktop.is_aurora() || desktop.is_hyper()) && desktop.custom_wallpaper.is_none() && desktop.active_wallpaper == 0 {
            desktop.apply_shell_default_wallpaper();
        }
        crate::serial_println!("[BOOT] Tema carregado");
        if !desktop.welcome.startup {
            desktop.z_order.retain(|&w| w != WindowId::SysMonitor);
        }
        desktop.load_agenda_note();
        Some(desktop)
    }

    pub fn console_max_lines(&self) -> usize {
        let r = self.rects[WindowId::Console.index()];
        let term_h = r.h.saturating_sub(54);
        (term_h.saturating_sub(24) / 18).saturating_sub(1).max(6)
    }

    pub(crate) fn top_visible_window(&self) -> Option<WindowId> {
        self.z_order.iter().rev().copied().find(|id| self.always_on_top[id.index()] && !self.minimized[id.index()] && self.win_workspace[id.index()]==self.active_workspace)
            .or_else(|| self.z_order.iter().rev().copied().find(|id| !self.minimized[id.index()] && self.win_workspace[id.index()]==self.active_workspace))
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

    pub fn redraw_notepad_only(&mut self, sh: &Shell) {
        if !self.is_notepad_active() || self.menu_open { return; }
        if self.peek_is_showing() { self.redraw_all(sh); return; }
        let r = self.rects[WindowId::Notepad.index()];
        self.draw_notepad_content(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39));
        self.cache_window(WindowId::Notepad,r);
        self.present_rect(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39));
    }

    pub fn redraw_console_only(&mut self, sh: &Shell) {
        if !self.is_console_active() { return; }
        if self.menu_open || self.flip3d.is_some() || self.tray_popup.is_some() || self.sidebar.gallery { self.redraw_all(sh);return; }
        let r = self.rects[WindowId::Console.index()];
        self.draw_console_inner(r.x + 8, r.y + 31, r.w.saturating_sub(16), r.h.saturating_sub(39), sh);
        self.cache_window(WindowId::Console,r);
        if self.peek_is_showing(){self.redraw_all(sh);return;}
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
        let x1 = x0.saturating_add(rw).min(self.width);
        let y1 = y0.saturating_add(rh).min(self.height);
        if x1 <= x0 + 2 || y1 <= y0 + 2 || radius == 0 { return; }
        let t0 = crate::arch::cpu_meter::rdtsc();
        let w = self.width;
        let win = (radius * 2 + 1) as u64;
        // Exact fixed-point reciprocal for win <= 65 and sum <= 255 * win: avoids 6 divisions/pixel/pass.
        let inv = ((1u64 << 24) + win - 1) / win;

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
                    let r = ((sr as u64 * inv) >> 24) as u8;
                    let g = ((sg as u64 * inv) >> 24) as u8;
                    let b = ((sb as u64 * inv) >> 24) as u8;
                    self.blur_tmp[x - x0] = pack_rgb24(r, g, b);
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
                    let r = ((sr as u64 * inv) >> 24) as u8;
                    let g = ((sg as u64 * inv) >> 24) as u8;
                    let b = ((sb as u64 * inv) >> 24) as u8;
                    self.blur_tmp[y - y0] = pack_rgb24(r, g, b);
                    let p_sub = self.back_buf[y.saturating_sub(radius).max(y0) * w + x];
                    let p_add = self.back_buf[(y + radius + 1).min(y1 - 1) * w + x];
                    sr = sr + ((p_add >> 16) & 0xFF) - ((p_sub >> 16) & 0xFF);
                    sg = sg + ((p_add >> 8) & 0xFF) - ((p_sub >> 8) & 0xFF);
                    sb = sb + (p_add & 0xFF) - (p_sub & 0xFF);
                }
                for y in y0..y1 { self.back_buf[y * w + x] = self.blur_tmp[y - y0]; }
            }
        }
        crate::perf::record_blur((x1 - x0) * (y1 - y0), crate::arch::cpu_meter::rdtsc().saturating_sub(t0));
    }

    /// Blurs only the visible `border`-pixel glass frame strips (with `radius` sampling margin)
    /// when the interior will be overwritten with an opaque reading surface.
    pub(super) fn blur_frame_strips(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        border: usize,
        radius: usize,
    ) {
        if radius == 0 || w == 0 || h == 0 {
            return;
        }
        let strip = border.saturating_add(radius);
        if w <= strip.saturating_mul(2).saturating_add(4)
            || h <= strip.saturating_mul(2).saturating_add(4)
        {
            self.blur_rect(x, y, w, h, radius);
            return;
        }
        // Left & right full-height strips (cover all 4 corners once);
        // top & bottom strips sit strictly between left/right borders and extend `radius` into the opaque interior.
        self.blur_rect(x, y, strip, h, radius);
        self.blur_rect(x + w - strip, y, strip, h, radius);
        let mid_w = w - border * 2;
        self.blur_rect(x + border, y, mid_w, strip, radius);
        self.blur_rect(x + border, y + h - strip, mid_w, strip, radius);
    }

    #[allow(dead_code)]
    pub(super) fn scale_px(&self, px: usize) -> usize {
        (px * self.ui_scale_pct + 50) / 100
    }

    fn draw_text_core(&mut self, x: usize, y: usize, text: &str, px: u16, bold: bool, color: (u8, u8, u8), opacity: u8, max_w: usize) {
        let px = ((px as usize * self.ui_scale_pct + 50) / 100).max(8) as u16;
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
        self.draw_text_aero_title_state(x, y, text, px, max_w, true);
    }

    pub(super) fn draw_text_aero_title_state(&mut self, x: usize, y: usize, text: &str, px: u16, max_w: usize, active: bool) {
        let scale: u16 = if active { 255 } else { 118 };
        for &(dx, dy, op) in &[(-2i32, 0i32, 70u8), (2, 0, 70), (0, -2, 70), (0, 2, 70), (-1, -1, 112), (1, -1, 112), (-1, 1, 112), (1, 1, 112), (-1, 0, 154), (1, 0, 154)] {
            let tx = (x as i32 + dx).max(0) as usize;
            let ty = (y as i32 + dy).max(0) as usize;
            let a = (u16::from(op) * scale / 255) as u8;
            self.draw_text_core(tx, ty, text, px, false, (255, 255, 255), a, max_w);
        }
        let (ink, ink_a) = if active {
            ((12, 10, 26), 255)
        } else {
            ((52, 58, 72), 215)
        };
        self.draw_text_core(x, y, text, px, active, ink, ink_a, max_w);
    }

    // ---- PRESENT RAPIDO RAM -> VRAM + CURSOR ----

    pub(super) fn present_rect(&self, x0: usize, y0: usize, rw: usize, rh: usize) {
        if rw == 0 || rh == 0 || x0 >= self.width || y0 >= self.height {
            return;
        }
        self.present_pixels(x0, y0, rw, rh);
        if rects_overlap(
            x0,
            y0,
            rw,
            rh,
            self.cursor_x.saturating_sub(8),
            self.cursor_y.saturating_sub(8),
            CURSOR_W + 16,
            CURSOR_H + 16,
        ) {
            self.draw_cursor_direct();
        }
    }

    fn present_pixels(&self, x0: usize, y0: usize, rw: usize, rh: usize) {
        if rw == 0 || rh == 0 || x0 >= self.width || y0 >= self.height {
            return;
        }
        let x1 = x0.saturating_add(rw).min(self.width);
        let y1 = y0.saturating_add(rh).min(self.height);
        if x1 <= x0 || y1 <= y0 { return; }
        let count = x1 - x0;
        let rows = y1 - y0;
        crate::perf::record_present(count * rows, x0 == 0 && y0 == 0 && count == self.width && rows == self.height);
        if self.fast_bgrx && self.display_brightness == 100 {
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
            let mut chunk = [0u32; 256];
            for y in y0..y1 {
                let src_row = &self.back_buf[y * self.width + x0..y * self.width + x1];
                let dst_base = unsafe { self.fb_addr.add(y * self.fb_pitch + x0 * 4) as *mut u32 };
                let mut off = 0usize;
                while off < count {
                    let n = (count - off).min(chunk.len());
                    for i in 0..n {
                        let p = src_row[off + i];
                        let scale = self.display_brightness as u32;
                        let red = ((p >> 16) & 0xFF) * scale / 100;
                        let green = ((p >> 8) & 0xFF) * scale / 100;
                        let blue = (p & 0xFF) * scale / 100;
                        chunk[i] = (red << self.r_shift) | (green << self.g_shift) | (blue << self.b_shift);
                    }
                    unsafe {
                        core::ptr::copy_nonoverlapping(chunk.as_ptr(), dst_base.add(off), n);
                    }
                    off += n;
                }
            }
        }
    }

    fn draw_cursor_direct(&self) {
        let over_app = self.z_order.iter().rev().any(|&id| {
            if matches!(id, WindowId::App(_)) && !self.minimized[id.index()] {
                let r = self.rects[id.index()];
                self.cursor_x >= r.x && self.cursor_x < r.x + r.w && self.cursor_y >= r.y && self.cursor_y < r.y + r.h
            } else {
                false
            }
        });
        if over_app {
            if let Some((cw, ch, px_buf)) = crate::gui::wayland::active_cursor() {
                for row in 0..ch.min(32) {
                    let py = self.cursor_y + row;
                    if py >= self.height { break; }
                    for col in 0..cw.min(32) {
                        let px = self.cursor_x + col;
                        if px >= self.width { break; }
                        let argb = px_buf[row * cw + col];
                        let a = (argb >> 24) & 0xFF;
                        if a > 32 {
                            let r = (argb >> 16) & 0xFF;
                            let g = (argb >> 8) & 0xFF;
                            let b = argb & 0xFF;
                            let packed = (r << self.r_shift) | (g << self.g_shift) | (b << self.b_shift);
                            unsafe { (self.fb_addr.add(py * self.fb_pitch + px * 4) as *mut u32).write_volatile(packed); }
                        }
                    }
                }
                return;
            }
        }
        let resize_hover = if self.screen_mode == ScreenMode::Desktop && !self.menu_open && self.dialog.is_none() {
            self.z_order
                .iter()
                .rev()
                .find(|&&id| {
                    self.win_workspace[id.index()] == self.active_workspace
                        && !self.minimized[id.index()]
                        && self.rects[id.index()].contains(self.cursor_x, self.cursor_y)
                })
                .and_then(|&id| {
                    if self.maximized[id.index()] {
                        None
                    } else {
                        Self::detect_resize_edge(self.rects[id.index()], self.cursor_x, self.cursor_y)
                    }
                })
        } else {
            None
        };
        if let Some(edge) = resize_hover {
            let (horiz, vert) = match edge {
                ResizeEdge::Left | ResizeEdge::Right => (true, false),
                ResizeEdge::Bottom => (false, true),
                ResizeEdge::BottomLeft | ResizeEdge::BottomRight => (true, true),
            };
            let put_px = |px: usize, py: usize, r: u8, g: u8, b: u8| {
                if px < self.width && py < self.height {
                    let packed = ((r as u32) << self.r_shift) | ((g as u32) << self.g_shift) | ((b as u32) << self.b_shift);
                    unsafe { (self.fb_addr.add(py * self.fb_pitch + px * 4) as *mut u32).write_volatile(packed); }
                }
            };
            if horiz {
                for dx in 0..13usize {
                    let px = self.cursor_x.saturating_sub(6) + dx;
                    put_px(px, self.cursor_y, 252, 254, 255);
                    if self.cursor_y > 0 { put_px(px, self.cursor_y - 1, 10, 18, 28); }
                    put_px(px, self.cursor_y + 1, 10, 18, 28);
                }
            }
            if vert {
                for dy in 0..13usize {
                    let py = self.cursor_y.saturating_sub(6) + dy;
                    put_px(self.cursor_x, py, 252, 254, 255);
                    if self.cursor_x > 0 { put_px(self.cursor_x - 1, py, 10, 18, 28); }
                    put_px(self.cursor_x + 1, py, 10, 18, 28);
                }
            }
            return;
        }
        let text_hover = self.screen_mode == ScreenMode::Desktop && !self.menu_open && self.dialog.is_none()
            && self.z_order.iter().rev().find(|&&id| {
                self.win_workspace[id.index()] == self.active_workspace
                    && !self.minimized[id.index()]
                    && self.rects[id.index()].contains(self.cursor_x, self.cursor_y)
            }).is_some_and(|&id| {
                let r = self.rects[id.index()];
                matches!(id, WindowId::Notepad | WindowId::Console | WindowId::CodeEditor | WindowId::WordPad)
                    && self.cursor_x >= r.x + 12 && self.cursor_x + 12 < r.x + r.w
                    && self.cursor_y >= r.y + 38 && self.cursor_y + 12 < r.y + r.h
            });
        if text_hover {
            for dy in 0..15usize {
                let py = self.cursor_y.saturating_sub(7) + dy;
                if py < self.height && self.cursor_x < self.width {
                    let packed = (252u32 << self.r_shift) | (254u32 << self.g_shift) | (255u32 << self.b_shift);
                    unsafe { (self.fb_addr.add(py * self.fb_pitch + self.cursor_x * 4) as *mut u32).write_volatile(packed); }
                }
            }
            for dx in 0..7usize {
                let px = self.cursor_x.saturating_sub(3) + dx;
                for py in [self.cursor_y.saturating_sub(7), (self.cursor_y + 7).min(self.height.saturating_sub(1))] {
                    if px < self.width && py < self.height {
                        let packed = (252u32 << self.r_shift) | (254u32 << self.g_shift) | (255u32 << self.b_shift);
                        unsafe { (self.fb_addr.add(py * self.fb_pitch + px * 4) as *mut u32).write_volatile(packed); }
                    }
                }
            }
            return;
        }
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

    pub fn move_cursor(&mut self, new_x: usize, new_y: usize, sh: &Shell) {
        let (old_x, old_y) = (self.cursor_x, self.cursor_y);
        self.cursor_x = new_x.min(self.width.saturating_sub(1));
        self.cursor_y = new_y.min(self.height.saturating_sub(1));
        if self.screen_mode == ScreenMode::Desktop && self.tray_popup == Some(TrayPopup::QuickSettings) {
            let (x, y, w, h) = self.tray_popup_rect(TrayPopup::QuickSettings);
            let tiles = Self::quick_layout(w, h);
            let target = |px: usize, py: usize| {
                let local = (px.checked_sub(x)?, py.checked_sub(y)?);
                tiles[..6].iter().position(|r| r.contains(local.0, local.1))
            };
            if target(old_x, old_y) != target(self.cursor_x, self.cursor_y) {
                self.present_pixels(old_x.saturating_sub(8), old_y.saturating_sub(8), CURSOR_W + 16, CURSOR_H + 16);
                self.draw_quick_settings(x, y, w, h);
                self.present_rect(x, y, w, h);
                self.draw_cursor_direct();
                return;
            }
        }
        if self.screen_mode == ScreenMode::Desktop && self.av_hover_changed(old_x, old_y) {
            self.present_pixels(old_x.saturating_sub(8), old_y.saturating_sub(8), CURSOR_W + 16, CURSOR_H + 16);
            if !self.redraw_av_popup_interior() {
                self.redraw_all(sh);
                return;
            }
            self.draw_cursor_direct();
            return;
        }
        self.present_rect(old_x.saturating_sub(8), old_y.saturating_sub(8), CURSOR_W + 16, CURSOR_H + 16);
        self.draw_cursor_direct();
    }

    pub(super) fn is_rect_covered_by_window(&self, target: WindowRect) -> bool {
        self.z_order.iter().any(|&id| {
            !self.minimized[id.index()] && self.win_workspace[id.index()] == self.active_workspace && {
                let wr = self.rects[id.index()];
                rects_overlap(target.x, target.y, target.w, target.h, wr.x, wr.y, wr.w + 12, wr.h + 12)
            }
        })
    }

    // ---- CONTEUDO INTERNO DAS JANELAS (WELCOME CENTER, EXPLORER COM PAINEL ESQUERDO, NOTEPAD, CONSOLE) ----

    pub(super) fn draw_notepad_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let aurora = self.is_aurora();
        let pal = self.ui_palette();
        let dark = self.notepad.dark_mode || self.dark_theme;
        let (bar_t, bar_b, bar_fg, sep_col) = if aurora {
            (pal.header, pal.header, pal.text, pal.border)
        } else if dark {
            ((34, 36, 52), (26, 28, 42), (232, 234, 248), (62, 64, 88))
        } else {
            ((248, 248, 253), (228, 228, 242), (24, 26, 38), (196, 198, 218))
        };
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 24, bar_t, bar_b);
        for (i, &(label, tx, tw)) in NOTEPAD_TABS.iter().enumerate() {
            let hov = self.cursor_x >= bx + tx && self.cursor_x < bx + tx + tw && self.cursor_y >= by + 2 && self.cursor_y < by + 23;
            let open = self.notepad.open_menu == Some(i);
            if open || hov {
                gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, bx + tx, by + 2, tw, 21, open, hov, dark);
            }
            self.draw_text_aa(bx + tx + 8, by + 5, label, 13, bar_fg, tw);
        }
        self.fill_rect(bx + 1, by + 25, bw.saturating_sub(2), 1, sep_col);

        let status_h = if self.notepad.show_statusbar { 24 } else { 0 };
        let paper_y = by + 26;
        let paper_h = bh.saturating_sub(27 + status_h);
        let (bg_col, fg_col) = if dark { ((22, 24, 34), (238, 240, 250)) } else { ((255, 255, 255), (24, 26, 38)) };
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
        let aurora = self.is_aurora();
        let pal = self.ui_palette();
        let bg = if aurora { (35, 38, 41) } else { (10, 18, 28) }; // #232629 Konsole
        self.fill_rect(tx, ty, tw, th, bg);
        let max_y = if aurora { ty + th.saturating_sub(26) } else { ty + th.saturating_sub(8) };
        let mut cy = ty + 10;
        for line in &sh.lines {
            let color = if line.starts_with("C:\\") {
                if aurora { pal.accent } else { (118, 232, 255) }
            } else if line.starts_with("Comando desconhecido") || line.starts_with("ERRO") {
                if aurora { pal.danger } else { (255, 128, 118) }
            } else {
                (239, 240, 241)
            };
            self.draw_text_aa(tx + 10, cy, line, 13, color, tw.saturating_sub(20));
            cy += 18;
            if cy + 18 >= max_y { break; }
        }
        let mut prompt = StackStr::<64>::new();
        let _ = write!(prompt, "{}{}_", sh.prompt_prefix(), sh.input);
        self.draw_text_aa(tx + 10, cy, prompt.as_str(), 13, if aurora { pal.accent_hover } else { (112, 255, 165) }, tw.saturating_sub(20));
        if aurora && th > 40 {
            let sy = ty + th.saturating_sub(18);
            self.fill_rect(tx, sy, tw, 18, (42, 46, 50));
            self.fill_rect(tx, sy, tw, 1, (66, 72, 78));
            self.draw_text_aa(tx + 8, sy + 3, "Konsole  •  Aurora (KDE Plasma)", 10, (161, 169, 177), tw.saturating_sub(16));
        }
    }

    // ---- COMPOSICAO, TRAY AO VIVO, MOVIMENTACAO, HOVER & CLIQUES ----

    pub(super) fn has_maximized_window(&self) -> bool {
        self.z_order.iter().any(|&id| !self.minimized[id.index()] && self.maximized[id.index()])
    }

    pub(super) fn compute_tray_sig(&self) -> u64 {
        let dt = crate::drivers::rtc::read_datetime();
        let tray_x0 = self.width.saturating_sub(self.tray_width());
        let cursor_in_tray = self.cursor_y >= self.bar_y && self.cursor_x >= tray_x0;
        let bat_sig: u64 = match self.network.radio.battery {
            crate::drivers::wifi::Battery::Reading { percent, source } => ((percent as u64) << 4) | (source as u64 & 0xF) | 0x1000,
            crate::drivers::wifi::Battery::Absent => 0x2000,
            crate::drivers::wifi::Battery::Unknown => 0x3000,
        };
        let audio_muted = (crate::drivers::audio::is_muted() || crate::drivers::audio::volume() == 0) as u64;
        let hover_bucket = if cursor_in_tray { ((self.cursor_x - tray_x0) / 16) as u64 + 1 } else { 0 };
        let notif_bits = ((self.dnd_mode as u64) << 6) | ((self.notifications.unread_count() as u64) & 0x3F);
        ((dt.day as u64) << 52)
            | ((dt.month as u64) << 46)
            | ((dt.hour as u64) << 40)
            | ((dt.minute as u64) << 34)
            | (audio_muted << 33)
            | (notif_bits << 26)
            | ((hover_bucket & 0xF) << 20)
            | (bat_sig & 0xFFFF)
    }

    pub fn draw_taskbar_tray(&mut self, uptime_secs: u64, used_kb: u64) {
        if self.flip3d.is_some(){return;}
        if self.screen_mode != ScreenMode::Desktop {
            return;
        }
        let sig = self.compute_tray_sig();
        if sig != self.last_tray_sig {
            self.last_tray_sig = sig;
            if self.is_hyper() {
                self.redraw_hyper_top_bar_only();
            } else {
                self.draw_taskbar_tray_inner(uptime_secs, used_kb);
                let tray_w = self.tray_width();
                self.present_rect(self.width.saturating_sub(tray_w), self.bar_y, tray_w, self.bar_h);
            }
        }

        if self.has_maximized_window() {
            return;
        }
        if self.tray_popup.is_none(){self.tick_sidebar();}
    }

    pub(super) fn snapshot_z_order(&self) -> ([WindowId; TOTAL_WINDOW_SLOTS], usize) {
        let mut buf = [WindowId::Explorer; TOTAL_WINDOW_SLOTS];
        let mut n = 0;
        for &id in &self.z_order {
            if !self.always_on_top[id.index()] && n < TOTAL_WINDOW_SLOTS {
                buf[n] = id;
                n += 1;
            }
        }
        for &id in &self.z_order {
            if self.always_on_top[id.index()] && n < TOTAL_WINDOW_SLOTS {
                buf[n] = id;
                n += 1;
            }
        }
        (buf, n)
    }

    pub(super) fn redraw_taskbar_only(&mut self) {
        if self.screen_mode != ScreenMode::Desktop || self.screensaver_active || self.flip3d.is_some() {
            return;
        }
        if self.is_hyper() {
            self.redraw_hyper_dock_only();
            return;
        }
        self.draw_taskbar_full();
        self.present_rect(0, self.bar_y, self.width, self.bar_h);
    }

    pub(super) fn redraw_region(&mut self, rx: usize, ry: usize, rw: usize, rh: usize, sh: &Shell) {
        if self.screen_mode != ScreenMode::Desktop
            || self.is_hyper()
            || self.screensaver_active
            || self.is_tablet_start_visible()
            || self.flip3d.is_some()
            || self.visual.overview
            || self.alt_tab.is_some()
            || self.dialog.is_some()
            || self.picker.is_some()
            || self.aero.exit.is_some()
            || self.snap_preview.is_some()
            || self.snipping
            || self.peek_is_showing()
            || self.sidebar.gallery
            || self.context_menu.is_some()
        {
            self.redraw_all(sh);
            return;
        }
        let mut ux0 = rx.min(self.width);
        let uy0 = ry.min(self.height);
        let mut ux1 = rx.saturating_add(rw).min(self.width);
        let uy1 = ry.saturating_add(rh).min(self.height);
        if ux1 <= ux0 || uy1 <= uy0 {
            return;
        }
        let touches_taskbar = uy1 > self.bar_y;
        let mut dy0 = uy0.min(self.bar_y);
        let mut dy1 = uy1.min(self.bar_y);

        // Expand desktop region to cover full bounds (including shadow) of any overlapping
        // window or translucent overlay so re-painting never double-blends or double-blurs.
        let (order, n) = self.snapshot_z_order();
        let mut expanded = true;
        while expanded && dy1 > dy0 {
            expanded = false;
            let dw = ux1 - ux0;
            let dh = dy1 - dy0;
            for &id in &order[..n] {
                if self.minimized[id.index()] || self.win_workspace[id.index()] != self.active_workspace {
                    continue;
                }
                let wr = self.rects[id.index()];
                let wx0 = wr.x.saturating_sub(14);
                let wy0 = wr.y.saturating_sub(10);
                let wx1 = (wr.x + wr.w + 16).min(self.width);
                let wy1 = (wr.y + wr.h + 18).min(self.bar_y);
                if rects_overlap(ux0, dy0, dw, dh, wx0, wy0, wx1 - wx0, wy1 - wy0) {
                    if wx0 < ux0 { ux0 = wx0; expanded = true; }
                    if wy0 < dy0 { dy0 = wy0; expanded = true; }
                    if wx1 > ux1 { ux1 = wx1; expanded = true; }
                    if wy1 > dy1 { dy1 = wy1; expanded = true; }
                }
            }
            if self.menu_open {
                let mx0 = self.menu_x.saturating_sub(14);
                let my0 = self.menu_y.saturating_sub(10);
                let mx1 = (self.menu_x + self.menu_w + 16).min(self.width);
                let my1 = (self.menu_y + self.menu_h + 18).min(self.bar_y);
                if rects_overlap(ux0, dy0, ux1 - ux0, dy1 - dy0, mx0, my0, mx1 - mx0, my1 - my0) {
                    if mx0 < ux0 { ux0 = mx0; expanded = true; }
                    if my0 < dy0 { dy0 = my0; expanded = true; }
                    if mx1 > ux1 { ux1 = mx1; expanded = true; }
                    if my1 > dy1 { dy1 = my1; expanded = true; }
                }
            }
            if let Some(kind) = self.tray_popup {
                let (px, py, pw, ph) = self.tray_popup_rect(kind);
                let px0 = px.saturating_sub(14);
                let py0 = py.saturating_sub(10);
                let px1 = (px + pw + 16).min(self.width);
                let py1 = (py + ph + 18).min(self.bar_y);
                if rects_overlap(ux0, dy0, ux1 - ux0, dy1 - dy0, px0, py0, px1 - px0, py1 - py0) {
                    if px0 < ux0 { ux0 = px0; expanded = true; }
                    if py0 < dy0 { dy0 = py0; expanded = true; }
                    if px1 > ux1 { ux1 = px1; expanded = true; }
                    if py1 > dy1 { dy1 = py1; expanded = true; }
                }
            }
            // If expanded region covers >80% of the desktop, fall back to full redraw.
            if (ux1 - ux0) * (dy1 - dy0) * 5 >= self.width * self.bar_y * 4 {
                self.redraw_all(sh);
                return;
            }
        }

        if dy1 > dy0 {
            let dw = ux1 - ux0;
            let dh = dy1 - dy0;
            self.restore_wallpaper_rect(ux0, dy0, dw, dh);
            self.draw_desktop_icons();
            if !self.has_maximized_window() && !self.tablet_mode {
                if self.sidebar_w > 0 && ux1 > self.width.saturating_sub(self.sidebar_w) {
                    self.draw_sidebar_full();
                }
                self.draw_floating_gadgets();
            }
            for &id in &order[..n] {
                if self.minimized[id.index()] || self.win_workspace[id.index()] != self.active_workspace {
                    continue;
                }
                let wr = self.rects[id.index()];
                let wx0 = wr.x.saturating_sub(14);
                let wy0 = wr.y.saturating_sub(10);
                let wx1 = (wr.x + wr.w + 16).min(self.width);
                let wy1 = (wr.y + wr.h + 18).min(self.bar_y);
                if rects_overlap(ux0, dy0, dw, dh, wx0, wy0, wx1 - wx0, wy1 - wy0) {
                    self.draw_window(id, sh);
                }
            }
            if self.menu_open {
                let mx0 = self.menu_x.saturating_sub(14);
                let my0 = self.menu_y.saturating_sub(10);
                let mx1 = (self.menu_x + self.menu_w + 16).min(self.width);
                let my1 = (self.menu_y + self.menu_h + 18).min(self.bar_y);
                if rects_overlap(ux0, dy0, dw, dh, mx0, my0, mx1 - mx0, my1 - my0) {
                    self.draw_start_menu_inner();
                }
            }
            if self.toast.is_some() {
                self.draw_toast();
            }
            if let Some(kind) = self.tray_popup {
                let (px, py, pw, ph) = self.tray_popup_rect(kind);
                let px0 = px.saturating_sub(14);
                let py0 = py.saturating_sub(10);
                let px1 = (px + pw + 16).min(self.width);
                let py1 = (py + ph + 18).min(self.bar_y);
                if rects_overlap(ux0, dy0, dw, dh, px0, py0, px1 - px0, py1 - py0) {
                    self.draw_tray_popup();
                }
            }
            self.present_rect(ux0, dy0, dw, dh);
        }
        if touches_taskbar {
            self.draw_taskbar_full();
            self.present_rect(0, self.bar_y, self.width, self.bar_h);
        }
    }

    pub fn redraw_all(&mut self, sh: &Shell) {
        crate::perf::inc_redraw_all();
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
        if self.flip3d.is_some() {
            self.draw_flip3d(sh);
            self.present_rect(0,0,self.width,self.height);
            return;
        }
        if self.is_tablet_start_visible() {
            self.draw_tablet_start_screen();
            if self.is_hyper() {
                self.draw_hyper_top_bar();
                self.draw_hyper_dock();
                if self.hyper_quick_open { self.draw_hyper_quick_settings(); }
                if self.hyper_notif_open { self.draw_hyper_notifications(); }
            } else {
                self.draw_taskbar_full();
                self.draw_tray_popup();
            }
            self.draw_toast();
            // #70: Subtle dim backdrop behind modal dialogs in Hyper
            if self.dialog.is_some() {
                self.fill_rect_alpha(0, 0, self.width, self.height, (0, 0, 0), 96);
            }
            self.draw_dialog_box();
            self.draw_files_overlay();
            self.present_rect(0, 0, self.width, self.height);
            return;
        }
        self.restore_wallpaper_rect(0, 0, self.width, if self.is_hyper() { self.height } else { self.bar_y });
        if self.is_hyper() {
            if !self.has_maximized_window() {
                if !self.hyper_widgets_hidden {
                    self.draw_hyper_widgets();
                }
                self.draw_hyper_right_icons();
            }
            let (order, n) = self.snapshot_z_order();
            for &id in &order[..n] {
                if self.win_workspace[id.index()] == self.active_workspace {
                    self.draw_window(id, sh);
                }
            }
            self.draw_snap_preview();
            self.draw_hyper_top_bar();
            self.draw_hyper_dock();
            self.draw_workspace_overview();
            if self.menu_open { self.draw_hyper_drawer(); }
            if self.hyper_quick_open { self.draw_hyper_quick_settings(); }
            if self.hyper_notif_open { self.draw_hyper_notifications(); }
            self.draw_toast();
            self.draw_context_menu();
            self.draw_alt_tab_overlay();
            self.draw_shell_switcher_overlay();
            self.draw_perf_hud_overlay();
            self.draw_app_picker_overlay();
            self.draw_serenity_overlay();
            self.draw_extra_overlay();
            self.draw_dev_center_overlay();
            self.draw_puter_registry_overlay();
            // #70: Subtle dim backdrop behind modal dialogs in Hyper
            if self.dialog.is_some() {
                self.fill_rect_alpha(0, 0, self.width, self.height, (0, 0, 0), 96);
            }
            self.draw_dialog_box();
            self.draw_files_overlay();
            self.draw_gallery();
            self.draw_snip();
            self.present_rect(0, 0, self.width, self.height);
            return;
        }
        self.draw_desktop_icons();
        if !self.has_maximized_window() && !self.tablet_mode {
            self.draw_sidebar_full();
            self.draw_floating_gadgets();
        }
        let (order, n) = self.snapshot_z_order();
        for &id in &order[..n] {
            if self.win_workspace[id.index()] == self.active_workspace {
                self.draw_window(id, sh);
            }
        }
        self.draw_exit();
        self.draw_snap_preview();
        self.draw_workspace_slide();
        self.draw_taskbar_full();
        self.draw_aero_peek(sh);
        self.draw_workspace_overview();
        if self.menu_open { self.draw_start_menu_inner(); }
        self.draw_toast();
        self.draw_tray_popup();
        self.draw_context_menu();
        self.draw_alt_tab_overlay();
        self.draw_shell_switcher_overlay();
        self.draw_perf_hud_overlay();
        self.draw_app_picker_overlay();
        self.draw_serenity_overlay();
        self.draw_extra_overlay();
        self.draw_dev_center_overlay();
        self.draw_puter_registry_overlay();
        self.draw_dialog_box();
        self.draw_files_overlay();
        self.draw_gallery();
        self.draw_snip();
        self.present_rect(0, 0, self.width, self.height);
    }

    pub fn has_active_animations(&self) -> bool {
        if self.screen_mode == ScreenMode::LockScreen {
            return self.lock_stage.is_animated();
        }
        self.aero.exit.is_some()
            || self.flip3d.is_some()
            || self.start_open_tick.is_some()
            || self.taskbar_hover.is_some()
            || self.peek.is_active()
            || self.context_menu.is_some()
            || self.visual.is_transitioning()
            || self.win_anim.iter().any(|&v| v < 255)
    }

    pub fn tray_poll_urgent(&self) -> bool {
        let popup_active = self.screen_mode == ScreenMode::Desktop
            && matches!(
                self.tray_popup,
                Some(TrayPopup::Battery | TrayPopup::Network | TrayPopup::Bluetooth)
            );
        popup_active || self.network.radio.state == crate::drivers::wifi::State::Loading
    }

    pub fn has_pending_notifications(&self) -> bool {
        self.toast.is_some() || self.notifications.is_dirty()
    }

    pub fn tick_animations(&mut self, sh: &Shell) -> bool {
        if self.screen_mode == ScreenMode::LockScreen {
            return self.tick_lock_animation(sh);
        }
        if !self.has_active_animations() {
            return false;
        }
        let mut any = self.advance_exit() | self.animate_flip() | self.advance_start_animation() | self.advance_peek() | self.context_animating() | self.advance_workspace();
        for v in self.win_anim.iter_mut() {
            if *v < 255 {
                *v = if self.visual.reduce_motion { 255 } else { v.saturating_add(44) };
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
        let mut cfg=format!("{}DARK={}\nVOLUME={}\nBRIGHTNESS={}\n",cfg,self.dark_theme as u8,crate::drivers::audio::volume(),self.display_brightness);
        self.visual.save(&mut cfg);
        let _=writeln!(cfg,"POWER={}",self.power_mode);
        let _=writeln!(cfg,"GLASS_AUTO={}\nWALL_MODE={}",u8::from(self.auto_glass),self.wallpaper_collection.placement.key());
        let _=writeln!(cfg,"QUIET={}",u8::from(self.dnd_mode));
        let _=writeln!(cfg,"SCALE={}",self.ui_scale_pct);
        let _=writeln!(cfg,"GADGETS={}",self.sidebar.mask);
        for (i, position) in self.sidebar.floating.iter().enumerate() {
            if let Some((x, y)) = position {
                let _ = writeln!(cfg, "FLOAT{i}={x},{y}");
            }
        }
        for line in self.sidebar.note.split('\n'){let _=writeln!(cfg,"NOTE={}",line);}
        let _=writeln!(cfg,"WELCOME={}", self.welcome.startup as u8);
        let _=writeln!(cfg,"SHELL={}", self.desktop_shell.key());
        let _=writeln!(cfg,"AURORA_FLOAT={}", self.aurora_floating_panel as u8);
        let _=writeln!(cfg,"AURORA_ACCENT={}", self.aurora_accent);
        let _=writeln!(cfg,"HYPER_WIDGETS={}", self.hyper_widget_mask & 0x0F);
        let _=writeln!(cfg,"HYPER_DOCK={},{},{},{},{}", self.hyper_dock_apps[0], self.hyper_dock_apps[1], self.hyper_dock_apps[2], self.hyper_dock_apps[3], self.hyper_dock_apps[4]);
        let _=writeln!(cfg,"TABLET={}", self.tablet_mode as u8);
        let _=writeln!(cfg,"TRANSPARENCY={}\nBLUR={}",self.aero.transparency,self.aero.blur);
        if let Some((r, g, b)) = self.custom_glass_rgb {
            let _ = writeln!(cfg, "GLASS_HEX=#{:02X}{:02X}{:02X}", r, g, b);
        }
        let _=writeln!(cfg,"ICON_COUNT={}",self.icon_positions.len());
        for (i,(x,y)) in self.icon_positions.iter().enumerate(){let _=writeln!(cfg,"ICON{}={},{}",i,x,y);}
        let _ = fat32::save_file_exact(dir, "CONFIG.INI", cfg.as_bytes());
    }

    fn apply_wallpaper_preset_buf(&mut self, idx: usize) -> bool {
        if idx >= wallpapers::FIRST_VISTA {
            let Some(photo) = wallpapers::vista_photo(idx) else { return false; };
            let Ok(data) = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(photo.compressed, 7 * 1024 * 1024) else { return false; };
            let ok = qoi::decode_wallpaper(&data, self.bg_buf, self.width, self.height, Some(self.wallpaper_collection.placement));
            drop(data);
            if !ok { return false; }
            self.active_wallpaper = idx;
            self.wallpaper_collection.vista = true;
            self.sample_wallpaper_color();
            return true;
        }
        let (w, h) = (self.width, self.height);
        if idx == 0 && self.is_aurora() {
            self.apply_shell_default_wallpaper();
            self.active_wallpaper = 0;
            self.wallpaper_collection.vista = false;
            return true;
        }
        if idx == 0 {
            for y in 0..h {
                let row = y * w;
                for x in 0..w {
                    let (r, g, b) = gfx::vista_aurora_pixel(x, y, w, h);
                    self.bg_buf[row + x] = pack_rgb24(r, g, b);
                }
            }
        } else if idx == 1 {
            if !qoi::decode_wallpaper(theme::WALLPAPER_QOI, self.bg_buf, w, h, Some(self.wallpaper_collection.placement)) {
                return false;
            }
        } else {
            for y in 0..h {
                let ty = (y * 255 / h.max(1)) as u32;
                let row = y * w;
                for x in 0..w {
                    let tx = (x * 255 / w.max(1)) as u32;
                    let mix = (tx + ty) / 2;
                    let (r, g, b) = match idx {
                        2 => gfx::lerp_rgb((6, 42, 92), (24, 146, 206), mix),
                        3 => gfx::lerp_rgb((8, 68, 56), (138, 198, 54), mix),
                        4 => (22, 76, 138),
                        5 => (11, 88, 92),
                        6 => gfx::lerp_rgb((14, 34, 72), (34, 88, 146), mix),
                        _ => gfx::lerp_rgb((28, 34, 43), (46, 58, 72), mix),
                    };
                    self.bg_buf[row + x] = pack_rgb24(r, g, b);
                }
            }
        }
        self.active_wallpaper = idx;
        self.wallpaper_collection.vista = false;
        self.sample_wallpaper_color();
        true
    }

    fn load_saved_theme_from_disk(&mut self) {
        self.dnd_mode = false;
        self.display_brightness = 100;
        self.auto_glass = false;
        self.visual=visual::Visual::default();
        self.font.set_ui_growth(0);
        self.wallpaper_collection.placement = qoi::Placement::Fill;
        self.wallpaper_collection.pending = qoi::Placement::Fill;
        self.wallpaper_collection.selected = None;
        if !fat32::is_mounted() { return; }
        let root = fat32::root_cluster();
        let Some(ydir) = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir) else { return; };
        self.power_mode=1;
        self.sidebar=sidebar::Sidebar::default();
        self.reset_aero();
        self.welcome = welcome::Welcome::default();
        self.custom_wallpaper=None;self.dark_theme=false;self.glass_tint=0;crate::drivers::audio::set_volume(80);
        self.desktop_shell = self.session_config.desktop_shell;
        self.tablet_mode = self.session_config.tablet_mode;
        self.sync_sidebar_width();
        self.tablet.start_open = self.tablet_mode;
        let cfg=self.profile_dir().ok().and_then(|d|fat32::find_entry(d,"CONFIG.INI")).or_else(||if self.user_name.eq_ignore_ascii_case("Convidado"){None}else{fat32::find_entry(ydir.first_cluster,"CONFIG.INI")});
        let Some(cfg_entry)=cfg else{
            if self.active_wallpaper != 0 {
                let _ = self.apply_wallpaper_preset_buf(0);
            }
            return;
        };
        let Ok(bytes) = fat32::read_file(&cfg_entry, 2048) else {
            if self.active_wallpaper != 0 {
                let _ = self.apply_wallpaper_preset_buf(0);
            }
            return;
        };
        let Ok(txt) = core::str::from_utf8(&bytes) else {
            if self.active_wallpaper != 0 {
                let _ = self.apply_wallpaper_preset_buf(0);
            }
            return;
        };
        let mut preset: Option<usize> = None;
        let mut custom_name: Option<&str> = None;
        let mut notes=0;
        for line in txt.lines() {
            if let Some(text)=line.strip_prefix("NOTE="){
                if notes<6{
                    if notes>0{self.sidebar.note.push('\n');}
                    self.sidebar.note.extend(text.chars().take(60));
                    notes+=1;
                }
                continue;
            }
            let l = line.trim();
            if let Some((key, value)) = l.split_once('=') {
                if let (Some(i), Some((x, y))) = (
                    key.strip_prefix("FLOAT").and_then(|i| i.parse::<usize>().ok()),
                    value.split_once(','),
                ) {
                    if let (Some(position), Ok(x), Ok(y)) =
                        (self.sidebar.floating.get_mut(i), x.parse::<usize>(), y.parse::<usize>())
                    {
                        *position = Some((x.min(self.width.saturating_sub(136)), y.min(self.bar_y.saturating_sub(148))));
                    }
                }
            }
            if let Some(mask)=l.strip_prefix("GADGETS=").and_then(|v|v.parse::<u8>().ok()){self.sidebar.mask=mask&63;}
            if let Some(mode)=l.strip_prefix("POWER=").and_then(|v|v.parse::<u8>().ok()){self.power_mode=mode.min(2);}
            self.load_aero_field(l);
            if let Some((key,value))=l.split_once('='){self.visual.load(key,value);}
            if let Some(v)=l.strip_prefix("GLASS_AUTO="){self.auto_glass=v=="1";}
            if let Some(v)=l.strip_prefix("WALL_MODE=") {
                self.wallpaper_collection.placement=qoi::Placement::parse(v);
                self.wallpaper_collection.pending=self.wallpaper_collection.placement;
            }
            if let Some(v)=l.strip_prefix("QUIET="){self.dnd_mode=v=="1";}
            if let Some(v)=l.strip_prefix("WELCOME="){self.welcome.startup=v!="0";}
            if let Some(v)=l.strip_prefix("SHELL="){
                self.desktop_shell = DesktopShell::parse(v);
                self.sync_sidebar_width();
            }
            if let Some(v)=l.strip_prefix("AURORA_FLOAT="){
                self.aurora_floating_panel = v != "0";
            }
            if let Some(n)=l.strip_prefix("AURORA_ACCENT=").and_then(|v|v.parse::<usize>().ok()){
                self.aurora_accent = n % aurora::AURORA_ACCENTS.len();
            }
            if let Some(n)=l.strip_prefix("HYPER_WIDGETS=").and_then(|v|v.parse::<u8>().ok()) { self.hyper_widget_mask = n & 0x0F; }
            if let Some(v)=l.strip_prefix("HYPER_DOCK=") {
                let mut pins = [u8::MAX; 5];
                let mut used = [false; 16];
                let mut count = 0;
                for part in v.split(',') {
                    if count == pins.len() { break; }
                    if let Ok(id) = part.parse::<u8>() {
                        if (id as usize) < used.len() && !used[id as usize] {
                            pins[count] = id;
                            used[id as usize] = true;
                            count += 1;
                        }
                    }
                }
                self.hyper_dock_apps = pins;
            }
            if let Some(v)=l.strip_prefix("TABLET="){
                self.tablet_mode = v == "1";
                self.sync_sidebar_width();
                self.tablet.start_open = self.tablet_mode;
            }
            if let Some(v)=l.strip_prefix("DARK="){self.dark_theme=v=="1";}
            if let Some(v)=l.strip_prefix("BRIGHTNESS=").and_then(|v|v.parse::<u8>().ok()){self.display_brightness=v.clamp(35,100);}
            if let Some(n)=l.strip_prefix("SCALE=").and_then(|v|v.parse::<usize>().ok()){self.ui_scale_pct=n.clamp(100,200);}
            if let Some(n)=l.strip_prefix("VOLUME=").and_then(|v|v.parse::<u8>().ok()){crate::drivers::audio::set_volume(n.min(100));}
            if let Some(val) = l.strip_prefix("WALLPAPER=") {
                if let Ok(n) = val.trim().parse::<usize>() {
                    preset = Some(n);
                }
            } else if let Some(val) = l.strip_prefix("GLASS=") {
                if let Ok(n) = val.trim().parse::<usize>() {
                    self.glass_tint = n % extras::GLASS_PALETTES.len();
                }
            } else if let Some(val) = l.strip_prefix("GLASS_HEX=") {
                if let Some(rgb) = wallpapers::parse_hex_rgb(val.trim()) {
                    self.custom_glass_rgb = Some(rgb);
                    self.hex_input = format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2);
                }
            } else if let Some(val) = l.strip_prefix("CUSTOM_WP=") {
                let v = val.trim();
                if !v.is_empty() { custom_name = Some(v); }
            }
        }
        self.font.set_ui_growth(self.visual.text);
        if custom_name.is_some_and(|name| self.apply_custom_wallpaper(name)) { return; }
        self.apply_wallpaper_preset_buf(preset.unwrap_or(0));
    }

    fn apply_custom_wallpaper(&mut self, name: &str) -> bool {
        let root = fat32::root_cluster();
        let entry = fat32::file_location(name).ok()
            .and_then(|(dir, file)| fat32::find_entry(dir, file))
            .or_else(|| fat32::find_entry(root, "YASMIN")
                .and_then(|dir| fat32::find_entry(dir.first_cluster, name)))
            .or_else(|| fat32::find_entry(root, name));
        let Some(entry) = entry else { return false };
        let Ok(bytes) = fat32::read_complete(&entry, 2 * 1024 * 1024) else { return false };
        let image = qoi::decode_image_auto(&bytes);
        drop(bytes);
        let Some(image) = image else { return false };
        qoi::fill_bg_from_image(self.bg_buf, self.width, self.height, &image);
        drop(image);
        self.custom_wallpaper = Some(name.into());
        self.active_wallpaper = 99;
        self.sample_wallpaper_color();
        true
    }

    pub fn apply_wallpaper_preset(&mut self, idx: usize, sh: &Shell) {
        let previous=self.wallpaper_collection.placement;
        self.wallpaper_collection.placement=self.wallpaper_collection.pending;
        if !self.apply_wallpaper_preset_buf(idx) {
            self.wallpaper_collection.placement=previous;
            self.show_toast("Papel de Parede", "Não foi possível carregar a imagem.");
            self.redraw_all(sh);
            return;
        }
        self.custom_wallpaper = None;
        self.finish_wallpaper_draft();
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
        if self.tray_popup == Some(TrayPopup::QuickSettings) { return; }
        if self.tray_popup==Some(TrayPopup::Audio)&&delta!=0{self.volume_step(delta<0,sh);return;}
        if self.tray_popup==Some(TrayPopup::Network){self.scroll_network(delta,sh);return;}
        if matches!(self.tray_popup,Some(TrayPopup::Notifications|TrayPopup::Bluetooth)){self.scroll_messages(delta,sh);return;}
        if self.flip3d.is_some(){self.rotate_flip(delta<0,sh);return;}
        if self.picker_scroll(delta,sh){return;}
        if self.screen_mode != ScreenMode::Desktop || delta == 0 { return; }
        if self.menu_open && self.is_aurora() {
            self.scroll_start_rows(delta, sh);
            return;
        }
        if self.handle_tablet_scroll(delta, sh) || self.scroll_theme_gallery(delta, sh) {
            return;
        }
        if self.top_visible_window() == Some(WindowId::TaskManager) {
            self.monitor_scroll(delta, sh);
        } else if self.top_visible_window() == Some(WindowId::Explorer) {
            self.explorer_scroll(delta,sh);
        } else if let Some(WindowId::App(slot)) = self.top_visible_window() {
            if let Some(pid) = app_host::push_event(slot, AppEvent::MouseWheel(delta)) {
                crate::sched::wake_pid(pid);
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
            self.redraw_notepad_only(sh);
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

    pub fn open_or_focus(&mut self, id: WindowId, sh: &Shell) {
        let idx = id.index();
        self.clear_transition(id);
        let was_hidden = self.minimized[idx] || !self.z_order.contains(&id);
        self.minimized[idx] = false;
        if let WindowId::App(slot) = id {
            crate::sched::set_window_efficiency_mode(slot, false);
        }
        self.win_workspace[idx] = self.active_workspace;
        if self.tablet_mode {
            self.tablet.start_open = false;
            self.tablet.power_menu = false;
            if !self.maximized[idx] && id != WindowId::RunDialog && id != WindowId::Osk {
                self.saved_rects[idx] = self.rects[idx];
                self.rects[idx] = if self.is_hyper() {
                    let top = hyper::HYPER_TOP_H;
                    let bot = hyper::HYPER_DOCK_H + hyper::HYPER_DOCK_MARGIN_B + 4;
                    WindowRect { x: 0, y: top, w: self.width, h: self.height.saturating_sub(top + bot) }
                } else {
                    WindowRect { x: 0, y: 0, w: self.width, h: self.bar_y }
                };
                self.maximized[idx] = true;
                if let WindowId::App(slot) = id {
                    self.sync_app_size(slot);
                }
            }
        } else if self.is_hyper() && !self.maximized[idx] && self.rects[idx].y < hyper::HYPER_TOP_H {
            self.rects[idx].y = hyper::HYPER_TOP_H + 6;
        }
        if was_hidden {
            self.win_anim[idx] = if self.visual.reduce_motion{255}else{36};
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
        self.begin_exit(id,false);
        self.minimized[id.index()] = false;
        self.maximized[id.index()] = false;
        if id == WindowId::Notepad { self.notepad.open_menu = None; }
        self.z_order.retain(|&w| w != id);
        if self.tablet_mode && !self.z_order.iter().any(|&w| !self.minimized[w.index()] && self.win_workspace[w.index()] == self.active_workspace) {
            self.tablet.start_open = true;
        }
        self.redraw_all(sh);
    }

    fn toggle_maximize(&mut self, id: WindowId, sh: &Shell) {
        let idx = id.index();
        if self.maximized[idx] {
            self.rects[idx] = self.saved_rects[idx];
            self.maximized[idx] = false;
        } else {
            self.saved_rects[idx] = self.rects[idx];
            self.rects[idx] = if self.is_hyper() {
                let top = hyper::HYPER_TOP_H;
                let bot = hyper::HYPER_DOCK_H + hyper::HYPER_DOCK_MARGIN_B + 4;
                WindowRect { x: 0, y: top, w: self.width, h: self.height.saturating_sub(top + bot) }
            } else {
                WindowRect { x: 0, y: 0, w: self.width, h: self.bar_y }
            };
            self.maximized[idx] = true;
        }
        if let WindowId::App(slot) = id {
            self.sync_app_size(slot);
        }
        self.redraw_all(sh);
    }

    pub fn sync_app_size(&self, slot: usize) {
        let r = self.rects[WindowId::App(slot).index()];
        if let Some(pid) = app_host::resize_canvas(slot, r.w.saturating_sub(18), r.h.saturating_sub(40)) {
            crate::sched::wake_pid(pid);
        }
    }

    pub fn move_window(&mut self, id: WindowId, new_x: usize, new_y: usize, sh: &Shell) {
        let idx = id.index();
        if self.maximized[idx] { return; }
        let old = self.rects[idx];
        let min_y = if self.is_hyper() { hyper::HYPER_TOP_H } else { 0 };
        let max_bottom = if self.is_hyper() {
            self.height.saturating_sub(hyper::HYPER_DOCK_H + hyper::HYPER_DOCK_MARGIN_B + 4)
        } else {
            self.bar_y
        };
        let cx = new_x.min(self.width.saturating_sub(old.w));
        let cy = new_y.max(min_y).min(max_bottom.saturating_sub(old.h).max(min_y));
        if cx == old.x && cy == old.y { return; }

        self.rects[idx].x = cx;
        self.rects[idx].y = cy;

        if self.is_hyper() {
            self.redraw_all(sh);
            return;
        }

        let ux0 = old.x.min(cx).saturating_sub(14);
        let uy0 = old.y.min(cy).saturating_sub(10);
        let ux1 = (old.x + old.w + 16).max(cx + old.w + 16).min(self.width);
        let uy1 = (old.y + old.h + 18).max(cy + old.h + 18).min(self.bar_y);

        self.restore_wallpaper_rect(ux0, uy0, ux1.saturating_sub(ux0), uy1.saturating_sub(uy0));
        self.draw_desktop_icons();
        if !self.has_maximized_window() && self.sidebar_w > 0 && ux1 >= self.width.saturating_sub(self.sidebar_w) { self.draw_sidebar_full(); }
        let (order, n) = self.snapshot_z_order();
        for &wid in &order[..n] {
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
        let (min_w,min_h) = match id { WindowId::Personalize => (528usize,396usize), WindowId::SysMonitor => (520,470), WindowId::Explorer => (520,400), WindowId::ControlPanel => (480,300), _ => (260,190) };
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

        let min_y = if self.is_hyper() { hyper::HYPER_TOP_H } else { 0 };
        let max_bottom = if self.is_hyper() {
            self.height.saturating_sub(hyper::HYPER_DOCK_H + hyper::HYPER_DOCK_MARGIN_B + 4)
        } else {
            self.bar_y
        };
        let fx = (nx.max(0) as usize).min(self.width.saturating_sub(min_w));
        let fy = (ny.max(min_y as isize) as usize).min(max_bottom.saturating_sub(min_h).max(min_y));
        let fw = (nw as usize).clamp(min_w, self.width.saturating_sub(fx));
        let fh = (nh as usize).clamp(min_h, max_bottom.saturating_sub(fy).max(min_h));

        if fx == old.x && fy == old.y && fw == old.w && fh == old.h {
            return;
        }
        self.rects[idx] = WindowRect { x: fx, y: fy, w: fw, h: fh };

        if self.is_hyper() {
            self.redraw_all(sh);
            return;
        }

        let ux0 = old.x.min(fx).saturating_sub(14);
        let uy0 = old.y.min(fy).saturating_sub(10);
        let ux1 = (old.x + old.w + 16).max(fx + fw + 16).min(self.width);
        let uy1 = (old.y + old.h + 18).max(fy + fh + 18).min(self.bar_y);

        self.restore_wallpaper_rect(ux0, uy0, ux1.saturating_sub(ux0), uy1.saturating_sub(uy0));
        self.draw_desktop_icons();
        if !self.has_maximized_window() && self.sidebar_w > 0 && ux1 >= self.width.saturating_sub(self.sidebar_w) { self.draw_sidebar_full(); }
        let (order, n) = self.snapshot_z_order();
        for &wid in &order[..n] {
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

    pub fn handle_hover(&mut self, mx: usize, my: usize, sh: &Shell) {
        if self.screen_mode != ScreenMode::Desktop { return; }
        if self.context_menu.is_some() {
            self.context_hover(mx,my,sh);
            return;
        }
        if self.menu_open {
            let hover = self.hit_start_menu(mx, my);
            if hover != self.menu_hover {
                if self.is_aurora() {
                    if let Some((false, row @ 50..=68)) = hover {
                        self.start_selected = self.start_offset + row - 50;
                    }
                }
                self.menu_hover = hover;
                self.redraw_region(
                    self.menu_x.saturating_sub(14),
                    self.menu_y.saturating_sub(10),
                    self.menu_w + 28,
                    self.menu_h + 24,
                    sh,
                );
            }
            return;
        }
        if self.dialog.is_some() { return; }

        if self.tray_popup.is_some(){return;}
        if self.is_tablet_start_visible() {
            if my < self.bar_y {
                self.handle_tablet_hover(mx, my, sh);
            } else {
                let mut new_tb_hover = None;
                for i in 0..self.taskbar_order.len() {
                    if self.taskbar_button_rect(i).contains(mx, my) {
                        new_tb_hover = Some(i);
                        break;
                    }
                }
                if new_tb_hover != self.taskbar_hover {
                    self.taskbar_hover = new_tb_hover;
                    self.redraw_taskbar_only();
                }
            }
            return;
        }
        if let Some(id) = self.peek_hover(mx,my) {
            let hover = self.taskbar_order.iter().position(|&w| w == id);
            if self.taskbar_hover != hover {
                self.taskbar_hover = hover;
                self.redraw_all(sh);
            }
            return;
        }
        let hot=self.caption_at(mx,my);
        if hot!=self.caption_hot {
            let old = self.caption_hot;
            self.caption_hot = hot;
            let mut bx0 = self.width;
            let mut by0 = self.bar_y;
            let mut bx1 = 0usize;
            let mut by1 = 0usize;
            for item in [old, hot].into_iter().flatten() {
                let r = self.rects[item.0.index()];
                bx0 = bx0.min(r.x.saturating_sub(14));
                by0 = by0.min(r.y.saturating_sub(10));
                bx1 = bx1.max((r.x + r.w + 16).min(self.width));
                by1 = by1.max((r.y + r.h + 18).min(self.bar_y));
            }
            if bx1 > bx0 && by1 > by0 {
                self.redraw_region(bx0, by0, bx1 - bx0, by1 - by0, sh);
            }
            if !self.is_hyper() && let Some((id, 1)) = hot {
                self.open_snap_layouts(id, sh);
            }
        }
        if self.top_visible_window()==Some(WindowId::Explorer) && self.tray_popup.is_none() {
            self.explorer_hover(mx,my,sh);
        }
        if self.is_hyper() {
            return;
        }
        // Hover Aero Peek na barra de tarefas
        let mut new_tb_hover = None;
        if my >= self.bar_y {
            for i in 0..self.taskbar_order.len() {
                if self.taskbar_button_rect(i).contains(mx, my) {
                    new_tb_hover = Some(i);
                    break;
                }
            }
        }
        if new_tb_hover != self.taskbar_hover {
            self.taskbar_hover = new_tb_hover;
            if self.peek_is_showing() {
                self.redraw_all(sh);
            } else {
                self.redraw_taskbar_only();
            }
        }

        // Hover azul-vidro estilo Vista nos icones da Area de Trabalho (so quando nao coberto por janela!)
        let mut new_icon = None;
        if my < self.bar_y && !self.visual.hide_icons {
            let covered = self.z_order.iter().any(|&id| !self.minimized[id.index()]
                && self.win_workspace[id.index()] == self.active_workspace
                && self.rects[id.index()].contains(mx, my));
            if !covered {
                for i in 0..DESKTOP_ICONS.len() {
                    if self.icon_rect(i).contains(mx, my) { new_icon = Some(i); break; }
                }
            }
        }
        if new_icon != self.hover_icon {
            let old = self.hover_icon;
            self.hover_icon = new_icon;
            let mut ix0 = self.width;
            let mut iy0 = self.bar_y;
            let mut ix1 = 0usize;
            let mut iy1 = 0usize;
            for idx in [old, new_icon].into_iter().flatten() {
                let r = self.icon_rect(idx);
                ix0 = ix0.min(r.x.saturating_sub(6));
                iy0 = iy0.min(r.y.saturating_sub(6));
                ix1 = ix1.max((r.x + r.w + 6).min(self.width));
                iy1 = iy1.max((r.y + r.h + 6).min(self.bar_y));
            }
            if ix1 > ix0 && iy1 > iy0 {
                self.redraw_region(ix0, iy0, ix1 - ix0, iy1 - iy0, sh);
            }
        }
    }

    pub fn handle_left_click(&mut self, mx: usize, my: usize, sh: &mut Shell) -> ClickAction {
        let close_thumb = self.peek_close_hit(mx, my);
        let thumbnail = self.peek_hit(mx,my);
        let dismiss_thumb = self.peek_is_showing();
        self.dismiss_peek();
        if let Some(id) = close_thumb {
            self.close_window(id, sh);
            return ClickAction::None;
        }
        if let Some(id) = thumbnail {
            self.open_or_focus(id,sh);
            return ClickAction::None;
        }
        if dismiss_thumb { self.redraw_all(sh); }
        if self.screen_mode == ScreenMode::Oobe {
            self.handle_oobe_click(mx, my, sh);
            return ClickAction::None;
        }
        if self.screen_mode == ScreenMode::LockScreen {
            self.handle_lock_click(mx, my, sh);
            return ClickAction::None;
        }
        if self.click_workspace_overview(mx,my,sh){return ClickAction::None;}
        if self.dialog.is_some() {
            if self.handle_dialog_click(mx, my) { self.redraw_all(sh); }
            return ClickAction::None;
        }
        if self.handle_serenity_click(mx, my, sh) || self.handle_extra_click(mx, my, sh) || self.handle_dev_center_click(mx, my, sh) || self.handle_puter_registry_click(mx, my, sh) {
            return ClickAction::None;
        }

        if self.files_click(mx,my,sh){return ClickAction::None;}
        if let Some(act) = self.handle_tray_popup_click(mx, my, sh) {
            return act;
        }

        if let Some(action) = self.hit_context_menu(mx, my) {
            if action==overlay::ContextAction::DesktopView {
                self.context_hover(mx,my,sh);
                return ClickAction::None;
            }
            self.context_menu = None;
            self.redraw_all(sh);
            return self.execute_context_action(action,sh);
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            self.redraw_all(sh);
        }

        if self.is_tablet_start_visible() {
            if self.is_hyper() {
                // Only handle Hyper top bar / dock / popups while tablet start is visible
                if my < hyper::HYPER_TOP_H
                    || self.hyper_quick_open
                    || self.hyper_notif_open
                    || self.hyper_dock_rect().contains(mx, my)
                {
                    if let Some(action) = self.handle_hyper_click(mx, my, sh) {
                        return action;
                    }
                }
            }
            if my < self.bar_y {
                if let Some(action) = self.handle_tablet_click(mx, my, sh) {
                    return action;
                }
            }
        } else if let Some(action) = self.handle_hyper_click(mx, my, sh) {
            return action;
        }
        if !self.tablet_mode && !self.menu_open && self.click_sidebar(mx,my,sh){return ClickAction::None;}
        if !self.is_hyper() && mx <= 48 && my >= self.bar_y.saturating_sub(10) {
            self.toggle_start(sh);
            return ClickAction::None;
        }
        if !self.is_hyper() && self.menu_open {
            if let Some(action)=self.start_click(mx,my,sh){return action;}
        }

        // 3. Barra de Tarefas (Quick Launch + Bandeja Interativa + Botoes — Aero/Aurora)
        if !self.is_hyper() && my >= self.bar_y {
            if self.handle_tray_icon_click(mx, sh) { return ClickAction::None; }
            if self.desktop_shell == DesktopShell::Aero {
                if mx >= 50 && mx <= 74 { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); return ClickAction::None; }
                if mx >= 75 && mx <= 97 { self.open_or_focus(WindowId::Console, sh); return ClickAction::None; }
                if mx >= 98 && mx <= 120 {
                    return self.launch_internet(sh);
                }
                if mx >= 121 && mx <= 144 { self.step_flip3d(sh); return ClickAction::None; }
            }
            // Seletor de Areas de Trabalho Virtuais [1][2][3][4] (antes da bandeja)
            let ws_x0 = self.width.saturating_sub(self.tray_width() + 52);
            if !(self.is_aurora() && self.width < 800) && (ws_x0..ws_x0 + 48).contains(&mx) {
                let ws = ((mx - ws_x0) / 12).min(3) as u8;
                self.select_workspace(ws,sh);
                return ClickAction::None;
            }
            for (i, &id) in self.taskbar_order.iter().enumerate() {
                if self.taskbar_button_rect(i).contains(mx, my) {
                    if !self.is_tablet_start_visible() && self.top_visible_window() == Some(id) && self.win_workspace[id.index()] == self.active_workspace {
                        self.minimize_window(id, sh);
                    } else {
                        self.open_or_focus(id, sh);
                    }
                    return ClickAction::None;
                }
            }
            return ClickAction::None;
        }

        // 4. Janelas abertas (Z-order frente -> tras)
        let (window_order, window_count) = self.snapshot_z_order();
        let rev_order: Vec<WindowId> = window_order[..window_count].iter().rev().copied().collect();
        for id in rev_order {
            if self.minimized[id.index()] || self.win_workspace[id.index()] != self.active_workspace { continue; }
            let r = self.rects[id.index()];
            if !r.contains(mx, my) { continue; }
            if self.top_visible_window() != Some(id) { self.open_or_focus(id, sh); }

            let border = 8usize;
            let top_h = self.window_top_chrome_h(id);
            if matches!(id, WindowId::Explorer | WindowId::Console) {
                if let Some(i) = Self::tab_buttons(r).iter().position(|b| b.contains(mx, my)) {
                    self.files_key([KeyEvent::NewTab, KeyEvent::NextTab, KeyEvent::CloseTab][i], sh);
                    return ClickAction::None;
                }
            }
            let [minimize, maximize, close] = Self::caption_rects(r);
            if close.contains(mx, my) {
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
            if maximize.contains(mx, my) { self.toggle_maximize(id, sh); return ClickAction::None; }
            if minimize.contains(mx, my) { self.minimize_window(id, sh); return ClickAction::None; }

            if id==WindowId::Explorer && (r.y+30..r.y+top_h).contains(&my){
                self.explorer_navigation_click(mx, my, r, sh);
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
                            (1, 1) => self.notepad.lines.push(format!("-- Yasmin OS {} (Rust AMD64)", crate::OS_VERSION)),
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
                if let Some(idx)=self.explorer_entry_at(r,mx,my) {
                    if !self.select_explorer_entry(idx) { self.redraw_all(sh); return ClickAction::None; }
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
                else {self.explorer_click(r,mx,my,sh);}
                return ClickAction::None;
            }

            // Cards clicaveis na Central de Boas-Vindas
            if id == WindowId::SysMonitor {
                return self.welcome_click(mx, my, r, sh);
            }

            // Cliques no Painel de Controle e Yasmin Update
            if id == WindowId::ControlPanel {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                self.handle_control_panel_click(mx, my, bx, bby, bw, r.h.saturating_sub(top_h + border), sh);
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
            if matches!(id, WindowId::TaskManager | WindowId::ResMon) {
                self.monitor_click(id, mx, my, r.x + border, r.y + top_h,
                    r.w.saturating_sub(border * 2), r.h.saturating_sub(top_h + border), sh);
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
            if id == WindowId::CalendarApp {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby {
                    return self.handle_calendar_click(mx - bx, my - bby, bw, sh);
                }
                return ClickAction::None;
            }
            if id == WindowId::DefragApp {
                let (bx, bby) = (r.x + border, r.y + top_h);
                if mx >= bx && my >= bby {
                    return self.handle_defrag_click(mx - bx, my - bby, sh);
                }
                return ClickAction::None;
            }
            if id == WindowId::NewsApp {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby { return self.handle_news_click(mx - bx, my - bby, bw, sh); }
                return ClickAction::None;
            }
            if id == WindowId::StickyNote {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby { return self.handle_sticky_click(mx - bx, my - bby, bw, sh); }
                return ClickAction::None;
            }
            if id == WindowId::RestoreApp {
                let (bx, bby) = (r.x + border, r.y + top_h);
                if mx >= bx && my >= bby { return self.handle_restore_click(mx - bx, my - bby, sh); }
                return ClickAction::None;
            }
            if id == WindowId::SlidesApp {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby { return self.handle_slides_click(mx - bx, my - bby, bw, sh); }
                return ClickAction::None;
            }
            if id == WindowId::SchedulerApp {
                let (bx, bby) = (r.x + border, r.y + top_h);
                if mx >= bx && my >= bby { return self.handle_scheduler_click(mx - bx, my - bby, sh); }
                return ClickAction::None;
            }
            if id == WindowId::PdfReader {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby { return self.handle_pdf_click(mx - bx, my - bby, bw, sh); }
                return ClickAction::None;
            }
            if id == WindowId::RunDialog {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby { return self.handle_run_dialog_click(mx - bx, my - bby, bw, sh); }
                return ClickAction::None;
            }
            if id == WindowId::UsersApp {
                let (bx, bby, bw) = (r.x + border, r.y + top_h, r.w.saturating_sub(border * 2));
                if mx >= bx && my >= bby { return self.handle_users_click(mx - bx, my - bby, bw, sh); }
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
                        self.wallpaper_collection.selected=None;
                        self.sample_wallpaper_color();
                        self.custom_wallpaper=Some(self.photo_name.clone());
                        self.save_theme_config(99, Some(&self.photo_name), self.glass_tint);
                        self.redraw_all(sh);
                    }
                    return ClickAction::None;
                }
            }

            if id == WindowId::Personalize {
                let bx = r.x + border;
                let by = r.y + top_h;
                let bw = r.w.saturating_sub(border * 2);
                let bh = r.h.saturating_sub(top_h + border);
                self.click_wallpaper_panel(mx,my,bx,by,bw,bh,sh);
            }
            return ClickAction::None;
        }

        // 5. Icones da Area de Trabalho (ordem alfabetica A-Z)
        if self.visual.hide_icons { return ClickAction::None; }
        for i in 0..DESKTOP_ICONS.len() {
            if self.icon_rect(i).contains(mx, my) {
                match i {
                    0 => self.open_or_focus(WindowId::SysMonitor, sh),
                    1 => {
                        if let Some(act) = self.try_launch_system_app("CALCWIN.EXE") {
                            return act;
                        }
                    }
                    2 => { self.explorer.refresh(); self.open_or_focus(WindowId::Explorer, sh); }
                    3 => self.open_or_focus(WindowId::Console, sh),
                    4 => return self.launch_search_target("@GIMP", sh),
                    5 => return self.launch_search_target("@LIBREOFFICE", sh),
                    6 => {
                        self.explorer.open_recycle_bin();
                        self.open_or_focus(WindowId::Explorer, sh);
                    }
                    7 => return self.launch_internet(sh),
                    8 => return self.launch_search_target("@OLLAMA", sh),
                    9 => return self.launch_search_target("@QBITTORRENT", sh),
                    10 => return self.launch_search_target("@THUNDERBIRD", sh),
                    11 => return self.launch_search_target("@VLC", sh),
                    12 => {
                        if let Some(act) = self.try_launch_system_app("BROWSER.ELF") {
                            return act;
                        }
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
