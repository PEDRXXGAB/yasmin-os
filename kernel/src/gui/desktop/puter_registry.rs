//! Puter-inspired extensions #5 and #6:
//! 5. Unified Installed Apps Registry (`installedApps`)
//! 6. Lightweight File Watcher event log (`devWatcher`)

use alloc::{format, string::String, vec::Vec};

use super::{Desktop, WindowRect};
use crate::{
    drivers::keyboard::KeyEvent,
    gui::gfx,
    shell::Shell,
};

/// Single source of truth for core native, Linux ELF, and Win32 PE apps.
pub const UNIFIED_APPS: [(&str, &str, &str); 12] = [
    ("Yasmin Explorer / Dolphin", "Nativo", "files"),
    ("Terminal / Konsole", "Nativo", "cmd"),
    ("Bloco de Notas", "Nativo", "notepad"),
    ("Yasmin Code IDE", "Nativo", "code"),
    ("Yasmin Calc (.CSV)", "Nativo", "calc"),
    ("Configuracoes / Painel", "Nativo", "control"),
    ("Gerenciador de Tarefas", "Nativo", "taskmgr"),
    ("Yasmin Store", "Loja", "store"),
    ("Mozilla Firefox ESR", "Linux ELF64", "firefox"),
    ("LibreOffice / GIMP / VLC", "Linux ELF64", "libreoffice"),
    ("Calc Windows (PE32+)", "Win32 PE", "calcwin.exe"),
    ("Dev Center / Serenity Pack", "Ferramentas", "dev"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RegistryTab {
    InstalledApps,
    FileWatcher,
    Thumbnails,
    ServicesDrop,
}

pub(super) struct RegistryState {
    pub(super) tab: Option<RegistryTab>,
    pub(super) events: Vec<(String, String)>,
    pub(super) seq: usize,
}

impl Default for RegistryState {
    fn default() -> Self {
        Self {
            tab: None,
            events: Vec::new(),
            seq: 1,
        }
    }
}

impl RegistryState {
    pub(super) fn record_event(&mut self, path: &str, op: &str) {
        if self.events.len() >= 10 {
            self.events.remove(0);
        }
        self.events.push((String::from(op), String::from(path)));
    }
}

impl Desktop {
    pub(super) fn open_puter_registry(&mut self, tab: RegistryTab, sh: &Shell) {
        self.puter_registry.tab = Some(tab);
        self.serenity_tab = None;
        self.serenity_extra.tab = None;
        self.dev_center.tab = None;
        self.menu_open = false;
        self.context_menu = None;
        self.tray_popup = None;
        self.redraw_all(sh);
    }

    fn registry_panel_rect(&self) -> WindowRect {
        let w = 620usize.min(self.width.saturating_sub(32));
        let h = 400usize.min(self.bar_y.saturating_sub(32));
        WindowRect {
            x: self.width.saturating_sub(w) / 2,
            y: self.bar_y.saturating_sub(h) / 2,
            w,
            h,
        }
    }

    pub(super) fn draw_puter_registry_overlay(&mut self) {
        let Some(tab) = self.puter_registry.tab else {
            return;
        };
        let r = self.registry_panel_rect();
        if r.w < 300 || r.h < 220 {
            return;
        }
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        gfx::draw_soft_shadow(
            self.back_buf,
            self.width,
            self.height,
            r.x as i32,
            r.y as i32,
            r.w as i32,
            r.h as i32,
            self.bar_y,
            true,
        );
        self.fill_rect(r.x, r.y, r.w, r.h, if aurora { pal.border } else { (64, 96, 132) });
        self.fill_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, pal.window_bg);
        if aurora {
            self.fill_rect(r.x + 1, r.y + 1, r.w - 2, 2, pal.accent);
        }

        // Titlebar
        self.fill_rect(r.x + 1, r.y + 3, r.w - 2, 28, pal.header);
        self.fill_rect(r.x + 1, r.y + 31, r.w - 2, 1, pal.border);
        self.draw_text_bold(
            r.x + 14,
            r.y + 9,
            match tab {
                RegistryTab::InstalledApps => "Registro Unificado de Apps (installedApps)",
                RegistryTab::FileWatcher => "File Watcher — Monitor de Arquivos (devWatcher)",
                RegistryTab::Thumbnails => "Servico de Miniaturas (thumbnails)",
                RegistryTab::ServicesDrop => "Servicos (serverInfo) & Drop Zone",
            },
            13,
            pal.text,
            r.w.saturating_sub(64),
        );
        let cx = r.x + r.w - 30;
        let cy = r.y + 7;
        let chov = self.cursor_x >= cx && self.cursor_x < cx + 22 && self.cursor_y >= cy && self.cursor_y < cy + 20;
        if chov {
            self.fill_rect(cx, cy, 22, 20, pal.danger);
        }
        self.draw_text_bold(cx + 7, cy + 3, "X", 11, if chov { (255, 255, 255) } else { pal.text }, 14);

        // 4 Tabs
        let ty = r.y + 34;
        let tw = (r.w - 16) / 4;
        for (i, (t, lbl)) in [
            (RegistryTab::InstalledApps, "Apps"),
            (RegistryTab::FileWatcher, "Watcher"),
            (RegistryTab::Thumbnails, "Miniaturas"),
            (RegistryTab::ServicesDrop, "Servicos/Drop"),
        ]
        .iter()
        .enumerate()
        {
            let tx = r.x + 8 + i * tw;
            let active = *t == tab;
            self.fill_rect(tx, ty, tw - 4, 24, if active { pal.accent } else { pal.border });
            self.fill_rect(tx + 1, ty + 1, tw - 6, 22, if active { pal.accent_soft } else { pal.surface });
            self.draw_text_aa(tx + 12, ty + 5, lbl, 11, if active { pal.text } else { pal.text_muted }, tw - 20);
        }

        let bx = r.x + 14;
        let by = r.y + 68;
        let bw = r.w - 28;
        let bh = r.h.saturating_sub(84);
        self.fill_rect(bx, by, bw, bh, pal.border);
        self.fill_rect(bx + 1, by + 1, bw - 2, bh - 2, pal.surface);

        match tab {
            RegistryTab::InstalledApps => {
                let pkg_count = crate::packages::installed()
                    .map(|m| m.count_ones())
                    .unwrap_or(0);
                self.draw_text_bold(
                    bx + 14,
                    by + 10,
                    &format!("{} apps no registro  |  {} pacotes Store instalados", UNIFIED_APPS.len(), pkg_count),
                    11,
                    pal.text_muted,
                    bw - 28,
                );
                for (i, (name, kind, cmd)) in UNIFIED_APPS.iter().enumerate() {
                    let ry = by + 34 + i * 22;
                    if ry + 20 > by + bh - 8 {
                        break;
                    }
                    if i % 2 == 0 {
                        self.fill_rect(bx + 10, ry, bw - 20, 20, pal.surface_alt);
                    }
                    self.draw_text_bold(bx + 16, ry + 3, name, 11, pal.text, 240);
                    self.draw_text_aa(bx + 266, ry + 3, kind, 10, pal.accent, 110);
                    self.draw_text_aa(bx + 390, ry + 3, &format!("Win+R -> {cmd}"), 10, pal.text_muted, bw - 404);
                }
            }
            RegistryTab::FileWatcher => {
                self.draw_text_bold(bx + 14, by + 10, "Eventos reais de disco (C:\\ FAT32)", 12, pal.text, bw - 28);
                let mut evs = crate::fs::fat32::recent_fs_events();
                evs.extend(self.puter_registry.events.iter().cloned());
                if evs.is_empty() {
                    self.draw_text_aa(bx + 14, by + 44, "Nenhum evento capturado ainda. Clique em 'Simular Evento' abaixo.", 11, pal.text_muted, bw - 28);
                } else {
                    for (i, (op, path)) in evs.iter().rev().take(9).enumerate() {
                        let ry = by + 36 + i * 24;
                        if i % 2 == 0 {
                            self.fill_rect(bx + 10, ry, bw - 20, 22, pal.surface_alt);
                        }
                        self.draw_text_bold(bx + 16, ry + 4, op, 10, pal.accent, 90);
                        self.draw_text_aa(bx + 114, ry + 4, path, 11, pal.text, bw - 130);
                    }
                }
                let ay = by + bh - 38;
                self.fill_rect(bx + 14, ay, 148, 26, pal.accent);
                self.draw_text_bold(bx + 28, ay + 6, "Simular Evento", 11, (255, 255, 255), 124);
                self.fill_rect(bx + 174, ay, 120, 26, pal.border);
                self.draw_text_bold(bx + 196, ay + 6, "Limpar Log", 11, pal.text, 88);
            }
            RegistryTab::Thumbnails => {
                self.draw_text_bold(bx + 14, by + 12, "Cache Unificado de Miniaturas (RAM)", 13, pal.text, bw - 28);
                let cache_kb = self.preview_cache_bytes() / 1024;
                let count = self.preview_cache_count();
                self.fill_rect(bx + 14, by + 44, bw - 28, 76, pal.window_bg);
                self.fill_rect(bx + 14, by + 44, 4, 76, pal.accent);
                self.draw_text_bold(bx + 28, by + 56, &format!("Miniaturas em cache: {count}"), 12, pal.text, bw - 56);
                self.draw_text_aa(bx + 28, by + 80, &format!("Memoria RAM alocada: {cache_kb} KB  (Aero Peek / Explorador)"), 11, pal.text_muted, bw - 56);
                let ay = by + 142;
                self.fill_rect(bx + 14, ay, 168, 28, pal.accent);
                self.draw_text_bold(bx + 28, ay + 7, "Limpar Cache Agora", 11, (255, 255, 255), 144);
                self.draw_text_aa(bx + 14, ay + 42, "O cache e reconstruido automaticamente ao abrir janelas ou prever apps.", 10, pal.text_muted, bw - 28);
            }
            RegistryTab::ServicesDrop => {
                self.draw_text_bold(bx + 14, by + 12, "Servicos Ativos (serverInfo)", 12, pal.text, bw - 28);
                let net_up = crate::net::status().is_some_and(|s| s.dhcp_ok);
                let svcs = [
                    ("DHCP / TCP-IP", if net_up { "ONLINE" } else { "OFFLINE" }, if net_up { pal.success } else { pal.danger }),
                    ("SSHServer (:22)", if self.serenity_extra.ssh_enabled { "ATIVO" } else { "PARADO" }, if self.serenity_extra.ssh_enabled { pal.success } else { pal.text_muted }),
                    ("SpiceAgent Clipboard", if self.serenity_extra.spice_clipboard_sync { "ATIVO" } else { "OFFLINE" }, if self.serenity_extra.spice_clipboard_sync { pal.success } else { pal.text_muted }),
                    ("Wayland (wayland-0)", "PRONTO", pal.accent),
                ];
                for (i, (name, st, col)) in svcs.iter().enumerate() {
                    let ry = by + 36 + i * 26;
                    if i % 2 == 0 {
                        self.fill_rect(bx + 10, ry, bw - 20, 22, pal.surface_alt);
                    }
                    self.fill_rect(bx + 16, ry + 8, 6, 6, *col);
                    self.draw_text_bold(bx + 28, ry + 4, name, 11, pal.text, 220);
                    self.draw_text_bold(bx + bw - 104, ry + 4, st, 10, *col, 86);
                }
                // Drop Zone box
                let dy = by + 150;
                self.fill_rect(bx + 14, dy, bw - 28, 92, pal.accent);
                self.fill_rect(bx + 16, dy + 2, bw - 32, 88, pal.accent_soft);
                self.draw_text_bold(bx + 28, dy + 14, "Drop Zone — Instalador & Extrator Rapido", 12, pal.text, bw - 56);
                self.draw_text_aa(bx + 28, dy + 36, "Formatos suportados: .ELF  .EXE  .DEB  .ZIP  .TXT  .BAS  .CSV", 10, pal.text_muted, bw - 56);
                self.fill_rect(bx + 28, dy + 56, 170, 24, pal.accent);
                self.draw_text_bold(bx + 42, dy + 61, "Abrir Explorador (C:\\)", 10, (255, 255, 255), 146);
            }
        }
    }

    pub(super) fn handle_puter_registry_click(&mut self, mx: usize, my: usize, sh: &Shell) -> bool {
        let Some(tab) = self.puter_registry.tab else {
            return false;
        };
        let r = self.registry_panel_rect();
        if mx < r.x || mx >= r.x + r.w || my < r.y || my >= r.y + r.h {
            return true;
        }
        let cx = r.x + r.w - 30;
        let cy = r.y + 7;
        if mx >= cx && mx < cx + 22 && my >= cy && my < cy + 20 {
            self.puter_registry.tab = None;
            self.redraw_all(sh);
            return true;
        }
        let ty = r.y + 34;
        let tw = (r.w - 16) / 4;
        if my >= ty && my < ty + 24 {
            for (i, t) in [
                RegistryTab::InstalledApps,
                RegistryTab::FileWatcher,
                RegistryTab::Thumbnails,
                RegistryTab::ServicesDrop,
            ]
            .iter()
            .enumerate()
            {
                if mx >= r.x + 8 + i * tw && mx < r.x + 8 + (i + 1) * tw - 4 {
                    self.open_puter_registry(*t, sh);
                    return true;
                }
            }
        }
        if tab == RegistryTab::ServicesDrop {
            let bx = r.x + 14;
            let by = r.y + 68;
            let dy = by + 150;
            if mx >= bx + 28 && mx < bx + 198 && my >= dy + 56 && my < dy + 80 {
                self.puter_registry.tab = None;
                self.explorer.go_root();
                self.open_or_focus(super::WindowId::Explorer, sh);
                return true;
            }
        }
        if tab == RegistryTab::Thumbnails {
            let bx = r.x + 14;
            let by = r.y + 68;
            if mx >= bx + 14 && mx < bx + 182 && my >= by + 142 && my < by + 170 {
                self.clear_preview_cache();
                self.redraw_all(sh);
            }
        }
        if tab == RegistryTab::FileWatcher {
            let bx = r.x + 14;
            let by = r.y + 68;
            let bh = r.h.saturating_sub(84);
            let ay = by + bh - 38;
            if my >= ay && my < ay + 26 {
                if mx >= bx + 14 && mx < bx + 162 {
                    let seq = self.puter_registry.seq;
                    self.puter_registry.seq += 1;
                    self.puter_registry.record_event(
                        &format!("C:\\YASMIN\\CONFIG_{seq}.INI"),
                        if seq % 2 == 0 { "SAVE" } else { "TOUCH" },
                    );
                    self.redraw_all(sh);
                } else if mx >= bx + 174 && mx < bx + 294 {
                    crate::fs::fat32::clear_fs_events();
                    self.puter_registry.events.clear();
                    self.redraw_all(sh);
                }
            }
        }
        true
    }

    pub fn handle_puter_registry_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        let Some(tab) = self.puter_registry.tab else {
            return false;
        };
        match ev {
            KeyEvent::Escape => {
                self.puter_registry.tab = None;
                self.redraw_all(sh);
            }
            KeyEvent::Tab => {
                let next = match tab {
                    RegistryTab::InstalledApps => RegistryTab::FileWatcher,
                    RegistryTab::FileWatcher => RegistryTab::Thumbnails,
                    RegistryTab::Thumbnails => RegistryTab::ServicesDrop,
                    RegistryTab::ServicesDrop => RegistryTab::InstalledApps,
                };
                self.open_puter_registry(next, sh);
            }
            _ => {}
        }
        true
    }
}
