//! Modo Tablet / Tela Inicial em blocos (estilo Windows 8 Start Screen / Windows 10 Tablet Mode)
//! com identidade Yasmin OS, rolagem horizontal, todos os apps do sistema e menus rápidos da bandeja.

use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;

use super::{ClickAction, Desktop, ScreenMode, TrayPopup, WindowId, WindowRect};
use crate::{
    arch::cpu_meter,
    drivers::{audio, mouse::MouseSnapshot, rtc, wifi::Battery},
    gui::{gfx, qoi, theme::ThemeAssets},
    memory::pmm,
    net,
    serial::StackStr,
    shell::Shell,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TileIcon {
    Store,
    Firefox,
    AeroDesktop,
    Calendar,
    Mail,
    Folder,
    Photos,
    Media,
    WeatherClock,
    Welcome,
    Writer,
    Browser,
    Notepad,
    File,
    Console,
    Note,
    WinApp,
    Control,
    Meter,
    Drive,
    Clock,
    Recycle,
    User,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LiveKind {
    None,
    Calendar,
    WeatherClock,
    AeroPreview,
    TaskMeter,
    Mail,
    Media,
}

struct TileSpec {
    group: usize,
    col: usize,
    row: usize,
    wide: bool,
    title: String,
    subtitle: String,
    target: String,
    color: (u8, u8, u8),
    icon: TileIcon,
    live: LiveKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TabletHit {
    Tile(usize),
    QuickTray(TrayPopup),
    AeroSwitch,
    PowerBtn,
    PowerOption(usize),
    ScrollLeft,
    ScrollRight,
    ScrollTrack,
    ScrollThumb,
}

pub(super) struct TabletState {
    pub(super) start_open: bool,
    pub(super) scroll_x: usize,
    pub(super) hover: Option<TabletHit>,
    pub(super) power_menu: bool,
    drag_thumb: Option<(usize, usize)>,
    press_tile: Option<(usize, usize, usize, usize)>,
    drag_grid_start: Option<(usize, usize)>,
    dragging_grid: bool,
}

impl Default for TabletState {
    fn default() -> Self {
        Self {
            start_open: true,
            scroll_x: 0,
            hover: None,
            power_menu: false,
            drag_thumb: None,
            press_tile: None,
            drag_grid_start: None,
            dragging_grid: false,
        }
    }
}

struct Metrics {
    grid_y: usize,
    tile: usize,
    gap: usize,
    group_gap: usize,
    margin_x: usize,
    bar_y_scroll: usize,
    scroll_h: usize,
}

impl Metrics {
    fn for_screen(w: usize, bar_y: usize) -> Self {
        let header_h = if bar_y < 560 { 72 } else { 92 };
        let scroll_h = 16usize;
        let bar_y_scroll = bar_y.saturating_sub(scroll_h + 12);
        let avail_h = bar_y_scroll.saturating_sub(header_h + 36);
        let gap = 10usize;
        let tile = ((avail_h.saturating_sub(gap * 2)) / 3).clamp(96, 146);
        let grid_h = tile * 3 + gap * 2;
        let grid_y = header_h + 24 + avail_h.saturating_sub(grid_h) / 2;
        Self {
            grid_y,
            tile,
            gap,
            group_gap: 44,
            margin_x: if w < 900 { 28 } else { 54 },
            bar_y_scroll,
            scroll_h,
        }
    }
}

const GROUP_NAMES: [&str; 4] = [
    "Principais",
    "Produtividade & Internet",
    "Sistema & Ferramentas",
    "Aplicativos Instalados",
];

fn quick_tray_items() -> [(TrayPopup, &'static str); 6] {
    [
        (TrayPopup::Battery, "Bateria"),
        (TrayPopup::Network, "Rede"),
        (TrayPopup::Bluetooth, "Bluetooth"),
        (TrayPopup::Audio, "Som"),
        (TrayPopup::Notifications, "Avisos"),
        (TrayPopup::Clock, "Relógio"),
    ]
}

fn tile_icon_img<'a>(t: &'a ThemeAssets, icon: TileIcon) -> &'a qoi::RgbaImage {
    match icon {
        TileIcon::Store => &t.logo_orb,
        TileIcon::Firefox => &t.firefox,
        TileIcon::AeroDesktop | TileIcon::Welcome => &t.computer,
        TileIcon::Calendar => &t.calendar_bg,
        TileIcon::Mail | TileIcon::Browser => &t.browser,
        TileIcon::Folder => &t.folder,
        TileIcon::Photos => &t.sunset,
        TileIcon::Media => &t.logo_orb,
        TileIcon::WeatherClock => &t.weather,
        TileIcon::Writer => &t.writer,
        TileIcon::Notepad => &t.notepad,
        TileIcon::File => &t.file,
        TileIcon::Console => &t.console,
        TileIcon::Note => &t.note,
        TileIcon::WinApp => &t.winapp,
        TileIcon::Control => &t.control,
        TileIcon::Meter => &t.meter_bg,
        TileIcon::Drive => &t.drive,
        TileIcon::Clock => &t.clock_face,
        TileIcon::Recycle => &t.recycle,
        TileIcon::User => &t.logo_mini,
    }
}

impl Desktop {
    pub fn is_tablet_start_visible(&self) -> bool {
        self.tablet_mode && self.tablet.start_open && self.screen_mode == ScreenMode::Desktop
    }

    pub fn dismiss_tablet_power_menu(&mut self, sh: &Shell) -> bool {
        if self.is_tablet_start_visible() && self.tablet.power_menu {
            self.tablet.power_menu = false;
            self.redraw_all(sh);
            return true;
        }
        false
    }

    pub fn set_tablet_mode(&mut self, enabled: bool, sh: &Shell) {
        self.tablet_mode = enabled;
        self.session_config.tablet_mode = enabled;
        self.menu_open = false;
        self.power_options = false;
        self.context_menu = None;
        self.tray_popup = None;
        self.tablet.power_menu = false;
        self.tablet.drag_thumb = None;
        if enabled {
            self.sidebar_w = 0;
            self.tablet.start_open = true;
            self.tablet.scroll_x = 0;
            self.tablet.hover = None;
        } else {
            self.sync_sidebar_width();
            self.tablet.start_open = false;
        }
        self.save_theme_to_disk();
        self.save_oobe_tablet_pref();
        self.redraw_all(sh);
    }

    fn build_tablet_tiles(&self) -> (Vec<TileSpec>, [usize; 4]) {
        let mut tiles = Vec::with_capacity(48);
        let mut add = |group: usize,
                       col: usize,
                       row: usize,
                       wide: bool,
                       title: &str,
                       subtitle: &str,
                       target: &str,
                       color: (u8, u8, u8),
                       icon: TileIcon,
                       live: LiveKind| {
            tiles.push(TileSpec {
                group,
                col,
                row,
                wide,
                title: String::from(title),
                subtitle: String::from(subtitle),
                target: String::from(target),
                color,
                icon,
                live,
            });
        };

        // ---- Grupo 0: Principais (6 colunas) ----
        add(0, 0, 0, false, "Yasmin Store", "Apps e jogos", "@STORE", (0, 114, 198), TileIcon::Store, LiveKind::None);
        add(0, 1, 0, false, "Mozilla Firefox", "Navegador Web", "@INTERNET", (28, 128, 214), TileIcon::Firefox, LiveKind::None);
        add(0, 2, 0, true, "Clima & Relógio", "Hora local", "@CLOCK", (38, 134, 232), TileIcon::WeatherClock, LiveKind::WeatherClock);
        add(0, 4, 0, true, "Yasmin Mail", "Mensagens", "@MAIL", (18, 138, 62), TileIcon::Mail, LiveKind::Mail);

        add(0, 0, 1, false, "Explorador", "Arquivos C:\\", "files", (104, 56, 204), TileIcon::Folder, LiveKind::None);
        add(0, 1, 1, false, "Galeria de Fotos", "Imagens", "@PHOTOS", (214, 82, 34), TileIcon::Photos, LiveKind::None);
        add(0, 2, 1, true, "Calendário", "Agenda", "@CALENDAR", (14, 148, 36), TileIcon::Calendar, LiveKind::Calendar);
        add(0, 4, 1, true, "Media Player", "Música e mídia", "@MEDIA", (118, 54, 198), TileIcon::Media, LiveKind::Media);

        add(0, 0, 2, true, "Área de Trabalho", "Voltar ao Modo Aero", "@AERO_MODE", (18, 110, 132), TileIcon::AeroDesktop, LiveKind::AeroPreview);
        add(0, 2, 2, false, "Boas-Vindas", "Visão geral", "welcome", (0, 132, 146), TileIcon::Welcome, LiveKind::None);
        add(0, 3, 2, false, "Painel de Controle", "Configurações", "@CONTROLPANEL", (96, 52, 188), TileIcon::Control, LiveKind::None);
        add(0, 4, 2, false, "Personalizar", "Temas e vidro", "@PERSONALIZE", (166, 44, 152), TileIcon::Control, LiveKind::None);
        add(0, 5, 2, false, "Bloco de Notas", "Editor de texto", "notes", (52, 92, 156), TileIcon::Notepad, LiveKind::None);

        // ---- Grupo 1: Produtividade, Mídia & Apps Linux (6 colunas) ----
        add(1, 0, 0, false, "GIMP", "Editor de Imagem", "@GIMP", (134, 72, 184), TileIcon::Photos, LiveKind::None);
        add(1, 1, 0, false, "LibreOffice", "Writer", "@LIBREOFFICE", (36, 98, 206), TileIcon::Writer, LiveKind::None);
        add(1, 2, 0, false, "Ollama IA", "LLM Local", "@OLLAMA", (22, 118, 152), TileIcon::Console, LiveKind::None);
        add(1, 3, 0, false, "qBittorrent", "Torrents Qt6", "@QBITTORRENT", (42, 126, 208), TileIcon::Browser, LiveKind::None);
        add(1, 4, 0, false, "Thunderbird", "E-mail ESR", "@THUNDERBIRD", (28, 86, 174), TileIcon::Mail, LiveKind::None);
        add(1, 5, 0, false, "VLC Media", "Vídeo & Áudio", "@VLC", (222, 108, 22), TileIcon::Media, LiveKind::None);

        add(1, 0, 1, false, "NetSurf Web", "Navegador leve", "@NETSURF", (16, 138, 178), TileIcon::Browser, LiveKind::None);
        add(1, 1, 1, false, "Yasmin Calc", "Planilha CSV", "@CALC", (24, 138, 84), TileIcon::File, LiveKind::None);
        add(1, 2, 1, false, "Yasmin Slides", "Apresentações", "@SLIDES", (206, 92, 34), TileIcon::Photos, LiveKind::None);
        add(1, 3, 1, false, "Leitor de PDF", "Documentos", "@PDF", (186, 40, 56), TileIcon::File, LiveKind::None);
        add(1, 4, 1, false, "Yasmin Code", "IDE BASIC", "@CODE", (82, 48, 156), TileIcon::Console, LiveKind::None);
        add(1, 5, 1, false, "Nota Rápida", "Lembretes", "@STICKY", (196, 138, 22), TileIcon::Note, LiveKind::None);

        add(1, 0, 2, false, "Yasmin WordPad", "Texto rico", "@WORDPAD", (76, 86, 196), TileIcon::File, LiveKind::None);
        add(1, 1, 2, false, "Yasmin News", "Notícias RSS", "@NEWS", (176, 38, 72), TileIcon::Browser, LiveKind::None);
        add(1, 2, 2, false, "Yasmin AI", "Assistente", "@ASSISTANT", (128, 62, 214), TileIcon::Store, LiveKind::None);
        add(1, 3, 2, false, "Calculadora", "Win32 App", "CALCWIN.EXE", (18, 132, 128), TileIcon::WinApp, LiveKind::None);
        add(1, 4, 2, false, "Prompt C:\\", "Terminal", "@CONSOLE", (44, 54, 72), TileIcon::Console, LiveKind::None);
        add(1, 5, 2, false, "Bloco de Notas", "Texto", "notes", (52, 92, 156), TileIcon::Notepad, LiveKind::None);

        // ---- Grupo 2: Sistema & Ferramentas (7 colunas) ----
        add(2, 0, 0, true, "Gerenciador de Tarefas", "CPU e RAM", "@TASKMGR", (30, 82, 148), TileIcon::Meter, LiveKind::TaskMeter);
        add(2, 2, 0, false, "Yasmin Update", "Atualizações", "@UPDATER", (28, 138, 68), TileIcon::Browser, LiveKind::None);
        add(2, 3, 0, false, "Teclado Virtual", "OSK na tela", "@OSK", (78, 72, 184), TileIcon::Console, LiveKind::None);
        add(2, 4, 0, false, "Discos GPT", "Partições", "@DISKMGR", (54, 108, 156), TileIcon::Drive, LiveKind::None);
        add(2, 5, 0, false, "Firewall", "Segurança", "@FIREWALL", (176, 46, 52), TileIcon::Control, LiveKind::None);
        add(2, 6, 0, false, "Monitor Recursos", "Telemetria", "@RESMON", (24, 126, 132), TileIcon::Meter, LiveKind::None);

        add(2, 0, 1, false, "Dispositivos", "Hardware PCI", "@DEVMGR", (38, 86, 142), TileIcon::Welcome, LiveKind::None);
        add(2, 1, 1, false, "Contas", "Usuários", "@USERS", (112, 58, 188), TileIcon::User, LiveKind::None);
        add(2, 2, 1, false, "Yasmin Vault", "Cofre", "@VAULT", (164, 114, 24), TileIcon::Control, LiveKind::None);
        add(2, 3, 1, false, "Índice WEI", "Benchmark", "@WEI", (18, 136, 168), TileIcon::Meter, LiveKind::None);
        add(2, 4, 1, false, "RegEdit", "Registro", "@REGEDIT", (76, 92, 118), TileIcon::Control, LiveKind::None);
        add(2, 5, 1, false, "HexView", "Binários", "@HEXVIEW", (64, 74, 96), TileIcon::File, LiveKind::None);
        add(2, 6, 1, false, "Desfragmentador", "Otimizar disco", "@DEFRAG", (78, 132, 42), TileIcon::Drive, LiveKind::None);

        add(2, 0, 2, false, "Restauração", "Backups", "@RESTORE", (22, 124, 122), TileIcon::Drive, LiveKind::None);
        add(2, 1, 2, false, "Agendador", "Tarefas", "@SCHED", (56, 78, 148), TileIcon::Clock, LiveKind::None);
        add(2, 2, 2, false, "Lupa", "Acessibilidade", "@LUPA", (28, 116, 148), TileIcon::Browser, LiveKind::None);
        add(2, 3, 2, false, "Executar", "Win+R", "@RUN", (88, 62, 138), TileIcon::Console, LiveKind::None);
        add(2, 4, 2, false, "Captura BMP", "PrintScreen", "@CAPTURE", (142, 64, 164), TileIcon::Photos, LiveKind::None);
        add(2, 5, 2, false, "Protetor Tela", "Bolhas Aero", "@SCREENSAVER", (42, 108, 164), TileIcon::Photos, LiveKind::None);
        add(2, 6, 2, false, "Lixeira", "Arquivos", "trash", (72, 82, 98), TileIcon::Recycle, LiveKind::None);

        // ---- Grupo 3: Aplicativos Instalados dinamicamente (.deb / extras) ----
        drop(add);
        let extra_palette: [(u8, u8, u8); 6] = [
            (108, 64, 206),
            (22, 126, 188),
            (32, 144, 88),
            (196, 94, 42),
            (156, 52, 142),
            (54, 106, 162),
        ];
        let mut extra_idx = 0usize;
        for app in &self.installed_apps {
            let already = tiles.iter().any(|t| t.target.eq_ignore_ascii_case(&app.exe_name));
            if already {
                continue;
            }
            let col = extra_idx / 3;
            let row = extra_idx % 3;
            let is_win = app.exe_name.to_ascii_uppercase().ends_with(".EXE");
            let icon = if is_win {
                TileIcon::WinApp
            } else if app.exe_name.starts_with("@DEB:") {
                TileIcon::Store
            } else {
                TileIcon::Console
            };
            let color = extra_palette[extra_idx % extra_palette.len()];
            tiles.push(TileSpec {
                group: 3,
                col,
                row,
                wide: false,
                title: app.name.clone(),
                subtitle: String::from(if is_win { "Windows PE" } else { "Linux / App" }),
                target: app.exe_name.clone(),
                color,
                icon,
                live: LiveKind::None,
            });
            extra_idx += 1;
        }

        let group_cols = [6, 6, 7, extra_idx.div_ceil(3)];
        (tiles, group_cols)
    }

    fn group_x_offset(group: usize, group_cols: &[usize; 4], m: &Metrics) -> usize {
        let mut x = m.margin_x;
        let step = m.tile + m.gap;
        for g in 0..group {
            if group_cols[g] > 0 {
                x += group_cols[g] * step - m.gap + m.group_gap;
            }
        }
        x
    }

    fn total_content_width(group_cols: &[usize; 4], m: &Metrics) -> usize {
        let mut x = m.margin_x;
        let step = m.tile + m.gap;
        let mut any = false;
        for &cols in group_cols {
            if cols > 0 {
                if any {
                    x += m.group_gap;
                }
                x += cols * step - m.gap;
                any = true;
            }
        }
        x + m.margin_x
    }

    fn tile_screen_rect(&self, t: &TileSpec, group_cols: &[usize; 4], m: &Metrics) -> (i32, i32, usize, usize) {
        let gx = Self::group_x_offset(t.group, group_cols, m);
        let step = m.tile + m.gap;
        let wx = gx + t.col * step;
        let sx = wx as i32 - self.tablet.scroll_x as i32;
        let sy = (m.grid_y + t.row * step) as i32;
        let tw = if t.wide { m.tile * 2 + m.gap } else { m.tile };
        (sx, sy, tw, m.tile)
    }

    fn tablet_max_scroll(&self, group_cols: &[usize; 4], m: &Metrics) -> usize {
        Self::total_content_width(group_cols, m).saturating_sub(self.width)
    }

    fn scrollbar_rects(&self, group_cols: &[usize; 4], m: &Metrics) -> (WindowRect, WindowRect, WindowRect, WindowRect) {
        let y = m.bar_y_scroll;
        let h = m.scroll_h;
        let pad = m.margin_x.min(36);
        let arrow_w = 24usize;
        let left_btn = WindowRect { x: pad, y, w: arrow_w, h };
        let right_btn = WindowRect {
            x: self.width.saturating_sub(pad + arrow_w),
            y,
            w: arrow_w,
            h,
        };
        let track_x = left_btn.x + left_btn.w + 4;
        let track_w = right_btn.x.saturating_sub(track_x + 4).max(40);
        let track = WindowRect { x: track_x, y, w: track_w, h };

        let content_w = Self::total_content_width(group_cols, m).max(self.width);
        let max_scroll = content_w.saturating_sub(self.width);
        let thumb_w = if max_scroll == 0 {
            track_w
        } else {
            ((track_w * self.width) / content_w).clamp(52, track_w)
        };
        let travel = track_w.saturating_sub(thumb_w);
        let thumb_x = if max_scroll == 0 {
            track_x
        } else {
            track_x + (self.tablet.scroll_x.min(max_scroll) * travel) / max_scroll
        };
        let thumb = WindowRect { x: thumb_x, y: y + 2, w: thumb_w, h: h.saturating_sub(4) };
        (left_btn, right_btn, track, thumb)
    }

    fn header_controls(&self) -> ([(TrayPopup, WindowRect); 6], WindowRect, WindowRect) {
        let y = 26usize;
        let h = 34usize;
        let mut rx = self.width.saturating_sub(24);
        // User chip sits at far right
        let user_w = (self.user_name.chars().count() * 9 + 52).clamp(108, 172);
        rx = rx.saturating_sub(user_w + 10);

        // Power button (36px)
        let power_btn = WindowRect { x: rx.saturating_sub(36), y, w: 36, h };
        rx = power_btn.x.saturating_sub(8);

        // Aero mode toggle button (112px)
        let aero_btn = WindowRect { x: rx.saturating_sub(112), y, w: 112, h };
        rx = aero_btn.x.saturating_sub(14);

        // 6 quick settings buttons (Clock, Notifications, Audio, Bluetooth, Network, Battery) from right to left
        let items = quick_tray_items();
        let mut out = [(TrayPopup::Battery, WindowRect { x: 0, y: 0, w: 0, h: 0 }); 6];
        for idx in (0..6).rev() {
            let (kind, label) = items[idx];
            let bw = if self.width < 1024 {
                44
            } else {
                (label.chars().count() * 7 + 22).clamp(58, 86)
            };
            let bx = rx.saturating_sub(bw);
            out[idx] = (kind, WindowRect { x: bx, y, w: bw, h });
            rx = bx.saturating_sub(6);
        }
        (out, aero_btn, power_btn)
    }

    fn power_menu_rect(&self, power_btn: WindowRect) -> WindowRect {
        let w = 156usize;
        WindowRect {
            x: (power_btn.x + power_btn.w).saturating_sub(w),
            y: power_btn.y + power_btn.h + 6,
            w,
            h: 98,
        }
    }

    fn draw_tablet_background(&mut self) {
        let aurora = self.is_aurora();
        let (top, bot) = if aurora {
            if self.dark_theme {
                ((20, 26, 36), (18, 42, 66))
            } else {
                ((24, 48, 88), (38, 108, 158))
            }
        } else if self.dark_theme {
            ((12, 20, 38), (24, 14, 48))
        } else {
            ((6, 54, 78), (16, 26, 62))
        };
        self.fill_vgrad(0, 0, self.width, self.bar_y, top, bot);

        // Subtle decorative translucent rings (Plasma Aurora cyan / Windows 8 motif)
        let rings: [(i32, i32, i32, u8); 9] = [
            (180, 110, 62, 18),
            (460, 74, 42, 16),
            (720, 148, 86, 14),
            (1020, 88, 54, 18),
            (1190, 178, 72, 14),
            (120, (self.bar_y as i32) - 96, 84, 16),
            (380, (self.bar_y as i32) - 62, 54, 14),
            (840, (self.bar_y as i32) - 82, 74, 16),
            (1140, (self.bar_y as i32) - 56, 64, 16),
        ];
        let ring_col = if aurora {
            (61, 174, 233)
        } else if self.dark_theme {
            (168, 130, 255)
        } else {
            (110, 208, 232)
        };
        for (cx, cy, r, alpha) in rings {
            let r_outer2 = r * r;
            let r_inner2 = (r - 2).max(1) * (r - 2).max(1);
            let y0 = (cy - r).max(0);
            let y1 = (cy + r).min(self.bar_y as i32 - 1);
            let x0 = (cx - r).max(0);
            let x1 = (cx + r).min(self.width as i32 - 1);
            for py in y0..=y1 {
                let dy = py - cy;
                let dy2 = dy * dy;
                for px in x0..=x1 {
                    let dx = px - cx;
                    let d2 = dx * dx + dy2;
                    if d2 <= r_outer2 && d2 >= r_inner2 {
                        self.blend_px(px as usize, py as usize, ring_col.0, ring_col.1, ring_col.2, alpha);
                    }
                }
            }
        }
    }

    fn fill_vgrad_clipped(
        &mut self,
        x: i32,
        y: i32,
        w: usize,
        h: usize,
        top: (u8, u8, u8),
        bot: (u8, u8, u8),
    ) -> Option<(usize, usize, usize, usize)> {
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = (x + w as i32).min(self.width as i32).max(0) as usize;
        let y1 = (y + h as i32).min(self.bar_y as i32).max(0) as usize;
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        self.fill_vgrad(x0, y0, x1 - x0, y1 - y0, top, bot);
        Some((x0, y0, x1 - x0, y1 - y0))
    }

    fn draw_tile(&mut self, idx: usize, t: &TileSpec, group_cols: &[usize; 4], m: &Metrics) {
        let (sx, sy, tw, th) = self.tile_screen_rect(t, group_cols, m);
        if sx + tw as i32 <= 0 || sx >= self.width as i32 {
            return;
        }
        let aurora = self.is_aurora();
        let pal = self.ui_palette();
        let hovered = self.tablet.hover == Some(TabletHit::Tile(idx));
        let pressed = !self.tablet.dragging_grid
            && self.tablet.press_tile.is_some_and(|(pidx, ..)| pidx == idx);
        let (top, bot) = if aurora {
            let base = gfx::lerp_rgb(pal.surface, t.color, if hovered { 92 } else { 58 });
            if pressed {
                (gfx::lerp_rgb(base, pal.accent, 115), gfx::lerp_rgb(pal.panel_bg, pal.accent, 92))
            } else {
                (gfx::lerp_rgb(base, (255, 255, 255), if hovered { 26 } else { 8 }), gfx::lerp_rgb(pal.surface_alt, t.color, 44))
            }
        } else {
            let t_col = if pressed {
                gfx::lerp_rgb(t.color, (124, 78, 224), 120)
            } else {
                gfx::lerp_rgb(t.color, (255, 255, 255), if hovered { 54 } else { 22 })
            };
            let b_col = if pressed {
                gfx::lerp_rgb(t.color, (48, 24, 108), 110)
            } else {
                gfx::lerp_rgb(t.color, (10, 12, 24), if hovered { 10 } else { 26 })
            };
            (t_col, b_col)
        };
        let Some((cx0, cy0, cw, ch)) = self.fill_vgrad_clipped(sx, sy, tw, th, top, bot) else {
            return;
        };

        // Top gloss band & crisp border (Breeze blue in Aurora, Yasmin purple/white in Aero)
        let border_col = if aurora {
            if pressed || hovered { pal.accent } else { pal.border }
        } else if pressed {
            (196, 152, 255)
        } else if hovered {
            (222, 198, 255)
        } else {
            (255, 255, 255)
        };
        let border_a = if pressed { 255u8 } else if hovered { 235u8 } else if aurora { 145u8 } else { 58u8 };
        self.fill_rect_alpha(cx0, cy0, cw, 1, border_col, border_a);
        self.fill_rect_alpha(cx0, cy0 + ch.saturating_sub(1), cw, 1, border_col, border_a);
        if sx >= 0 {
            self.fill_rect_alpha(cx0, cy0, 1, ch, border_col, border_a);
        }
        if sx + tw as i32 <= self.width as i32 {
            self.fill_rect_alpha(cx0 + cw.saturating_sub(1), cy0, 1, ch, border_col, border_a);
        }
        if hovered || pressed {
            let inner = if pressed { (216, 184, 255) } else { (168, 126, 255) };
            self.fill_rect_alpha(cx0 + 1, cy0 + 1, cw.saturating_sub(2), 1, inner, 220);
            self.fill_rect_alpha(cx0 + 1, cy0 + ch.saturating_sub(2), cw.saturating_sub(2), 1, inner, 220);
        }
        // Subtle diagonal sheen on upper half
        self.fill_rect_alpha(cx0, cy0, cw, ch / 3, (255, 255, 255), if hovered { 26 } else { 14 });

        // Only draw interior graphics/text when comfortably inside horizontal viewport
        if sx < -4 || sx + tw as i32 > self.width as i32 + 4 {
            // Partial clipped edge tile: draw title if visible
            if sx >= 0 && cw > 36 {
                self.draw_text_shadow(
                    cx0 + 10,
                    cy0 + ch.saturating_sub(24),
                    &t.title,
                    12,
                    (255, 255, 255),
                    cw.saturating_sub(16),
                );
            }
            return;
        }
        let ux = sx.max(0) as usize;
        let uy = sy.max(0) as usize;

        match t.live {
            LiveKind::Calendar => {
                let dt = rtc::read_datetime();
                let mut day_s = StackStr::<8>::new();
                let _ = write!(day_s, "{:02}", dt.day);
                let weekday = rtc::weekday_pt(dt.year, dt.month, dt.day);
                let month = rtc::month_short(dt.month);
                self.draw_text_bold(ux + tw.saturating_sub(92), uy + 18, day_s.as_str(), 44, (255, 255, 255), 80);
                self.draw_text_aa(ux + tw.saturating_sub(92), uy + 72, weekday, 12, (226, 255, 234), 84);
                self.draw_text_bold(ux + 16, uy + 22, "Agenda de hoje", 14, (255, 255, 255), tw.saturating_sub(112));
                self.draw_text_aa(ux + 16, uy + 46, &format!("{} {}", month, dt.year), 12, (222, 252, 230), tw.saturating_sub(112));
                let note = self.agenda_note.clone();
                self.draw_text_aa(ux + 16, uy + 68, &note, 11, (236, 255, 240), tw.saturating_sub(112));
            }
            LiveKind::WeatherClock => {
                let dt = rtc::read_datetime();
                let mut ts = StackStr::<12>::new();
                let _ = write!(ts, "{:02}:{:02}", dt.hour, dt.minute);
                let img = &self.theme.weather;
                qoi::blit_fit(self.back_buf, self.width, self.height, img, ux + 16, uy + 20, 62, 62);
                self.draw_text_bold(ux + 92, uy + 18, ts.as_str(), 32, (255, 255, 255), tw.saturating_sub(104));
                let city = self.weather_city.replace('_', " ");
                self.draw_text_aa(ux + 92, uy + 58, &city, 13, (230, 246, 255), tw.saturating_sub(104));
                let wt = self.weather_text.clone();
                self.draw_text_aa(ux + 92, uy + 78, &wt, 11, (214, 238, 255), tw.saturating_sub(104));
            }
            LiveKind::AeroPreview => {
                // Mini stylized Aero wallpaper preview strip inside the tile
                self.fill_vgrad(ux + 12, uy + 12, tw.saturating_sub(24), th.saturating_sub(46), (26, 84, 132), (96, 48, 168));
                self.fill_rect_alpha(ux + 12, uy + th.saturating_sub(42), tw.saturating_sub(24), 8, (10, 18, 32), 210);
                let img = &self.theme.computer;
                qoi::blit_fit(self.back_buf, self.width, self.height, img, ux + 24, uy + 22, 48, 48);
                self.draw_text_bold(ux + 84, uy + 26, "Desktop Aero", 16, (255, 255, 255), tw.saturating_sub(104));
                self.draw_text_aa(ux + 84, uy + 50, "Barra clássica e sidebar", 11, (226, 242, 255), tw.saturating_sub(104));
            }
            LiveKind::TaskMeter => {
                let cpu = cpu_meter::current_percent();
                let ram_mb = pmm::current_stats().map_or(0, |s| s.allocated_by_kernel_bytes / (1024 * 1024));
                let img = &self.theme.meter_bg;
                qoi::blit_fit(self.back_buf, self.width, self.height, img, ux + 16, uy + 22, 56, 56);
                self.draw_text_bold(ux + 86, uy + 22, &format!("CPU: {}%", cpu), 20, (255, 255, 255), tw.saturating_sub(98));
                self.draw_text_aa(ux + 86, uy + 52, &format!("RAM em uso: {} MB", ram_mb), 12, (214, 236, 255), tw.saturating_sub(98));
                // Mini CPU bar
                let bar_w = tw.saturating_sub(104);
                self.fill_rect_alpha(ux + 86, uy + 76, bar_w, 8, (12, 22, 40), 180);
                let fill_w = (bar_w * cpu as usize) / 100;
                if fill_w > 0 {
                    self.fill_rect(ux + 86, uy + 76, fill_w, 8, (168, 130, 255));
                }
            }
            LiveKind::Mail => {
                let img = &self.theme.browser;
                qoi::blit_fit(self.back_buf, self.width, self.height, img, ux + 16, uy + 22, 46, 46);
                self.draw_text_bold(ux + 74, uy + 20, "Caixa de Entrada", 15, (255, 255, 255), tw.saturating_sub(86));
                let draft = self.mail_draft.clone();
                self.draw_text_aa(ux + 74, uy + 44, &draft, 11, (222, 250, 230), tw.saturating_sub(86));
                self.draw_text_aa(ux + 74, uy + 64, &format!("Enviadas: {}", self.mail_sent_count), 11, (206, 245, 218), tw.saturating_sub(86));
            }
            LiveKind::Media => {
                let img = &self.theme.logo_orb;
                qoi::blit_fit(self.back_buf, self.width, self.height, img, ux + 16, uy + 20, 52, 52);
                let status = if self.media_playing { "Tocando agora" } else { "Pronto para reproduzir" };
                self.draw_text_bold(ux + 80, uy + 22, status, 15, (255, 255, 255), tw.saturating_sub(92));
                let track = self.media_track.clone();
                self.draw_text_aa(ux + 80, uy + 46, &track, 11, (238, 224, 255), tw.saturating_sub(92));
                let vol = if audio::is_muted() {
                    String::from("Volume: Mudo")
                } else {
                    format!("Volume: {}%", audio::volume())
                };
                self.draw_text_aa(ux + 80, uy + 66, &vol, 11, (224, 210, 255), tw.saturating_sub(92));
            }
            LiveKind::None => {
                let icon_sz = (th / 2).clamp(40, 58);
                let ix = ux + (tw.saturating_sub(icon_sz)) / 2;
                let iy = uy + (th.saturating_sub(icon_sz + 26)) / 2;
                let img = tile_icon_img(&self.theme, t.icon);
                qoi::blit_fit(self.back_buf, self.width, self.height, img, ix, iy, icon_sz, icon_sz);
            }
        }

        // Bottom-left title label (standard Windows 8 tile label placement)
        self.draw_text_shadow(
            ux + 12,
            uy + th.saturating_sub(24),
            &t.title,
            12,
            (255, 255, 255),
            tw.saturating_sub(24),
        );
        if t.wide && !t.subtitle.is_empty() {
            let sw = self.font.measure_width(&t.subtitle, 10);
            self.draw_text_aa(
                ux + tw.saturating_sub(sw + 12),
                uy + th.saturating_sub(22),
                &t.subtitle,
                10,
                (234, 240, 252),
                sw + 4,
            );
        }
    }

    fn draw_tablet_header(&mut self) {
        let m = Metrics::for_screen(self.width, self.bar_y);
        let aurora = self.is_aurora();
        let pal = self.ui_palette();
        if aurora {
            self.fill_rect_alpha(0, 0, self.width, 72, pal.panel_bg, 110);
            self.fill_rect_alpha(0, 72, self.width, 1, pal.accent, 140);
        }
        self.draw_text_shadow_bold(m.margin_x, 22, if aurora { "Aurora" } else { "Iniciar" }, 34, (255, 255, 255), 220);

        let (quick, aero_btn, power_btn) = self.header_controls();
        let items = quick_tray_items();
        let dt = rtc::read_datetime();

        // Quick settings pills: Battery, Network, Bluetooth, Audio, Notifications, Clock
        for idx in 0..6 {
            let (kind, label) = items[idx];
            let r = quick[idx].1;
            let active = self.tray_popup == Some(kind);
            let hovered = self.tablet.hover == Some(TabletHit::QuickTray(kind));
            let bg = if aurora {
                if active { pal.accent } else if hovered { pal.accent_soft } else { pal.panel_bg }
            } else if active {
                (118, 66, 224)
            } else if hovered {
                (76, 54, 138)
            } else {
                (16, 36, 58)
            };
            self.fill_rect_alpha(r.x, r.y, r.w, r.h, bg, if active || hovered { 232 } else { 182 });
            let edge_top = if aurora { pal.accent } else { (226, 214, 255) };
            let edge_bot = if aurora { pal.border } else { (168, 130, 255) };
            self.fill_rect_alpha(r.x, r.y, r.w, 1, edge_top, if active || hovered { 230 } else { 96 });
            self.fill_rect_alpha(r.x, r.y + r.h - 1, r.w, 1, edge_bot, if active { 230 } else { 64 });

            let caption = match kind {
                TrayPopup::Battery => match self.network.radio.battery {
                    Battery::Reading { percent, .. } => format!("{}%", percent),
                    _ => String::from(label),
                },
                TrayPopup::Network => {
                    if net::status().is_some_and(|s| s.link_up) { String::from("Rede") } else { String::from("Offline") }
                }
                TrayPopup::Audio => {
                    if audio::is_muted() { String::from("Mudo") } else { format!("{}%", audio::volume()) }
                }
                TrayPopup::Notifications => {
                    let n = self.notifications.unread_count();
                    if n > 0 { format!("Avisos ({})", n) } else { String::from(label) }
                }
                TrayPopup::Clock => {
                    let mut s = StackStr::<8>::new();
                    let _ = write!(s, "{:02}:{:02}", dt.hour, dt.minute);
                    String::from(s.as_str())
                }
                TrayPopup::QuickSettings => String::from("Ajustes"),
                TrayPopup::Bluetooth => String::from(label),
            };
            let tw = self.font.measure_width(&caption, 11);
            let tx = r.x + r.w.saturating_sub(tw) / 2;
            self.draw_text_bold(tx, r.y + 10, &caption, 11, (246, 248, 255), r.w.saturating_sub(8));
        }

        // "Modo Aero" switch button
        let aero_hov = self.tablet.hover == Some(TabletHit::AeroSwitch);
        self.fill_rect_alpha(
            aero_btn.x,
            aero_btn.y,
            aero_btn.w,
            aero_btn.h,
            if aero_hov { (134, 82, 240) } else { (98, 52, 198) },
            232,
        );
        self.fill_rect_alpha(aero_btn.x, aero_btn.y, aero_btn.w, 1, (232, 220, 255), 180);
        qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.computer, aero_btn.x + 8, aero_btn.y + 8, 18, 18);
        self.draw_text_bold(aero_btn.x + 31, aero_btn.y + 10, "Modo Aero", 11, (255, 255, 255), aero_btn.w.saturating_sub(36));

        // Power button
        let p_hov = self.tablet.hover == Some(TabletHit::PowerBtn) || self.tablet.power_menu;
        self.fill_rect_alpha(
            power_btn.x,
            power_btn.y,
            power_btn.w,
            power_btn.h,
            if p_hov { (186, 54, 62) } else { (24, 34, 56) },
            218,
        );
        self.fill_rect_alpha(power_btn.x, power_btn.y, power_btn.w, 1, (255, 255, 255), 96);
        let cx = power_btn.x + power_btn.w / 2;
        let cy = power_btn.y + power_btn.h / 2;
        for u in 0usize..15 {
            for v in 0usize..15 {
                let d = u.abs_diff(7).pow(2) + v.abs_diff(7).pow(2);
                if (23..=38).contains(&d) && (v >= 7 || u.abs_diff(7) > 2) {
                    self.fill_rect(cx + u - 7, cy + v - 7, 1, 1, (255, 255, 255));
                }
            }
        }
        self.fill_rect(cx, cy - 7, 2, 7, (255, 255, 255));

        // User name + avatar at top right (matching reference layout)
        let avatar_x = self.width.saturating_sub(56);
        self.fill_rect_alpha(avatar_x - 2, 22, 40, 40, (168, 130, 255), 180);
        self.fill_rect(avatar_x, 24, 36, 36, (34, 26, 64));
        qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_orb, avatar_x + 4, 28, 28, 28);
        let user = self.user_name.clone();
        let uw = self.font.measure_width(&user, 15);
        self.draw_text_shadow_bold(
            avatar_x.saturating_sub(uw + 12),
            28,
            &user,
            15,
            (255, 255, 255),
            120,
        );
        let sub = "Modo Tablet";
        let sw = self.font.measure_width(sub, 10);
        self.draw_text_aa(
            avatar_x.saturating_sub(sw + 12),
            48,
            sub,
            10,
            (196, 178, 248),
            120,
        );

        // Power dropdown menu if open
        if self.tablet.power_menu {
            let pm = self.power_menu_rect(power_btn);
            gfx::draw_soft_shadow(self.back_buf, self.width, self.height, pm.x as i32, pm.y as i32, pm.w as i32, pm.h as i32, self.bar_y, true);
            self.fill_rect(pm.x, pm.y, pm.w, pm.h, (24, 26, 42));
            self.fill_rect(pm.x, pm.y, pm.w, 1, (168, 130, 255));
            for (i, label) in ["Bloquear sessão", "Reiniciar", "Desligar"].iter().enumerate() {
                let ry = pm.y + 4 + i * 30;
                let hov = self.tablet.hover == Some(TabletHit::PowerOption(i));
                if hov {
                    self.fill_rect(pm.x + 3, ry, pm.w - 6, 28, (104, 56, 212));
                }
                self.draw_text_bold(pm.x + 14, ry + 7, label, 12, (248, 248, 255), pm.w - 24);
            }
        }
    }

    fn draw_tablet_scrollbar(&mut self, group_cols: &[usize; 4], m: &Metrics) {
        let (left_btn, right_btn, track, thumb) = self.scrollbar_rects(group_cols, m);
        // Track
        self.fill_rect_alpha(track.x, track.y, track.w, track.h, (8, 18, 32), 156);
        self.fill_rect_alpha(track.x, track.y, track.w, 1, (255, 255, 255), 34);
        // Arrows
        let aurora = self.is_aurora();
        let pal = self.ui_palette();
        for (btn, is_left, hit) in [
            (left_btn, true, TabletHit::ScrollLeft),
            (right_btn, false, TabletHit::ScrollRight),
        ] {
            let hov = self.tablet.hover == Some(hit);
            let bg = if aurora {
                if hov { pal.accent } else { pal.panel_bg }
            } else if hov {
                (118, 66, 224)
            } else {
                (16, 32, 52)
            };
            self.fill_rect_alpha(btn.x, btn.y, btn.w, btn.h, bg, 210);
            self.draw_text_bold(
                btn.x + 7,
                btn.y + 1,
                if is_left { "<" } else { ">" },
                12,
                (244, 248, 255),
                12,
            );
        }
        // Thumb
        let thumb_hot = self.tablet.hover == Some(TabletHit::ScrollThumb) || self.tablet.drag_thumb.is_some();
        let thumb_col = if aurora {
            if thumb_hot { pal.accent_hover } else { pal.accent }
        } else if thumb_hot {
            (176, 138, 255)
        } else {
            (132, 92, 232)
        };
        self.fill_rect(thumb.x, thumb.y, thumb.w, thumb.h, thumb_col);
        self.fill_rect_alpha(thumb.x, thumb.y, thumb.w, 1, (255, 255, 255), 140);
    }

    pub(super) fn draw_tablet_start_screen(&mut self) {
        let m = Metrics::for_screen(self.width, self.bar_y);
        let (tiles, group_cols) = self.build_tablet_tiles();
        let max_scroll = self.tablet_max_scroll(&group_cols, &m);
        if self.tablet.scroll_x > max_scroll {
            self.tablet.scroll_x = max_scroll;
        }

        self.draw_tablet_background();

        // Group headers
        for g in 0..4 {
            if group_cols[g] == 0 {
                continue;
            }
            let gx = Self::group_x_offset(g, &group_cols, &m) as i32 - self.tablet.scroll_x as i32;
            if gx >= -120 && gx < self.width as i32 - 20 {
                self.draw_text_bold(
                    gx.max(8) as usize,
                    m.grid_y.saturating_sub(22),
                    GROUP_NAMES[g],
                    13,
                    (206, 226, 246),
                    240,
                );
            }
        }

        // Tiles
        for (idx, t) in tiles.iter().enumerate() {
            self.draw_tile(idx, t, &group_cols, &m);
        }

        self.draw_tablet_scrollbar(&group_cols, &m);
        self.draw_tablet_header();
    }

    fn hit_test_tablet(&self, mx: usize, my: usize) -> Option<TabletHit> {
        let m = Metrics::for_screen(self.width, self.bar_y);
        let (tiles, group_cols) = self.build_tablet_tiles();
        let (quick, aero_btn, power_btn) = self.header_controls();

        if self.tablet.power_menu {
            let pm = self.power_menu_rect(power_btn);
            if pm.contains(mx, my) {
                let idx = my.saturating_sub(pm.y + 4) / 30;
                if idx < 3 {
                    return Some(TabletHit::PowerOption(idx));
                }
            }
        }
        if power_btn.contains(mx, my) {
            return Some(TabletHit::PowerBtn);
        }
        if aero_btn.contains(mx, my) {
            return Some(TabletHit::AeroSwitch);
        }
        for (kind, r) in quick {
            if r.contains(mx, my) {
                return Some(TabletHit::QuickTray(kind));
            }
        }

        let (left_btn, right_btn, track, thumb) = self.scrollbar_rects(&group_cols, &m);
        if left_btn.contains(mx, my) {
            return Some(TabletHit::ScrollLeft);
        }
        if right_btn.contains(mx, my) {
            return Some(TabletHit::ScrollRight);
        }
        if thumb.contains(mx, my) {
            return Some(TabletHit::ScrollThumb);
        }
        if track.contains(mx, my) {
            return Some(TabletHit::ScrollTrack);
        }

        if my >= m.grid_y && my < m.bar_y_scroll {
            let mxi = mx as i32;
            let myi = my as i32;
            for (idx, t) in tiles.iter().enumerate() {
                let (sx, sy, tw, th) = self.tile_screen_rect(t, &group_cols, &m);
                if mxi >= sx && mxi < sx + tw as i32 && myi >= sy && myi < sy + th as i32 {
                    return Some(TabletHit::Tile(idx));
                }
            }
        }
        None
    }

    pub(super) fn cancel_tablet_gesture(&mut self) {
        self.tablet.drag_thumb = None;
        self.tablet.press_tile = None;
        self.tablet.drag_grid_start = None;
        self.tablet.dragging_grid = false;
    }

    pub fn tablet_scroll_drag(&mut self, ms: &MouseSnapshot, sh: &Shell) -> Option<ClickAction> {
        if let Some((grab_x, start_scroll)) = self.tablet.drag_thumb {
            if !self.is_tablet_start_visible() || !ms.left_down || ms.left_released {
                self.tablet.drag_thumb = None;
                return if ms.left_released { Some(ClickAction::None) } else { None };
            }
            if ms.moved {
                let m = Metrics::for_screen(self.width, self.bar_y);
                let (_, group_cols) = self.build_tablet_tiles();
                let (_, _, track, thumb) = self.scrollbar_rects(&group_cols, &m);
                let travel = track.w.saturating_sub(thumb.w);
                let max_scroll = self.tablet_max_scroll(&group_cols, &m);
                if travel > 0 && max_scroll > 0 {
                    let dx = ms.x as isize - grab_x as isize;
                    let delta = (dx * max_scroll as isize) / travel as isize;
                    let new_scroll = (start_scroll as isize + delta).clamp(0, max_scroll as isize) as usize;
                    if new_scroll != self.tablet.scroll_x {
                        self.tablet.scroll_x = new_scroll;
                        self.redraw_all(sh);
                    }
                }
            }
            return Some(ClickAction::None);
        }

        let (start_x, start_scroll, tile_idx) = if let Some((idx, sx, _sy, ssc)) = self.tablet.press_tile {
            (sx, ssc, Some(idx))
        } else if let Some((sx, ssc)) = self.tablet.drag_grid_start {
            (sx, ssc, None)
        } else {
            return None;
        };

        if !self.is_tablet_start_visible() || self.tray_popup.is_some() || self.tablet.power_menu {
            self.cancel_tablet_gesture();
            return None;
        }

        if ms.left_released || !ms.left_down {
            let was_dragging = self.tablet.dragging_grid;
            self.cancel_tablet_gesture();
            if ms.left_released && !was_dragging {
                if let Some(idx) = tile_idx {
                    let m = Metrics::for_screen(self.width, self.bar_y);
                    if ms.y >= m.grid_y && ms.y < m.bar_y_scroll {
                        if let Some(TabletHit::Tile(hit_idx)) = self.hit_test_tablet(ms.x, ms.y) {
                            if hit_idx == idx {
                                let (tiles, _) = self.build_tablet_tiles();
                                if let Some(tile) = tiles.get(idx) {
                                    let target = tile.target.clone();
                                    return Some(self.launch_tablet_tile(&target, sh));
                                }
                            }
                        }
                    }
                }
            }
            self.redraw_all(sh);
            return Some(ClickAction::None);
        }

        if ms.moved {
            let dx = ms.x as isize - start_x as isize;
            if !self.tablet.dragging_grid && dx.abs() >= 8 {
                self.tablet.dragging_grid = true;
                self.redraw_all(sh);
            }
            if self.tablet.dragging_grid {
                let m = Metrics::for_screen(self.width, self.bar_y);
                let (_, group_cols) = self.build_tablet_tiles();
                let max_scroll = self.tablet_max_scroll(&group_cols, &m);
                let new_scroll = (start_scroll as isize - dx).clamp(0, max_scroll as isize) as usize;
                if new_scroll != self.tablet.scroll_x {
                    self.tablet.scroll_x = new_scroll;
                    self.redraw_all(sh);
                }
            }
        }
        Some(ClickAction::None)
    }

    pub(super) fn handle_tablet_hover(&mut self, mx: usize, my: usize, sh: &Shell) {
        if !self.is_tablet_start_visible() || self.tray_popup.is_some() {
            return;
        }
        let hit = self.hit_test_tablet(mx, my);
        if hit != self.tablet.hover {
            self.tablet.hover = hit;
            self.redraw_all(sh);
        }
    }

    pub(super) fn handle_tablet_scroll(&mut self, delta: i8, sh: &Shell) -> bool {
        if !self.is_tablet_start_visible() {
            return false;
        }
        let m = Metrics::for_screen(self.width, self.bar_y);
        let (_, group_cols) = self.build_tablet_tiles();
        let max_scroll = self.tablet_max_scroll(&group_cols, &m);
        let step = 120isize;
        let next = (self.tablet.scroll_x as isize + (delta as isize) * step).clamp(0, max_scroll as isize) as usize;
        if next != self.tablet.scroll_x {
            self.tablet.scroll_x = next;
            self.redraw_all(sh);
        }
        true
    }

    pub(super) fn handle_tablet_click(&mut self, mx: usize, my: usize, sh: &Shell) -> Option<ClickAction> {
        if !self.is_tablet_start_visible() || my >= self.bar_y {
            return None;
        }
        let hit = self.hit_test_tablet(mx, my);
        if !matches!(hit, Some(TabletHit::PowerBtn | TabletHit::PowerOption(_))) && self.tablet.power_menu {
            self.tablet.power_menu = false;
        }
        let m = Metrics::for_screen(self.width, self.bar_y);
        let Some(hit) = hit else {
            if my >= m.grid_y && my < m.bar_y_scroll {
                self.tablet.drag_grid_start = Some((mx, self.tablet.scroll_x));
                self.tablet.dragging_grid = false;
            }
            self.redraw_all(sh);
            return Some(ClickAction::None);
        };
        let (_tiles, group_cols) = self.build_tablet_tiles();
        let max_scroll = self.tablet_max_scroll(&group_cols, &m);

        match hit {
            TabletHit::PowerBtn => {
                self.cancel_tablet_gesture();
                self.tablet.power_menu = !self.tablet.power_menu;
                self.redraw_all(sh);
            }
            TabletHit::PowerOption(0) => {
                self.cancel_tablet_gesture();
                self.tablet.power_menu = false;
                self.lock_session(sh);
            }
            TabletHit::PowerOption(1) => return Some(ClickAction::Reboot),
            TabletHit::PowerOption(_) => return Some(ClickAction::Shutdown),
            TabletHit::AeroSwitch => {
                self.cancel_tablet_gesture();
                self.set_tablet_mode(false, sh);
            }
            TabletHit::QuickTray(kind) => {
                self.cancel_tablet_gesture();
                self.controls.expanded = false;
                self.tray_popup = if self.tray_popup == Some(kind) { None } else { Some(kind) };
                if self.tray_popup == Some(TrayPopup::Notifications) {
                    self.notifications.open();
                }
                if self.tray_popup == Some(TrayPopup::Bluetooth) {
                    self.notifications.bt_offset = 0;
                }
                self.redraw_all(sh);
            }
            TabletHit::ScrollLeft => {
                self.tablet.scroll_x = self.tablet.scroll_x.saturating_sub(260);
                self.redraw_all(sh);
            }
            TabletHit::ScrollRight => {
                self.tablet.scroll_x = (self.tablet.scroll_x + 260).min(max_scroll);
                self.redraw_all(sh);
            }
            TabletHit::ScrollThumb => {
                self.tablet.drag_thumb = Some((mx, self.tablet.scroll_x));
            }
            TabletHit::ScrollTrack => {
                let (_, _, track, thumb) = self.scrollbar_rects(&group_cols, &m);
                let travel = track.w.saturating_sub(thumb.w);
                if travel > 0 && max_scroll > 0 {
                    let target_x = mx.saturating_sub(track.x + thumb.w / 2).min(travel);
                    self.tablet.scroll_x = (target_x * max_scroll) / travel;
                    self.redraw_all(sh);
                }
            }
            TabletHit::Tile(idx) => {
                self.tablet.press_tile = Some((idx, mx, my, self.tablet.scroll_x));
                self.tablet.dragging_grid = false;
                self.redraw_all(sh);
            }
        }
        Some(ClickAction::None)
    }

    fn launch_tablet_tile(&mut self, target: &str, sh: &Shell) -> ClickAction {
        self.cancel_tablet_gesture();
        if target == "@AERO_MODE" {
            self.set_tablet_mode(false, sh);
            return ClickAction::None;
        }
        self.tablet.start_open = false;
        self.tablet.hover = None;
        self.tablet.power_menu = false;
        self.tray_popup = None;
        match target {
            "files" => {
                self.explorer.go_root();
                self.open_or_focus(WindowId::Explorer, sh);
                ClickAction::None
            }
            "trash" => {
                if let Ok(dir) = crate::fs::fat32::directory("C:/YASMIN/TRASH") {
                    self.explorer.cwd_path = String::from("C:\\YASMIN\\TRASH");
                    self.explorer.cwd_cluster = dir;
                }
                self.explorer.refresh();
                self.open_or_focus(WindowId::Explorer, sh);
                ClickAction::None
            }
            "welcome" => {
                self.open_or_focus(WindowId::SysMonitor, sh);
                ClickAction::None
            }
            "notes" => {
                self.open_or_focus(WindowId::Notepad, sh);
                ClickAction::None
            }
            "@PHOTOS" => {
                self.open_or_focus(WindowId::PhotoViewer, sh);
                ClickAction::None
            }
            _ => {
                let act = self.launch_search_target(target, sh);
                self.redraw_all(sh);
                act
            }
        }
    }
}
