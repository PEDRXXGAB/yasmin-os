//! Pre-Welcome App Picker — Shown before the Welcome Center on first boot.
//! Web apps (Firefox, LibreOffice, NetSurf, Thunderbird) are fetched from official sites;
//! Yasmin OS apps are fetched from the online GitHub repository.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::Desktop;
use crate::drivers::keyboard::KeyEvent;
use crate::fs::{fat32, journal};
use crate::net;
use crate::shell::Shell;
use crate::subsystems::audit;

#[derive(Clone, Copy)]
pub(super) struct PickerApp {
    pub name: &'static str,
    pub category: &'static str,
    pub source_label: &'static str,
    pub url: &'static str,
}

pub(super) const PICKER_APPS: [PickerApp; 8] = [
    PickerApp {
        name: "Firefox ESR",
        category: "Web Oficial",
        source_label: "mozilla.org",
        url: "https://download.mozilla.org/?product=firefox-esr-latest-ssl&os=linux64&lang=pt-BR",
    },
    PickerApp {
        name: "LibreOffice",
        category: "Web Oficial",
        source_label: "libreoffice.org",
        url: "https://www.libreoffice.org/download/download-libreoffice/",
    },
    PickerApp {
        name: "NetSurf Browser",
        category: "Web Oficial",
        source_label: "netsurf-browser.org",
        url: "https://www.netsurf-browser.org/downloads/releases/",
    },
    PickerApp {
        name: "Thunderbird",
        category: "Web Oficial",
        source_label: "thunderbird.net",
        url: "https://www.thunderbird.net/pt-BR/",
    },
    PickerApp {
        name: "Yasmin Code IDE",
        category: "Repo Yasmin OS",
        source_label: "github.com/PEDRXXGAB",
        url: "https://github.com/PEDRXXGAB/yasmin-os/releases/latest",
    },
    PickerApp {
        name: "Yasmin Calc",
        category: "Repo Yasmin OS",
        source_label: "github.com/PEDRXXGAB",
        url: "https://github.com/PEDRXXGAB/yasmin-os/releases/latest",
    },
    PickerApp {
        name: "Yasmin Media Player",
        category: "Repo Yasmin OS",
        source_label: "github.com/PEDRXXGAB",
        url: "https://github.com/PEDRXXGAB/yasmin-os/releases/latest",
    },
    PickerApp {
        name: "Yasmin Games Pack",
        category: "Repo Yasmin OS",
        source_label: "github.com/PEDRXXGAB",
        url: "https://github.com/PEDRXXGAB/yasmin-os/releases/latest",
    },
];

pub(super) struct AppPickerState {
    pub open: bool,
    pub selected: [bool; 8],
    pub status_msg: String,
}

impl Default for AppPickerState {
    fn default() -> Self {
        Self {
            open: false,
            selected: [true, false, false, false, true, true, false, false],
            status_msg: String::new(),
        }
    }
}

pub(super) fn has_completed_selection() -> bool {
    let Ok(dir) = fat32::directory("C:/YASMIN") else {
        return false;
    };
    let Some(ent) = fat32::find_entry(dir, "APPS_SEL.CFG") else {
        return false;
    };
    fat32::read_complete(&ent, 4096)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .is_some_and(|txt| txt.contains("DONE=1"))
}

impl Desktop {
    pub fn open_app_picker(&mut self, sh: &Shell) {
        self.app_picker.open = true;
        self.app_picker.status_msg = String::from("Escolha os apps desejados. Web = site oficial • Yasmin = GitHub.");
        self.menu_open = false;
        self.context_menu = None;
        self.redraw_all(sh);
    }

    fn finish_app_picker(&mut self, install: bool, sh: &Shell) {
        let mut cfg = String::from("DONE=1\n");
        let mut queued = 0usize;
        let mut chosen_names: Vec<&str> = Vec::new();
        if install {
            for (i, app) in PICKER_APPS.iter().enumerate() {
                if self.app_picker.selected[i] {
                    cfg.push_str(&format!("APP={}|{}|{}\n", app.name, app.category, app.url));
                    let _ = net::download_start(app.url, None);
                    chosen_names.push(app.name);
                    queued += 1;
                }
            }
        }
        let _ = journal::atomic_save_file("C:/YASMIN", "APPS_SEL.CFG", cfg.as_bytes());
        audit::record(
            "APPS",
            0,
            &format!("Selecao inicial: {} apps enfileirados", queued),
        );
        self.app_picker.open = false;
        if queued > 0 {
            self.show_toast(
                "Yasmin App Installer",
                &format!("{} app(s) enfileirados para download online!", queued),
            );
        } else {
            self.show_toast("Yasmin App Installer", "Nenhum app selecionado (abra com Win+S -> picker).");
        }
        // Now show the Welcome Center as requested!
        self.welcome.startup = true;
        self.redraw_all(sh);
    }

    pub fn handle_app_picker_key(&mut self, key: KeyEvent, sh: &Shell) -> bool {
        if !self.app_picker.open {
            return false;
        }
        match key {
            KeyEvent::Escape => self.finish_app_picker(false, sh),
            KeyEvent::Enter => self.finish_app_picker(true, sh),
            KeyEvent::Char(ch) if ('1'..='8').contains(&ch) => {
                let idx = (ch as u8 - b'1') as usize;
                self.app_picker.selected[idx] = !self.app_picker.selected[idx];
                self.redraw_all(sh);
            }
            _ => {}
        }
        true
    }

    pub fn handle_app_picker_click(&mut self, mx: usize, my: usize, sh: &Shell) -> bool {
        if !self.app_picker.open {
            return false;
        }
        let pw = 760usize.min(self.width.saturating_sub(40));
        let ph = 420usize.min(self.height.saturating_sub(40));
        let px = self.width.saturating_sub(pw) / 2;
        let py = self.height.saturating_sub(ph) / 2;

        // Card toggles (2 columns x 4 rows)
        let col_w = (pw.saturating_sub(56)) / 2;
        let row_h = 54usize;
        let start_y = py + 74;
        for i in 0..8 {
            let col = i / 4;
            let row = i % 4;
            let cx = px + 20 + col * (col_w + 16);
            let cy = start_y + row * (row_h + 10);
            if mx >= cx && mx < cx + col_w && my >= cy && my < cy + row_h {
                self.app_picker.selected[i] = !self.app_picker.selected[i];
                self.redraw_all(sh);
                return true;
            }
        }

        // Bottom action buttons
        let by = py + ph - 52;
        let skip_x = px + 20;
        let ok_x = px + pw - 252;
        if my >= by && my < by + 34 {
            if mx >= skip_x && mx < skip_x + 150 {
                self.finish_app_picker(false, sh);
                return true;
            }
            if mx >= ok_x && mx < ok_x + 232 {
                self.finish_app_picker(true, sh);
                return true;
            }
        }
        true
    }

    pub(super) fn draw_app_picker_overlay(&mut self) {
        if !self.app_picker.open {
            return;
        }
        self.fill_rect_alpha(0, 0, self.width, self.height, (8, 12, 22), 185);

        let pw = 760usize.min(self.width.saturating_sub(40));
        let ph = 420usize.min(self.height.saturating_sub(40));
        let px = self.width.saturating_sub(pw) / 2;
        let py = self.height.saturating_sub(ph) / 2;

        self.fill_aurora_round_rect(px.saturating_sub(2), py.saturating_sub(2), pw + 4, ph + 4, (124, 96, 245), 220, 18);
        self.fill_aurora_round_rect(px, py, pw, ph, (18, 22, 36), 248, 16);

        self.draw_text_shadow_bold(
            px + 20,
            py + 16,
            "Instalação Inicial de Aplicativos  •  Antes das Boas-Vindas",
            15,
            (244, 248, 255),
            pw - 40,
        );
        self.draw_text_aa(
            px + 20,
            py + 40,
            "ISO leve sem Firefox embutido: apps Web vêm do site oficial; apps Yasmin vêm do GitHub.",
            11,
            (172, 192, 222),
            pw - 40,
        );

        let col_w = (pw.saturating_sub(56)) / 2;
        let row_h = 54usize;
        let start_y = py + 74;
        for (i, app) in PICKER_APPS.iter().enumerate() {
            let col = i / 4;
            let row = i % 4;
            let cx = px + 20 + col * (col_w + 16);
            let cy = start_y + row * (row_h + 10);
            let on = self.app_picker.selected[i];
            let border = if on { (132, 108, 248) } else { (60, 72, 98) };
            let bg = if on { (38, 44, 74) } else { (26, 31, 48) };
            self.fill_aurora_round_rect(cx, cy, col_w, row_h, border, 255, 10);
            self.fill_aurora_round_rect(cx + 2, cy + 2, col_w - 4, row_h - 4, bg, 255, 8);

            let badge = if on { "[X]" } else { "[ ]" };
            let badge_col = if on { (108, 232, 158) } else { (138, 152, 178) };
            self.draw_text_bold(cx + 12, cy + 10, &format!("{} {}  {}", badge, i + 1, app.name), 12, (242, 246, 255), col_w - 24);
            let sub_col = if i < 4 { (124, 198, 255) } else { (194, 162, 255) };
            self.draw_text_aa(cx + 12, cy + 31, &format!("{}  •  {}", app.category, app.source_label), 10, if on { sub_col } else { badge_col }, col_w - 24);
        }

        let by = py + ph - 52;
        self.fill_aurora_round_rect(px + 20, by, 150, 34, (64, 76, 102), 255, 9);
        self.draw_text_shadow_bold(px + 42, by + 9, "Pular (Esc)", 11, (232, 238, 250), 120);

        let selected_count = self.app_picker.selected.iter().filter(|&&b| b).count();
        self.fill_aurora_round_rect(px + pw - 252, by, 232, 34, (108, 86, 228), 255, 9);
        self.draw_text_shadow_bold(
            px + pw - 234,
            by + 9,
            &format!("Baixar {} App(s) (Enter)", selected_count),
            11,
            (255, 255, 255),
            200,
        );
    }
}
