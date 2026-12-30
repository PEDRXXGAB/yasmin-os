//! First run, local account provisioning, and installation onto existing GPT volumes.
use alloc::{format, string::String, vec::Vec};
use core::fmt::Write;
use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;

use super::{Desktop, DesktopShell, ScreenMode, WindowId, WindowRect};
use crate::{
    arch::{acpi, idt},
    drivers::{
        keyboard::{self, KeyEvent},
        rtc,
    },
    fs::{
        fat32, installer,
        partition::{self, Partition, Scheme},
    },
    gui::{gfx, qoi},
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    ModeSelect,
    Prefs,
    TimeZone,
    Account,
    Experience,
    Startup,
    Partitions,
    Review,
    Progress,
    Done,
}

const LIVE_STEPS: [Step; 4] = [Step::ModeSelect, Step::Prefs, Step::Experience, Step::Done];
const CONFIG_STEPS: [Step; 8] = [
    Step::ModeSelect,
    Step::Prefs,
    Step::TimeZone,
    Step::Account,
    Step::Experience,
    Step::Startup,
    Step::Review,
    Step::Done,
];
const INSTALL_STEPS: [Step; 10] = [
    Step::ModeSelect,
    Step::Prefs,
    Step::TimeZone,
    Step::Account,
    Step::Experience,
    Step::Startup,
    Step::Partitions,
    Step::Review,
    Step::Progress,
    Step::Done,
];

fn steps_for(mode: Mode) -> &'static [Step] {
    match mode {
        Mode::Live => &LIVE_STEPS,
        Mode::Configure => &CONFIG_STEPS,
        Mode::Install => &INSTALL_STEPS,
    }
}

fn step_label(step: Step, english: bool) -> &'static str {
    match (step, english) {
        (Step::ModeSelect, false) => "Início",
        (Step::ModeSelect, true) => "Start",
        (Step::Prefs, false) => "Idioma e teclado",
        (Step::Prefs, true) => "Language & keyboard",
        (Step::TimeZone, false) => "Fuso horário",
        (Step::TimeZone, true) => "Time zone",
        (Step::Account, false) => "Conta local",
        (Step::Account, true) => "Local account",
        (Step::Experience, false) => "Aparência",
        (Step::Experience, true) => "Experience",
        (Step::Startup, false) => "Aplicativos",
        (Step::Startup, true) => "Startup apps",
        (Step::Partitions, false) => "Partições",
        (Step::Partitions, true) => "Partitions",
        (Step::Review, false) => "Revisão",
        (Step::Review, true) => "Review",
        (Step::Progress, false) => "Progresso",
        (Step::Progress, true) => "Progress",
        (Step::Done, false) => "Concluído",
        (Step::Done, true) => "Done",
    }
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
    pub(super) desktop_shell: DesktopShell,
    pub(super) tablet_mode: bool,
    scale: usize,
    contrast: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            host: String::from("yasmin-os"),
            english: false,
            abnt2: true,
            zone: 0,
            apps: 0,
            extra_apps: String::new(),
            welcome: true,
            ask_login: true,
            desktop_shell: DesktopShell::Aero,
            tablet_mode: false,
            scale: 100,
            contrast: false,
        }
    }
}

pub(super) struct Wizard {
    step_idx: usize,
    focus: usize,
    mode: Mode,
    prefs: Preferences,
    user: String,
    password: String,
    confirmation: String,
    kb_test: String,
    status: String,
    parts: Vec<Partition>,
    system: usize,
    esp: usize,
    ready: bool,
    busy: bool,
    progress_phase: &'static str,
    progress_pct: u8,
    install_err: Option<installer::InstallError>,
    installed_summary: String,
    review_entered_tick: u64,
}
impl Wizard {
    pub(super) fn new() -> Self {
        Self {
            step_idx: 0,
            focus: 0,
            mode: Mode::Configure,
            prefs: Preferences::default(),
            user: String::new(),
            password: String::new(),
            confirmation: String::new(),
            kb_test: String::new(),
            status: String::new(),
            parts: Vec::new(),
            system: 0,
            esp: 0,
            ready: false,
            busy: false,
            progress_phase: "",
            progress_pct: 0,
            install_err: None,
            installed_summary: String::new(),
            review_entered_tick: 0,
        }
    }
    fn current_step(&self) -> Step {
        let seq = steps_for(self.mode);
        seq[self.step_idx.min(seq.len() - 1)]
    }
    fn step_count(&self) -> usize {
        steps_for(self.mode).len()
    }
    fn text<'a>(&self, pt: &'a str, en: &'a str) -> &'a str {
        if self.prefs.english { en } else { pt }
    }
    fn mode_available(&self, mode: Mode) -> Result<(), &'static str> {
        match mode {
            Mode::Live => Ok(()),
            Mode::Configure => {
                if current_target().is_some() {
                    Ok(())
                } else {
                    Err(self.text("Unidade C: não encontrada", "Drive C: not found"))
                }
            }
            Mode::Install => {
                if !installer::can_install() {
                    Err(self.text("ISO sem arquivos UEFI", "ISO missing UEFI files"))
                } else if self.candidates(false).next().is_none()
                    || self.candidates(true).next().is_none()
                {
                    Err(self.text(
                        "Requer GPT FAT32 + EFI",
                        "Requires GPT FAT32 + EFI",
                    ))
                } else {
                    Ok(())
                }
            }
        }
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
    fn switch_mode(&mut self, new_mode: Mode) {
        if self.mode != new_mode {
            self.mode = new_mode;
            self.step_idx = 0;
            self.system = 0;
            self.esp = 0;
            self.install_err = None;
            self.installed_summary.clear();
            self.progress_pct = 0;
            self.progress_phase = "";
            self.status.clear();
        }
    }
    fn account_error(&self) -> Option<(usize, &'static str)> {
        let host = self.prefs.host.as_bytes();
        if host.is_empty()
            || host.len() > 63
            || !host[0].is_ascii_alphanumeric()
            || !host[host.len() - 1].is_ascii_alphanumeric()
            || !host.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        {
            return Some((
                0,
                self.text(
                    "Use letras, números e hífens no nome do computador.",
                    "Use letters, digits and hyphens for the computer name.",
                ),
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
            return Some((
                1,
                self.text(
                    "Use de 1 a 8 caracteres no usuário, começando com uma letra.",
                    "Use 1 to 8 username characters, starting with a letter.",
                ),
            ));
        }
        if self.password.chars().count() < 8 {
            return Some((
                2,
                self.text(
                    "A senha precisa ter pelo menos 8 caracteres.",
                    "Use at least 8 characters for the password.",
                ),
            ));
        }
        if self.password != self.confirmation {
            return Some((
                3,
                self.text(
                    "As senhas precisam ser iguais.",
                    "The passwords must match.",
                ),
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
        "USER={user}\nHASH={hash}\nHOST={}\nLANG={}\nABNT2={}\nZONE={}\nAPPS={}\nEXTRA={}\nWELCOME={}\nLOGIN={}\nSHELL={}\nTABLET={}\nSCALE={}\nCONTRAST={}\nBOOTS={boots}\n",
        p.host,
        if p.english { "en-US" } else { "pt-BR" },
        u8::from(p.abnt2),
        p.zone,
        p.apps,
        p.extra_apps,
        u8::from(p.welcome),
        u8::from(p.ask_login),
        p.desktop_shell.key(),
        u8::from(p.tablet_mode),
        p.scale,
        u8::from(p.contrast)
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
                                .unwrap_or(0)
                        }
                        "APPS" => prefs.apps = value.parse().unwrap_or(0),
                        "EXTRA" if value.len() <= 150 => prefs.extra_apps = String::from(value),
                        "WELCOME" => prefs.welcome = value != "0",
                        "LOGIN" => prefs.ask_login = value != "0",
                        "SHELL" => prefs.desktop_shell = DesktopShell::parse(value),
                        "TABLET" => prefs.tablet_mode = value == "1",
                        "SCALE" => prefs.scale = value.parse::<usize>().unwrap_or(100).clamp(100, 150),
                        "CONTRAST" => prefs.contrast = value == "1",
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
        self.setup.focus = match self.setup.mode {
            Mode::Live => 0,
            Mode::Configure => 1,
            Mode::Install => 2,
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

    pub(super) fn save_oobe_shell_pref(&mut self) {
        self.session_config.desktop_shell = self.desktop_shell;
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
        self.desktop_shell = prefs.desktop_shell;
        if self.desktop_shell.is_hyper() {
            self.dark_theme = true;
        }
        self.tablet_mode = prefs.tablet_mode;
        self.ui_scale_pct = prefs.scale.clamp(100, 150);
        self.visual.contrast = prefs.contrast;
        self.sync_sidebar_width();
        self.tablet.start_open = self.tablet_mode;
        if self.custom_wallpaper.is_none() && self.active_wallpaper == 0 {
            self.apply_shell_default_wallpaper();
        }
    }

    pub fn open_startup_apps(&mut self, sh: &Shell) {
        if !self.startup_pending
            || self.screen_mode != ScreenMode::Desktop
            || self.user_name.eq_ignore_ascii_case("Convidado")
        {
            return;
        }
        self.startup_pending = false;
        if !super::app_picker::has_completed_selection() {
            self.app_picker.open = true;
            self.welcome.startup = false;
        }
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

    fn run_install_with_progress(&mut self, sh: &Shell) {
        if self.setup.busy {
            return;
        }
        let Some(sys_lba) = self.setup.part(false).map(|p| p.first_lba) else {
            self.setup.status = String::from("Selecione uma partição FAT32 para o sistema.");
            return;
        };
        let Some(efi_lba) = self.setup.part(true).map(|p| p.first_lba) else {
            self.setup.status = String::from("Selecione uma partição EFI FAT32.");
            return;
        };
        self.setup.busy = true;
        self.setup.install_err = None;
        self.setup.status.clear();
        self.setup.progress_phase = "Verificando destinos";
        self.setup.progress_pct = 5;
        let seq = steps_for(self.setup.mode);
        if let Some(pos) = seq.iter().position(|&s| s == Step::Progress) {
            self.setup.step_idx = pos;
        }
        self.redraw_all(sh);

        let hash = hash_password(&self.setup.password);
        let contents = config(&self.setup.prefs, &self.setup.user, &hash, 1);
        let user = self.setup.user.clone();
        // Present phase updates live during blocking writes
        let res = installer::install_selected_with_progress(
            sys_lba,
            efi_lba,
            &user,
            contents.as_bytes(),
            |phase, pct| {
                self.setup.progress_phase = phase;
                self.setup.progress_pct = pct;
                crate::serial_println!("[OOBE] {} ({}%)", phase, pct);
                self.draw_oobe_screen();
                self.present_rect(0, 0, self.width, self.height);
            },
        );
        self.setup.busy = false;
        match res {
            Ok(report) => {
                crate::subsystems::vault_crypto::zeroize_string(&mut self.setup.password);
                crate::subsystems::vault_crypto::zeroize_string(&mut self.setup.confirmation);
                self.setup.progress_phase = "Concluído";
                self.setup.progress_pct = 100;
                self.setup.installed_summary = format!(
                    "Sistema em GPT #{}  ·  Boot EFI em GPT #{}{}",
                    report.system_index,
                    report.efi_index,
                    if report.rootfs_written {
                        "  ·  Linux EXT2 gravado"
                    } else {
                        ""
                    }
                );
                self.setup.ready = true;
                if let Some(pos) = seq.iter().position(|&s| s == Step::Done) {
                    self.setup.step_idx = pos;
                }
            }
            Err(err) => {
                self.setup.status = String::from(err.message);
                self.setup.install_err = Some(err);
            }
        }
    }

    fn finish_configure(&mut self) -> Result<(), &'static str> {
        if current_target().is_none() {
            return Err("Unidade C: de configuração indisponível.");
        }
        let hash = hash_password(&self.setup.password);
        let contents = config(&self.setup.prefs, &self.setup.user, &hash, 1);
        write_profile(&self.setup.user, contents.as_bytes())?;
        self.session_config = self.setup.prefs.clone();
        self.local_user = self.setup.user.clone();
        self.user_name = self.local_user.clone();
        self.password_hash = hash;
        crate::subsystems::vault_crypto::zeroize_string(&mut self.setup.password);
        crate::subsystems::vault_crypto::zeroize_string(&mut self.setup.confirmation);
        self.load_saved_theme_from_disk();
        self.welcome.startup = self.session_config.welcome;
        self.apply_setup_preferences();
        self.save_theme_to_disk();
        self.load_shortcuts();
        self.setup.ready = true;
        Ok(())
    }

    fn enter_desktop_from_setup(&mut self, sh: &Shell) {
        let mode = self.setup.mode;
        if mode == Mode::Live && self.password_hash.is_empty() {
            self.session_config = core::mem::take(&mut self.setup.prefs);
            self.user_name = String::from("Convidado");
        }
        self.apply_setup_preferences();
        self.screen_mode = ScreenMode::Desktop;
        self.setup = Wizard::new();
        self.startup_pending = mode != Mode::Live;
        if mode != Mode::Live {
            self.open_startup_apps(sh);
        }
        self.redraw_all(sh);
    }
}

type Color = (u8, u8, u8);
const INK: Color = (31, 38, 56);
const MUTED: Color = (91, 104, 126);
const ACCENT: Color = (91, 87, 214);
const ACCENT_BRIGHT: Color = (126, 122, 242);
const PAPER: Color = (248, 250, 253);
const LINE: Color = (218, 224, 234);
const WHITE: Color = (255, 255, 255);
const ERR_FG: Color = (162, 34, 58);

struct Layout {
    frame: WindowRect,
    x: usize,
    y: usize,
    w: usize,
    rail: usize,
    footer: usize,
    #[allow(dead_code)]
    selection: [WindowRect; 8],
}
impl Layout {
    fn new(width: usize, height: usize) -> Self {
        let w = width.min(940).saturating_sub(24);
        let h = height.min(700).saturating_sub(24);
        let frame = WindowRect {
            x: (width - w) / 2,
            y: (height - h) / 2,
            w,
            h,
        };
        let rail = if w < 680 { 0 } else { 196 };
        let x = frame.x + rail + 24;
        let y = frame.y + 82;
        let w = frame.w.saturating_sub(rail + 48);
        let footer = frame.y + h.saturating_sub(50);
        let mut selection = [WindowRect { x: 0, y: 0, w: 0, h: 0 }; 8];
        for (i, r) in selection.iter_mut().enumerate() {
            *r = WindowRect {
                x,
                y: y + 36 + i * 40,
                w,
                h: 34,
            };
        }
        Self { frame, x, y, w, rail, footer, selection }
    }
    fn button(&self, n: usize) -> WindowRect {
        let w = (self.w / 3).clamp(96, 176);
        let x = if n == 0 { self.x } else { self.x + self.w - w };
        WindowRect { x, y: self.footer, w, h: 34 }
    }
    fn mode_card(&self, i: usize) -> WindowRect {
        if self.w >= 540 {
            let gap = 12usize;
            let cw = (self.w - gap * 2) / 3;
            WindowRect {
                x: self.x + i * (cw + gap),
                y: self.y + 42,
                w: cw,
                h: 196,
            }
        } else {
            WindowRect {
                x: self.x,
                y: self.y + 34 + i * 96,
                w: self.w,
                h: 86,
            }
        }
    }
    fn exp_card(&self, i: usize) -> WindowRect {
        let gap = 10usize;
        let cw = (self.w.saturating_sub(gap * 2)) / 3;
        WindowRect {
            x: self.x + i * (cw + gap),
            y: self.y + 34,
            w: cw,
            h: 178,
        }
    }
    fn exp_tablet_row(&self) -> WindowRect {
        WindowRect {
            x: self.x,
            y: self.y + 224,
            w: self.w,
            h: 36,
        }
    }
    fn kb_test(&self) -> WindowRect {
        WindowRect { x: self.x, y: self.y + 228, w: self.w, h: 34 }
    }
    fn zone(&self, index: usize) -> WindowRect {
        let w = (self.w - 10) / 2;
        WindowRect {
            x: self.x + (index % 2) * (w + 10),
            y: self.y + 46 + (index / 2) * 48,
            w,
            h: 40,
        }
    }
    fn account(&self, index: usize) -> WindowRect {
        let w = (self.w - 12) / 2;
        WindowRect {
            x: self.x + (index % 2) * (w + 12),
            y: self.y + 66 + (index / 2) * 74,
            w,
            h: 34,
        }
    }
    fn startup(&self, index: usize) -> WindowRect {
        WindowRect {
            x: self.x,
            y: self.y + 40 + index * 35,
            w: self.w,
            h: 30,
        }
    }
    fn extra_apps(&self) -> WindowRect {
        WindowRect { x: self.x, y: self.y + 244, w: self.w, h: 32 }
    }
    fn disk_arrow(&self, index: usize, forward: bool) -> WindowRect {
        WindowRect {
            x: self.x + if forward { self.w - 38 } else { 0 },
            y: self.y + 68 + index * 96,
            w: 36,
            h: 38,
        }
    }
    fn rescan_btn(&self) -> WindowRect {
        WindowRect {
            x: self.x + self.w.saturating_sub(124),
            y: self.y + 2,
            w: 124,
            h: 26,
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
    fn setup_button(&mut self, r: WindowRect, text: &str, primary: bool, enabled: bool) {
        let hovered = enabled && r.contains(self.cursor_x, self.cursor_y);
        let shell = self.setup.prefs.desktop_shell;
        let aurora = shell.is_aurora();
        let hyper = shell.is_hyper();
        let (acc, acc_hi, hov_bg) = if hyper { ((104, 120, 235), (132, 148, 250), (234, 237, 255)) } else if aurora {
            ((61, 174, 233), (92, 194, 246), (222, 242, 252))
        } else {
            (ACCENT, ACCENT_BRIGHT, (238, 230, 252))
        };
        let (fill, border, fg) = if !enabled {
            ((234, 230, 240), (206, 198, 218), (146, 136, 160))
        } else if primary {
            (if hovered { acc_hi } else { acc }, acc_hi, WHITE)
        } else {
            (if hovered { hov_bg } else { WHITE }, if hovered { acc } else { LINE }, INK)
        };
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, border, 255, 10);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w.saturating_sub(2), r.h.saturating_sub(2), fill, 255, 9);
        let tw = self.font.measure_width_ex(text, 13, true);
        self.draw_text_bold(
            r.x + r.w.saturating_sub(tw) / 2,
            r.y + (r.h - 14) / 2,
            text,
            13,
            fg,
            r.w.saturating_sub(6),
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
        let border = if focused {
            ACCENT_BRIGHT
        } else if selected {
            ACCENT
        } else {
            LINE
        };
        let fill = if selected { (240, 228, 254) } else { WHITE };
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, border, 255, 10);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w.saturating_sub(2), r.h.saturating_sub(2), fill, 255, 9);
        if focused {
            self.fill_aurora_round_rect(r.x + 2, r.y + r.h - 4, r.w.saturating_sub(4), 2, ACCENT, 255, 1);
        }
        self.fill_rect(
            r.x + 12,
            r.y + (r.h - 13) / 2,
            13,
            13,
            if selected { ACCENT } else { (150, 136, 168) },
        );
        self.fill_rect(
            r.x + 14,
            r.y + (r.h - 9) / 2,
            9,
            9,
            if selected { ACCENT } else { WHITE },
        );
        if selected {
            self.draw_text_bold(
                r.x + 14,
                r.y + (r.h - 12) / 2,
                if check { "v" } else { "*" },
                10,
                WHITE,
                10,
            );
        }
        self.setup_text(r.x + 34, r.y + (r.h - 15) / 2, r.w - 40, label, INK);
    }
    fn setup_field(&mut self, r: WindowRect, label: &str, value: &str, focus: bool, secret: bool) {
        self.draw_text_aa(r.x, r.y - 18, label, 12, MUTED, r.w);
        let invalid = (label.contains("Nome do computador") || label.contains("Computer name")) && !value.is_empty()
            && (value.len() > 63
                || !value.as_bytes()[0].is_ascii_alphanumeric()
                || !value.as_bytes()[value.len() - 1].is_ascii_alphanumeric()
                || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            || (label.contains("Usuário") || label.contains("Username")) && !value.is_empty()
                && (value.len() > 8
                    || !value.as_bytes()[0].is_ascii_alphabetic()
                    || value.eq_ignore_ascii_case("Convidado")
                    || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
            || (label.contains("Senha") || label.contains("Password")) && !value.is_empty() && value.chars().count() < 8
            || (label.contains("Confirmar") || label.contains("Confirm")) && !value.is_empty() && value != self.setup.password;
        let edge = if invalid { ERR_FG } else if focus { ACCENT } else { LINE };
        self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, edge, 255, 9);
        self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w.saturating_sub(2), r.h.saturating_sub(2), WHITE, 255, 8);
        let text = if secret {
            "*".repeat(value.chars().count())
        } else {
            String::from(value)
        };
        let mut tail = text.as_str();
        while self.font.measure_width(tail, 13) > r.w.saturating_sub(24) {
            let Some(ch) = tail.chars().next() else { break };
            tail = &tail[ch.len_utf8()..];
        }
        self.setup_text(r.x + 10, r.y + 8, r.w - 20, tail, INK);
        if focus {
            let caret = self.font.measure_width(tail, 13).min(r.w - 16);
            self.fill_rect(r.x + 11 + caret, r.y + 8, 2, 17, ACCENT);
        }
    }

    pub(super) fn draw_oobe_screen(&mut self) {
        // Wallpaper backdrop dimmed softly, purple Aero gradient fallback
        if self.bg_buf.len() == self.width * self.height {
            self.back_buf.copy_from_slice(self.bg_buf);
            let tint = if self.setup.prefs.desktop_shell.is_aurora() {
                (16, 32, 54)
            } else {
                (24, 14, 42)
            };
            self.fill_rect_alpha(0, 0, self.width, self.height, tint, 148);
        } else {
            self.fill_vgrad(0, 0, self.width, self.height, (34, 20, 52), (69, 42, 91));
        }
        if self.width < 360 || self.height < 460 {
            self.setup_text(12, 12, self.width.saturating_sub(24), "Yasmin OS — 360x460", WHITE);
            return;
        }
        let l = Layout::new(self.width, self.height);
        let f = l.frame;
        let (x, y, w) = (l.x, l.y, l.w);
        let english = self.setup.prefs.english;
        let tr = |pt, en| if english { en } else { pt };
        let mode = self.setup.mode;
        let step = self.setup.current_step();
        let step_idx = self.setup.step_idx;
        let step_total = self.setup.step_count();
        let focus = self.setup.focus;
        let busy = self.setup.busy;
        let status = self.setup.status.clone();

        // Quiet, shell-aware backdrop with a clean setup surface.
        gfx::draw_soft_shadow(
            self.back_buf, self.width, self.height,
            f.x as i32, f.y as i32, f.w as i32, f.h as i32,
            self.height, true,
        );
        let shell_accent = if self.setup.prefs.desktop_shell.is_hyper() { (104, 120, 235) }
            else if self.setup.prefs.desktop_shell.is_aurora() { (40, 151, 210) } else { ACCENT };
        self.fill_aurora_round_rect(f.x.saturating_sub(3), f.y.saturating_sub(3), f.w + 6, f.h + 6, shell_accent, 72, 20);
        self.fill_aurora_round_rect(f.x, f.y, f.w, f.h, (210, 216, 228), 255, 18);
        self.fill_aurora_round_rect(f.x + 1, f.y + 1, f.w.saturating_sub(2), f.h.saturating_sub(2), PAPER, 255, 17);

        // Left step rail on wider screens
        if l.rail > 0 {
            self.fill_vgrad(f.x + 1, f.y + 1, l.rail - 1, f.h - 2, (24, 31, 54), (37, 43, 72));
            qoi::blit_rgba(
                self.back_buf, self.width, self.height,
                &self.theme.logo_mini, (f.x + 20) as i32, (f.y + 22) as i32,
            );
            self.draw_text_bold(f.x + 44, f.y + 20, "Yasmin OS", 17, WHITE, 130);
            let seq = steps_for(mode);
            for (i, &st) in seq.iter().enumerate() {
                let py = f.y + 68 + i * 34;
                if i == step_idx {
                    self.fill_aurora_round_rect(f.x + 10, py - 5, l.rail - 20, 28, (108, 119, 213), 90, 9);
                    self.fill_aurora_round_rect(f.x + 10, py - 5, 3, 28, shell_accent, 255, 1);
                }
                let done_mark = i < step_idx;
                let col = if i == step_idx {
                    WHITE
                } else if done_mark {
                    (226, 206, 248)
                } else {
                    (178, 158, 204)
                };
                let lbl = step_label(st, english);
                self.fill_aurora_round_rect(f.x + 20, py + 1, 18, 18, if done_mark { (69, 177, 139) } else if i == step_idx { shell_accent } else { (75, 83, 112) }, 255, 9);
                self.draw_text_bold(f.x + 25, py + 5, if done_mark { "✓" } else { if i == step_idx { "•" } else { "·" } }, 10, WHITE, 10);
                self.draw_text_aa(f.x + 46, py + 1, lbl, 12, col, l.rail - 56);
            }
        }

        // Consistent header: Step N of M badge + title
        let badge = format!(
            "{} {} {} {}",
            tr("Etapa", "Step"),
            step_idx + 1,
            tr("de", "of"),
            step_total
        );
        self.draw_text_bold(x, f.y + 16, &badge, 11, ACCENT, w);
        self.draw_text_bold(
            x,
            f.y + 34,
            step_label(step, english),
            if w < 420 { 20 } else { 23 },
            INK,
            w,
        );
        self.fill_aurora_round_rect(x, f.y + 66, w, 3, LINE, 255, 2);
        let progress_w = w.saturating_mul(step_idx + 1) / step_total.max(1);
        self.fill_aurora_round_rect(x, f.y + 66, progress_w, 3, shell_accent, 255, 2);

        match step {
            Step::ModeSelect => {
                self.setup_text(
                    x, y + 6, w,
                    tr("Como você deseja usar o Yasmin OS hoje?", "How would you like to use Yasmin OS today?"),
                    MUTED,
                );
                let cards = [
                    (
                        Mode::Live,
                        tr("Experimentar", "Try Yasmin OS"),
                        tr("Sessão temporária no desktop, sem gravar no disco.", "Temporary desktop session without writing to disk."),
                    ),
                    (
                        Mode::Configure,
                        tr("Configurar este sistema", "Set up this system"),
                        tr("Salva conta local e preferências na unidade C:.", "Saves local account and preferences on drive C:."),
                    ),
                    (
                        Mode::Install,
                        tr("Instalar em disco", "Install to disk"),
                        tr("Grava o Yasmin OS nas partições GPT/FAT32 + EFI.", "Writes Yasmin OS to GPT/FAT32 + EFI partitions."),
                    ),
                ];
                for (i, (m, title, desc)) in cards.iter().enumerate() {
                    let r = l.mode_card(i);
                    let avail = self.setup.mode_available(*m);
                    let selected = mode == *m;
                    let focused = focus == i;
                    let hov = r.contains(self.cursor_x, self.cursor_y);
                    let border = if focused {
                        ACCENT_BRIGHT
                    } else if selected {
                        ACCENT
                    } else if hov && avail.is_ok() {
                        (168, 134, 224)
                    } else {
                        LINE
                    };
                    let fill = if avail.is_err() {
                        (242, 238, 246)
                    } else if selected {
                        (240, 228, 255)
                    } else {
                        WHITE
                    };
                    self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, border, 255, 14);
                    self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w.saturating_sub(2), r.h.saturating_sub(2), fill, 255, 13);
                    if selected {
                        let active_accent = if self.setup.prefs.desktop_shell.is_hyper() { (104, 120, 235) }
                            else if self.setup.prefs.desktop_shell.is_aurora() { (40, 151, 210) } else { ACCENT };
                        self.fill_aurora_round_rect(r.x + 10, r.y + r.h - 5, r.w.saturating_sub(20), 3, active_accent, 255, 2);
                    }
                    if r.h >= 120 {
                        let icon_ref = match m {
                            Mode::Live => &self.theme.computer,
                            Mode::Configure => &self.theme.logo_orb,
                            Mode::Install => &self.theme.drive,
                        };
                        qoi::blit_fit(self.back_buf, self.width, self.height, icon_ref, r.x + (r.w - 40) / 2, r.y + 16, 40, 40);
                        self.draw_text_bold(r.x + 12, r.y + 68, title, 13, if avail.is_ok() { INK } else { MUTED }, r.w - 24);
                        self.draw_text_aa(r.x + 12, r.y + 92, desc, 11, MUTED, r.w - 24);
                        let badge_y = r.y + r.h - 28;
                        match avail {
                            Ok(()) if selected => {
                                self.fill_rect_alpha(r.x + 12, badge_y, 94, 18, ACCENT, 235);
                                self.draw_text_bold(r.x + 18, badge_y + 3, tr("Selecionado", "Selected"), 10, WHITE, 82);
                            }
                            Ok(()) => {
                                self.draw_text_aa(r.x + 12, badge_y + 3, tr("Disponível", "Available"), 10, (54, 128, 72), r.w - 24);
                            }
                            Err(reason) => {
                                self.draw_text_bold(r.x + 12, badge_y + 3, reason, 10, ERR_FG, r.w - 24);
                            }
                        }
                    } else {
                        let icon_ref = match m {
                            Mode::Live => &self.theme.computer,
                            Mode::Configure => &self.theme.logo_orb,
                            Mode::Install => &self.theme.drive,
                        };
                        qoi::blit_fit(self.back_buf, self.width, self.height, icon_ref, r.x + 12, r.y + 22, 36, 36);
                        self.draw_text_bold(r.x + 58, r.y + 12, title, 13, if avail.is_ok() { INK } else { MUTED }, r.w - 70);
                        self.draw_text_aa(r.x + 58, r.y + 32, desc, 11, MUTED, r.w - 70);
                        if let Err(reason) = avail {
                            self.draw_text_bold(r.x + 58, r.y + 56, reason, 10, ERR_FG, r.w - 70);
                        }
                    }
                }
            }
            Step::Prefs => {
                let e = self.setup.prefs.english;
                let abnt = self.setup.prefs.abnt2;
                self.draw_text_bold(x, y + 4, tr("Idioma", "Language"), 12, INK, w);
                self.setup_row(WindowRect { x, y: y + 24, w, h: 32 }, "Português (Brasil)", !e, focus == 0, false);
                self.setup_row(WindowRect { x, y: y + 62, w, h: 32 }, "English (United States)", e, focus == 1, false);
                self.draw_text_bold(x, y + 108, tr("Layout do teclado", "Keyboard layout"), 12, INK, w);
                self.setup_row(WindowRect { x, y: y + 128, w, h: 32 }, "Português (Brasil) · ABNT2", abnt, focus == 2, false);
                self.setup_row(WindowRect { x, y: y + 166, w, h: 32 }, "English (US) · QWERTY", !abnt, focus == 3, false);
                let kb_val = self.setup.kb_test.clone();
                self.setup_field(
                    l.kb_test(),
                    tr("Teste de teclado (digite acentos e ç)", "Keyboard test (try accents & symbols)"),
                    &kb_val,
                    focus == 4,
                    false,
                );
                let scale_label = format!("{} · {}%", tr("Tamanho do texto", "Text size"), self.setup.prefs.scale);
                self.setup_row(WindowRect { x, y: y + 270, w, h: 32 }, &scale_label, self.setup.prefs.scale > 100, focus == 5, true);
                self.setup_row(WindowRect { x, y: y + 308, w, h: 32 }, tr("Contraste reforçado", "High contrast"), self.setup.prefs.contrast, focus == 6, true);
            }
            Step::TimeZone => {
                let zone = self.setup.prefs.zone;
                self.setup_text(x, y + 6, w, tr("O relógio usará o deslocamento UTC escolhido.", "The clock uses the selected UTC offset."), MUTED);
                for (i, (name, offset, _)) in ZONES.iter().enumerate() {
                    let text = if w < 460 { String::from(*offset) } else { format!("{name}  {offset}") };
                    self.setup_row(l.zone(i), &text, zone == i, focus == i, false);
                }
            }
            Step::Account => {
                let (host, user, pass, repeat) = (
                    self.setup.prefs.host.clone(),
                    self.setup.user.clone(),
                    self.setup.password.clone(),
                    self.setup.confirmation.clone(),
                );
                let login = self.setup.prefs.ask_login;
                self.setup_text(x, y + 6, w, tr("Crie sua conta local e nomeie o computador.", "Create your local account and name the computer."), MUTED);
                for (i, (label, value)) in [
                    (tr("Nome do computador", "Computer name"), host),
                    (tr("Usuário (1–8 caracteres)", "Username (1–8 chars)"), user),
                    (tr("Senha (mín. 8 caracteres)", "Password (min 8 chars)"), pass),
                    (tr("Confirmar senha", "Confirm password"), repeat),
                ]
                .iter()
                .enumerate()
                {
                    let field = l.account(i);
                    let invalid = match i {
                        0 => !value.is_empty() && (value.len() > 63 || !value.as_bytes()[0].is_ascii_alphanumeric() || !value.as_bytes()[value.len() - 1].is_ascii_alphanumeric() || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')),
                        1 => !value.is_empty() && (value.len() > 8 || !value.as_bytes()[0].is_ascii_alphabetic() || value.eq_ignore_ascii_case("Convidado") || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')),
                        2 => !value.is_empty() && value.chars().count() < 8,
                        3 => !value.is_empty() && *value != self.setup.password,
                        _ => false,
                    };
                    self.setup_field(field, label, value, focus == i, i >= 2);
                    if invalid {
                        let hint = match i {
                            0 => tr("Use letras, números e hífens.", "Use letters, numbers and hyphens."),
                            1 => tr("Até 8 caracteres, começando com letra.", "Up to 8 characters, starting with a letter."),
                            2 => tr("Use ao menos 8 caracteres.", "Use at least 8 characters."),
                            _ => tr("As senhas ainda não coincidem.", "Passwords do not match yet."),
                        };
                        self.draw_text_aa(field.x + 2, field.y + field.h + 3, hint, 10, ERR_FG, field.w - 4);
                    }
                }
                self.setup_row(
                    WindowRect { x, y: y + 206, w, h: 32 },
                    tr("Pedir senha ao iniciar", "Require my password when signing in"),
                    login,
                    focus == 4,
                    true,
                );
            }
            Step::Experience => {
                let shell = self.setup.prefs.desktop_shell;
                let tablet = self.setup.prefs.tablet_mode;
                self.setup_text(
                    x,
                    y + 4,
                    w,
                    tr(
                        "Escolha a interface do sistema (você pode trocar depois no Painel de Controle).",
                        "Choose the system interface (you can switch later in Control Panel).",
                    ),
                    MUTED,
                );
                for (i, (target_shell, title, desc)) in [
                    (
                        DesktopShell::Aero,
                        tr("Aero (Vista)", "Aero (Vista)"),
                        tr("Vidro, sidebar e menu clássico.", "Glass, sidebar & classic menu."),
                    ),
                    (
                        DesktopShell::Aurora,
                        tr("Aurora (Plasma)", "Aurora (Plasma)"),
                        tr("Breeze, Kickoff e Dolphin.", "Breeze, Kickoff & Dolphin."),
                    ),
                    (
                        DesktopShell::Hyper,
                        tr("Hyper (Googlebook)", "Hyper (Googlebook)"),
                        tr("Leve, dock, widgets e gaveta.", "Fast, dock, widgets & drawer."),
                    ),
                ]
                .iter()
                .enumerate()
                {
                    let r = l.exp_card(i);
                    let sel = shell == *target_shell;
                    let is_aurora = target_shell.is_aurora();
                    let is_hyper = target_shell.is_hyper();
                    let sel_accent = if is_hyper {
                        (96, 122, 232)
                    } else if is_aurora {
                        (61, 174, 233)
                    } else {
                        ACCENT
                    };
                    let sel_bg = if is_hyper {
                        (234, 238, 255)
                    } else if is_aurora {
                        (232, 246, 253)
                    } else {
                        (240, 228, 255)
                    };
                    let border = if focus == i { ACCENT_BRIGHT } else if sel { sel_accent } else { LINE };
                    self.fill_aurora_round_rect(r.x, r.y, r.w, r.h, border, 255, 12);
                    self.fill_aurora_round_rect(r.x + 1, r.y + 1, r.w.saturating_sub(2), r.h.saturating_sub(2), if sel { sel_bg } else { WHITE }, 255, 11);
                    // Miniature preview graphic
                    let (px, py, pw, ph) = (r.x + 10, r.y + 10, r.w - 20, 88);
                    if is_hyper {
                        // Hyper (Googlebook OS) miniature: obsidian + prismatic stripe + top bar + widgets + floating pill dock
                        self.fill_vgrad(px, py, pw, ph, (10, 14, 34), (18, 26, 58));
                        self.fill_rect_alpha(px, py, pw, 8, (8, 10, 20), 210);
                        self.fill_rect_alpha(px + 8, py + 16, 44, 44, (40, 48, 82), 230);
                        self.fill_rect_alpha(px + pw / 2, py + 10, 18, ph - 22, (56, 198, 224), 140);
                        self.fill_rect_alpha(px + pw / 2 + 12, py + 10, 14, ph - 22, (248, 198, 72), 140);
                        // Floating bottom pill dock
                        let dw = pw.saturating_sub(28);
                        self.fill_rect_alpha(px + 14, py + ph - 13, dw, 10, (24, 26, 40), 240);
                        self.fill_rect(px + 20, py + ph - 10, 6, 4, (158, 178, 255));
                        self.fill_rect(px + 30, py + ph - 10, 6, 4, (238, 240, 248));
                        self.fill_rect(px + 40, py + ph - 10, 6, 4, (102, 214, 152));
                    } else if !is_aurora {
                        // Aero miniature: Vista gradient + sidebar + glass window + dark taskbar
                        self.fill_vgrad(px, py, pw, ph, (18, 72, 118), (68, 36, 128));
                        self.fill_rect_alpha(px + pw.saturating_sub(26), py + 4, 22, ph - 18, (255, 255, 255), 60);
                        self.fill_rect_alpha(px + 8, py + 12, pw.saturating_sub(42), 50, (250, 248, 255), 220);
                        self.fill_rect(px + 8, py + 12, pw.saturating_sub(42), 10, ACCENT);
                        self.fill_rect(px, py + ph - 12, pw, 12, (20, 14, 32));
                        self.fill_rect(px + 4, py + ph - 10, 8, 8, ACCENT_BRIGHT);
                    } else {
                        // Aurora (KDE Plasma) miniature: Breeze blue gradient, NO sidebar, flat window & floating panel
                        self.fill_vgrad(px, py, pw, ph, (26, 46, 86), (48, 122, 178));
                        self.fill_rect(px + 10, py + 10, pw.saturating_sub(20), 50, (239, 240, 241));
                        self.fill_rect(px + 10, py + 10, pw.saturating_sub(20), 10, (49, 54, 59));
                        self.fill_rect(px + pw.saturating_sub(18), py + 13, 4, 4, (218, 68, 83));
                        self.fill_rect(px + 10, py + 20, 28, 40, (226, 230, 234));
                        // Plasma floating bottom panel
                        self.fill_rect_alpha(px + 6, py + ph - 14, pw.saturating_sub(12), 11, (27, 30, 34), 228);
                        self.fill_rect(px + 10, py + ph - 11, 6, 6, (61, 174, 233));
                        self.fill_rect(px + 20, py + ph - 11, 8, 6, (239, 240, 241));
                        self.fill_rect(px + 32, py + ph - 11, 8, 6, (61, 174, 233));
                    }
                    self.draw_text_bold(r.x + 10, r.y + 108, title, 12, INK, r.w - 20);
                    self.draw_text_aa(r.x + 10, r.y + 128, desc, 10, MUTED, r.w - 20);
                    if sel {
                        self.fill_rect_alpha(r.x + 10, r.y + 150, 82, 18, sel_accent, 240);
                        self.draw_text_bold(r.x + 16, r.y + 153, tr("Selecionado", "Selected"), 10, WHITE, 74);
                    }
                }
                let tr_row = l.exp_tablet_row();
                let label = if shell.is_hyper() {
                    tr("Iniciar em Modo Tablet (visual Hyper)", "Start in Tablet Mode (Hyper look)")
                } else if shell.is_aurora() {
                    tr("Iniciar em Modo Tablet (visual Aurora / Plasma)", "Start in Tablet Mode (Aurora / Plasma look)")
                } else {
                    tr("Iniciar em Modo Tablet (visual Aero)", "Start in Tablet Mode (Aero look)")
                };
                self.setup_row(tr_row, label, tablet, focus == 3, true);
            }
            Step::Startup => {
                let apps = self.setup.prefs.apps;
                let welcome = self.setup.prefs.welcome;
                self.setup_text(x, y + 6, w, tr("Opcional: escolha o que abrir ao entrar.", "Optional: choose what opens when signing in."), MUTED);
                let names = if english { STARTUP_EN } else { STARTUP_PT };
                for (i, label) in names.iter().enumerate() {
                    self.setup_row(l.startup(i), label, apps & (1 << i) != 0, focus == i, true);
                }
                self.setup_row(l.startup(4), tr("Central de Boas-Vindas", "Welcome Center"), welcome, focus == 4, true);
                let extra = self.setup.prefs.extra_apps.clone();
                self.setup_field(
                    l.extra_apps(),
                    tr("Outros (.ELF ou .EXE, opcional)", "Others (.ELF or .EXE, optional)"),
                    &extra,
                    focus == 5,
                    false,
                );
            }
            Step::Partitions => {
                self.setup_text(x, y + 6, w.saturating_sub(132), tr("Selecione destinos GPT/FAT32 distintos. A cópia costuma levar alguns minutos.", "Choose separate GPT/FAT32 targets. Copying usually takes a few minutes."), MUTED);
                self.setup_button(l.rescan_btn(), tr("Atualizar", "Rescan"), false, true);
                for (i, label) in [
                    tr("Sistema Yasmin (C:)", "Yasmin System (C:)"),
                    tr("Inicialização EFI", "EFI Boot"),
                ]
                .iter()
                .enumerate()
                {
                    let py = y + 44 + i * 96;
                    self.draw_text_bold(x, py, label, 13, if focus == i { ACCENT } else { INK }, w);
                    let cnt = self.setup.candidates(i == 1).count();
                    self.setup_button(l.disk_arrow(i, false), "<", focus == i, cnt > 1);
                    self.setup_button(l.disk_arrow(i, true), ">", focus == i, cnt > 1);
                    let bx = x + 42;
                    let bw = w.saturating_sub(84);
                    self.fill_rect(bx, py + 24, bw, 38, if focus == i { ACCENT } else { LINE });
                    self.fill_rect(bx + 1, py + 25, bw - 2, 36, WHITE);
                    let info = self.setup.part(i == 1)
                        .map(|p| {
                            format!(
                                "GPT #{} · {} · {} MiB · FAT32",
                                p.index,
                                if p.name.is_empty() { &p.type_name } else { &p.name },
                                p.size_mb()
                            )
                        })
                        .unwrap_or_else(|| String::from(tr("Nenhum volume compatível encontrado", "No compatible volume found")));
                    self.setup_text(bx + 10, py + 34, bw.saturating_sub(20), &info, if cnt > 0 { INK } else { ERR_FG });
                }
                let total_parts = self.setup.parts.len();
                let incompatible = self.setup.parts.iter().filter(|p| p.scheme != Scheme::Gpt || !p.is_fat32).count();
                let summary = format!(
                    "{} {}  ·  {} {}",
                    total_parts, tr("partição(ões) detectada(s)", "partition(s) detected"),
                    incompatible, tr("incompatível(eis) (não GPT/FAT32)", "incompatible (non-GPT/FAT32)")
                );
                self.draw_text_aa(x, y + 236, &summary, 11, MUTED, w);
            }
            Step::Review => {
                self.fill_aurora_round_rect(x, y + 6, w, 240, LINE, 255, 14);
                self.fill_aurora_round_rect(x + 1, y + 7, w.saturating_sub(2), 238, WHITE, 255, 13);
                let title = if mode == Mode::Install {
                    tr("Confirme antes de gravar no disco", "Confirm before writing to disk")
                } else {
                    tr("Confirme suas configurações", "Confirm your settings")
                };
                self.draw_text_bold(x + 14, y + 18, title, 14, INK, w - 28);
                let acc_line = format!(
                    "{}: {}   ·   {}: {}",
                    tr("Conta", "Account"), self.setup.user,
                    tr("Computador", "Host"), self.setup.prefs.host
                );
                self.draw_text_aa(x + 14, y + 48, &acc_line, 12, INK, w - 28);
                let pref_line = format!(
                    "{}  ·  {}  ·  {}  ·  {}{}",
                    if english { "English" } else { "Português (BR)" },
                    if self.setup.prefs.abnt2 { "ABNT2" } else { "US" },
                    ZONES[self.setup.prefs.zone].1,
                    self.setup.prefs.desktop_shell.label(),
                    if self.setup.prefs.tablet_mode { " + Tablet" } else { "" }
                );
                self.draw_text_aa(x + 14, y + 72, &pref_line, 12, MUTED, w - 28);
                let startup_line = format!(
                    "{}: {} {}  ·  {}: {}%  ·  {}: {}",
                    tr("Inicialização", "Startup"),
                    self.setup.prefs.apps.count_ones() + u32::from(self.setup.prefs.welcome),
                    tr("itens", "items"),
                    tr("Texto", "Text"), self.setup.prefs.scale,
                    tr("Contraste", "Contrast"), if self.setup.prefs.contrast { tr("alto", "high") } else { tr("padrão", "standard") }
                );
                self.draw_text_aa(x + 14, y + 96, &startup_line, 11, MUTED, w - 28);
                self.draw_text_aa(x + 14, y + 220, tr("Clique em uma linha para voltar e editar essa escolha.", "Click a line to go back and edit that choice."), 10, ACCENT, w - 28);
                if mode == Mode::Install {
                    for (i, prefix) in [tr("Sistema Yasmin", "Yasmin System"), tr("Inicialização EFI", "EFI Boot")].iter().enumerate() {
                        let txt = self.setup.part(i == 1)
                            .map(|p| format!("{}: GPT #{} ({}) · {} MiB FAT32", prefix, p.index, p.name, p.size_mb()))
                            .unwrap_or_else(|| format!("{}: —", prefix));
                        self.draw_text_bold(x + 14, y + 120 + i * 22, &txt, 12, ACCENT, w - 28);
                    }
                    self.draw_text_aa(
                        x + 14, y + 174,
                        tr("Arquivos gravados: kernel, bootloader Limine, OOBE.CFG e estrutura C:\\.", "Files written: kernel, Limine bootloader, OOBE.CFG & C:\\ layout."),
                        11, MUTED, w - 28,
                    );
                    self.draw_text_aa(
                        x + 14, y + 196,
                        tr("Sua senha é protegida por hash SHA-256 (PBKDF2) e não é exibida.", "Your password is hashed with PBKDF2-SHA256 and never shown."),
                        11, MUTED, w - 28,
                    );
                } else {
                    self.draw_text_aa(
                        x + 14, y + 126,
                        tr("As preferências serão salvas em C:\\YASMIN\\OOBE.CFG.", "Preferences will be saved to C:\\YASMIN\\OOBE.CFG."),
                        12, MUTED, w - 28,
                    );
                }
            }
            Step::Progress => {
                let phase = self.setup.progress_phase;
                let pct = self.setup.progress_pct;
                if let Some(err) = self.setup.install_err.as_ref() {
                    let stage = err.stage;
                    let target = err.target.clone();
                    let msg = err.message;
                    let partial = err.partial_write;
                    let retryable = err.retryable;
                    self.fill_aurora_round_rect(x, y + 20, w, 178, (196, 56, 72), 255, 14);
                    self.fill_aurora_round_rect(x + 1, y + 21, w.saturating_sub(2), 176, (255, 244, 246), 255, 13);
                    self.draw_text_bold(x + 14, y + 34, tr("Falha na instalação", "Installation failed"), 15, ERR_FG, w - 28);
                    self.draw_text_aa(x + 14, y + 64, &format!("{}: {}  ·  {}: {}", tr("Etapa", "Stage"), stage, tr("Destino", "Target"), target), 12, INK, w - 28);
                    self.draw_text_aa(x + 14, y + 90, msg, 12, ERR_FG, w - 28);
                    self.draw_text_aa(
                        x + 14, y + 120,
                        if partial {
                            tr("Atenção: houve gravação parcial. Verifique os destinos.", "Warning: partial writes occurred. Check destinations.")
                        } else {
                            tr("Nenhuma alteração parcial foi realizada no disco.", "No partial changes were made to the disk.")
                        },
                        11, MUTED, w - 28,
                    );
                    self.setup_button(l.button(0), tr("Voltar", "Back"), false, true);
                    if retryable {
                        self.setup_button(l.button(1), tr("Tentar novamente", "Retry"), true, true);
                    }
                    return;
                }
                self.draw_text_bold(x, y + 40, phase, 15, INK, w);
                self.draw_text_aa(x, y + 68, &format!("{}%", pct), 13, ACCENT, w);
                self.fill_rect(x, y + 98, w, 16, (226, 216, 242));
                let fill_w = (w * pct as usize) / 100;
                if fill_w > 0 {
                    self.fill_vgrad(x, y + 98, fill_w, 16, ACCENT_BRIGHT, ACCENT);
                }
                self.draw_text_aa(
                    x, y + 132,
                    tr("Aguarde enquanto o Yasmin OS grava os arquivos. A cópia costuma levar alguns minutos; o tempo depende do disco.", "Please wait while Yasmin OS writes the files. Copying usually takes a few minutes; time depends on the drive."),
                    12, MUTED, w,
                );
                return;
            }
            Step::Done => {
                let (title, body, next_lbl) = match mode {
                    Mode::Live => (
                        tr("Sessão temporária pronta", "Temporary session ready"),
                        tr("As alterações desta sessão não serão salvas após reiniciar.", "Changes in this session will not persist after restart."),
                        tr("Abrir desktop", "Open desktop"),
                    ),
                    Mode::Configure => (
                        tr("Sistema configurado!", "System configured!"),
                        tr("Sua conta local e preferências foram gravadas em C:\\.", "Your local account and preferences were saved to C:\\."),
                        tr("Entrar no Yasmin OS", "Enter Yasmin OS"),
                    ),
                    Mode::Install => (
                        tr("Instalação concluída!", "Installation complete!"),
                        tr("Remova a ISO e reinicie para iniciar pelo disco.", "Remove the ISO and restart to boot from disk."),
                        tr("Reiniciar", "Restart"),
                    ),
                };
                self.fill_aurora_round_rect(x, y + 20, w, 150, ACCENT, 255, 14);
                self.fill_aurora_round_rect(x + 1, y + 21, w.saturating_sub(2), 148, (242, 234, 255), 255, 13);
                self.draw_text_bold(x + 16, y + 36, title, 18, ACCENT, w - 32);
                self.draw_text_aa(x + 16, y + 72, body, 13, INK, w - 32);
                if mode == Mode::Install && !self.setup.installed_summary.is_empty() {
                    let sum = self.setup.installed_summary.clone();
                    self.draw_text_bold(x + 16, y + 108, &sum, 12, MUTED, w - 32);
                }
                self.setup_button(l.button(1), next_lbl, true, true);
                return;
            }
        }

        if !status.is_empty() {
            self.setup_text(x, l.footer.saturating_sub(24), w, &status, if busy { ACCENT } else { ERR_FG });
        }
        if step_idx > 0 {
            self.setup_button(l.button(0), tr("Voltar", "Back"), false, true);
        }
        let next_lbl = match step {
            Step::Review if mode == Mode::Install => tr("Iniciar instalação", "Start installation"),
            Step::Review => tr("Salvar configuração", "Save configuration"),
            _ => tr("Avançar", "Next"),
        };
        let next_ok = if step == Step::ModeSelect {
            self.setup.mode_available(mode).is_ok()
        } else {
            true
        };
        self.setup_button(l.button(1), next_lbl, true, next_ok);
    }

    fn advance_setup(&mut self, sh: &Shell) {
        let step = self.setup.current_step();
        self.setup.status.clear();
        match step {
            Step::Done => {
                if self.setup.mode == Mode::Install {
                    acpi::reboot();
                } else {
                    self.enter_desktop_from_setup(sh);
                }
                return;
            }
            Step::Progress => {
                if self.setup.install_err.as_ref().is_some_and(|e| e.retryable) {
                    self.run_install_with_progress(sh);
                }
            }
            Step::ModeSelect => {
                if let Err(reason) = self.setup.mode_available(self.setup.mode) {
                    self.setup.status = String::from(reason);
                } else {
                    self.setup.step_idx += 1;
                    self.setup.focus = 0;
                }
            }
            Step::Partitions => {
                if self.setup.part(false).is_none() || self.setup.part(true).is_none() {
                    self.setup.status = String::from(self.setup.text(
                        "São necessárias uma partição FAT32 e uma EFI FAT32.",
                        "A FAT32 system partition and a FAT32 EFI are required.",
                    ));
                } else {
                    self.setup.step_idx += 1;
                    self.setup.focus = 0;
                    self.setup.review_entered_tick = idt::ticks();
                }
            }
            Step::Account => {
                if let Some((bad_focus, msg)) = self.setup.account_error() {
                    self.setup.focus = bad_focus;
                    self.setup.status = String::from(msg);
                } else {
                    self.setup.step_idx += 1;
                    self.setup.focus = 0;
                }
            }
            Step::Startup => {
                if !extra_apps_valid(&self.setup.prefs.extra_apps) {
                    self.setup.focus = 5;
                    self.setup.status = String::from(self.setup.text(
                        "Informe até 8 nomes de arquivos .ELF ou .EXE.",
                        "Enter up to 8 .ELF or .EXE filenames.",
                    ));
                } else {
                    self.setup.step_idx += 1;
                    self.setup.focus = 0;
                    if self.setup.current_step() == Step::Review {
                        self.setup.review_entered_tick = idt::ticks();
                    }
                }
            }
            Step::Review => {
                // Guard against a held Enter key skipping Review and writing immediately
                if idt::ticks().saturating_sub(self.setup.review_entered_tick) < 25 {
                    return;
                }
                if self.setup.mode == Mode::Install {
                    self.run_install_with_progress(sh);
                } else {
                    match self.finish_configure() {
                        Ok(()) => {
                            let seq = steps_for(self.setup.mode);
                            if let Some(pos) = seq.iter().position(|&s| s == Step::Done) {
                                self.setup.step_idx = pos;
                            }
                        }
                        Err(err) => self.setup.status = String::from(err),
                    }
                }
            }
            _ => {
                self.setup.step_idx = (self.setup.step_idx + 1).min(self.setup.step_count() - 1);
                self.setup.focus = 0;
                if self.setup.current_step() == Step::Review {
                    self.setup.review_entered_tick = idt::ticks();
                }
            }
        }
        self.redraw_all(sh);
    }

    fn back_setup(&mut self, sh: &Shell) {
        let step = self.setup.current_step();
        if matches!(step, Step::Done) || (step == Step::Progress && self.setup.install_err.is_none()) {
            return;
        }
        if step == Step::Progress {
            self.setup.install_err = None;
        }
        self.setup.step_idx = self.setup.step_idx.saturating_sub(1);
        self.setup.status.clear();
        self.setup.focus = 0;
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
        let step = self.setup.current_step();
        if matches!(step, Step::Done) || (step == Step::Progress && self.setup.install_err.is_none()) {
            return true;
        }
        self.setup.status.clear();
        let tab_delta: isize = match ev {
            KeyEvent::Tab => 1,
            KeyEvent::ShiftTab => -1,
            _ => 0,
        };
        let direction: isize = match ev {
            KeyEvent::Up => -1,
            KeyEvent::Down => 1,
            _ => 0,
        };
        let s = &mut self.setup;
        match step {
            Step::ModeSelect if direction != 0 || tab_delta != 0 => {
                let d = if direction != 0 { direction } else { tab_delta };
                let idx = (s.focus as isize + d).rem_euclid(3) as usize;
                s.focus = idx;
                let chosen = [Mode::Live, Mode::Configure, Mode::Install][idx];
                s.switch_mode(chosen);
            }
            Step::Prefs => {
                if tab_delta != 0 {
                    s.focus = (s.focus as isize + tab_delta).rem_euclid(7) as usize;
                } else if s.focus == 5 && direction != 0 {
                    s.prefs.scale = if s.prefs.scale >= 150 { 100 } else { s.prefs.scale + 25 };
                    self.ui_scale_pct = s.prefs.scale;
                } else if s.focus == 6 && direction != 0 {
                    s.prefs.contrast = !s.prefs.contrast;
                    self.visual.contrast = s.prefs.contrast;
                } else if s.focus == 4 {
                    match ev {
                        KeyEvent::Char(c) if !c.is_control() && s.kb_test.len() + c.len_utf8() <= 64 => {
                            s.kb_test.push(c)
                        }
                        KeyEvent::Backspace => { s.kb_test.pop(); }
                        _ => return true,
                    }
                } else if direction != 0 {
                    if s.focus < 2 {
                        s.prefs.english = !s.prefs.english;
                    } else {
                        s.prefs.abnt2 = !s.prefs.abnt2;
                        keyboard::set_abnt2(s.prefs.abnt2);
                    }
                }
            }
            Step::TimeZone if direction != 0 || tab_delta != 0 => {
                let d = if direction != 0 { direction } else { tab_delta };
                s.prefs.zone = (s.prefs.zone as isize + d).rem_euclid(ZONES.len() as isize) as usize;
                s.focus = s.prefs.zone;
            }
            Step::Account if tab_delta != 0 => {
                s.focus = (s.focus as isize + tab_delta).rem_euclid(5) as usize;
            }
            Step::Account if s.focus == 4 && matches!(ev, KeyEvent::Char(' ')) => {
                s.prefs.ask_login = !s.prefs.ask_login;
            }
            Step::Account if s.focus < 4 => {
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
                    KeyEvent::Backspace => { field.pop(); }
                    _ => return true,
                }
            }
            Step::Experience if tab_delta != 0 || direction != 0 => {
                let d = if tab_delta != 0 { tab_delta } else { direction };
                s.focus = (s.focus as isize + d).rem_euclid(4) as usize;
                match s.focus {
                    0 => s.prefs.desktop_shell = DesktopShell::Aero,
                    1 => s.prefs.desktop_shell = DesktopShell::Aurora,
                    2 => s.prefs.desktop_shell = DesktopShell::Hyper,
                    _ => {}
                }
            }
            Step::Experience if matches!(ev, KeyEvent::Char(' ')) => {
                match s.focus {
                    0 => s.prefs.desktop_shell = DesktopShell::Aero,
                    1 => s.prefs.desktop_shell = DesktopShell::Aurora,
                    2 => s.prefs.desktop_shell = DesktopShell::Hyper,
                    _ => s.prefs.tablet_mode = !s.prefs.tablet_mode,
                }
            }
            Step::Startup if tab_delta != 0 || direction != 0 => {
                let d = if tab_delta != 0 { tab_delta } else { direction };
                s.focus = (s.focus as isize + d).rem_euclid(6) as usize;
            }
            Step::Startup if s.focus == 5 => match ev {
                KeyEvent::Char(c) if !c.is_control() && s.prefs.extra_apps.len() + c.len_utf8() <= 150 => {
                    s.prefs.extra_apps.push(c)
                }
                KeyEvent::Backspace => { s.prefs.extra_apps.pop(); }
                _ => return true,
            },
            Step::Startup if matches!(ev, KeyEvent::Char(' ')) => toggle_startup(s, s.focus),
            Step::Partitions if tab_delta != 0 => s.focus = 1 - s.focus,
            Step::Partitions if direction != 0 => s.cycle_part(s.focus == 1, direction),
            _ => return true,
        }
        self.redraw_all(sh);
        true
    }

    pub(super) fn handle_oobe_click(&mut self, mx: usize, my: usize, sh: &Shell) {
        if self.width < 360 || self.height < 460 {
            return;
        }
        let l = Layout::new(self.width, self.height);
        let step = self.setup.current_step();
        if contains(l.button(1), mx, my) {
            self.advance_setup(sh);
            return;
        }
        if contains(l.button(0), mx, my) {
            self.back_setup(sh);
            return;
        }
        if matches!(step, Step::Done | Step::Progress) {
            return;
        }
        if step == Step::Review && mx >= l.x && mx < l.x + l.w {
            let target = if my >= l.y + 42 && my < l.y + 66 {
                Some(Step::Account)
            } else if my >= l.y + 66 && my < l.y + 94 {
                Some(Step::Prefs)
            } else if my >= l.y + 94 && my < l.y + 118 {
                Some(Step::Startup)
            } else if self.setup.mode == Mode::Install && my >= l.y + 118 && my < l.y + 164 {
                Some(Step::Partitions)
            } else {
                None
            };
            if let Some(target) = target {
                if let Some(index) = steps_for(self.setup.mode).iter().position(|&item| item == target) {
                    self.setup.step_idx = index;
                    self.setup.focus = 0;
                    self.setup.status.clear();
                    self.redraw_all(sh);
                    return;
                }
            }
        }
        self.setup.status.clear();
        let s = &mut self.setup;
        match step {
            Step::ModeSelect => {
                for (i, m) in [Mode::Live, Mode::Configure, Mode::Install].iter().enumerate() {
                    if contains(l.mode_card(i), mx, my) {
                        s.focus = i;
                        s.switch_mode(*m);
                        break;
                    }
                }
            }
            Step::Prefs => {
                let rows = [
                    WindowRect { x: l.x, y: l.y + 24, w: l.w, h: 32 },
                    WindowRect { x: l.x, y: l.y + 62, w: l.w, h: 32 },
                    WindowRect { x: l.x, y: l.y + 128, w: l.w, h: 32 },
                    WindowRect { x: l.x, y: l.y + 166, w: l.w, h: 32 },
                ];
                if contains(rows[0], mx, my) { s.prefs.english = false; s.focus = 0; }
                else if contains(rows[1], mx, my) { s.prefs.english = true; s.focus = 1; }
                else if contains(rows[2], mx, my) { s.prefs.abnt2 = true; keyboard::set_abnt2(true); s.focus = 2; }
                else if contains(rows[3], mx, my) { s.prefs.abnt2 = false; keyboard::set_abnt2(false); s.focus = 3; }
                else if contains(l.kb_test(), mx, my) { s.focus = 4; }
                else if contains(WindowRect { x: l.x, y: l.y + 270, w: l.w, h: 32 }, mx, my) {
                    s.prefs.scale = if s.prefs.scale >= 150 { 100 } else { s.prefs.scale + 25 };
                    self.ui_scale_pct = s.prefs.scale;
                    s.focus = 5;
                } else if contains(WindowRect { x: l.x, y: l.y + 308, w: l.w, h: 32 }, mx, my) {
                    s.prefs.contrast = !s.prefs.contrast;
                    self.visual.contrast = s.prefs.contrast;
                    s.focus = 6;
                }
            }
            Step::TimeZone => {
                if let Some(i) = (0..ZONES.len()).find(|&i| contains(l.zone(i), mx, my)) {
                    s.prefs.zone = i;
                    s.focus = i;
                }
            }
            Step::Account => {
                if let Some(i) = (0..4).find(|&i| contains(l.account(i), mx, my)) {
                    s.focus = i;
                }
                if contains(WindowRect { x: l.x, y: l.y + 206, w: l.w, h: 32 }, mx, my) {
                    s.focus = 4;
                    s.prefs.ask_login = !s.prefs.ask_login;
                }
            }
            Step::Experience => {
                if contains(l.exp_card(0), mx, my) {
                    s.prefs.desktop_shell = DesktopShell::Aero;
                    s.focus = 0;
                } else if contains(l.exp_card(1), mx, my) {
                    s.prefs.desktop_shell = DesktopShell::Aurora;
                    s.focus = 1;
                } else if contains(l.exp_card(2), mx, my) {
                    s.prefs.desktop_shell = DesktopShell::Hyper;
                    s.focus = 2;
                } else if contains(l.exp_tablet_row(), mx, my) {
                    s.prefs.tablet_mode = !s.prefs.tablet_mode;
                    s.focus = 3;
                }
            }
            Step::Startup => {
                if contains(l.extra_apps(), mx, my) {
                    s.focus = 5;
                } else if let Some(i) = (0..5).find(|&i| contains(l.startup(i), mx, my)) {
                    s.focus = i;
                    toggle_startup(s, i);
                }
            }
            Step::Partitions => {
                if contains(l.rescan_btn(), mx, my) {
                    s.parts = partition::scan_disk();
                    s.system = 0;
                    s.esp = 0;
                } else {
                    for i in 0..2 {
                        for forward in [false, true] {
                            if contains(l.disk_arrow(i, forward), mx, my) {
                                s.focus = i;
                                s.cycle_part(i == 1, if forward { 1 } else { -1 });
                            }
                        }
                    }
                }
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
        && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && (ext.eq_ignore_ascii_case("elf") || ext.eq_ignore_ascii_case("exe"))
}

fn extra_apps_valid(list: &str) -> bool {
    let mut count = 0;
    for name in list.split(',').map(str::trim).filter(|name| !name.is_empty()) {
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
