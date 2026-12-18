use crate::gui::qoi::{self, RgbaImage};

pub static WALLPAPER_QOI: &[u8] = include_bytes!("../../assets/theme/wallpaper.qoi");
static START_ORB_QOI: &[u8] = include_bytes!("../../assets/theme/start_orb.qoi");
static START_ORB_ACTIVE_QOI: &[u8] = include_bytes!("../../assets/theme/start_orb_active.qoi");
static LOGO_BIG_QOI: &[u8] = include_bytes!("../../assets/theme/logo_big.qoi");
static LOGO_ORB_QOI: &[u8] = include_bytes!("../../assets/theme/logo_orb.qoi");
static LOGO_MINI_QOI: &[u8] = include_bytes!("../../assets/theme/logo_mini.qoi");
static CLOCK_FACE_QOI: &[u8] = include_bytes!("../../assets/theme/clock_face.qoi");
static CALENDAR_BG_QOI: &[u8] = include_bytes!("../../assets/theme/calendar_bg.qoi");
static METER_BG_QOI: &[u8] = include_bytes!("../../assets/theme/meter_bg.qoi");
static NAV_BACK_QOI: &[u8] = include_bytes!("../../assets/theme/nav_back.qoi");
static NAV_FWD_QOI: &[u8] = include_bytes!("../../assets/theme/nav_fwd.qoi");
static ICON_COMPUTER_QOI: &[u8] = include_bytes!("../../assets/theme/icon_computer.qoi");
static ICON_RECYCLE_QOI: &[u8] = include_bytes!("../../assets/theme/icon_recycle.qoi");
static ICON_CONSOLE_QOI: &[u8] = include_bytes!("../../assets/theme/icon_console.qoi");
static ICON_CONSOLE_MINI_QOI: &[u8] = include_bytes!("../../assets/theme/icon_console_mini.qoi");
static ICON_BROWSER_QOI: &[u8] = include_bytes!("../../assets/theme/icon_browser.qoi");
static ICON_BROWSER_MINI_QOI: &[u8] = include_bytes!("../../assets/theme/icon_browser_mini.qoi");
static ICON_WRITER_QOI: &[u8] = include_bytes!("../../assets/theme/icon_writer.qoi");
static ICON_FIREFOX_QOI: &[u8] = include_bytes!("../../assets/theme/icon_firefox.qoi");
static ICON_CONTROL_QOI: &[u8] = include_bytes!("../../assets/theme/icon_control.qoi");
static ICON_CONTROL_MINI_QOI: &[u8] = include_bytes!("../../assets/theme/icon_control_mini.qoi");
static ICON_WINAPP_QOI: &[u8] = include_bytes!("../../assets/theme/icon_winapp.qoi");
static ICON_WINAPP_MINI_QOI: &[u8] = include_bytes!("../../assets/theme/icon_winapp_mini.qoi");
static ICON_NOTEPAD_QOI: &[u8] = include_bytes!("../../assets/theme/icon_notepad.qoi");
static ICON_DRIVE_QOI: &[u8] = include_bytes!("../../assets/theme/icon_drive.qoi");
static ICON_FOLDER_QOI: &[u8] = include_bytes!("../../assets/theme/icon_folder.qoi");
static ICON_FILE_QOI: &[u8] = include_bytes!("../../assets/theme/icon_file.qoi");

pub struct ThemeAssets {
    pub tray_network: RgbaImage,
    pub tray_audio: RgbaImage,
    pub tray_notice: RgbaImage,
    pub tray_bluetooth: RgbaImage,
    pub tray_bluetooth_idle: RgbaImage,
    pub start_orb: RgbaImage,
    pub start_orb_active: RgbaImage,
    pub logo_big: RgbaImage,
    pub logo_orb: RgbaImage,
    pub logo_mini: RgbaImage,
    pub weather: RgbaImage,
    pub palm: RgbaImage,
    pub sunset: RgbaImage,
    pub note: RgbaImage,
    pub clock_face: RgbaImage,
    pub calendar_bg: RgbaImage,
    pub meter_bg: RgbaImage,
    pub nav_back: RgbaImage,
    pub nav_fwd: RgbaImage,
    pub computer: RgbaImage,
    pub recycle: RgbaImage,
    pub console: RgbaImage,
    pub console_mini: RgbaImage,
    pub browser: RgbaImage,
    pub browser_mini: RgbaImage,
    pub firefox: RgbaImage,
    pub writer: RgbaImage,
    pub control: RgbaImage,
    pub control_mini: RgbaImage,
    pub winapp: RgbaImage,
    pub winapp_mini: RgbaImage,
    pub notepad: RgbaImage,
    pub drive: RgbaImage,
    pub folder: RgbaImage,
    pub file: RgbaImage,
}

impl ThemeAssets {
    pub fn load() -> Option<Self> {
        Some(Self {
            tray_network: qoi::decode_rgba(include_bytes!("../../assets/theme/tray_network.qoi"))?,
            tray_audio: qoi::decode_rgba(include_bytes!("../../assets/theme/tray_audio.qoi"))?,
            tray_notice: qoi::decode_rgba(include_bytes!("../../assets/theme/tray_notice.qoi"))?,
            tray_bluetooth: qoi::decode_rgba(include_bytes!("../../assets/theme/tray_bluetooth.qoi"))?,
            tray_bluetooth_idle: qoi::decode_rgba(include_bytes!("../../assets/theme/tray_bluetooth_idle.qoi"))?,
            start_orb: qoi::decode_rgba(START_ORB_QOI)?,
            start_orb_active: qoi::decode_rgba(START_ORB_ACTIVE_QOI)?,
            logo_big: qoi::decode_rgba(LOGO_BIG_QOI)?,
            logo_orb: qoi::decode_rgba(LOGO_ORB_QOI)?,
            logo_mini: qoi::decode_rgba(LOGO_MINI_QOI)?,
            weather: qoi::decode_rgba(include_bytes!("../../assets/theme/weather.qoi"))?,
            palm: qoi::decode_rgba(include_bytes!("../../assets/theme/palm.qoi"))?,
            sunset: qoi::decode_rgba(include_bytes!("../../assets/theme/sunset.qoi"))?,
            note: qoi::decode_rgba(include_bytes!("../../assets/theme/note.qoi"))?,
            clock_face: qoi::decode_rgba(CLOCK_FACE_QOI)?,
            calendar_bg: qoi::decode_rgba(CALENDAR_BG_QOI)?,
            meter_bg: qoi::decode_rgba(METER_BG_QOI)?,
            nav_back: qoi::decode_rgba(NAV_BACK_QOI)?,
            nav_fwd: qoi::decode_rgba(NAV_FWD_QOI)?,
            computer: qoi::decode_rgba(ICON_COMPUTER_QOI)?,
            recycle: qoi::decode_rgba(ICON_RECYCLE_QOI)?,
            console: qoi::decode_rgba(ICON_CONSOLE_QOI)?,
            console_mini: qoi::decode_rgba(ICON_CONSOLE_MINI_QOI)?,
            browser: qoi::decode_rgba(ICON_BROWSER_QOI)?,
            browser_mini: qoi::decode_rgba(ICON_BROWSER_MINI_QOI)?,
            firefox: qoi::decode_rgba(ICON_FIREFOX_QOI)?,
            writer: qoi::decode_rgba(ICON_WRITER_QOI)?,
            control: qoi::decode_rgba(ICON_CONTROL_QOI)?,
            control_mini: qoi::decode_rgba(ICON_CONTROL_MINI_QOI)?,
            winapp: qoi::decode_rgba(ICON_WINAPP_QOI)?,
            winapp_mini: qoi::decode_rgba(ICON_WINAPP_MINI_QOI)?,
            notepad: qoi::decode_rgba(ICON_NOTEPAD_QOI)?,
            drive: qoi::decode_rgba(ICON_DRIVE_QOI)?,
            folder: qoi::decode_rgba(ICON_FOLDER_QOI)?,
            file: qoi::decode_rgba(ICON_FILE_QOI)?,
        })
    }
}
