//! SerenityOS-inspired utilities built natively in Rust for Yasmin OS:
//! 1. SpaceAnalyzer (visual disk usage breakdown for C:\ FAT32)
//! 2. CrashReporter (Ring 3 fault viewer + save report to C:\YASMIN\CRASHES\LAST.TXT)
//! 3. ThemeEditor (live Aero/Aurora palette, accent & panel mode editor)
//! 4. About Yasmin OS + offline Help viewer
//! 5. LaunchServer (unified file extension -> application association registry)

use alloc::{format, string::String, vec::Vec};

use super::{Desktop, DesktopShell, WindowRect, aurora::AURORA_ACCENTS};
use crate::{
    arch::idt,
    drivers::keyboard::KeyEvent,
    fs::fat32,
    gui::{gfx, qoi},
    memory::pmm,
    sched,
    shell::Shell,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SerenityTab {
    SpaceAnalyzer,
    CrashReporter,
    ThemeEditor,
    AboutHelp,
    LaunchServer,
}

impl SerenityTab {
    pub(super) const ALL: [Self; 5] = [
        Self::SpaceAnalyzer,
        Self::CrashReporter,
        Self::ThemeEditor,
        Self::AboutHelp,
        Self::LaunchServer,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::SpaceAnalyzer => "SpaceAnalyzer",
            Self::CrashReporter => "CrashReporter",
            Self::ThemeEditor => "ThemeEditor",
            Self::AboutHelp => "Sobre & Ajuda",
            Self::LaunchServer => "LaunchServer",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }
}

/// Unified LaunchServer extension association registry.
pub const LAUNCH_ASSOCIATIONS: [(&str, &str, &str); 10] = [
    (".TXT / .MD / .INI", "Bloco de Notas", "Editor de texto simples"),
    (".BAS", "Yasmin Code IDE", "Editor BASIC com F5"),
    (".CSV", "Yasmin Calc", "Planilha eletronica"),
    (".BMP / .PNG / .QOI", "Galeria de Fotos", "Visualizador de imagem"),
    (".JPG / .JPEG", "Galeria de Fotos", "Visualizador JPEG"),
    (".PDF", "Yasmin Reader", "Leitor de documentos PDF"),
    (".ELF", "Subsistema Linux", "Binario ELF64 Ring 3"),
    (".EXE", "Subsistema Win32", "Binario PE32+ Ring 3"),
    (".DEB", "Instalador DEB", "Pacote Debian amd64"),
    (".ZIP", "Explorador", "Compactador/extrator ZIP"),
];

fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        let mb = bytes / (1024 * 1024);
        let tenths = (bytes % (1024 * 1024)) * 10 / (1024 * 1024);
        format!("{mb}.{tenths} MB")
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn format_bytes_limit(limit: usize, bytes: u64) -> u64 {
    bytes.min(limit as u64)
}

impl Desktop {
    pub(super) fn open_serenity_tool(&mut self, tab: SerenityTab, sh: &Shell) {
        self.serenity_tab = Some(tab);
        self.serenity_extra.tab = None;
        self.dev_center.tab = None;
        self.puter_registry.tab = None;
        self.serenity_status.clear();
        if tab == SerenityTab::SpaceAnalyzer {
            self.scan_serenity_space();
        }
        self.menu_open = false;
        self.context_menu = None;
        self.tray_popup = None;
        self.redraw_all(sh);
    }

    fn scan_serenity_space(&mut self) {
        self.serenity_space.clear();
        if !fat32::is_mounted() {
            self.serenity_status = String::from("Unidade C:\\ nao montada.");
            return;
        }
        let root = fat32::root_cluster();
        let Some(entries) = fat32::list_dir(root) else {
            return;
        };
        let mut items: Vec<(String, u64, bool)> = Vec::new();
        for e in entries {
            if e.name == "." || e.name == ".." {
                continue;
            }
            if e.is_dir {
                let mut total = 0u64;
                if let Some(sub) = fat32::list_dir(e.first_cluster) {
                    for s in sub {
                        if !s.is_dir {
                            total = total.saturating_add(s.size as u64);
                        }
                    }
                }
                items.push((format!("{}\\", e.name), total, true));
            } else {
                items.push((e.name, e.size as u64, false));
            }
        }
        items.sort_by(|a, b| b.1.cmp(&a.1));
        items.truncate(8);
        self.serenity_space = items;
    }

    fn serenity_panel_rect(&self) -> WindowRect {
        let w = 640usize.min(self.width.saturating_sub(32));
        let h = 410usize.min(self.bar_y.saturating_sub(32));
        WindowRect {
            x: self.width.saturating_sub(w) / 2,
            y: self.bar_y.saturating_sub(h) / 2,
            w,
            h,
        }
    }

    fn save_last_crash_report(&mut self) {
        let Some(c) = sched::last_crash() else {
            self.serenity_status = String::from("Nenhum travamento para salvar.");
            return;
        };
        if !fat32::is_mounted() {
            self.serenity_status = String::from("Unidade C:\\ nao montada.");
            return;
        }
        let root = fat32::root_cluster();
        let Ok(yasmin_dir) = fat32::find_entry(root, "YASMIN")
            .filter(|e| e.is_dir)
            .map(|e| e.first_cluster)
            .ok_or("Pasta YASMIN ausente")
        else {
            self.serenity_status = String::from("Pasta C:\\YASMIN indisponivel.");
            return;
        };
        let crashes_dir = if let Some(d) = fat32::find_entry(yasmin_dir, "CRASHES").filter(|e| e.is_dir) {
            d.first_cluster
        } else {
            let _ = fat32::create_dir(yasmin_dir, "CRASHES");
            fat32::find_entry(yasmin_dir, "CRASHES")
                .filter(|e| e.is_dir)
                .map(|e| e.first_cluster)
                .unwrap_or(yasmin_dir)
        };
        let report = format!(
            "Yasmin OS CrashReporter\r\nProcesso: {}\r\nPID: {}\r\nFalha: {}\r\nRIP: {:#x}\r\nSinal: {}\r\n",
            c.name, c.pid, c.fault, c.rip, c.sig
        );
        match fat32::save_file_exact(crashes_dir, "LAST.TXT", report.as_bytes()) {
            Ok(_) => self.serenity_status = String::from("Salvo em C:\\YASMIN\\CRASHES\\LAST.TXT"),
            Err(e) => self.serenity_status = format!("Erro ao salvar: {e}"),
        }
    }

    pub(super) fn draw_serenity_overlay(&mut self) {
        let Some(tab) = self.serenity_tab else {
            return;
        };
        let r = self.serenity_panel_rect();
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

        // Title bar
        self.fill_rect(r.x + 1, r.y + 3, r.w - 2, 28, pal.header);
        self.fill_rect(r.x + 1, r.y + 31, r.w - 2, 1, pal.border);
        self.draw_text_bold(
            r.x + 14,
            r.y + 9,
            &format!("Serenity Pack  •  {}", tab.label()),
            13,
            pal.text,
            r.w.saturating_sub(64),
        );
        // Close button
        let cx = r.x + r.w - 30;
        let cy = r.y + 7;
        let chov = self.cursor_x >= cx && self.cursor_x < cx + 22 && self.cursor_y >= cy && self.cursor_y < cy + 20;
        if chov {
            self.fill_rect(cx, cy, 22, 20, pal.danger);
        }
        self.draw_text_bold(cx + 7, cy + 3, "X", 11, if chov { (255, 255, 255) } else { pal.text }, 14);

        // Tabs bar
        let ty = r.y + 34;
        let tw = (r.w - 16) / SerenityTab::ALL.len();
        for (i, &t) in SerenityTab::ALL.iter().enumerate() {
            let tx = r.x + 8 + i * tw;
            let active = t == tab;
            self.fill_rect(tx, ty, tw - 4, 24, if active { pal.accent } else { pal.border });
            self.fill_rect(tx + 1, ty + 1, tw - 6, 22, if active { pal.accent_soft } else { pal.surface });
            self.draw_text_aa(tx + 8, ty + 5, t.label(), 11, if active { pal.text } else { pal.text_muted }, tw - 16);
        }

        let bx = r.x + 14;
        let by = r.y + 68;
        let bw = r.w - 28;
        let bh = r.h.saturating_sub(96);
        self.fill_rect(bx, by, bw, bh, pal.border);
        self.fill_rect(bx + 1, by + 1, bw - 2, bh - 2, pal.surface);

        match tab {
            SerenityTab::SpaceAnalyzer => {
                self.draw_text_bold(bx + 14, by + 12, "Analisador de Espaco — Unidade C:\\ (FAT32)", 13, pal.text, bw - 130);
                // Refresh button
                let rx = bx + bw - 96;
                let rhov = self.cursor_x >= rx && self.cursor_x < rx + 82 && self.cursor_y >= by + 9 && self.cursor_y < by + 31;
                self.fill_rect(rx, by + 9, 82, 22, if rhov { pal.accent_hover } else { pal.accent });
                self.draw_text_bold(rx + 14, by + 14, "Atualizar", 11, (255, 255, 255), 64);

                let max_bytes = self.serenity_space.first().map(|e| e.1.max(1)).unwrap_or(1);
                let total: u64 = self.serenity_space.iter().map(|e| e.1).sum();
                let colors = [
                    pal.accent,
                    (39, 174, 96),
                    (155, 89, 182),
                    (243, 156, 18),
                    (218, 68, 83),
                    (52, 152, 219),
                    (26, 188, 156),
                    (127, 140, 141),
                ];
                let bar_w = bw.saturating_sub(240).max(80);
                let space_items = self.serenity_space.clone();
                for (i, (name, sz, is_dir)) in space_items.iter().enumerate() {
                    let row_y = by + 44 + i * 30;
                    if row_y + 24 > by + bh - 24 {
                        break;
                    }
                    let tag = if *is_dir { "[DIR]" } else { "[ARQ]" };
                    self.draw_text_aa(bx + 14, row_y + 4, &format!("{tag} {name}"), 11, pal.text, 150);
                    let fill = ((format_bytes_limit(usize::MAX, *sz) * bar_w as u64) / max_bytes) as usize;
                    self.fill_rect(bx + 170, row_y + 4, bar_w, 16, pal.window_bg);
                    self.fill_rect(bx + 170, row_y + 4, fill.max(4), 16, colors[i % colors.len()]);
                    let pct = if total > 0 { (*sz * 100) / total } else { 0 };
                    self.draw_text_aa(bx + 178 + bar_w, row_y + 4, &format!("{} ({pct}%)", human_size(*sz)), 11, pal.text_muted, 84);
                }
                if self.serenity_space.is_empty() {
                    self.draw_text_aa(bx + 14, by + 56, "Nenhum arquivo encontrado em C:\\ ou unidade nao montada.", 11, pal.text_muted, bw - 28);
                } else {
                    self.draw_text_bold(bx + 14, by + bh - 22, &format!("Total exibido (top 8): {}", human_size(total)), 11, pal.text_muted, bw - 28);
                }
            }
            SerenityTab::CrashReporter => {
                self.draw_text_bold(bx + 14, by + 12, "CrashReporter — Diagnostico de Falhas Ring 3", 13, pal.text, bw - 28);
                if let Some(c) = sched::last_crash() {
                    self.fill_rect(bx + 14, by + 40, bw - 28, 128, pal.window_bg);
                    self.fill_rect(bx + 14, by + 40, 4, 128, pal.danger);
                    self.draw_text_bold(bx + 28, by + 50, &format!("Processo: {}  (PID {})", c.name, c.pid), 12, pal.text, bw - 56);
                    self.draw_text_aa(bx + 28, by + 76, &format!("Falha: {}", c.fault), 12, pal.danger, bw - 56);
                    self.draw_text_aa(bx + 28, by + 100, &format!("RIP: {:#x}", c.rip), 12, pal.text_muted, bw - 56);
                    self.draw_text_aa(bx + 28, by + 124, &format!("Sinal/Exit: {}", c.sig), 12, pal.text_muted, bw - 56);
                    self.draw_text_aa(bx + 28, by + 146, "O kernel isolou a falha sem derrubar o sistema.", 11, pal.success, bw - 56);

                    let sx = bx + 14;
                    let sy = by + 184;
                    let shov = self.cursor_x >= sx && self.cursor_x < sx + 220 && self.cursor_y >= sy && self.cursor_y < sy + 28;
                    self.fill_rect(sx, sy, 220, 28, if shov { pal.accent_hover } else { pal.accent });
                    self.draw_text_bold(sx + 16, sy + 7, "Salvar em C:\\YASMIN\\CRASHES", 11, (255, 255, 255), 196);
                } else {
                    self.fill_rect(bx + 14, by + 44, bw - 28, 64, pal.window_bg);
                    self.fill_rect(bx + 14, by + 44, 4, 64, pal.success);
                    self.draw_text_bold(bx + 28, by + 56, "Nenhum travamento registrado nesta sessao!", 12, pal.text, bw - 56);
                    self.draw_text_aa(bx + 28, by + 78, "Falhas Ring 3 (Linux ELF / Win32 PE) aparecem aqui automaticamente.", 11, pal.text_muted, bw - 56);
                }
            }
            SerenityTab::ThemeEditor => {
                self.draw_text_bold(bx + 14, by + 12, "ThemeEditor — Editor de Aparencia ao Vivo", 13, pal.text, bw - 108);
                self.fill_rect(bx + bw - 74, by + 10, 60, 18, pal.accent_soft);
                self.draw_text_bold(bx + bw - 65, by + 13, "Ao vivo", 10, pal.accent, 48);
                let btns = [
                    (bx + 14, by + 46, 175, 32, match self.desktop_shell {
                        DesktopShell::Aero => "Interface: Aero (Vista)",
                        DesktopShell::Aurora => "Interface: Aurora (KDE)",
                        DesktopShell::Hyper => "Interface: Hyper (OS)",
                    }),
                    (bx + 200, by + 46, 175, 32, if self.aurora_floating_panel { "Painel: Flutuante" } else { "Painel: Fixo" }),
                    (bx + 386, by + 46, 175, 32, if self.dark_theme { "Tema: Escuro" } else { "Tema: Claro" }),
                ];
                for (px, py, pw, ph, lbl) in btns {
                    self.fill_rect(px, py, pw, ph, pal.accent);
                    self.fill_rect(px + 1, py + 1, pw - 2, ph - 2, pal.accent_soft);
                    self.draw_text_bold(px + 12, py + 9, lbl, 11, pal.text, pw - 20);
                }
                self.draw_text_bold(bx + 14, by + 98, "Cor de destaque do Aurora:", 12, pal.text, bw - 28);
                for (i, (label, col, _, _)) in AURORA_ACCENTS.iter().enumerate() {
                    let sx = bx + 14 + i * 144;
                    let sy = by + 122;
                    let sel = self.aurora_accent == i;
                    self.fill_rect(sx, sy, 134, 42, if sel { *col } else { pal.border });
                    self.fill_rect(sx + 2, sy + 2, 130, 38, pal.window_bg);
                    self.fill_rect(sx + 10, sy + 11, 20, 20, *col);
                    self.draw_text_aa(sx + 36, sy + 14, label, 11, pal.text, 92);
                }
                self.draw_text_aa(bx + 14, by + 186, "Todas as alteracoes sao salvas automaticamente em CONFIG.INI.", 11, pal.text_muted, bw - 28);
            }
            SerenityTab::AboutHelp => {
                qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_orb, bx + 18, by + 16, 48, 48);
                self.draw_text_bold(bx + 80, by + 18, &format!("Yasmin OS {}", env!("CARGO_PKG_VERSION")), 16, pal.text, bw - 210);
                self.fill_rect(bx + bw - 122, by + 18, 104, 20, pal.accent_soft);
                self.draw_text_bold(bx + bw - 114, by + 22, "x86_64 • no_std", 10, pal.accent, 92);
                self.draw_text_aa(bx + 80, by + 40, &format!("Interface ativa: {}  |  Rust no_std AMD64", self.desktop_shell.label()), 11, pal.text_muted, bw - 100);
                let (used_mb, total_mb) = pmm::PMM
                    .lock()
                    .as_ref()
                    .map(|p| {
                        let st = p.stats();
                        (
                            st.total_usable_bytes.saturating_sub(st.free_bytes) / (1024 * 1024),
                            st.total_usable_bytes / (1024 * 1024),
                        )
                    })
                    .unwrap_or((0, 0));
                let up = idt::uptime_seconds();
                self.draw_text_aa(bx + 18, by + 76, &format!("Memoria RAM: {used_mb} MB usados de {total_mb} MB  |  Uptime: {} min {} s", up / 60, up % 60), 11, pal.text, bw - 36);
                self.fill_rect(bx + 18, by + 98, bw - 36, 1, pal.border);
                self.draw_text_bold(bx + 18, by + 108, "Ajuda rapida & Atalhos (Offline)", 12, pal.accent, bw - 36);
                let lines = [
                    "Win              Menu Iniciar / Kickoff (ou Tela Inicial Tablet)",
                    "Win+R            Executar / KRunner (space, crash, tema, sobre, launch)",
                    "Win+E / Win+D    Explorador / Mostrar Area de Trabalho",
                    "Alt+Tab          Alternador de janelas (Aero / Breeze)",
                    "Ctrl+Shift+Esc   Gerenciador de Tarefas / System Monitor",
                    "Win+L            Bloquear sessao (SDDM Breeze no Aurora)",
                ];
                for (i, line) in lines.iter().enumerate() {
                    self.draw_text_aa(bx + 18, by + 132 + i * 22, line, 11, pal.text, bw - 36);
                }
            }
            SerenityTab::LaunchServer => {
                self.draw_text_bold(bx + 14, by + 12, "LaunchServer — Associacoes de Arquivos do Sistema", 13, pal.text, bw - 28);
                for (i, (ext, app, desc)) in LAUNCH_ASSOCIATIONS.iter().enumerate() {
                    let row_y = by + 40 + i * 24;
                    if row_y + 20 > by + bh - 8 {
                        break;
                    }
                    if i % 2 == 0 {
                        self.fill_rect(bx + 10, row_y, bw - 20, 22, pal.surface_alt);
                    }
                    self.draw_text_bold(bx + 16, row_y + 4, ext, 10, pal.accent, 150);
                    self.draw_text_aa(bx + 174, row_y + 4, app, 11, pal.text, 150);
                    self.draw_text_aa(bx + 332, row_y + 4, desc, 10, pal.text_muted, bw - 350);
                }
            }
        }

        if !self.serenity_status.is_empty() {
            let st = self.serenity_status.clone();
            self.draw_text_aa(r.x + 14, r.y + r.h - 21, &st, 10, pal.accent, r.w - 28);
        }
    }

    pub(super) fn handle_serenity_click(&mut self, mx: usize, my: usize, sh: &Shell) -> bool {
        let Some(tab) = self.serenity_tab else {
            return false;
        };
        let r = self.serenity_panel_rect();
        if mx < r.x || mx >= r.x + r.w || my < r.y || my >= r.y + r.h {
            return true;
        }
        // Close button
        let cx = r.x + r.w - 30;
        let cy = r.y + 7;
        if mx >= cx && mx < cx + 22 && my >= cy && my < cy + 20 {
            self.serenity_tab = None;
            self.serenity_space.clear();
            self.serenity_status.clear();
            self.redraw_all(sh);
            return true;
        }
        // Tabs
        let ty = r.y + 34;
        let tw = (r.w - 16) / SerenityTab::ALL.len();
        if my >= ty && my < ty + 24 {
            for (i, &t) in SerenityTab::ALL.iter().enumerate() {
                let tx = r.x + 8 + i * tw;
                if mx >= tx && mx < tx + tw - 4 {
                    self.open_serenity_tool(t, sh);
                    return true;
                }
            }
        }
        let bx = r.x + 14;
        let by = r.y + 68;
        let bw = r.w - 28;
        match tab {
            SerenityTab::SpaceAnalyzer => {
                let rx = bx + bw - 96;
                if mx >= rx && mx < rx + 82 && my >= by + 9 && my < by + 31 {
                    self.scan_serenity_space();
                    self.redraw_all(sh);
                }
            }
            SerenityTab::CrashReporter => {
                if mx >= bx + 14 && mx < bx + 234 && my >= by + 184 && my < by + 212 {
                    self.save_last_crash_report();
                    self.redraw_all(sh);
                }
            }
            SerenityTab::ThemeEditor => {
                if my >= by + 46 && my < by + 78 {
                    if mx >= bx + 14 && mx < bx + 189 {
                        let next = self.desktop_shell.next();
                        self.set_desktop_shell(next, sh);
                        return true;
                    } else if mx >= bx + 200 && mx < bx + 375 {
                        self.aurora_floating_panel = !self.aurora_floating_panel;
                        self.save_theme_to_disk();
                        self.redraw_all(sh);
                        return true;
                    } else if mx >= bx + 386 && mx < bx + 561 {
                        self.dark_theme = !self.dark_theme;
                        self.save_theme_to_disk();
                        self.redraw_all(sh);
                        return true;
                    }
                }
                if my >= by + 122 && my < by + 164 {
                    for i in 0..AURORA_ACCENTS.len() {
                        let sx = bx + 14 + i * 144;
                        if mx >= sx && mx < sx + 134 {
                            self.aurora_accent = i;
                            self.save_theme_to_disk();
                            self.redraw_all(sh);
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }

    pub fn handle_serenity_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        let Some(tab) = self.serenity_tab else {
            return false;
        };
        match ev {
            KeyEvent::Escape => {
                self.serenity_tab = None;
                self.serenity_space.clear();
                self.serenity_status.clear();
                self.redraw_all(sh);
            }
            KeyEvent::Tab => {
                let next = (tab.index() + 1) % SerenityTab::ALL.len();
                self.open_serenity_tool(SerenityTab::ALL[next], sh);
            }
            _ => {}
        }
        true
    }
}
