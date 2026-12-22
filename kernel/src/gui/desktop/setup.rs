//! First run, local account provisioning, and installation onto existing GPT volumes.
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;
use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;

use super::{Desktop, ScreenMode, WindowId, WindowRect};
use crate::{
    arch::acpi,
    drivers::{
        keyboard::{self, KeyEvent},
        rtc,
    },
    fs::{
        fat32, installer,
        partition::{self, Partition, Scheme},
    },
    gui::qoi,
    shell::Shell,
};

const ZONES: [(&str, &str, i16); 8] = [
    ("São Paulo / Brasília", "UTC−03:00", -180),
    ("Manaus", "UTC−04:00", -240),
    ("Rio Branco", "UTC−05:00", -300),
    ("Fernando de Noronha", "UTC−02:00", -120),
    ("UTC / Lisboa (inverno)", "UTC+00:00", 0),
    ("Paris (inverno)", "UTC+01:00", 60),
    ("Nova Delhi", "UTC+05:30", 330),
    ("Tóquio", "UTC+09:00", 540),
];
const STARTUP_PT: [&str; 4] = [
    "Explorador de arquivos",
    "Bloco de Notas",
    "Relógio",
    "Firefox ESR",
];
const STARTUP_EN: [&str; 4] = ["File Explorer", "Notepad", "Clock", "Firefox ESR"];
const STARTUP_WINDOWS: [WindowId; 3] = [WindowId::Explorer, WindowId::Notepad, WindowId::ClockApp];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Live,
    Configure,
    Install,
}

#[derive(Clone)]
pub(super) struct Preferences {
    host: String,
    english: bool,
    abnt2: bool,
    zone: usize,
    apps: u8,
    extra_apps: String,
    welcome: bool,
    ask_login: bool,
    pub(super) tablet_mode: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            host: String::from("yasmin-os"),
            english: false,
            abnt2: true,
            zone: 4,
            apps: 0,
            extra_apps: String::new(),
            welcome: true,
            ask_login: true,
            tablet_mode: false,
        }
    }
}

pub(super) struct Wizard {
    step: usize,
    focus: usize,
    mode: Mode,
    prefs: Preferences,
    user: String,
    password: String,
    confirmation: String,
    status: String,
    parts: Vec<Partition>,
    system: usize,
    esp: usize,
    ready: bool,
    busy: bool,
}
impl Wizard {
    pub(super) fn new() -> Self {
        let mut prefs = Preferences::default();
        prefs.zone = 0;
        Self {
            step: 0,
            focus: 0,
            mode: Mode::Configure,
            prefs,
            user: String::new(),
            password: String::new(),
            confirmation: String::new(),
            status: String::new(),
            parts: Vec::new(),
            system: 0,
            esp: 0,
            ready: false,
            busy: false,
        }
    }
    fn text<'a>(&self, pt: &'a str, en: &'a str) -> &'a str {
        if self.prefs.english { en } else { pt }
    }
    fn candidates(&self, esp: bool) -> impl Iterator<Item = &Partition> {
        self.parts
            .iter()
            .filter(move |p| p.scheme == Scheme::Gpt && p.is_fat32 && installer::is_esp(p) == esp)
    }
    fn part(&self, esp: bool) -> Option<&Partition> {
        self.candidates(esp)
            .nth(if esp { self.esp } else { self.system })
    }
    fn cycle_part(&mut self, esp: bool, delta: isize) {
        let count = self.candidates(esp).count();
        if count == 0 {
            return;
        }
        let selection = if esp { &mut self.esp } else { &mut self.system };
        *selection = (*selection as isize + delta).rem_euclid(count as isize) as usize;
    }
    fn account_error(&self) -> Option<&'static str> {
        let host = self.prefs.host.as_bytes();
        if host.is_empty()
            || host.len() > 63
            || !host[0].is_ascii_alphanumeric()
            || !host[host.len() - 1].is_ascii_alphanumeric()
            || !host.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        {
            return Some(self.text(
                "Use letras, números e hífens no nome do computador.",
                "Use letters, digits and hyphens for the computer name.",
            ));
        }
        if self.user.is_empty()
            || self.user.len() > 8
            || !self.user.as_bytes()[0].is_ascii_alphabetic()
            || !self
                .user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || self.user.eq_ignore_ascii_case("Convidado")
        {
            return Some(self.text(
                "Use de 1 a 8 caracteres no usuário, começando com uma letra.",
                "Use 1 to 8 username characters, starting with a letter.",
            ));
        }
        if self.password.chars().count() < 8 {
            return Some(self.text(
                "A senha precisa ter pelo menos 8 caracteres.",
                "Use at least 8 characters for the password.",
            ));
        }
        if self.password != self.confirmation {
            return Some(self.text(
                "As senhas precisam ser iguais.",
                "The passwords must match.",
            ));
        }
        None
    }
}

fn hash_password(password: &str) -> String {
    let mut salt = [0u8; 8];
    crate::rng::fill(&mut salt);
    let mut digest = [0; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, 120_000, &mut digest);
    let mut text = String::with_capacity(80);
    for byte in salt.iter().chain(digest.iter()) {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub(super) fn verify_password(hash: &str, password: &str) -> bool {
    if hash.len() != 80 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    let mut salt = [0u8; 8];
    for (i, byte) in salt.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).unwrap_or(0);
    }
    let mut actual = [0; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, 120_000, &mut actual);
    let mut diff = 0;
    for (i, byte) in actual.iter().enumerate() {
        let p = 16 + i * 2;
        diff |= *byte ^ u8::from_str_radix(&hash[p..p + 2], 16).unwrap_or(0);
    }
    diff == 0
}

fn config(p: &Preferences, user: &str, hash: &str, boots: usize) -> String {
    format!(
        "USER={user}\nHASH={hash}\nHOST={}\nLANG={}\nABNT2={}\nZONE={}\nAPPS={}\nEXTRA={}\nWELCOME={}\nLOGIN={}\nTABLET={}\nBOOTS={boots}\n",
        p.host,
        if p.english { "en-US" } else { "pt-BR" },
        u8::from(p.abnt2),
        p.zone,
        p.apps,
        p.extra_apps,
        u8::from(p.welcome),
        u8::from(p.ask_login),
        u8::from(p.tablet_mode)
    )
}
fn current_target() -> Option<u64> {
    let mounted = fat32::mounted_lba()?;
    partition::list()
        .iter()
        .any(|p| p.first_lba == mounted && !installer::is_esp(p))
        .then_some(mounted)
}
fn write_profile(user: &str, contents: &[u8]) -> Result<(), &'static str> {
    let root = fat32::root_cluster();
    let dir = ensure_dir(root, "USERS")?;
    ensure_dir(dir, user)?;
    let yasmin = ensure_dir(root, "YASMIN")?;
    fat32::save_file_exact(yasmin, "OOBE.CFG", contents)?;
    Ok(())
}
fn ensure_dir(parent: u32, name: &str) -> Result<u32, &'static str> {
    if fat32::find_entry(parent, name).is_none() {
        fat32::create_dir(parent, name)?;
    }
    fat32::find_entry(parent, name)
        .filter(|e| e.is_dir)
        .map(|e| e.first_cluster)
        .ok_or("Diretório do perfil indisponível.")
}

impl Desktop {
    pub(super) fn password_required(&self) -> bool {
        !self.password_hash.is_empty() && !self.user_name.eq_ignore_ascii_case("Convidado")
    }

    pub(super) fn load_oobe_and_apps_from_disk(&mut self) {
        let loaded = current_target()
            .and_then(|_| fat32::directory("C:/YASMIN").ok())
            .and_then(|dir| {
                let entry = fat32::find_entry(dir, "OOBE.CFG")
                    .or_else(|| fat32::find_entry(dir, "OOBE.INI"))?;
                let bytes = fat32::read_complete(&entry, 4096).ok()?;
                String::from_utf8(bytes).ok()
            });
        if let Some(contents) = loaded {
            let mut prefs = Preferences::default();
            let mut legacy = None;
            let mut user = None;
            for line in contents.lines() {
                if let Some((key, value)) = line.split_once('=') {
                    match key {
                        "USER" if !value.is_empty() => user = Some(value),
                        "HASH" => self.password_hash = String::from(value),
                        "PASS" if !value.is_empty() => legacy = Some(value),
                        "HOST" if !value.is_empty() && value.len() <= 63 => {
                            prefs.host = String::from(value)
                        }
                        "LANG" => prefs.english = value == "en-US",
                        "ABNT2" => prefs.abnt2 = value != "0",
                        "ZONE" => {
                            prefs.zone = value
                                .parse::<usize>()
                                .ok()
                                .filter(|i| *i < ZONES.len())
                                .unwrap_or(4)
                        }
                        "APPS" => prefs.apps = value.parse().unwrap_or(0),
                        "EXTRA" if value.len() <= 150 => prefs.extra_apps = String::from(value),
                        "WELCOME" => prefs.welcome = value != "0",
                        "LOGIN" => prefs.ask_login = value != "0",
                        "TABLET" => prefs.tablet_mode = value == "1",
                        "BOOTS" => {
                            self.boot_count = value.parse::<usize>().unwrap_or(0).saturating_add(1)
                        }
                        _ => {}
                    }
                }
            }
            if let Some(user) = user {
                if let Some(old) = legacy.filter(|_| self.password_hash.is_empty()) {
                    self.password_hash = hash_password(old);
                }
                self.user_name = String::from(user);
                self.local_user = self.user_name.clone();
                self.session_config = prefs;
                self.apply_setup_preferences();
                if self.password_required() && self.session_config.ask_login {
                    self.screen_mode = ScreenMode::LockScreen;
                }
                if let Ok(dir) = fat32::directory("C:/YASMIN") {
                    let contents = config(
                        &self.session_config,
                        user,
                        &self.password_hash,
                        self.boot_count,
                    );
                    let _ = fat32::save_file_exact(dir, "OOBE.CFG", contents.as_bytes());
                }
                self.load_shortcuts();
                return;
            }
        }
        self.reset_setup();
    }

    fn reset_setup(&mut self) {
        self.setup = Wizard::new();
        self.setup.parts = partition::list();
        self.setup.mode = if current_target().is_some() {
            Mode::Configure
        } else {
            Mode::Live
        };
        self.screen_mode = ScreenMode::Oobe;
    }

    pub(super) fn reopen_setup(&mut self, sh: &Shell) {
        if self.user_name.eq_ignore_ascii_case("Convidado") && !self.password_hash.is_empty() {
            self.show_toast(
                "Instalador",
                "Entre na conta local para alterar a configuração.",
            );
        } else {
            self.reset_setup();
            if !self.password_hash.is_empty() {
                self.setup.user = self.local_user.clone();
                self.setup.prefs = self.session_config.clone();
            }
        }
        self.redraw_all(sh);
    }

    pub(super) fn set_welcome_startup(&mut self) {
        self.session_config.welcome = self.welcome.startup;
        self.save_oobe_prefs_if_local();
    }

    pub(super) fn save_oobe_tablet_pref(&mut self) {
        self.session_config.tablet_mode = self.tablet_mode;
        self.save_oobe_prefs_if_local();
    }

    fn save_oobe_prefs_if_local(&self) {
        if let Ok(dir) = fat32::directory("C:/YASMIN") {
            if fat32::find_entry(dir, "OOBE.CFG").is_some() && self.user_name == self.local_user {
                let text = config(
                    &self.session_config,
                    &self.local_user,
                    &self.password_hash,
                    self.boot_count,
                );
                let _ = fat32::save_file_exact(dir, "OOBE.CFG", text.as_bytes());
            }
        }
    }

    fn apply_setup_preferences(&mut self) {
        let prefs = &self.session_config;
        keyboard::set_abnt2(prefs.abnt2);
        rtc::set_offset_minutes(ZONES[prefs.zone].2);
        crate::set_host_name(&prefs.host);
        crate::set_language(prefs.english);
        self.tablet_mode = prefs.tablet_mode;
        self.sidebar_w = if self.tablet_mode { 0 } else if self.width >= 900 { 152 } else { 0 };
        self.tablet.start_open = self.tablet_mode;
    }

    pub fn open_startup_apps(&mut self, sh: &Shell) {
        if !self.startup_pending
            || self.screen_mode != ScreenMode::Desktop
            || self.user_name.eq_ignore_ascii_case("Convidado")
        {
            return;
        }
        self.startup_pending = false;
        self.welcome.startup &= self.session_config.welcome;
        if !self.welcome.startup {
            self.z_order.retain(|id| *id != WindowId::SysMonitor);
        }
        for (i, id) in STARTUP_WINDOWS.iter().enumerate() {
            if self.session_config.apps & (1 << i) != 0 {
                self.open_or_focus(*id, sh);
            }
        }
        if self.session_config.apps & 8 != 0
            && crate::subsystems::linux::spawn_firefox(false).is_err()
        {
            self.show_toast("Firefox ESR", "Firefox ESR indisponível na partição Linux.");
        }
        self.start_additional_apps();
    }

    fn start_additional_apps(&mut self) {
        let apps = self.session_config.extra_apps.clone();
        let mut unavailable = 0;
        for file in apps
            .split(',')
            .map(str::trim)
            .filter(|name| is_executable_name(name))
            .take(8)
        {
            let result = match self.try_launch_system_app(file) {
                Some(super::ClickAction::RunApp {
                    name,
                    bytes,
                    is_windows: true,
                }) => crate::subsystems::windows::spawn_pe(&name, &bytes, false).is_ok(),
                Some(super::ClickAction::RunApp {
                    name,
                    bytes,
                    is_windows: false,
                }) => crate::subsystems::linux::spawn_elf(&name, &bytes, false).is_ok(),
                _ => false,
            };
            if !result {
                unavailable += 1;
            }
        }
        if unavailable > 0 {
            self.show_toast(
                "Inicialização",
                &format!("{unavailable} aplicativo(s) configurado(s) não abriram."),
            );
        }
    }

    fn finish_setup(&mut self, sh: &Shell) {
        let s = &self.setup;
        let result = match s.mode {
            Mode::Live => Ok(String::new()),
            Mode::Configure | Mode::Install => {
                let hash = hash_password(&s.password);
                let contents = config(&s.prefs, &s.user, &hash, 1);
                let written = if s.mode == Mode::Install {
                    match (s.part(false), s.part(true)) {
                        (Some(system), Some(efi)) => installer::install_selected(
                            system.first_lba,
                            efi.first_lba,
                            &s.user,
                            contents.as_bytes(),
                        ),
                        _ => Err("Selecione a partição do sistema e a EFI."),
                    }
                } else if current_target().is_some() {
                    write_profile(&s.user, contents.as_bytes())
                } else {
                    Err("Unidade de configuração indisponível.")
                };
                written.map(|_| hash)
            }
        };
        match result {
            Ok(hash) => {
                if s.mode == Mode::Install {
                    self.setup.password.clear();
                    self.setup.confirmation.clear();
                    self.setup.ready = true;
                    return;
                }
                self.screen_mode = ScreenMode::Desktop;
                if s.mode == Mode::Configure {
                    self.session_config = core::mem::take(&mut self.setup.prefs);
                    self.local_user = core::mem::take(&mut self.setup.user);
                    self.user_name = self.local_user.clone();
                    self.password_hash = hash;
                    self.load_saved_theme_from_disk();
                    self.welcome.startup = self.session_config.welcome;
                    self.tablet_mode = self.session_config.tablet_mode;
                    self.sidebar_w = if self.tablet_mode { 0 } else if self.width >= 900 { 152 } else { 0 };
                    self.tablet.start_open = self.tablet_mode;
                    self.save_theme_to_disk();
                    self.load_shortcuts();
                } else if self.password_hash.is_empty() {
                    self.session_config = core::mem::take(&mut self.setup.prefs);
                    self.user_name = String::from("Convidado");
                }
                self.apply_setup_preferences();
                self.setup = Wizard::new();
                self.startup_pending = true;
                self.open_startup_apps(sh);
            }
            Err(err) => self.setup.status = String::from(err),
        }
    }
}
type Color = (u8, u8, u8);
const INK: Color = (41, 32, 53);
const MUTED: Color = (94, 84, 109);
const ACCENT: Color = (105, 57, 164);
const PAPER: Color = (252, 250, 255);
const LINE: Color = (220, 210, 231);
const WHITE: Color = (255, 255, 255);

struct Layout {
    frame: WindowRect,
    x: usize,
    y: usize,
    w: usize,
    footer: usize,
    selection: [WindowRect; 8],
}
impl Layout {
    fn new(width: usize, height: usize) -> Self {
        let w = width.min(930).saturating_sub(20);
        let h = height.min(610).saturating_sub(20);
        let frame = WindowRect {
            x: (width - w) / 2,
            y: (height - h) / 2,
            w,
            h,
        };
        let rail = if w < 630 { 0 } else { 190 };
        let x = frame.x + rail + 22;
        let y = frame.y + 77;
        let w = frame.w.saturating_sub(rail + 44);
        let footer = frame.y + h.saturating_sub(50);
        let mut selection = [WindowRect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        }; 8];
        for (i, r) in selection.iter_mut().enumerate() {
            *r = WindowRect {
                x,
                y: y + 56 + i * 42,
                w,
                h: 34,
            };
        }
        Self {
            frame,
            x,
            y,
            w,
            footer,
            selection,
        }
    }
    fn button(&self, n: usize) -> WindowRect {
        let w = (self.w / 3).clamp(84, 152);
        let x = if n == 0 { self.x } else { self.x + self.w - w };
        WindowRect {
            x,
            y: self.footer,
            w,
            h: 34,
        }
    }
    fn zone(&self, index: usize) -> WindowRect {
        let w = (self.w - 10) / 2;
        WindowRect {
            x: self.x + (index % 2) * (w + 10),
            y: self.y + 74 + (index / 2) * 48,
            w,
            h: 40,
        }
    }
    fn account(&self, index: usize) -> WindowRect {
        let w = (self.w - 12) / 2;
        WindowRect {
            x: self.x + (index % 2) * (w + 12),
            y: self.y + 101 + (index / 2) * 76,
            w,
            h: 34,
        }
    }
    fn startup(&self, index: usize) -> WindowRect {
        WindowRect {
            x: self.x,
            y: self.y + 49 + index * 36,
            w: self.w,
            h: 30,
        }
    }
    fn extra_apps(&self) -> WindowRect {
        WindowRect {
            x: self.x,
            y: self.y + 262,
            w: self.w,
            h: 30,
        }
    }

    fn disk_arrow(&self, index: usize, forward: bool) -> WindowRect {
        WindowRect {
            x: self.x + if forward { self.w - 34 } else { 0 },
            y: self.y + 86 + index * 86,
            w: 34,
            h: 35,
        }
    }
}
fn contains(r: WindowRect, x: usize, y: usize) -> bool {
    x >= r.x && y >= r.y && x - r.x < r.w && y - r.y < r.h
}

impl Desktop {
    fn setup_text(&mut self, x: usize, y: usize, w: usize, text: &str, tone: Color) {
        self.draw_text_aa(x, y, text, 13, tone, w);
    }
    fn setup_button(&mut self, r: WindowRect, text: &str, primary: bool) {
        let hovered = r.contains(self.cursor_x, self.cursor_y);
        let fill = if primary {
            if hovered { (118, 72, 186) } else { ACCENT }
        } else if hovered {
            (238, 232, 252)
        } else {
            WHITE
        };
        let border = if primary || hovered { ACCENT } else { LINE };
        self.fill_rect(r.x, r.y, r.w, r.h, border);
        self.fill_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, fill);
        let tw = self.font.measure_width_ex(text, 13, true);
        self.draw_text_bold(
            r.x + r.w.saturating_sub(tw) / 2,
            r.y + (r.h - 14) / 2,
            text,
            13,
            if primary { WHITE } else { INK },
            r.w - 4,
        );
    }
    fn setup_row(
        &mut self,
        r: WindowRect,
        label: &str,
        selected: bool,
        focused: bool,
        check: bool,
    ) {
        self.fill_rect(
            r.x,
            r.y,
            r.w,
            r.h,
            if focused || selected { ACCENT } else { LINE },
        );
        self.fill_rect(
            r.x + 1,
            r.y + 1,
            r.w - 2,
            r.h - 2,
            if selected { (241, 230, 252) } else { WHITE },
        );
        self.fill_rect(
            r.x + 12,
            r.y + (r.h - 12) / 2,
            12,
            12,
            if selected { ACCENT } else { (151, 137, 169) },
        );
        self.fill_rect(
            r.x + 14,
            r.y + (r.h - 8) / 2,
            8,
            8,
            if selected { ACCENT } else { WHITE },
        );
        if selected {
            self.draw_text_bold(
                r.x + 13,
                r.y + (r.h - 12) / 2,
                if check { "✓" } else { "•" },
                11,
                WHITE,
                11,
            );
        }
        self.setup_text(r.x + 32, r.y + (r.h - 15) / 2, r.w - 36, label, INK);
    }
    fn setup_field(&mut self, r: WindowRect, label: &str, value: &str, focus: bool, secret: bool) {
        self.setup_text(r.x, r.y - 19, r.w, label, MUTED);
        self.fill_rect(r.x, r.y, r.w, r.h, if focus { ACCENT } else { LINE });
        self.fill_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, WHITE);
        let text = if secret {
            "•".repeat(value.chars().count())
        } else {
            String::from(value)
        };
        let mut tail = text.as_str();
        while self.font.measure_width(tail, 13) > r.w.saturating_sub(23) {
            let Some(ch) = tail.chars().next() else { break };
            tail = &tail[ch.len_utf8()..];
        }
        self.setup_text(r.x + 10, r.y + 8, r.w - 20, tail, INK);
        if focus {
            let caret = self.font.measure_width(tail, 13).min(r.w - 16);
            self.fill_rect(r.x + 11 + caret, r.y + 8, 1, 17, ACCENT);
        }
    }

    pub(super) fn draw_oobe_screen(&mut self) {
        self.fill_vgrad(0, 0, self.width, self.height, (34, 20, 52), (69, 42, 91));
        if self.width < 360 || self.height < 470 {
            self.setup_text(
                12,
                12,
                self.width.saturating_sub(24),
                "Yasmin OS — 360 × 470",
                WHITE,
            );
            return;
        }
        let l = Layout::new(self.width, self.height);
        let f = l.frame;
        let (x, y, w) = (l.x, l.y, l.w);
        let s = &self.setup;
        let english = s.prefs.english;
        let tr = |pt, en| if english { en } else { pt };
        let step = s.step;
        let focus = s.focus;
        let mode = s.mode;
        let ready = s.ready;
        let busy = s.busy;
        let status = s.status.clone();
        let titles = if english {
            [
                "Language",
                "Keyboard",
                "Installation type",
                "Partitions",
                "Time zone",
                "Local account",
                "Experience",
                "Startup apps",
                "Review",
            ]
        } else {
            [
                "Idioma",
                "Teclado",
                "Tipo de instalação",
                "Partições",
                "Fuso horário",
                "Conta local",
                "Interface",
                "Aplicativos",
                "Revisão",
            ]
        };
        self.fill_rect(f.x, f.y, f.w, f.h, (127, 99, 155));
        self.fill_rect(f.x + 1, f.y + 1, f.w - 2, f.h - 2, PAPER);
        if x > f.x + 22 {
            self.fill_vgrad(f.x + 1, f.y + 1, 189, f.h - 2, (61, 34, 88), (95, 57, 140));
            qoi::blit_rgba(
                self.back_buf,
                self.width,
                self.height,
                &self.theme.logo_mini,
                (f.x + 21) as i32,
                (f.y + 22) as i32,
            );
            self.draw_text_bold(f.x + 47, f.y + 20, "Yasmin OS", 17, WHITE, 125);
            for (i, title) in titles.iter().enumerate() {
                let py = f.y + 66 + i * 33;
                if i == step {
                    self.fill_rect_alpha(f.x + 12, py - 5, 166, 28, WHITE, 47);
                }
                let color = if i == step { WHITE } else { (218, 198, 237) };
                self.setup_text(f.x + 22, py, 150, title, color);
            }
        }
        let label = if ready {
            tr("Instalação concluída", "Installation complete")
        } else {
            titles[step]
        };
        self.draw_text_bold(x, f.y + 24, label, if w < 400 { 21 } else { 25 }, INK, w);
        self.fill_rect(x, f.y + 61, w, 1, LINE);
        if ready {
            self.setup_text(
                x,
                y + 8,
                w,
                tr(
                    "O Yasmin OS está pronto para iniciar pelo disco.",
                    "Yasmin OS is ready to boot from disk.",
                ),
                INK,
            );
            self.setup_text(
                x,
                y + 36,
                w,
                tr(
                    "Remova a mídia de instalação após reiniciar.",
                    "Remove the installation media after restarting.",
                ),
                MUTED,
            );
            self.setup_button(l.button(1), tr("Reiniciar", "Restart"), true);
            return;
        }
        match step {
            0 => {
                let e = self.setup.prefs.english;
                self.setup_text(
                    x,
                    y + 8,
                    w,
                    tr(
                        "Selecione o idioma do assistente.",
                        "Choose the setup language.",
                    ),
                    MUTED,
                );
                self.setup_row(l.selection[0], "Português (Brasil)", !e, !e, false);
                self.setup_row(l.selection[1], "English (United States)", e, e, false);
            }
            1 => {
                let abnt = self.setup.prefs.abnt2;
                self.setup_text(
                    x,
                    y + 8,
                    w,
                    tr(
                        "Escolha o layout do seu teclado físico.",
                        "Choose your physical keyboard layout.",
                    ),
                    MUTED,
                );
                self.setup_row(
                    l.selection[0],
                    "Português (Brasil) · ABNT2",
                    abnt,
                    abnt,
                    false,
                );
                self.setup_row(l.selection[1], "English (US) · QWERTY", !abnt, !abnt, false);
            }
            2 => {
                self.setup_text(
                    x,
                    y + 8,
                    w,
                    tr(
                        "Como você deseja usar o Yasmin OS?",
                        "How would you like to use Yasmin OS?",
                    ),
                    MUTED,
                );
                for (i, (option, name)) in [
                    (
                        Mode::Install,
                        tr(
                            "Instalar em partições existentes",
                            "Install to existing partitions",
                        ),
                    ),
                    (
                        Mode::Configure,
                        tr("Configurar este sistema", "Set up this system"),
                    ),
                    (Mode::Live, tr("Experimentar o desktop", "Try the desktop")),
                ]
                .iter()
                .enumerate()
                {
                    self.setup_row(l.selection[i], name, *option == mode, false, false);
                }
                let note = match mode {
                    Mode::Install => tr(
                        "Instalação UEFI em duas partições GPT/FAT32.",
                        "UEFI installation requires two GPT/FAT32 partitions.",
                    ),
                    Mode::Configure => tr(
                        "Salvar a conta e os ajustes na unidade C:.",
                        "Save the account and settings to drive C:.",
                    ),
                    Mode::Live => tr(
                        "Abrir o desktop em modo temporário.",
                        "Open a temporary desktop session.",
                    ),
                };
                self.setup_text(x, y + 192, w, note, MUTED);
            }
            3 => {
                self.setup_text(
                    x,
                    y + 8,
                    w,
                    tr(
                        "Escolha os volumes FAT32 do disco detectado.",
                        "Choose the FAT32 volumes on the detected disk.",
                    ),
                    MUTED,
                );
                for (i, name) in [
                    tr("Partição do sistema (C:)", "System partition (C:)"),
                    tr("Partição de inicialização UEFI", "UEFI boot partition"),
                ]
                .iter()
                .enumerate()
                {
                    let py = y + 61 + i * 86;
                    self.draw_text_bold(x, py, name, 13, if focus == i { ACCENT } else { INK }, w);
                    self.setup_button(l.disk_arrow(i, false), "‹", focus == i);
                    self.setup_button(l.disk_arrow(i, true), "›", focus == i);
                    let disk = self
                        .setup
                        .part(i == 1)
                        .map(|p| {
                            format!(
                                "#{}  {}  ·  {} MiB",
                                p.index,
                                if p.name.is_empty() {
                                    &p.type_name
                                } else {
                                    &p.name
                                },
                                p.size_mb()
                            )
                        })
                        .unwrap_or_else(|| {
                            String::from(tr("Nenhum volume compatível", "No compatible volume"))
                        });
                    self.setup_text(x + 45, py + 34, w - 90, &disk, INK);
                }
                self.setup_text(
                    x,
                    y + 217,
                    w,
                    tr(
                        "A instalação não formata nem redimensiona partições.",
                        "Installation keeps existing partition sizes and formats.",
                    ),
                    MUTED,
                );
            }
            4 => {
                let zone = self.setup.prefs.zone;
                self.setup_text(
                    x,
                    y + 8,
                    w,
                    tr(
                        "O relógio usará o deslocamento UTC escolhido.",
                        "The clock uses the selected UTC offset.",
                    ),
                    MUTED,
                );
                for (i, (name, offset, _)) in ZONES.iter().enumerate() {
                    let text = if w < 450 {
                        String::from(*offset)
                    } else {
                        format!("{name}  {offset}")
                    };
                    self.setup_row(l.zone(i), &text, zone == i, zone == i, false);
                }
            }
            5 => {
                let (host, user, pass, repeat) = (
                    self.setup.prefs.host.clone(),
                    self.setup.user.clone(),
                    self.setup.password.clone(),
                    self.setup.confirmation.clone(),
                );
                let login = self.setup.prefs.ask_login;
                self.setup_text(
                    x,
                    y + 8,
                    w,
                    tr(
                        "Crie sua conta e dê um nome ao computador.",
                        "Create your account and name the computer.",
                    ),
                    MUTED,
                );
                for (i, (label, value)) in [
                    (tr("Nome do computador", "Computer name"), host),
                    (
                        tr(
                            "Usuário (até 8 caracteres)",
                            "Username (up to 8 characters)",
                        ),
                        user,
                    ),
                    (tr("Senha", "Password"), pass),
                    (tr("Confirmar senha", "Confirm password"), repeat),
                ]
                .iter()
                .enumerate()
                {
                    self.setup_field(l.account(i), label, value, focus == i, i >= 2);
                }
                self.setup_row(
                    WindowRect {
                        x,
                        y: y + 226,
                        w,
                        h: 32,
                    },
                    tr(
                        "Pedir senha ao iniciar",
                        "Require my password when signing in",
                    ),
                    login,
                    focus == 4,
                    true,
                );
            }
            6 => {
                let tablet = self.setup.prefs.tablet_mode;
                self.setup_text(
                    x,
                    y + 8,
                    w,
                    tr(
                        "Escolha o estilo da área de trabalho. Você poderá alternar depois no Menu Iniciar ou Painel de Controle.",
                        "Choose your desktop style. You can switch later from Start or Control Panel.",
                    ),
                    MUTED,
                );
                self.setup_row(
                    l.selection[0],
                    tr(
                        "Modo Aero (tradicional) — Barra de tarefas, ícones e sidebar",
                        "Aero Mode (traditional) — Taskbar, desktop icons and sidebar",
                    ),
                    !tablet,
                    !tablet,
                    false,
                );
                self.setup_row(
                    l.selection[1],
                    tr(
                        "Modo Tablet (Tela Inicial) — Blocos com rolagem horizontal, sem sidebar",
                        "Tablet Mode (Start Screen) — Horizontal app tiles, no sidebar",
                    ),
                    tablet,
                    tablet,
                    false,
                );
            }
            7 => {
                let apps = self.setup.prefs.apps;
                let welcome = self.setup.prefs.welcome;
                self.setup_text(
                    x,
                    y + 8,
                    w,
                    tr(
                        "Escolha o que abrir quando você entrar.",
                        "Choose what opens when you sign in.",
                    ),
                    MUTED,
                );
                let names = if english { STARTUP_EN } else { STARTUP_PT };
                for (i, label) in names.iter().enumerate() {
                    self.setup_row(l.startup(i), label, apps & (1 << i) != 0, focus == i, true);
                }
                self.setup_row(
                    l.startup(4),
                    tr("Central de Boas-Vindas", "Welcome Center"),
                    welcome,
                    focus == 4,
                    true,
                );
                let extra = self.setup.prefs.extra_apps.clone();
                self.setup_field(
                    l.extra_apps(),
                    tr(
                        "Outros (.ELF ou .EXE, separados por vírgula)",
                        "Others (.ELF or .EXE, comma-separated)",
                    ),
                    &extra,
                    focus == 5,
                    false,
                );
            }
            _ => {
                let title = match mode {
                    Mode::Install => tr("Instalar o Yasmin OS", "Install Yasmin OS"),
                    _ => tr("Salvar a configuração", "Save configuration"),
                };
                self.draw_text_bold(x, y + 8, title, 16, INK, w);
                let account = format!("{}  ·  {}", self.setup.user, self.setup.prefs.host);
                let zone = ZONES[self.setup.prefs.zone];
                self.setup_text(x, y + 40, w, &account, INK);
                self.setup_text(
                    x,
                    y + 63,
                    w,
                    &format!(
                        "{}  ·  {}  ·  {}  ·  {}",
                        tr("Português", "English"),
                        if self.setup.prefs.abnt2 {
                            "ABNT2"
                        } else {
                            "US"
                        },
                        zone.1,
                        if self.setup.prefs.tablet_mode {
                            tr("Modo Tablet", "Tablet Mode")
                        } else {
                            tr("Modo Aero", "Aero Mode")
                        }
                    ),
                    MUTED,
                );
                if mode == Mode::Install {
                    for (i, name) in [tr("Sistema", "System"), "UEFI"].iter().enumerate() {
                        if let Some(p) = self.setup.part(i == 1) {
                            let text = format!(
                                "{name} — #{}  {}  ·  {} MiB",
                                p.index,
                                p.name,
                                p.size_mb()
                            );
                            self.setup_text(x, y + 104 + 25 * i, w, &text, INK);
                        }
                    }
                    self.setup_text(
                        x,
                        y + 173,
                        w,
                        tr(
                            "Instalar grava os arquivos do sistema e do boot nas partições acima.",
                            "Install writes system and boot files to the partitions above.",
                        ),
                        MUTED,
                    );
                }
            }
        }
        if !status.is_empty() {
            let status_y = l.footer.saturating_sub(24);
            self.setup_text(
                x,
                status_y,
                w,
                &status,
                if busy { ACCENT } else { (150, 39, 67) },
            );
        }
        if busy {
            return;
        }
        if step > 0 {
            self.setup_button(l.button(0), tr("Voltar", "Back"), false);
        }
        let next = if step == 8 {
            if mode == Mode::Install {
                tr("Instalar", "Install")
            } else {
                tr("Salvar", "Save")
            }
        } else if step == 2 && mode == Mode::Live {
            tr("Experimentar", "Try Yasmin OS")
        } else {
            tr("Avançar", "Next")
        };
        self.setup_button(l.button(1), next, true);
    }

    fn advance_setup(&mut self, sh: &Shell) {
        let s = &mut self.setup;
        s.status.clear();
        if s.ready {
            acpi::reboot();
        }
        match s.step {
            2 if s.mode == Mode::Live => self.finish_setup(sh),
            2 if s.mode == Mode::Configure && current_target().is_none() => {
                s.status = String::from(s.text(
                    "Nenhuma partição de sistema montada.",
                    "No mounted system partition.",
                ))
            }
            2 if s.mode == Mode::Configure => s.step = 4,
            2 if !installer::can_install() => {
                s.status = String::from(s.text(
                    "Inicie com uma ISO que contenha os arquivos UEFI.",
                    "Boot from an ISO containing the UEFI files.",
                ))
            }
            3 if s.part(false).is_none() || s.part(true).is_none() => {
                s.status = String::from(s.text(
                    "São necessárias uma partição FAT32 e uma EFI FAT32.",
                    "A FAT32 system partition and a FAT32 ESP are required.",
                ))
            }
            5 if s.account_error().is_some() => {
                s.status = String::from(s.account_error().unwrap_or(""))
            }
            7 if !extra_apps_valid(&s.prefs.extra_apps) => {
                s.status = String::from(s.text(
                    "Informe até 8 nomes de arquivos .ELF ou .EXE.",
                    "Enter up to 8 .ELF or .EXE filenames.",
                ));
            }
            8 => {
                let label = s.text("Salvando no disco…", "Writing to disk…");
                self.setup.status = String::from(label);
                self.setup.busy = true;
                self.redraw_all(sh);
                self.setup.busy = false;
                self.setup.status.clear();
                self.finish_setup(sh);
            }
            _ => {
                s.step += 1;
                s.focus = 0;
            }
        }
        self.redraw_all(sh);
    }

    fn back_setup(&mut self, sh: &Shell) {
        let s = &mut self.setup;
        if s.ready {
            return;
        }
        s.step = if s.step == 4 && s.mode != Mode::Install {
            2
        } else {
            s.step.saturating_sub(1)
        };
        s.status.clear();
        s.focus = 0;
        self.redraw_all(sh);
    }

    pub fn handle_oobe_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        if self.screen_mode != ScreenMode::Oobe {
            return false;
        }
        if matches!(ev, KeyEvent::Enter) {
            self.advance_setup(sh);
            return true;
        }
        if matches!(ev, KeyEvent::Escape) {
            self.back_setup(sh);
            return true;
        }
        let s = &mut self.setup;
        if s.ready {
            return true;
        }
        s.status.clear();
        let direction: isize = match ev {
            KeyEvent::Up => -1,
            KeyEvent::Down => 1,
            _ => 0,
        };
        match s.step {
            0 if direction != 0 => s.prefs.english = !s.prefs.english,
            1 if direction != 0 => {
                s.prefs.abnt2 = !s.prefs.abnt2;
                keyboard::set_abnt2(s.prefs.abnt2);
            }
            2 if direction != 0 => {
                let index = match s.mode {
                    Mode::Install => 0,
                    Mode::Configure => 1,
                    Mode::Live => 2,
                };
                s.mode = [Mode::Install, Mode::Configure, Mode::Live]
                    [(index + direction).rem_euclid(3isize) as usize];
            }
            3 if matches!(ev, KeyEvent::Tab) => s.focus = 1 - s.focus,
            3 if direction != 0 => s.cycle_part(s.focus == 1, direction),
            4 if direction != 0 => {
                let delta = direction;
                s.prefs.zone =
                    (s.prefs.zone as isize + delta).rem_euclid(ZONES.len() as isize) as usize;
            }
            5 if matches!(ev, KeyEvent::Tab) => s.focus = (s.focus + 1) % 5,
            5 if s.focus == 4 && matches!(ev, KeyEvent::Char(' ')) => {
                s.prefs.ask_login = !s.prefs.ask_login
            }
            5 if s.focus < 4 => {
                let (field, max) = match s.focus {
                    0 => (&mut s.prefs.host, 63),
                    1 => (&mut s.user, 8),
                    2 => (&mut s.password, 64),
                    _ => (&mut s.confirmation, 64),
                };
                match ev {
                    KeyEvent::Char(c) if !c.is_control() && field.len() + c.len_utf8() <= max => {
                        field.push(c)
                    }
                    KeyEvent::Backspace => {
                        field.pop();
                    }
                    _ => return true,
                }
            }
            6 if direction != 0 || matches!(ev, KeyEvent::Char(' ')) => {
                s.prefs.tablet_mode = !s.prefs.tablet_mode;
            }
            7 if direction != 0 || matches!(ev, KeyEvent::Tab) => {
                s.focus = (s.focus as isize + if direction == 0 { 1 } else { direction })
                    .rem_euclid(6) as usize
            }
            7 if s.focus == 5 => match ev {
                KeyEvent::Char(c)
                    if !c.is_control() && s.prefs.extra_apps.len() + c.len_utf8() <= 150 =>
                {
                    s.prefs.extra_apps.push(c)
                }
                KeyEvent::Backspace => {
                    s.prefs.extra_apps.pop();
                }
                _ => return true,
            },
            7 if matches!(ev, KeyEvent::Char(' ')) => toggle_startup(s, s.focus),
            _ => return true,
        }
        self.redraw_all(sh);
        true
    }

    pub(super) fn handle_oobe_click(&mut self, mx: usize, my: usize, sh: &Shell) {
        if self.width < 360 || self.height < 470 {
            return;
        }
        let l = Layout::new(self.width, self.height);
        if contains(l.button(1), mx, my) {
            self.advance_setup(sh);
            return;
        }
        if contains(l.button(0), mx, my) {
            self.back_setup(sh);
            return;
        }
        let s = &mut self.setup;
        if s.ready {
            return;
        }
        s.status.clear();
        let row = l.selection.iter().position(|&r| contains(r, mx, my));
        match s.step {
            0 if row.is_some_and(|i| i < 2) => s.prefs.english = row == Some(1),
            1 if row.is_some_and(|i| i < 2) => {
                s.prefs.abnt2 = row == Some(0);
                keyboard::set_abnt2(s.prefs.abnt2);
            }
            2 if let Some(i) = row.filter(|i| *i < 3) => {
                s.mode = [Mode::Install, Mode::Configure, Mode::Live][i]
            }
            3 => {
                for i in 0..2 {
                    for forward in [false, true] {
                        if contains(l.disk_arrow(i, forward), mx, my) {
                            s.focus = i;
                            s.cycle_part(i == 1, if forward { 1 } else { -1 });
                        }
                    }
                }
            }
            4 => {
                if let Some(i) = (0..ZONES.len()).find(|&i| contains(l.zone(i), mx, my)) {
                    s.prefs.zone = i;
                }
            }
            5 => {
                if let Some(i) = (0..4).find(|&i| contains(l.account(i), mx, my)) {
                    s.focus = i;
                }
                if contains(
                    WindowRect {
                        x: l.x,
                        y: l.y + 226,
                        w: l.w,
                        h: 32,
                    },
                    mx,
                    my,
                ) {
                    s.focus = 4;
                    s.prefs.ask_login = !s.prefs.ask_login;
                }
            }
            6 if row.is_some_and(|i| i < 2) => s.prefs.tablet_mode = row == Some(1),
            7 if contains(l.extra_apps(), mx, my) => s.focus = 5,
            7 if let Some(i) = (0..5).find(|&i| contains(l.startup(i), mx, my)) => {
                s.focus = i;
                toggle_startup(s, i);
            }
            _ => {}
        }
        self.redraw_all(sh);
    }
}

fn is_executable_name(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    !stem.is_empty()
        && stem.len() <= 8
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && (ext.eq_ignore_ascii_case("elf") || ext.eq_ignore_ascii_case("exe"))
}

fn extra_apps_valid(list: &str) -> bool {
    let mut count = 0;
    for name in list
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        count += 1;
        if count > 8 || !is_executable_name(name) {
            return false;
        }
    }
    true
}

fn toggle_startup(s: &mut Wizard, index: usize) {
    if index == 4 {
        s.prefs.welcome = !s.prefs.welcome;
    } else {
        s.prefs.apps ^= 1 << index;
    }
}
