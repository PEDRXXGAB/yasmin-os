//! Puter-inspired Developer Experience for Yasmin OS:
//! 1. Unified persistent Key-Value Store (`C:\YASMIN\KV.INI`)
//! 2. Dev Center overlay (KV Inspector, SDK & Syscalls reference, Session Info)

use alloc::{format, string::String, vec::Vec};

use super::{Desktop, WindowRect};
use crate::{
    arch::idt,
    drivers::keyboard::KeyEvent,
    fs::fat32,
    gui::gfx,
    memory::pmm,
    shell::Shell,
};

const KV_FILE: &str = "KV.INI";
const MAX_KV_ENTRIES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DevTab {
    KvStore,
    SdkSyscalls,
    SessionInfo,
    AppTelemetry,
    AiModels,
}

impl DevTab {
    const ALL: [Self; 5] = [
        Self::KvStore,
        Self::SdkSyscalls,
        Self::SessionInfo,
        Self::AppTelemetry,
        Self::AiModels,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::KvStore => "KV Store",
            Self::SdkSyscalls => "SDK",
            Self::SessionInfo => "Sessao",
            Self::AppTelemetry => "Telemetria",
            Self::AiModels => "IA Monitor",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }
}

pub(super) struct DevCenter {
    pub(super) tab: Option<DevTab>,
    pub(super) entries: Vec<(String, String)>,
    pub(super) loaded: bool,
    pub(super) status: String,
    pub(super) demo_seq: usize,
}

impl Default for DevCenter {
    fn default() -> Self {
        Self {
            tab: None,
            entries: Vec::new(),
            loaded: false,
            status: String::new(),
            demo_seq: 1,
        }
    }
}

impl DevCenter {
    pub(super) fn load_from_disk(&mut self) {
        self.entries.clear();
        self.loaded = true;
        if !fat32::is_mounted() {
            return;
        }
        let Ok(dir) = fat32::directory("C:/YASMIN") else {
            return;
        };
        let Some(entry) = fat32::find_entry(dir, KV_FILE) else {
            return;
        };
        let Ok(bytes) = fat32::read_complete(&entry, 4096) else {
            return;
        };
        let Ok(text) = core::str::from_utf8(&bytes) else {
            return;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                self.set(k.trim(), v.trim());
            }
        }
    }

    pub(super) fn save_to_disk(&mut self) -> Result<(), &'static str> {
        if !fat32::is_mounted() {
            return Err("Unidade C:\\ nao montada");
        }
        let root = fat32::root_cluster();
        let dir = if let Some(d) = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir) {
            d.first_cluster
        } else {
            let _ = fat32::create_dir(root, "YASMIN");
            fat32::find_entry(root, "YASMIN")
                .filter(|e| e.is_dir)
                .map(|e| e.first_cluster)
                .ok_or("Pasta C:\\YASMIN indisponivel")?
        };
        let mut out = String::from("# Yasmin OS Unified Key-Value Store (puter.kv style)\n");
        for (k, v) in &self.entries {
            out.push_str(k);
            out.push('=');
            out.push_str(v);
            out.push('\n');
        }
        fat32::save_file_exact(dir, KV_FILE, out.as_bytes()).map(|_| ())
    }

    pub(super) fn set(&mut self, key: &str, value: &str) {
        if key.is_empty() {
            return;
        }
        if let Some(pair) = self.entries.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
            pair.1 = String::from(value);
        } else if self.entries.len() < MAX_KV_ENTRIES {
            self.entries.push((String::from(key), String::from(value)));
        }
    }

    #[allow(dead_code)]
    pub(super) fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    pub(super) fn clear(&mut self) {
        self.entries.clear();
    }
}

const SDK_ROWS: [(&str, &str); 9] = [
    ("kv.set / kv.get", "Persistencia chave-valor em C:\\YASMIN\\KV.INI"),
    ("pledge(promises)", "Restringe capacidades: stdio rpath wpath inet gui"),
    ("unveil(path, perms)", "Restringe caminhos visiveis com trava irreversivel"),
    ("SYS_waitid(247)", "Espera por processos filhos (Linux ABI)"),
    ("SYS_shutdown(48)", "Encerra sockets TCP/UNIX (Linux ABI)"),
    ("SYS_kill(62)", "Envia sinais entre processos (Linux ABI)"),
    ("Win32 PE32+ (.EXE/.DLL)", "KERNEL32, USER32, GDI32, ADVAPI32, WS2_32"),
    ("Wayland (wayland-0)", "Compositor proprio para GTK / Firefox / LibreOffice"),
    ("DesktopShell", "Alternancia ao vivo: Aero (Vista) <-> Aurora (KDE)"),
];

impl Desktop {
    pub(super) fn open_dev_center(&mut self, tab: DevTab, sh: &Shell) {
        if !self.dev_center.loaded {
            self.dev_center.load_from_disk();
        }
        self.dev_center.tab = Some(tab);
        self.dev_center.status.clear();
        self.serenity_tab = None;
        self.serenity_extra.tab = None;
        self.puter_registry.tab = None;
        self.menu_open = false;
        self.context_menu = None;
        self.tray_popup = None;
        self.redraw_all(sh);
    }

    fn dev_panel_rect(&self) -> WindowRect {
        let w = 640usize.min(self.width.saturating_sub(32));
        let h = 420usize.min(self.bar_y.saturating_sub(32));
        WindowRect {
            x: self.width.saturating_sub(w) / 2,
            y: self.bar_y.saturating_sub(h) / 2,
            w,
            h,
        }
    }

    pub(super) fn draw_dev_center_overlay(&mut self) {
        let Some(tab) = self.dev_center.tab else {
            return;
        };
        let r = self.dev_panel_rect();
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
            &format!("Yasmin Dev Center (Puter-style)  •  {}", tab.label()),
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

        // Tabs
        let ty = r.y + 34;
        let tw = (r.w - 16) / DevTab::ALL.len();
        for (i, &t) in DevTab::ALL.iter().enumerate() {
            let tx = r.x + 8 + i * tw;
            let active = t == tab;
            self.fill_rect(tx, ty, tw - 4, 24, if active { pal.accent } else { pal.border });
            self.fill_rect(tx + 1, ty + 1, tw - 6, 22, if active { pal.accent_soft } else { pal.surface });
            self.draw_text_aa(tx + 10, ty + 5, t.label(), 11, if active { pal.text } else { pal.text_muted }, tw - 18);
        }

        let bx = r.x + 14;
        let by = r.y + 68;
        let bw = r.w - 28;
        let bh = r.h.saturating_sub(96);
        self.fill_rect(bx, by, bw, bh, pal.border);
        self.fill_rect(bx + 1, by + 1, bw - 2, bh - 2, pal.surface);

        match tab {
            DevTab::KvStore => {
                self.draw_text_bold(bx + 14, by + 12, "Key-Value Store — C:\\YASMIN\\KV.INI", 13, pal.text, bw - 140);
                let count_txt = format!("{} chaves", self.dev_center.entries.len());
                self.fill_rect(bx + bw - 96, by + 10, 82, 18, pal.accent_soft);
                self.draw_text_bold(bx + bw - 86, by + 13, &count_txt, 10, pal.accent, 68);

                let kv_snapshot = self.dev_center.entries.clone();
                if kv_snapshot.is_empty() {
                    self.draw_text_aa(bx + 14, by + 48, "Nenhuma chave salva ainda. Clique em 'Adicionar Demo' para testar.", 11, pal.text_muted, bw - 28);
                } else {
                    for (i, (k, v)) in kv_snapshot.iter().take(9).enumerate() {
                        let ry = by + 40 + i * 24;
                        if i % 2 == 0 {
                            self.fill_rect(bx + 10, ry, bw - 20, 22, pal.surface_alt);
                        }
                        self.draw_text_bold(bx + 16, ry + 4, k, 11, pal.accent, 190);
                        self.draw_text_aa(bx + 214, ry + 4, v, 11, pal.text, bw - 234);
                    }
                }

                // Action buttons
                let ay = by + bh - 40;
                let btns = [
                    (bx + 14, 150usize, "Adicionar Demo", pal.accent, (255, 255, 255)),
                    (bx + 174, 140, "Salvar KV.INI", pal.success, (255, 255, 255)),
                    (bx + 324, 110, "Recarregar", pal.border, pal.text),
                    (bx + 444, 110, "Limpar Tudo", pal.danger, (255, 255, 255)),
                ];
                for (px, pw, lbl, bg, fg) in btns {
                    self.fill_rect(px, ay, pw, 26, bg);
                    self.draw_text_bold(px + 12, ay + 6, lbl, 11, fg, pw - 20);
                }
            }
            DevTab::SdkSyscalls => {
                self.draw_text_bold(bx + 14, by + 12, "Referencia Rapida — SDK & Syscalls Yasmin OS", 13, pal.text, bw - 28);
                for (i, (api, desc)) in SDK_ROWS.iter().enumerate() {
                    let ry = by + 40 + i * 26;
                    if ry + 22 > by + bh - 10 {
                        break;
                    }
                    if i % 2 == 0 {
                        self.fill_rect(bx + 10, ry, bw - 20, 24, pal.surface_alt);
                    }
                    self.draw_text_bold(bx + 16, ry + 5, api, 11, pal.accent, 210);
                    self.draw_text_aa(bx + 232, ry + 5, desc, 10, pal.text_muted, bw - 250);
                }
            }
            DevTab::SessionInfo => {
                self.draw_text_bold(bx + 14, by + 12, "Informacoes da Sessao & Runtime (whoami)", 13, pal.text, bw - 28);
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
                let ip = crate::net::status()
                    .filter(|s| s.dhcp_ok)
                    .map(|s| format!("{}.{}.{}.{}", s.ip[0], s.ip[1], s.ip[2], s.ip[3]))
                    .unwrap_or_else(|| String::from("Offline / sem DHCP"));
                let rows = [
                    ("Usuario ativo", self.user_name.clone()),
                    ("Interface (Shell)", format!("{}  |  Painel {}", self.desktop_shell.label(), if self.aurora_floating_panel { "Flutuante" } else { "Fixo" })),
                    ("Modo Tablet", String::from(if self.tablet_mode { "Ativo" } else { "Desativado" })),
                    ("Rede IPv4", ip),
                    ("Resolucao", format!("{}x{} @ 32bpp", self.width, self.height)),
                    ("Memoria RAM", format!("{used_mb} MB / {total_mb} MB")),
                    ("Janelas abertas", format!("{}", self.z_order.len())),
                    ("Uptime", format!("{} min {} s", up / 60, up % 60)),
                ];
                for (i, (label, val)) in rows.iter().enumerate() {
                    let ry = by + 42 + i * 28;
                    if i % 2 == 0 {
                        self.fill_rect(bx + 12, ry, bw - 24, 24, pal.surface_alt);
                    }
                    self.draw_text_bold(bx + 20, ry + 5, label, 11, pal.accent, 170);
                    self.draw_text_aa(bx + 200, ry + 5, val, 11, pal.text, bw - 220);
                }
            }
            DevTab::AppTelemetry => {
                self.draw_text_bold(bx + 14, by + 12, "Telemetria por App (Puter appTelemetry style)", 13, pal.text, bw - 28);
                let (open_buf, open_len) = self.snapshot_z_order();
                if open_len == 0 {
                    self.draw_text_aa(bx + 14, by + 44, "Nenhuma janela aberta no momento.", 11, pal.text_muted, bw - 28);
                } else {
                    for (i, &wid) in open_buf[..open_len].iter().take(9).enumerate() {
                        let ry = by + 40 + i * 26;
                        if i % 2 == 0 {
                            self.fill_rect(bx + 10, ry, bw - 20, 24, pal.surface_alt);
                        }
                        let idx = wid.index();
                        let state = if self.minimized[idx] {
                            "Minimizada"
                        } else if self.maximized[idx] {
                            "Maximizada"
                        } else {
                            "Visivel"
                        };
                        let kind = match wid {
                            super::WindowId::App(slot) => {
                                if crate::gui::app_host::slot_title_and_kind(slot).1 {
                                    "Win32 PE"
                                } else {
                                    "Linux ELF"
                                }
                            }
                            _ => "Nativo",
                        };
                        let ws = self.win_workspace[idx] + 1;
                        self.draw_text_bold(bx + 16, ry + 5, &wid.taskbar_label(), 11, pal.accent, 210);
                        self.draw_text_aa(bx + 236, ry + 5, kind, 11, pal.text, 100);
                        self.draw_text_aa(bx + 344, ry + 5, state, 11, pal.text_muted, 110);
                        self.draw_text_aa(bx + 462, ry + 5, &format!("WS {ws}"), 11, pal.text_muted, 80);
                    }
                }
            }
            DevTab::AiModels => {
                self.draw_text_bold(bx + 14, by + 12, "Monitor de Modelos de IA (Ollama / Yasmin Assistant)", 13, pal.text, bw - 28);
                let models = [
                    ("Yasmin Assistant (Local)", "Nativo Ring 0", "PRONTO", pal.success),
                    ("Ollama Endpoint", "127.0.0.1:11434", "AGUARDANDO", pal.accent),
                    ("llama3.2 / qwen2.5", "Opcional (Linux ABI)", "OFFLINE", pal.text_muted),
                ];
                for (i, (name, endpoint, status, col)) in models.iter().enumerate() {
                    let ry = by + 44 + i * 58;
                    self.fill_rect(bx + 14, ry, bw - 28, 48, pal.window_bg);
                    self.fill_rect(bx + 14, ry, 4, 48, *col);
                    self.draw_text_bold(bx + 28, ry + 8, name, 12, pal.text, bw - 180);
                    self.draw_text_aa(bx + 28, ry + 26, endpoint, 11, pal.text_muted, bw - 180);
                    self.fill_rect(bx + bw - 134, ry + 14, 106, 20, *col);
                    self.draw_text_bold(bx + bw - 124, ry + 17, status, 10, (255, 255, 255), 90);
                }
                self.draw_text_aa(bx + 14, by + bh - 26, "Dica: abra o Yasmin Assistant ou Ollama pela Area de Trabalho.", 10, pal.text_muted, bw - 28);
            }
        }

        if !self.dev_center.status.is_empty() {
            let st = self.dev_center.status.clone();
            self.draw_text_aa(r.x + 14, r.y + r.h - 21, &st, 10, pal.accent, r.w - 28);
        }
    }

    pub(super) fn handle_dev_center_click(&mut self, mx: usize, my: usize, sh: &Shell) -> bool {
        let Some(tab) = self.dev_center.tab else {
            return false;
        };
        let r = self.dev_panel_rect();
        if mx < r.x || mx >= r.x + r.w || my < r.y || my >= r.y + r.h {
            return true;
        }
        let cx = r.x + r.w - 30;
        let cy = r.y + 7;
        if mx >= cx && mx < cx + 22 && my >= cy && my < cy + 20 {
            self.dev_center.tab = None;
            self.dev_center.status.clear();
            self.redraw_all(sh);
            return true;
        }
        let ty = r.y + 34;
        let tw = (r.w - 16) / DevTab::ALL.len();
        if my >= ty && my < ty + 24 {
            for (i, &t) in DevTab::ALL.iter().enumerate() {
                let tx = r.x + 8 + i * tw;
                if mx >= tx && mx < tx + tw - 4 {
                    self.open_dev_center(t, sh);
                    return true;
                }
            }
        }
        if tab == DevTab::KvStore {
            let bx = r.x + 14;
            let by = r.y + 68;
            let bh = r.h.saturating_sub(96);
            let ay = by + bh - 40;
            if my >= ay && my < ay + 26 {
                if mx >= bx + 14 && mx < bx + 164 {
                    let seq = self.dev_center.demo_seq;
                    self.dev_center.demo_seq += 1;
                    let key = format!("app.demo.{seq}");
                    let val = format!("shell={} uptime={}s", self.desktop_shell.key(), idt::uptime_seconds());
                    self.dev_center.set(&key, &val);
                    self.dev_center.status = format!("Chave '{key}' adicionada em memoria.");
                } else if mx >= bx + 174 && mx < bx + 314 {
                    self.dev_center.status = match self.dev_center.save_to_disk() {
                        Ok(()) => String::from("Salvo em C:\\YASMIN\\KV.INI!"),
                        Err(e) => format!("Aviso: {e}"),
                    };
                } else if mx >= bx + 324 && mx < bx + 434 {
                    self.dev_center.load_from_disk();
                    self.dev_center.status = String::from("Recarregado de C:\\YASMIN\\KV.INI.");
                } else if mx >= bx + 444 && mx < bx + 554 {
                    self.dev_center.clear();
                    self.dev_center.status = String::from("KV Store limpo (em memoria).");
                }
                self.redraw_all(sh);
            }
        }
        true
    }

    pub fn handle_dev_center_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        let Some(tab) = self.dev_center.tab else {
            return false;
        };
        match ev {
            KeyEvent::Escape => {
                self.dev_center.tab = None;
                self.dev_center.status.clear();
                self.redraw_all(sh);
            }
            KeyEvent::Tab => {
                let next = (tab.index() + 1) % DevTab::ALL.len();
                self.open_dev_center(DevTab::ALL[next], sh);
            }
            _ => {}
        }
        true
    }
}
