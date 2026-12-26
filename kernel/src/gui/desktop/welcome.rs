use super::{ClickAction, Desktop, WindowId, WindowRect};
use crate::{
    arch::smp,
    drivers::pci,
    gui::{gfx, qoi},
    memory::pmm,
    shell::Shell,
};
use alloc::format;

pub(super) struct Welcome {
    pub startup: bool,
    details: bool,
    collapsed: [bool; 2],
}
impl Default for Welcome {
    fn default() -> Self {
        Self {
            startup: true,
            details: false,
            collapsed: [false; 2],
        }
    }
}

const ITEMS: [(&str, &str); 12] = [
    ("Detalhes do computador", "details"),
    ("Explorar arquivos", "files"),
    ("Painel de Controle", "@CONTROLPANEL"),
    ("Navegar na Internet", "@INTERNET"),
    ("Índice de experiência", "@WEI"),
    ("Personalizar o Yasmin OS", "@PERSONALIZE"),
    ("Yasmin Update", "@UPDATER"),
    ("Gerenciar discos", "@DISKMGR"),
    ("Gerenciador de Tarefas", "@TASKMGR"),
    ("Loja de aplicativos", "@STORE"),
    ("Yasmin Mail", "@MAIL"),
    ("Yasmin Vault", "@VAULT"),
];

struct Layout {
    x: usize,
    y: usize,
    w: usize,
    banner: usize,
    footer: usize,
    cols: usize,
    row: usize,
    section: [usize; 2],
}
impl Layout {
    fn new(x: usize, y: usize, w: usize, h: usize, collapsed: [bool; 2]) -> Option<Self> {
        if w < 308 || h < 320 {
            return None;
        }
        let cols = if w >= 626 { 3 } else { 2 };
        let banner = (h * 37 / 100).clamp(136, 198);
        let footer = y + h - 26;
        let row = (h - banner - 26 - 84) / (12 / cols);
        let first = y + banner;
        let second = first
            + 22
            + if collapsed[0] {
                0
            } else {
                row * (6 / cols) + 20
            };
        Some(Self {
            x,
            y,
            w,
            banner,
            footer,
            cols,
            row,
            section: [first, second],
        })
    }
    fn cell(&self, i: usize) -> WindowRect {
        let cw = (self.w - 20) / self.cols;
        WindowRect {
            x: self.x + 10 + i % self.cols * cw,
            y: self.section[i / 6] + 22 + (i % 6) / self.cols * self.row,
            w: cw,
            h: self.row,
        }
    }
    fn link_y(&self, s: usize) -> usize {
        self.section[s] + 22 + (6 / self.cols) * self.row
    }
    fn more(&self) -> WindowRect {
        WindowRect {
            x: self.x + self.w - 166,
            y: self.y + 44,
            w: 160,
            h: 26,
        }
    }
}

impl Desktop {
    fn welcome_computer(&mut self, x: usize, y: usize, size: usize) {
        // Draw in a 116-unit square so the large monitor stays sharp.
        for dy in 0..size {
            let v = dy * 116 / size;
            for dx in 0..size {
                let u = dx * 116 / size;
                let silver =
                    |t: usize| gfx::lerp_rgb((255, 255, 248), (89, 102, 121), t.min(255) as u32);
                let mut color = None;
                if (4..40).contains(&u) && v >= 37 - u / 3 && v < 95 - u / 2 {
                    color = Some(if u == 4 || u == 12 || v == 37 - u / 3 {
                        silver(220)
                    } else if u < 12 {
                        silver(26)
                    } else {
                        silver(195 - u * 3)
                    });
                    if u == 8 && (43..49).contains(&v) {
                        color = Some((16, 121, 185));
                    }
                }
                if (59..77).contains(&u) && (71..99).contains(&v) {
                    color = Some(silver(250 - (v - 71) * 6));
                }
                let d = (u.abs_diff(68) * u.abs_diff(68)) + 9 * v.abs_diff(98) * v.abs_diff(98);
                if d < 760 {
                    color = Some(if d > 640 {
                        silver(190)
                    } else {
                        silver(u.abs_diff(58) * 5 + 16)
                    });
                }
                let sx = u + v / 8;
                let sy = v.saturating_sub(u / 10);
                if (39..115).contains(&sx) && (11..78).contains(&sy) {
                    let edge = (sx - 39).min(114 - sx).min(sy - 11).min(77 - sy);
                    color = Some(if edge == 0 {
                        silver(200)
                    } else if edge < 5 {
                        silver(edge * 26)
                    } else if sy > 68 {
                        silver(88)
                    } else {
                        let blue =
                            gfx::lerp_rgb((33, 68, 176), (6, 13, 85), ((sy - 16) * 4) as u32);
                        if sx + sy / 2 > 104 {
                            gfx::lerp_rgb(blue, (246, 254, 255), ((sx + sy / 2 - 104) * 5) as u32)
                        } else {
                            blue
                        }
                    });
                }
                if let Some((r, g, b)) = color {
                    self.put_px(x + dx, y + dy, r, g, b);
                }
            }
        }
    }

    fn welcome_symbol(&mut self, i: usize, x: usize, y: usize) {
        match i {
            4 => {
                self.fill_rect(x + 2, y + 6, 36, 28, (49, 90, 133));
                self.fill_vgrad(x + 3, y + 7, 34, 26, (114, 202, 255), (4, 56, 133));
                for j in 0..4 {
                    self.fill_vgrad(
                        x + 7 + j * 7,
                        y + 23 - j * 4,
                        5,
                        6 + j * 4,
                        (249, 255, 250),
                        (122, 215, 253),
                    );
                }
            }
            10 => {
                self.fill_rect(x + 1, y + 8, 38, 26, (57, 103, 145));
                self.fill_vgrad(x + 2, y + 9, 36, 24, (255, 255, 252), (175, 217, 251));
                for j in 0usize..36 {
                    self.fill_rect(
                        x + 2 + j,
                        y + 23 - j.abs_diff(18) * 3 / 4,
                        1,
                        2,
                        (81, 137, 178),
                    );
                }
            }
            _ => {
                for j in 0usize..22 {
                    let t = j.abs_diff(11);
                    let top = y + 2 + t * t / 14;
                    self.fill_rect(
                        x + 9 + j,
                        top,
                        1,
                        if t >= 8 { 16 } else { 4 },
                        (105, 113, 120),
                    );
                    self.fill_rect(x + 9 + j, top + 1, 1, 2, (223, 234, 248));
                }
                self.fill_rect(x + 6, y + 16, 28, 22, (139, 92, 14));
                self.fill_vgrad(x + 7, y + 17, 26, 20, (255, 248, 155), (217, 137, 16));
                self.fill_rect(x + 18, y + 23, 5, 5, (77, 50, 15));
                self.fill_rect(x + 19, y + 26, 3, 6, (77, 50, 15));
            }
        }
    }
    fn welcome_banner(&mut self, l: &Layout) {
        let (x, y, w, h) = (l.x, l.y, l.w, l.banner);
        let white = (255, 255, 255);
        let strip = if h >= 165 { 38 } else { 29 };
        if self.is_hyper() || self.is_aurora() {
            let pal = self.ui_palette();
            self.fill_rect(x + 1, y + 1, w - 2, h - 1, pal.surface);
            self.fill_rect_alpha(x + 1, y + 1, w - 2, h - 1, pal.accent, 22);
            self.fill_rect(x + 1, y + 1, w - 2, strip, pal.header);
            self.fill_rect(x + 1, y + strip, w - 2, 1, pal.border);
            self.fill_rect(x + 1, y + h - 2, w - 2, 2, pal.accent);
        } else {
            for dx in 1..w - 1 {
                let u = dx * 256 / w;
                let glow = u.saturating_sub(126);
                for dy in 1..h {
                    let v = dy * 256 / h;
                    let light = glow * glow / 134 * (260 - v.abs_diff(110)) / 260;
                    let shine = if dx + dy / 5 < w / 4 { 7 } else { 0 };
                    let a = light + shine;
                    let c = (
                        (50 + a) as u8,
                        (108 + a + u / 12) as u8,
                        (119 + a / 3 - u / 12) as u8,
                    );
                    self.put_px(x + dx, y + dy, c.0, c.1, c.2);
                }
            }
            for n in 0..8 {
                for i in 0..w / 2 {
                    let t = i * 256 / (w / 2);
                    let dy = (t * t * (h / 2) / 65536) + t * n / 70;
                    if dy < h - strip - 8 {
                        self.blend_px(x + w / 2 + i, y + h - 8 - dy, 218, 255, 165, 36);
                    }
                }
            }
            self.fill_rect_alpha(x + 1, y + 1, w - 2, strip, (4, 47, 77), 110);
            self.fill_rect_alpha(x + 1, y + strip, w - 2, 1, white, 65);
        }
        let avatar = strip - 8;
        if !(self.is_hyper() || self.is_aurora()) {
            self.fill_rect(x + 6, y + 5, avatar, avatar, (183, 215, 217));
            self.fill_rect(x + 7, y + 6, avatar - 2, avatar - 2, (18, 49, 79));
        }
        qoi::blit_fit(
            self.back_buf,
            self.width,
            self.height,
            &self.theme.logo_orb,
            x + 7,
            y + 6,
            avatar - 2,
            avatar - 2,
        );
        let name_col = if self.is_hyper() || self.is_aurora() {
            self.ui_palette().text
        } else {
            white
        };
        self.draw_text_shadow(
            x + strip + 6,
            y + (strip - 17) / 2,
            &self.user_name.clone(),
            16,
            name_col,
            w - strip - 15,
        );
        if w > 580 && h >= 175 && !(self.is_hyper() || self.is_aurora()) {
            let tw = self.font.measure_width("welcome", 62);
            self.draw_text_alpha(
                x + w - tw - 9,
                y + h - 68,
                "welcome",
                62,
                (235, 255, 242),
                66,
                tw + 4,
            );
        }
        let size = if w >= 620 { 116.min(h - strip - 8) } else { 64 };
        if w >= 475 {
            self.welcome_computer(x + 17, y + strip + (h - strip - size) / 2, size);
        }
        let tx = if w >= 475 { x + size + 35 } else { x + 10 };
        let top = y + strip + if h >= 175 { 17 } else { 6 };
        let step = if h >= 175 { 18 } else { 16 };
        let ram = pmm::current_stats()
            .map(|m| format!("{} MB de RAM utilizável", m.total_usable_bytes >> 20))
            .unwrap_or_else(|| "RAM não detectada".into());
        let video = pci::devices_snapshot()
            .into_iter()
            .find(|d| d.class_code == 3)
            .map(|d| format!("{} {}", d.vendor_name(), d.class_name()))
            .unwrap_or_else(|| "Vídeo".into());
        let lines = if self.welcome.details {
            [
                format!("Processadores lógicos ativos — {}", smp::online_cpus()),
                self.cpu_brand.clone(),
                ram,
                format!("Vídeo — {} × {} pixels", self.width, self.height),
                "Arquitetura x86-64 • 64 bits".into(),
            ]
        } else {
            [
                format!("Yasmin OS {}", crate::OS_VERSION),
                self.cpu_brand.clone(),
                ram,
                format!("{} • {} × {}", video, self.width, self.height),
                format!("Nome do computador — {}", crate::host_name()),
            ]
        };
        for (i, line) in lines.iter().enumerate() {
            let width = if i == 0 {
                l.more().x.saturating_sub(tx)
            } else {
                x + w - tx - 8
            };
            self.draw_text_shadow(tx, top + i * step, line, 13, white, width);
        }
        let m = l.more();
        for i in 0..6 {
            self.fill_rect(m.x + 9 + i, m.y + 7 + i, 2, 2, white);
            self.fill_rect(m.x + 9 + i, m.y + 17 - i, 2, 2, white);
        }
        self.draw_text_shadow(
            m.x + 22,
            m.y + 5,
            if self.welcome.details {
                "Voltar ao resumo"
            } else {
                "Mostrar mais detalhes"
            },
            14,
            white,
            138,
        );
    }
    pub(super) fn draw_welcome_center_content(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let Some(l) = Layout::new(x, y, w, h, self.welcome.collapsed) else {
            return;
        };
        self.welcome_banner(&l);
        let ink = if self.dark_theme {
            (239, 244, 250)
        } else {
            (18, 25, 32)
        };
        let blue = if self.dark_theme {
            (136, 202, 255)
        } else {
            (21, 73, 140)
        };
        let titles = [
            "1. Começar a usar o Yasmin OS (6)",
            "2. Recursos do Yasmin OS (6)",
        ];
        for (s, title) in titles.iter().enumerate() {
            let sy = l.section[s];
            self.draw_text_aa(x + 11, sy + 4, title, 12, blue, w - 32);
            let start = self.font.measure_width(title, 12) + 19;
            self.fill_rect(
                x + start,
                sy + 11,
                w.saturating_sub(start + 31),
                1,
                (180, 198, 212),
            );
            for j in 0usize..9 {
                let dy = j.abs_diff(4);
                self.fill_rect(
                    x + w - 21 + j,
                    sy + 8
                        + if self.welcome.collapsed[s] {
                            4 - dy
                        } else {
                            dy
                        },
                    1,
                    2,
                    blue,
                );
            }
            if self.welcome.collapsed[s] {
                continue;
            }
            for i in s * 6..s * 6 + 6 {
                let r = l.cell(i);
                if r.contains(self.cursor_x, self.cursor_y) {
                    let hov_c = if self.dark_theme { (58, 96, 142) } else { (214, 234, 252) };
                    self.fill_rect_alpha(r.x, r.y, r.w, r.h, hov_c, 120);
                }
                let size = r.h.saturating_sub(4).min(46);
                if size >= 40 && matches!(i, 4 | 10 | 11) {
                    self.welcome_symbol(i, r.x + (size - 40) / 2, r.y + (r.h - 40) / 2);
                } else {
                    let icon = match i {
                        0 => &self.theme.computer,
                        1 => &self.theme.folder,
                        2 => &self.theme.control,
                        3 => &self.theme.browser,
                        4 => &self.theme.computer,
                        5 => &self.theme.winapp,
                        6 => &self.theme.logo_orb,
                        7 => &self.theme.drive,
                        8 => &self.theme.console,
                        9 => &self.theme.logo_orb,
                        10 => &self.theme.notepad,
                        _ => &self.theme.file,
                    };

                    qoi::blit_fit(
                        self.back_buf,
                        self.width,
                        self.height,
                        icon,
                        r.x,
                        r.y + (r.h - size) / 2,
                        size,
                        size,
                    );
                }
                let label = ITEMS[i].0;
                let available = r.w - size - 9;
                let px = if self.font.measure_width(label, 12) > available {
                    11
                } else {
                    12
                };
                self.draw_text_aa(
                    r.x + size + 6,
                    r.y + r.h.saturating_sub(14) / 2,
                    label,
                    px,
                    ink,
                    available,
                );
            }
            let link = if s == 0 {
                "Abrir o Painel de Controle"
            } else {
                "Ver todos os programas"
            };
            let ty = l.link_y(s);
            self.draw_text_aa(x + 13, ty + 2, link, 12, blue, w - 22);
            let tw = self.font.measure_width(link, 12);
            self.fill_rect(x + 13, ty + 16, tw, 1, blue);
        }
        let fy = l.footer;
        self.fill_rect(x + 1, fy, w - 2, 1, (211, 222, 231));
        self.fill_rect(x + 8, fy + 7, 13, 13, (103, 130, 151));
        self.fill_vgrad(x + 9, fy + 8, 11, 11, (222, 235, 245), (255, 255, 255));
        if self.welcome.startup {
            for j in 0usize..9 {
                self.fill_rect(x + 10 + j, fy + 15 - j.abs_diff(3), 1, 2, (31, 88, 138));
            }
        }
        self.draw_text_aa(
            x + 26,
            fy + 6,
            "Abrir a Central de Boas-Vindas ao iniciar o Yasmin OS",
            12,
            ink,
            w - 32,
        );
    }

    pub(super) fn welcome_click(
        &mut self,
        mx: usize,
        my: usize,
        r: WindowRect,
        sh: &Shell,
    ) -> ClickAction {
        let top = self.window_top_chrome_h(WindowId::SysMonitor);
        let Some(l) = Layout::new(
            r.x + 8,
            r.y + top,
            r.w - 16,
            r.h - top - 8,
            self.welcome.collapsed,
        ) else {
            return ClickAction::None;
        };
        if my < l.y {
            if my >= r.y + 30 && mx < r.x + r.w - 178 {
                self.open_or_focus(WindowId::ControlPanel, sh);
            }
            return ClickAction::None;
        }
        if my >= l.footer && mx < l.x + 332 {
            self.welcome.startup = !self.welcome.startup;
            self.set_welcome_startup();
            self.save_theme_to_disk();
        } else if l.more().contains(mx, my) {
            self.welcome.details = !self.welcome.details;
        } else {
            for s in 0..2 {
                if (l.section[s]..l.section[s] + 22).contains(&my) {
                    self.welcome.collapsed[s] = !self.welcome.collapsed[s];
                    break;
                }
                if self.welcome.collapsed[s] {
                    continue;
                }
                if (l.link_y(s)..l.link_y(s) + 20).contains(&my) && mx < l.x + 163 {
                    if s == 0 {
                        return self.launch_search_target("@CONTROLPANEL", sh);
                    }
                    self.open_start();
                    self.all_programs_open = true;
                    self.refresh_start_rows();
                    self.menu_hover = None;
                    break;
                }
                for i in s * 6..s * 6 + 6 {
                    if l.cell(i).contains(mx, my) {
                        match ITEMS[i].1 {
                            "details" => self.welcome.details = !self.welcome.details,
                            "files" => {
                                self.explorer.refresh();
                                self.open_or_focus(WindowId::Explorer, sh);
                                return ClickAction::None;
                            }
                            target => return self.launch_search_target(target, sh),
                        }
                    }
                }
            }
        }
        self.redraw_all(sh);
        ClickAction::None
    }
}
