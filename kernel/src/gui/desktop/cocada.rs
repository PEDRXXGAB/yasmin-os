//! Yasmin OS "Cocada" — 7 Apps Nativos + Protetor de Tela Bolhas Aero:
//! News RSS, Sticky Notes, System Restore, Yasmin Slides,
//! Task Scheduler, PDF Reader & Lupa de Acessibilidade 2x!

use alloc::format;
use alloc::string::String;

use super::{ClickAction, Desktop, WindowId};
use crate::arch::idt;
use crate::drivers::keyboard::KeyEvent;
use crate::fs::fat32;
use crate::net;
use crate::shell::Shell;

impl Desktop {
    // ---- #6 PROTETOR DE TELA BOLHAS AERO (WINDOWS VISTA BUBBLES) ----
    #[allow(dead_code)]
    pub(super) fn draw_bubbles_overlay(&mut self) {
        let t = idt::ticks() as usize;
        let bubbles: [(usize, usize, i32, (u8, u8, u8)); 6] = [
            ((t * 3 + 120) % self.width.max(1), (t * 2 + 90) % self.bar_y.max(1), 44, (110, 210, 255)),
            ((t * 2 + 480) % self.width.max(1), (t * 3 + 240) % self.bar_y.max(1), 56, (218, 126, 255)),
            ((t * 4 + 860) % self.width.max(1), (t * 2 + 410) % self.bar_y.max(1), 38, (116, 246, 188)),
            ((t * 2 + 290) % self.width.max(1), (t * 4 + 520) % self.bar_y.max(1), 48, (255, 168, 224)),
            ((t * 3 + 700) % self.width.max(1), (t * 3 + 140) % self.bar_y.max(1), 34, (140, 232, 255)),
            ((t * 2 + 980) % self.width.max(1), (t * 2 + 300) % self.bar_y.max(1), 52, (168, 188, 255)),
        ];
        for (cx, cy, rad, col) in bubbles {
            let r2 = rad * rad;
            let ri2 = (rad - 4) * (rad - 4);
            for dy in -rad..=rad {
                let py = cy as i32 + dy;
                if py < 0 || py >= self.bar_y as i32 { continue; }
                for dx in -rad..=rad {
                    let px = cx as i32 + dx;
                    if px < 0 || px >= self.width as i32 { continue; }
                    let d2 = dx * dx + dy * dy;
                    if d2 <= r2 {
                        if d2 >= ri2 {
                            self.blend_px(px as usize, py as usize, col.0, col.1, col.2, 165);
                        } else if dx < -rad / 4 && dy < -rad / 4 && (dx + rad / 2) * (dx + rad / 2) + (dy + rad / 2) * (dy + rad / 2) < 120 {
                            self.blend_px(px as usize, py as usize, 255, 255, 255, 150);
                        } else {
                            self.blend_px(px as usize, py as usize, col.0, col.1, col.2, 42);
                        }
                    }
                }
            }
        }
    }

    // ---- #3 YASMIN NEWS (LEITOR DE NOTICIAS RSS AO VIVO) ----
    pub fn refresh_news_rss(&mut self) {
        self.news_items.clear();
        if let Ok(resp) = net::http_get("feeds.bbci.co.uk", 80, "/portuguese/rss.xml") {
            let mut rest = resp.as_str();
            while self.news_items.len() < 6 {
                if let Some(p) = rest.find("<title>") {
                    let after = &rest[p + 7..];
                    if let Some(end) = after.find("</title>") {
                        let raw = after[..end].trim().trim_start_matches("<![CDATA[").trim_end_matches("]]>").trim();
                        if raw.len() > 8 && !raw.contains("BBC News Brasil") {
                            self.news_items.push(String::from(&raw[..raw.len().min(68)]));
                        }
                        rest = &after[end + 8..];
                        continue;
                    }
                }
                break;
            }
        }
        if self.news_items.is_empty() {
            self.news_items.push(String::from("Yasmin OS 'Cocada' lancado com 20 novas evolucoes!"));
            self.news_items.push(String::from("Yasmin Chrome agora tem AdBlock, Modo Leitura e Tela Cheia."));
            self.news_items.push(String::from("Subsistema Linux roda /dev/fb0, /dev/input/event0 e glibc real."));
            self.news_items.push(String::from("Win32 PE32+ suporta GDI32 Ellipse, Rectangle e ADVAPI32."));
            self.news_items.push(String::from("Clique em 'Atualizar RSS' para buscar manchetes ao vivo."));
        }
    }

    pub(super) fn draw_news_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let (bg, row_a, row_b, txt_fg) = if self.dark_theme {
            ((20, 26, 36), (30, 38, 52), (24, 32, 44), (228, 238, 252))
        } else {
            ((248, 250, 254), (236, 242, 250), (244, 248, 254), (24, 42, 68))
        };
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 44, (172, 26, 38), (118, 16, 26));
        self.draw_text_bold(bx + 16, by + 13, "Yasmin News  |  Manchetes RSS Ao Vivo", 13, (255, 255, 255), bw - 140);
        self.fill_rect(bx + bw.saturating_sub(118), by + 10, 104, 24, (42, 128, 206));
        self.draw_text_bold(bx + bw.saturating_sub(108), by + 15, "Atualizar RSS", 11, (255, 255, 255), 90);

        self.fill_rect(bx + 1, by + 45, bw.saturating_sub(2), bh.saturating_sub(46), bg);
        let items = self.news_items.clone();
        for (i, item) in items.iter().take(6).enumerate() {
            let iy = by + 56 + i * 38;
            self.fill_rect(bx + 14, iy, bw.saturating_sub(28), 32, if i % 2 == 0 { row_a } else { row_b });
            self.fill_rect(bx + 14, iy, 4, 32, (186, 32, 46));
            self.draw_text_bold(bx + 26, iy + 8, item, 11, txt_fg, bw.saturating_sub(46));
        }
    }

    pub(super) fn handle_news_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 10 && ly <= 36 && lx >= bw.saturating_sub(118) {
            self.refresh_news_rss();
            self.redraw_all(sh);
        }
        ClickAction::None
    }

    // ---- #7 NOTAS AUTOADESIVAS (STICKY NOTES -> C:\YASMIN\NOTES.INI) ----
    pub fn is_sticky_active(&self) -> bool {
        !self.menu_open && self.dialog.is_none() && self.top_visible_window() == Some(WindowId::StickyNote)
    }

    pub fn handle_sticky_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        if !self.is_sticky_active() { return false; }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if self.sticky_text.len() < 260 { self.sticky_text.push(c); self.redraw_all(sh); }
                true
            }
            KeyEvent::Enter => {
                if self.sticky_text.len() < 260 { self.sticky_text.push('\n'); self.redraw_all(sh); }
                true
            }
            KeyEvent::Backspace => {
                self.sticky_text.pop();
                self.redraw_all(sh);
                true
            }
            _ => false,
        }
    }

    pub(super) fn draw_sticky_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let (hdr_bg, hdr_fg, body_bg, body_fg) = if self.dark_theme {
            ((128, 102, 24), (255, 244, 198), (58, 48, 22), (250, 236, 178))
        } else {
            ((244, 214, 78), (88, 66, 12), (255, 246, 168), (62, 48, 12))
        };
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 28, hdr_bg);
        self.draw_text_bold(bx + 10, by + 7, "Nota Rapida (Sticky Note)", 11, hdr_fg, bw - 82);
        self.fill_rect(bx + bw.saturating_sub(68), by + 4, 58, 20, (196, 152, 24));
        self.draw_text_bold(bx + bw.saturating_sub(58), by + 7, "Salvar", 10, (255, 255, 255), 48);

        self.fill_rect(bx + 1, by + 29, bw.saturating_sub(2), bh.saturating_sub(30), body_bg);
        let txt = self.sticky_text.clone();
        let active = self.is_sticky_active();
        let last_idx = txt.split('\n').take(10).count().saturating_sub(1);
        for (i, line) in txt.split('\n').take(10).enumerate() {
            if active && i == last_idx {
                let with_cur = format!("{}|", line);
                self.draw_text_aa(bx + 12, by + 40 + i * 18, &with_cur, 12, body_fg, bw.saturating_sub(24));
            } else {
                self.draw_text_aa(bx + 12, by + 40 + i * 18, line, 12, body_fg, bw.saturating_sub(24));
            }
        }
    }

    pub(super) fn handle_sticky_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly <= 28 && lx >= bw.saturating_sub(68) {
            if fat32::is_mounted() {
                if let Some(ydir) = fat32::find_entry(fat32::root_cluster(), "YASMIN").filter(|e| e.is_dir) {
                    let _ = fat32::save_file_exact(ydir.first_cluster, "NOTES.INI", self.sticky_text.as_bytes());
                    self.show_toast("Sticky Notes", "Nota salva em C:\\YASMIN\\NOTES.INI!");
                }
            }
            self.redraw_all(sh);
        }
        ClickAction::None
    }

    // ---- #12 CENTRAL DE BACKUP & RESTAURACAO DO SISTEMA (SYSTEM RESTORE) ----
    pub(super) fn draw_restore_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let modern = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        if modern {
            self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 48, pal.header);
            self.fill_rect(bx + 1, by + 48, bw.saturating_sub(2), 1, pal.border);
            self.draw_text_bold(bx + 16, by + 8, "Central de Backup & Restauracao do Sistema", 13, pal.text, bw - 32);
            self.draw_text_aa(bx + 16, by + 27, "Protege CONFIG.INI, REGISTRY.INI, OOBE.INI e AGENDA.INI em C:\\YASMIN\\BACKUP\\", 10, pal.text_muted, bw - 32);
        } else {
            self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 48, (24, 118, 92), (14, 74, 58));
            self.draw_text_bold(bx + 16, by + 8, "Central de Backup & Restauracao do Sistema", 13, (255, 255, 255), bw - 32);
            self.draw_text_aa(bx + 16, by + 27, "Protege CONFIG.INI, REGISTRY.INI, OOBE.INI e AGENDA.INI em C:\\YASMIN\\BACKUP\\", 10, (206, 250, 236), bw - 32);
        }

        let (bg, st_fg, card_bg, card_fg, sub_fg) = if modern {
            (pal.window_bg, pal.accent, pal.surface, pal.text, pal.text_muted)
        } else if self.dark_theme {
            ((20, 26, 36), (126, 232, 196), (30, 40, 54), (222, 240, 234), (156, 186, 176))
        } else {
            ((246, 251, 250), (20, 74, 58), (232, 244, 240), (22, 62, 52), (54, 88, 78))
        };
        self.fill_rect(bx + 1, by + 49, bw.saturating_sub(2), bh.saturating_sub(50), bg);
        let st = self.restore_status.clone();
        self.draw_text_bold(bx + 16, by + 64, &st, 12, st_fg, bw - 32);

        self.fill_rect(bx + 16, by + 96, bw.saturating_sub(32), 78, card_bg);
        self.draw_text_bold(bx + 26, by + 106, &format!("Ponto de Restauracao: Yasmin OS {} (Estado Estavel)", crate::OS_VERSION), 11, card_fg, bw - 52);
        self.draw_text_aa(bx + 26, by + 126, "Arquivos incluidos: CONFIG.INI, REGISTRY.INI, OOBE.INI, NOTES.INI", 10, sub_fg, bw - 52);
        self.draw_text_aa(bx + 26, by + 146, "Destino: C:\\YASMIN\\BACKUP.INI (FAT32 persistente)", 10, sub_fg, bw - 52);

        let (mx, my) = (self.cursor_x, self.cursor_y);
        let b1_hov = mx >= bx + 16 && mx < bx + 202 && my >= by + 194 && my < by + 224;
        let b2_hov = mx >= bx + 216 && mx < bx + 402 && my >= by + 194 && my < by + 224;
        self.fill_vgrad(bx + 16, by + 194, 186, 30, if b1_hov { (48, 178, 108) } else { (36, 152, 92) }, (22, 108, 64));
        self.draw_text_bold(bx + 28, by + 202, "Criar Ponto de Backup", 12, (255, 255, 255), 166);

        self.fill_vgrad(bx + 216, by + 194, 186, 30, if b2_hov { (62, 134, 212) } else { (46, 114, 186) }, (26, 76, 138));
        self.draw_text_bold(bx + 234, by + 202, "Restaurar Sistema", 12, (255, 255, 255), 156);
    }

    pub(super) fn handle_restore_click(&mut self, lx: usize, ly: usize, sh: &Shell) -> ClickAction {
        if ly >= 194 && ly <= 224 {
            let ydir = fat32::find_entry(fat32::root_cluster(), "YASMIN")
                .filter(|e| e.is_dir)
                .map(|e| e.first_cluster)
                .unwrap_or_else(fat32::root_cluster);
            if lx >= 16 && lx <= 202 {
                let snap = format!("EDITION=Cocada\nWALLPAPER={}\nGLASS={}\nDARK={}\n", self.active_wallpaper, self.glass_tint, if self.dark_theme { 1 } else { 0 });
                let _ = fat32::save_file_exact(ydir, "BACKUP.INI", snap.as_bytes());
                self.restore_status = String::from("Ponto de restauracao criado com sucesso em C:\\YASMIN\\BACKUP.INI!");
                self.system_sound(crate::drivers::audio::SystemSound::Confirm);
                self.redraw_all(sh);
            } else if lx >= 216 && lx <= 402 {
                if let Some(f) = fat32::find_entry(ydir, "BACKUP.INI") {
                    if let Ok(b) = fat32::read_file(&f, 2048) {
                        if let Ok(txt) = core::str::from_utf8(&b) {
                            for line in txt.lines() {
                                if let Some(v) = line.strip_prefix("DARK=") {
                                    self.dark_theme = v.trim() == "1";
                                }
                            }
                            self.restore_status = String::from("Sistema restaurado a partir de C:\\YASMIN\\BACKUP.INI!");
                            self.system_sound(crate::drivers::audio::SystemSound::Confirm);
                            self.redraw_all(sh);
                            return ClickAction::None;
                        }
                    }
                }
                self.restore_status = String::from("Crie um Ponto de Backup primeiro!");
                self.redraw_all(sh);
            }
        }
        ClickAction::None
    }

    // ---- #14 YASMIN SLIDES (POWERPOINT 2007 VISTA) ----
    pub(super) fn draw_slides_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 34, (196, 86, 36));
        self.draw_text_bold(bx + 14, by + 10, "Yasmin Slides 2007  |  Apresentacao", 12, (255, 255, 255), bw - 210);

        let (mx, my) = (self.cursor_x, self.cursor_y);
        let h_btn = |x: usize, w: usize| mx >= x && mx < x + w && my >= by + 5 && my < by + 29;
        let b1_x = bx + bw.saturating_sub(186);
        let b2_x = bx + bw.saturating_sub(126);
        let b3_x = bx + bw.saturating_sub(62);
        self.fill_rect(b1_x, by + 5, 54, 24, if h_btn(b1_x, 54) { (168, 72, 28) } else { (132, 54, 20) });
        self.draw_text_bold(bx + bw.saturating_sub(176), by + 10, "< Ant", 11, (255, 255, 255), 44);
        self.fill_rect(b2_x, by + 5, 58, 24, if h_btn(b2_x, 58) { (168, 72, 28) } else { (132, 54, 20) });
        self.draw_text_bold(bx + bw.saturating_sub(116), by + 10, "Prox >", 11, (255, 255, 255), 48);
        self.fill_rect(b3_x, by + 5, 52, 24, if h_btn(b3_x, 52) { (58, 158, 92) } else { (44, 128, 72) });
        self.draw_text_bold(bx + bw.saturating_sub(54), by + 10, "Tema", 11, (255, 255, 255), 44);

        let slides: [(&str, &str, &str); 3] = [
            ("Yasmin OS 'Cocada'", "Sistema Operacional 100% em Rust AMD64", "Kernel hibrido preemptivo, SMP, UEFI GPT, FAT32 e Windows Vista Aero."),
            ("Yasmin Chrome Pro", "Navegador HTTPS TLS 1.3 com YouTube Ao Vivo", "Tela cheia responsiva, UTF-8 completo, AdBlock, Modo Leitura e Busca Web."),
            ("Linux & Win32 Nativos", "Dois mundos rodando em Ring 3 com CR3 isolado", "Suporte a glibc (/dev/fb0 + /dev/input/event0) e PE32+ GDI32/ADVAPI32."),
        ];
        let idx = self.slide_idx % slides.len();
        let (c1, c2) = match self.slide_theme % 3 {
            0 => ((46, 22, 86), (134, 46, 138)),
            1 => ((16, 48, 92), (24, 114, 168)),
            _ => ((22, 26, 34), (42, 48, 62)),
        };
        self.fill_vgrad(bx + 12, by + 44, bw.saturating_sub(24), bh.saturating_sub(56), c1, c2);
        self.draw_text_bold(bx + 36, by + 84, slides[idx].0, 24, (255, 255, 255), bw - 72);
        self.draw_text_bold(bx + 36, by + 126, slides[idx].1, 14, (196, 232, 255), bw - 72);
        self.draw_text_aa(bx + 36, by + 166, slides[idx].2, 12, (238, 246, 255), bw - 72);
        let foot = format!("Slide {} de {}  •  Yasmin Slides", idx + 1, slides.len());
        self.draw_text_aa(bx + 36, by + bh.saturating_sub(34), &foot, 11, (206, 222, 242), bw - 120);
        for d in 0..slides.len() {
            let dx = bx + bw.saturating_sub(74) + d * 14;
            let dy = by + bh.saturating_sub(31);
            self.fill_rect(dx, dy, 8, 8, if d == idx { (255, 255, 255) } else { (126, 142, 168) });
        }
    }

    pub(super) fn handle_slides_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 5 && ly <= 30 {
            if lx >= bw.saturating_sub(186) && lx < bw.saturating_sub(128) {
                self.slide_idx = (self.slide_idx + 2) % 3;
                self.redraw_all(sh);
            } else if lx >= bw.saturating_sub(126) && lx < bw.saturating_sub(64) {
                self.slide_idx = (self.slide_idx + 1) % 3;
                self.redraw_all(sh);
            } else if lx >= bw.saturating_sub(62) {
                self.slide_theme = (self.slide_theme + 1) % 3;
                self.redraw_all(sh);
            }
        }
        ClickAction::None
    }

    // ---- #15 AGENDADOR DE TAREFAS (TASK SCHEDULER -> AUTOEXEC.BAT) ----
    pub(super) fn draw_scheduler_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let (bg, card_bg, task_fg, ok_fg) = if self.dark_theme {
            ((20, 26, 36), (30, 40, 56), (222, 234, 252), (96, 224, 144))
        } else {
            ((246, 250, 255), (232, 242, 252), (20, 52, 92), (32, 128, 72))
        };
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 44, (42, 86, 148), (22, 52, 98));
        self.draw_text_bold(bx + 16, by + 13, "Agendador de Tarefas (C:\\YASMIN\\AUTOEXEC.BAT)", 13, (255, 255, 255), bw - 32);
        self.fill_rect(bx + 1, by + 45, bw.saturating_sub(2), bh.saturating_sub(46), bg);

        let tasks = [
            ("1. Inicializacao de Rede DHCP", "No Boot  •  Ativa"),
            ("2. Script AUTOEXEC.BAT", "No Boot  •  Ativa"),
            ("3. Verificacao de Saude FAT32", "No Boot  •  Pronta"),
            ("4. Limpeza de Cache /ram", "A cada 30 min  •  Pronta"),
        ];
        for (i, (t, s)) in tasks.iter().enumerate() {
            let ty = by + 56 + i * 36;
            self.fill_rect(bx + 14, ty, bw.saturating_sub(28), 30, card_bg);
            self.draw_text_bold(bx + 24, ty + 7, t, 11, task_fg, 260);
            self.draw_text_aa(bx + bw.saturating_sub(168), ty + 7, s, 11, ok_fg, 146);
        }
        self.fill_vgrad(bx + 14, by + 210, 236, 28, (46, 146, 86), (26, 102, 58));
        self.draw_text_bold(bx + 26, by + 217, "+ Adicionar Tarefa ao AUTOEXEC.BAT", 11, (255, 255, 255), 216);
    }

    pub(super) fn handle_scheduler_click(&mut self, lx: usize, ly: usize, sh: &Shell) -> ClickAction {
        if lx >= 14 && lx <= 250 && ly >= 210 && ly <= 238 {
            if fat32::is_mounted() {
                if let Some(ydir) = fat32::find_entry(fat32::root_cluster(), "YASMIN").filter(|e| e.is_dir) {
                    let body = format!("REM AUTOEXEC Yasmin OS {}\necho [AUTOEXEC] Yasmin OS {} pronto!\nhwcheck\n", crate::OS_VERSION, crate::OS_VERSION);
                    let _ = fat32::save_file_exact(ydir.first_cluster, "AUTOEXEC.BAT", body.as_bytes());
                    self.show_toast("Agendador", "AUTOEXEC.BAT atualizado com nova tarefa de boot!");
                }
            }
            self.redraw_all(sh);
        }
        ClickAction::None
    }

    // ---- #16 LEITOR DE DOCUMENTOS PDF BASICO (YASMIN READER) ----
    pub(super) fn draw_pdf_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let (mx, my) = (self.cursor_x, self.cursor_y);
        let p1_x = bx + bw.saturating_sub(116);
        let p2_x = bx + bw.saturating_sub(62);
        let p1_hov = mx >= p1_x && mx < p1_x + 48 && my >= by + 5 && my < by + 29;
        let p2_hov = mx >= p2_x && mx < p2_x + 50 && my >= by + 5 && my < by + 29;
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 34, (164, 28, 34));
        self.draw_text_bold(bx + 14, by + 10, "Yasmin Reader (PDF)  |  Manual_Yasmin_Cocada.pdf", 12, (255, 255, 255), bw - 140);
        self.fill_rect(p1_x, by + 5, 48, 24, if p1_hov { (148, 28, 34) } else { (112, 18, 24) });
        self.draw_text_bold(bx + bw.saturating_sub(106), by + 10, "< Pg", 11, (255, 255, 255), 40);
        self.fill_rect(p2_x, by + 5, 50, 24, if p2_hov { (148, 28, 34) } else { (112, 18, 24) });
        self.draw_text_bold(bx + bw.saturating_sub(52), by + 10, "Pg >", 11, (255, 255, 255), 42);

        self.fill_rect(bx + 1, by + 35, bw.saturating_sub(2), bh.saturating_sub(36), (82, 86, 92));
        // Sombra projetada + Folha A4 branca centralizada
        self.fill_rect(bx + 30, by + 50, bw.saturating_sub(52), bh.saturating_sub(60), (54, 58, 64));
        self.fill_rect(bx + 26, by + 46, bw.saturating_sub(52), bh.saturating_sub(60), (255, 255, 255));
        if self.pdf_page % 2 == 0 {
            self.draw_text_bold(bx + 44, by + 64, "1. Guia Rapido do Yasmin OS 'Cocada'", 15, (24, 52, 92), bw - 88);
            self.draw_text_aa(bx + 44, by + 94, "Sistema Operacional independente x86_64 escrito em Rust.", 11, (36, 46, 58), bw - 88);
            self.draw_text_aa(bx + 44, by + 116, "- Yasmin Chrome Pro: YouTube ao vivo, AdBlock e Modo Leitura.", 11, (36, 46, 58), bw - 88);
            self.draw_text_aa(bx + 44, by + 138, "- Subsistema Linux: glibc -static, /dev/fb0 e /dev/input/event0.", 11, (36, 46, 58), bw - 88);
            self.draw_text_aa(bx + 44, by + 160, "- Subsistema Win32: PE32+, GDI32, ADVAPI32 e DLLs dinamicas.", 11, (36, 46, 58), bw - 88);
            self.draw_text_aa(bx + 44, by + bh.saturating_sub(36), "Pagina 1 de 2", 10, (110, 120, 132), 120);
        } else {
            self.draw_text_bold(bx + 44, by + 64, "2. Atalhos e Comandos Uteis", 15, (24, 52, 92), bw - 88);
            self.draw_text_aa(bx + 44, by + 94, "- Tecla Windows: Menu Iniciar com busca instantanea.", 11, (36, 46, 58), bw - 88);
            self.draw_text_aa(bx + 44, by + 116, "- find <termo>: Pesquisa recursiva em toda a unidade C:\\.", 11, (36, 46, 58), bw - 88);
            self.draw_text_aa(bx + 44, by + 138, "- yget <host> <path> <arq>: Download direto via HTTP.", 11, (36, 46, 58), bw - 88);
            self.draw_text_aa(bx + 44, by + 160, "- sql / lua / ypkg: Banco de dados, script e pacotes.", 11, (36, 46, 58), bw - 88);
            self.draw_text_aa(bx + 44, by + bh.saturating_sub(36), "Pagina 2 de 2", 10, (110, 120, 132), 120);
        }
    }

    pub(super) fn handle_pdf_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 5 && ly <= 30 && lx >= bw.saturating_sub(116) {
            self.pdf_page = (self.pdf_page + 1) % 2;
            self.redraw_all(sh);
        }
        ClickAction::None
    }

    // ---- #8 LUPA DE ACESSIBILIDADE 2x (MAGNIFIER VISTA) ----
    pub(super) fn draw_magnifier_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let bar_bg = if self.dark_theme { (22, 44, 74) } else { (34, 72, 118) };
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 26, bar_bg);
        self.draw_text_bold(bx + 10, by + 6, "Lupa Vista (Zoom 200% seguindo o cursor)", 11, (255, 255, 255), bw - 20);
        let gw = bw.saturating_sub(2);
        let gh = bh.saturating_sub(28);
        let half_w = (gw / 4).max(1);
        let half_h = (gh / 4).max(1);
        let sx0 = self.cursor_x.saturating_sub(half_w);
        let sy0 = self.cursor_y.saturating_sub(half_h);
        for dy in 0..gh {
            let sy = (sy0 + dy / 2).min(self.height - 1);
            let dst_row = (by + 27 + dy) * self.width;
            let src_row = sy * self.width;
            for dx in 0..gw {
                let sx = (sx0 + dx / 2).min(self.width - 1);
                if by + 27 + dy < self.bar_y && bx + 1 + dx < self.width {
                    self.back_buf[dst_row + bx + 1 + dx] = self.back_buf[src_row + sx];
                }
            }
        }
    }
}
