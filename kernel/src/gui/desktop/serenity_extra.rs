//! SerenityOS-inspired utilities pack 2 (items 6–11):
//! 6. Pledge / Unveil sandbox monitor
//! 7. SpiceAgent (QEMU clipboard/resolution bridge panel)
//! 8. SSHServer status & toggle panel
//! 9. CharacterMap (Arial TTF glyph browser)
//! 10. 3DFileViewer (interactive wireframe Cube / Pyramid / Octahedron)
//! 11. FontEditor (clickable 8x8 bitmap glyph editor with hex export)

use alloc::{format, string::String};

use super::{Desktop, WindowRect};
use crate::{
    drivers::keyboard::KeyEvent,
    gui::gfx,
    shell::Shell,
    subsystems::pledge,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExtraTab {
    PledgeUnveil,
    SpiceSsh,
    CharacterMap,
    Viewer3D,
    FontEditor,
}

impl ExtraTab {
    pub(super) const ALL: [Self; 5] = [
        Self::PledgeUnveil,
        Self::SpiceSsh,
        Self::CharacterMap,
        Self::Viewer3D,
        Self::FontEditor,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::PledgeUnveil => "Pledge/Unveil",
            Self::SpiceSsh => "Spice & SSH",
            Self::CharacterMap => "CharacterMap",
            Self::Viewer3D => "3D Viewer",
            Self::FontEditor => "FontEditor",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }
}

pub(super) struct ExtraState {
    pub(super) tab: Option<ExtraTab>,
    pub(super) selected_char: u8,
    pub(super) model_3d: u8, // 0=Cube, 1=Pyramid, 2=Octahedron
    pub(super) yaw_step: i32,
    pub(super) pitch_step: i32,
    pub(super) ssh_enabled: bool,
    pub(super) spice_clipboard_sync: bool,
    pub(super) glyph: [u8; 8],
    pub(super) status: String,
}

impl Default for ExtraState {
    fn default() -> Self {
        // Default 8x8 smiley / 'Y' glyph preview
        Self {
            tab: None,
            selected_char: b'Y',
            model_3d: 0,
            yaw_step: 4,
            pitch_step: 2,
            ssh_enabled: false,
            spice_clipboard_sync: true,
            glyph: [
                0b1000_0001,
                0b0100_0010,
                0b0010_0100,
                0b0001_1000,
                0b0001_1000,
                0b0001_1000,
                0b0001_1000,
                0b0000_0000,
            ],
            status: String::new(),
        }
    }
}

// Fixed-point sin/cos lookup table (32 steps, scaled by 100)
const SIN32: [i32; 32] = [
    0, 20, 38, 56, 71, 83, 92, 98,
    100, 98, 92, 83, 71, 56, 38, 20,
    0, -20, -38, -56, -71, -83, -92, -98,
    -100, -98, -92, -83, -71, -56, -38, -20,
];

fn sin32(step: i32) -> i32 {
    SIN32[step.rem_euclid(32) as usize]
}

fn cos32(step: i32) -> i32 {
    SIN32[(step + 8).rem_euclid(32) as usize]
}

fn project(v: [i32; 3], yaw: i32, pitch: i32, cx: i32, cy: i32, scale: i32) -> (i32, i32) {
    let sy = sin32(yaw);
    let cy_r = cos32(yaw);
    let sp = sin32(pitch);
    let cp = cos32(pitch);

    let x1 = (v[0] * cy_r + v[2] * sy) / 100;
    let z1 = (-v[0] * sy + v[2] * cy_r) / 100;
    let y2 = (v[1] * cp - z1 * sp) / 100;
    let z2 = (v[1] * sp + z1 * cp) / 100;

    let dist = 320 + z2;
    let f = if dist < 80 { 80 } else { dist };
    (cx + x1 * scale / f, cy - y2 * scale / f)
}

impl Desktop {
    pub(super) fn open_extra_tool(&mut self, tab: ExtraTab, sh: &Shell) {
        self.serenity_extra.tab = Some(tab);
        self.serenity_extra.status.clear();
        self.serenity_tab = None;
        self.dev_center.tab = None;
        self.puter_registry.tab = None;
        self.menu_open = false;
        self.context_menu = None;
        self.tray_popup = None;
        self.redraw_all(sh);
    }

    fn extra_panel_rect(&self) -> WindowRect {
        let w = 640usize.min(self.width.saturating_sub(32));
        let h = 420usize.min(self.bar_y.saturating_sub(32));
        WindowRect {
            x: self.width.saturating_sub(w) / 2,
            y: self.bar_y.saturating_sub(h) / 2,
            w,
            h,
        }
    }

    pub(super) fn draw_extra_overlay(&mut self) {
        let Some(tab) = self.serenity_extra.tab else {
            return;
        };
        let r = self.extra_panel_rect();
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
            &format!("Yasmin Tools (Serenity 6-11)  •  {}", tab.label()),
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
        let tw = (r.w - 16) / ExtraTab::ALL.len();
        for (i, &t) in ExtraTab::ALL.iter().enumerate() {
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
            ExtraTab::PledgeUnveil => {
                self.draw_text_bold(bx + 14, by + 12, "Pledge & Unveil — Sandbox de Capacidades", 13, pal.text, bw - 28);
                let policies = pledge::snapshot();
                if policies.is_empty() {
                    self.draw_text_aa(bx + 14, by + 40, "Nenhuma politica ativa. Clique abaixo para testar uma sandbox de exemplo.", 11, pal.text_muted, bw - 28);
                } else {
                    for (i, p) in policies.iter().take(4).enumerate() {
                        let ry = by + 42 + i * 38;
                        self.fill_rect(bx + 14, ry, bw - 28, 32, pal.window_bg);
                        self.fill_rect(bx + 14, ry, 3, 32, pal.accent);
                        self.draw_text_bold(bx + 24, ry + 3, &format!("PID {}  |  promises: {}", p.pid, pledge::format_promises(p.promises)), 11, pal.text, bw - 48);
                        self.draw_text_aa(bx + 24, ry + 17, &format!("regras unveil: {}  |  locked: {}", p.rules.len(), p.locked), 10, pal.text_muted, bw - 48);
                    }
                }
                let ax = bx + 14;
                let ay = by + bh - 44;
                self.fill_rect(ax, ay, 210, 28, pal.accent);
                self.draw_text_bold(ax + 12, ay + 7, "Criar Sandbox Demo (PID 9001)", 11, (255, 255, 255), 192);
                self.fill_rect(ax + 224, ay, 130, 28, pal.border);
                self.draw_text_bold(ax + 240, ay + 7, "Limpar Demo", 11, pal.text, 104);
            }
            ExtraTab::SpiceSsh => {
                self.draw_text_bold(bx + 14, by + 12, "SpiceAgent (QEMU) & SSHServer", 13, pal.text, bw - 28);
                // SpiceAgent card
                self.fill_rect(bx + 14, by + 40, bw - 28, 86, pal.window_bg);
                self.fill_rect(bx + 14, by + 40, 4, 86, pal.accent);
                self.draw_text_bold(bx + 28, by + 48, "SpiceAgent — Integracao Host <-> Guest", 12, pal.text, bw - 56);
                let spice_col = if self.serenity_extra.spice_clipboard_sync { pal.success } else { pal.text_muted };
                self.fill_rect(bx + 28, by + 73, 6, 6, spice_col);
                self.draw_text_aa(bx + 38, by + 70, &format!("Resolucao atual: {}x{} (32bpp)  |  Clipboard sync: {}", self.width, self.height, if self.serenity_extra.spice_clipboard_sync { "ATIVO" } else { "DESLIGADO" }), 11, pal.text_muted, bw - 66);
                self.fill_rect(bx + 28, by + 92, 168, 24, if self.serenity_extra.spice_clipboard_sync { pal.success } else { pal.border });
                self.draw_text_bold(bx + 38, by + 97, "Alternar Clipboard Sync", 11, (255, 255, 255), 152);

                // SSHServer card
                self.fill_rect(bx + 14, by + 140, bw - 28, 92, pal.window_bg);
                self.fill_rect(bx + 14, by + 140, 4, 92, if self.serenity_extra.ssh_enabled { pal.success } else { pal.danger });
                self.draw_text_bold(bx + 28, by + 148, "SSHServer — Acesso Remoto Seguro (porta 22)", 12, pal.text, bw - 56);
                let ssh_col = if self.serenity_extra.ssh_enabled { pal.success } else { pal.danger };
                self.fill_rect(bx + 28, by + 173, 6, 6, ssh_col);
                self.draw_text_aa(bx + 38, by + 170, &format!("Status: {}  |  Cifra: Ed25519 / ChaCha20-Poly1305 (stub)", if self.serenity_extra.ssh_enabled { "ESCUTANDO :22" } else { "PARADO" }), 11, pal.text_muted, bw - 66);
                self.fill_rect(bx + 28, by + 194, 150, 26, if self.serenity_extra.ssh_enabled { pal.danger } else { pal.accent });
                self.draw_text_bold(bx + 44, by + 200, if self.serenity_extra.ssh_enabled { "Parar SSHServer" } else { "Iniciar SSHServer" }, 11, (255, 255, 255), 126);
            }
            ExtraTab::CharacterMap => {
                self.draw_text_bold(bx + 14, by + 10, "CharacterMap — Fonte TrueType Arial", 13, pal.text, bw - 28);
                let cols = 16usize;
                let cell = 24usize;
                let gx = bx + 14;
                let gy = by + 34;
                for i in 0..96u8 {
                    let ch = 32u8 + i;
                    let col = (i as usize) % cols;
                    let row = (i as usize) / cols;
                    let px = gx + col * cell;
                    let py = gy + row * cell;
                    let sel = self.serenity_extra.selected_char == ch;
                    self.fill_rect(px, py, cell - 2, cell - 2, if sel { pal.accent } else { pal.window_bg });
                    if sel {
                        self.fill_rect_alpha(px + 1, py + 1, cell - 4, 1, (255, 255, 255), 180);
                    }
                    let mut buf = [0u8; 4];
                    let s = (ch as char).encode_utf8(&mut buf);
                    self.draw_text_aa(px + 6, py + 4, s, 12, if sel { (255, 255, 255) } else { pal.text }, 18);
                }
                // Preview panel on the right
                let sc = self.serenity_extra.selected_char;
                let px = gx + cols * cell + 16;
                let pw = (bx + bw - 14).saturating_sub(px);
                if pw >= 120 {
                    self.fill_rect(px, gy, pw, 142, pal.window_bg);
                    let mut buf = [0u8; 4];
                    let s = (sc as char).encode_utf8(&mut buf);
                    self.draw_text_bold(px + pw / 2 - 14, gy + 18, s, 44, pal.accent, 64);
                    self.draw_text_aa(px + 12, gy + 86, &format!("Char: '{s}'"), 11, pal.text, pw - 20);
                    self.draw_text_aa(px + 12, gy + 104, &format!("Unicode: U+{:04X}", sc), 11, pal.text_muted, pw - 20);
                    self.draw_text_aa(px + 12, gy + 122, &format!("Decimal: {sc}"), 11, pal.text_muted, pw - 20);
                }
            }
            ExtraTab::Viewer3D => {
                let model = self.serenity_extra.model_3d;
                let model_name = ["Cubo", "Piramide", "Octaedro"][model as usize % 3];
                self.draw_text_bold(bx + 14, by + 10, &format!("3DFileViewer — {} (wireframe software)", model_name), 13, pal.text, bw - 28);
                let vp_x = bx + 14;
                let vp_y = by + 34;
                let vp_w = bw - 28;
                let vp_h = bh.saturating_sub(84);
                self.fill_rect(vp_x, vp_y, vp_w, vp_h, (18, 22, 30));
                let cx3 = (vp_x + vp_w / 2) as i32;
                let cy3 = (vp_y + vp_h / 2) as i32;
                let yaw = self.serenity_extra.yaw_step;
                let pitch = self.serenity_extra.pitch_step;

                let (verts, edges): (&[[i32; 3]], &[(usize, usize)]) = match model % 3 {
                    0 => (
                        &[
                            [-80, -80, -80], [80, -80, -80], [80, 80, -80], [-80, 80, -80],
                            [-80, -80, 80], [80, -80, 80], [80, 80, 80], [-80, 80, 80],
                        ],
                        &[
                            (0,1),(1,2),(2,3),(3,0),
                            (4,5),(5,6),(6,7),(7,4),
                            (0,4),(1,5),(2,6),(3,7),
                        ],
                    ),
                    1 => (
                        &[
                            [-85, -65, -85], [85, -65, -85], [85, -65, 85], [-85, -65, 85],
                            [0, 95, 0],
                        ],
                        &[(0,1),(1,2),(2,3),(3,0),(0,4),(1,4),(2,4),(3,4)],
                    ),
                    _ => (
                        &[
                            [0, 95, 0], [0, -95, 0],
                            [-85, 0, 0], [85, 0, 0], [0, 0, -85], [0, 0, 85],
                        ],
                        &[
                            (0,2),(0,3),(0,4),(0,5),
                            (1,2),(1,3),(1,4),(1,5),
                            (2,4),(4,3),(3,5),(5,2),
                        ],
                    ),
                };
                for &(a, b) in edges {
                    let (x0, y0) = project(verts[a], yaw, pitch, cx3, cy3, 250);
                    let (x1, y1) = project(verts[b], yaw, pitch, cx3, cy3, 250);
                    gfx::draw_line_buf(self.back_buf, self.width, self.height, x0, y0, x1, y1, pal.accent, 255);
                }
                // Controls
                self.draw_text_aa(vp_x + vp_w.saturating_sub(148), vp_y + 8, &format!("Yaw: {yaw}  Pitch: {pitch}"), 10, (161, 169, 177), 140);
                let cby = by + bh - 38;
                for (i, lbl) in ["Trocar Modelo", "Girar <-", "Girar ->", "Inclinar +"].iter().enumerate() {
                    let ox = bx + 14 + i * 116;
                    self.fill_rect(ox, cby, 108, 26, if i == 0 { pal.accent } else { pal.border });
                    self.draw_text_bold(ox + 12, cby + 6, lbl, 11, if i == 0 { (255, 255, 255) } else { pal.text }, 90);
                }
            }
            ExtraTab::FontEditor => {
                self.draw_text_bold(bx + 14, by + 10, "FontEditor — Matriz Bitmap 8x8 (clique nos pixels)", 13, pal.text, bw - 28);
                let gx = bx + 20;
                let gy = by + 38;
                let cell = 28usize;
                for row in 0..8usize {
                    let bits = self.serenity_extra.glyph[row];
                    for col in 0..8usize {
                        let on = (bits & (1 << (7 - col))) != 0;
                        let px = gx + col * cell;
                        let py = gy + row * cell;
                        self.fill_rect(px, py, cell - 2, cell - 2, if on { pal.accent } else { pal.window_bg });
                    }
                }
                // Live 1:1 preview + hex bytes
                let px = gx + 8 * cell + 28;
                self.draw_text_bold(px, gy, "Previa 1x / 3x:", 12, pal.text, 200);
                self.fill_rect(px, gy + 22, 40, 40, (18, 22, 30));
                for row in 0..8usize {
                    let bits = self.serenity_extra.glyph[row];
                    for col in 0..8usize {
                        if (bits & (1 << (7 - col))) != 0 {
                            self.fill_rect(px + 8 + col * 3, gy + 30 + row * 3, 3, 3, (255, 255, 255));
                        }
                    }
                }
                let g = self.serenity_extra.glyph;
                self.draw_text_aa(px, gy + 74, &format!("[0x{:02X}, 0x{:02X}, 0x{:02X}, 0x{:02X},", g[0], g[1], g[2], g[3]), 11, pal.text_muted, 260);
                self.draw_text_aa(px, gy + 92, &format!(" 0x{:02X}, 0x{:02X}, 0x{:02X}, 0x{:02X}]", g[4], g[5], g[6], g[7]), 11, pal.text_muted, 260);
                // Buttons
                self.fill_rect(px, gy + 132, 92, 26, pal.accent);
                self.draw_text_bold(px + 18, gy + 138, "Inverter", 11, (255, 255, 255), 64);
                self.fill_rect(px + 104, gy + 132, 92, 26, pal.border);
                self.draw_text_bold(px + 124, gy + 138, "Limpar", 11, pal.text, 64);
            }
        }

        if !self.serenity_extra.status.is_empty() {
            let st = self.serenity_extra.status.clone();
            self.draw_text_aa(r.x + 14, r.y + r.h - 21, &st, 10, pal.accent, r.w - 28);
        }
    }

    pub(super) fn handle_extra_click(&mut self, mx: usize, my: usize, sh: &Shell) -> bool {
        let Some(tab) = self.serenity_extra.tab else {
            return false;
        };
        let r = self.extra_panel_rect();
        if mx < r.x || mx >= r.x + r.w || my < r.y || my >= r.y + r.h {
            return true;
        }
        let cx = r.x + r.w - 30;
        let cy = r.y + 7;
        if mx >= cx && mx < cx + 22 && my >= cy && my < cy + 20 {
            self.serenity_extra.tab = None;
            self.serenity_extra.status.clear();
            self.redraw_all(sh);
            return true;
        }
        let ty = r.y + 34;
        let tw = (r.w - 16) / ExtraTab::ALL.len();
        if my >= ty && my < ty + 24 {
            for (i, &t) in ExtraTab::ALL.iter().enumerate() {
                let tx = r.x + 8 + i * tw;
                if mx >= tx && mx < tx + tw - 4 {
                    self.open_extra_tool(t, sh);
                    return true;
                }
            }
        }
        let bx = r.x + 14;
        let by = r.y + 68;
        let bh = r.h.saturating_sub(96);
        match tab {
            ExtraTab::PledgeUnveil => {
                let ax = bx + 14;
                let ay = by + bh - 44;
                if my >= ay && my < ay + 28 {
                    if mx >= ax && mx < ax + 210 {
                        let _ = pledge::pledge(9001, pledge::parse_promises("stdio rpath gui"));
                        let _ = pledge::unveil(9001, "C:\\YASMIN", "r");
                        let _ = pledge::unveil(9001, "", "");
                        self.serenity_extra.status = String::from("Sandbox PID 9001 criada e bloqueada (unveil locked).");
                    } else if mx >= ax + 224 && mx < ax + 354 {
                        pledge::clear_pid(9001);
                        self.serenity_extra.status = String::from("Politica PID 9001 removida.");
                    }
                    self.redraw_all(sh);
                }
            }
            ExtraTab::SpiceSsh => {
                if mx >= bx + 28 && mx < bx + 196 && my >= by + 92 && my < by + 116 {
                    self.serenity_extra.spice_clipboard_sync = !self.serenity_extra.spice_clipboard_sync;
                    self.redraw_all(sh);
                } else if mx >= bx + 28 && mx < bx + 178 && my >= by + 194 && my < by + 220 {
                    self.serenity_extra.ssh_enabled = !self.serenity_extra.ssh_enabled;
                    self.serenity_extra.status = String::from(if self.serenity_extra.ssh_enabled {
                        "SSHServer iniciado (painel de configuracao)."
                    } else {
                        "SSHServer parado."
                    });
                    self.redraw_all(sh);
                }
            }
            ExtraTab::CharacterMap => {
                let gx = bx + 14;
                let gy = by + 34;
                if mx >= gx && mx < gx + 16 * 24 && my >= gy && my < gy + 6 * 24 {
                    let col = (mx - gx) / 24;
                    let row = (my - gy) / 24;
                    self.serenity_extra.selected_char = 32 + (row * 16 + col) as u8;
                    self.redraw_all(sh);
                }
            }
            ExtraTab::Viewer3D => {
                let cby = by + bh - 38;
                if my >= cby && my < cby + 26 {
                    for i in 0..4usize {
                        let ox = bx + 14 + i * 116;
                        if mx >= ox && mx < ox + 108 {
                            match i {
                                0 => self.serenity_extra.model_3d = (self.serenity_extra.model_3d + 1) % 3,
                                1 => self.serenity_extra.yaw_step -= 2,
                                2 => self.serenity_extra.yaw_step += 2,
                                _ => self.serenity_extra.pitch_step += 2,
                            }
                            self.redraw_all(sh);
                            break;
                        }
                    }
                }
            }
            ExtraTab::FontEditor => {
                let gx = bx + 20;
                let gy = by + 38;
                let cell = 28usize;
                if mx >= gx && mx < gx + 8 * cell && my >= gy && my < gy + 8 * cell {
                    let col = (mx - gx) / cell;
                    let row = (my - gy) / cell;
                    self.serenity_extra.glyph[row] ^= 1 << (7 - col);
                    self.redraw_all(sh);
                } else {
                    let px = gx + 8 * cell + 28;
                    if my >= gy + 132 && my < gy + 158 {
                        if mx >= px && mx < px + 92 {
                            for b in &mut self.serenity_extra.glyph {
                                *b = !*b;
                            }
                            self.redraw_all(sh);
                        } else if mx >= px + 104 && mx < px + 196 {
                            self.serenity_extra.glyph = [0; 8];
                            self.redraw_all(sh);
                        }
                    }
                }
            }
        }
        true
    }

    pub fn handle_extra_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        let Some(tab) = self.serenity_extra.tab else {
            return false;
        };
        match ev {
            KeyEvent::Escape => {
                self.serenity_extra.tab = None;
                self.serenity_extra.status.clear();
                self.redraw_all(sh);
            }
            KeyEvent::Tab => {
                let next = (tab.index() + 1) % ExtraTab::ALL.len();
                self.open_extra_tool(ExtraTab::ALL[next], sh);
            }
            KeyEvent::Up if tab == ExtraTab::Viewer3D => {
                self.serenity_extra.pitch_step += 2;
                self.redraw_all(sh);
            }
            KeyEvent::Down if tab == ExtraTab::Viewer3D => {
                self.serenity_extra.pitch_step -= 2;
                self.redraw_all(sh);
            }
            _ => {}
        }
        true
    }
}
