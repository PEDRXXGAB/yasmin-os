//! Yasmin OS v7.0 — Yasmin Code (IDE com Syntax Highlighting + Executar),
//! Relogio/Cronometro/Alarme Aero, Ferramenta de Captura (.BMP) & Clima!

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{ClickAction, Desktop, WindowId};
use crate::arch::idt;
use crate::drivers::{keyboard::KeyEvent, rtc};
use crate::fs::fat32;
use crate::gui::clipboard;
use crate::shell::Shell;

impl Desktop {
    pub fn show_history(&mut self, sh: &Shell) {
        use super::overlay::{ContextAction, ContextItem};
        let items: Vec<_> = clipboard::history()
            .iter()
            .enumerate()
            .map(|(i, text)| ContextItem {
                label: text
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .take(32)
                    .collect(),
                action: ContextAction::PasteHistory(i),
            })
            .collect();
        if items.is_empty() {
            self.show_toast("Clipboard", "Historico vazio");
            self.redraw_all(sh);
        } else {
            self.open_context_menu(self.width / 2, self.height / 3, items, sh);
        }
    }
    fn draft_dir(&self) -> Result<u32, &'static str> {
        let user: String = self.user_name.chars().take(8).collect();
        fat32::directory(&format!("C:/USERS/{}", user))
    }
    pub(super) fn has_draft(&self) -> bool {
        self.draft_dir()
            .ok()
            .and_then(|dir| fat32::find_entry(dir, "CODE.DRF"))
            .is_some()
    }
    pub fn flush_draft(&mut self) {
        if !self.draft_dirty {
            return;
        }
        let data = format!("{}\n{}", self.code_filename, self.code_text);
        if self
            .draft_dir()
            .and_then(|dir| fat32::save_file_exact(dir, "CODE.DRF", data.as_bytes()))
            .is_ok()
        {
            self.draft_dirty = false;
        }
    }
    pub(super) fn clear_draft(&mut self) {
        if let Ok(dir) = self.draft_dir() {
            let _ = fat32::remove(dir, "CODE.DRF", false);
        }
        self.draft_dirty = false;
    }
    pub(super) fn offer_draft(&mut self, sh: &Shell) -> bool {
        use super::overlay::{ContextAction, ContextItem};
        if !self.has_draft() {
            return false;
        }
        self.open_context_menu(
            self.width / 2,
            self.height / 3,
            alloc::vec![
                ContextItem {
                    label: "Recuperar rascunho".into(),
                    action: ContextAction::RecoverDraft
                },
                ContextItem {
                    label: "Descartar rascunho".into(),
                    action: ContextAction::DiscardDraft
                },
            ],
            sh,
        );
        true
    }
    pub(super) fn recover_code(&mut self, sh: &Shell) {
        if let Ok(dir) = self.draft_dir() {
            if let Some(entry) = fat32::find_entry(dir, "CODE.DRF") {
                if let Ok(data) = fat32::read_complete(&entry, 4096) {
                    if let Some((path, code)) = core::str::from_utf8(&data)
                        .ok()
                        .and_then(|s| s.split_once('\n'))
                    {
                        self.code_filename = path.into();
                        self.code_text = code.into();
                        self.code_output = "Rascunho recuperado".into();
                    }
                }
            }
        }
        self.redraw_all(sh);
    }
    pub(super) fn open_document(
        &mut self,
        path: &str,
        entry: &fat32::DirEntry,
        sh: &Shell,
    ) -> ClickAction {
        let ext = entry
            .name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        let limit = match ext.as_str() {
            "BAS" | "BAT" => 2048,
            "CSV" => 8192,
            _ => 8 * 1024 * 1024,
        };
        let bytes = match fat32::read_complete(entry, limit) {
            Ok(data) => data,
            Err(e) => {
                self.show_toast("Abrir arquivo", e);
                self.redraw_all(sh);
                return ClickAction::None;
            }
        };
        match ext.as_str() {
            "BAS" | "BAT" => {
                self.flush_draft();
                if (self.draft_dirty || self.has_draft()) && self.draft_checked {
                    self.show_toast("Yasmin Code", "Salve o programa aberto primeiro");
                    self.redraw_all(sh);
                } else if let Ok(code) = core::str::from_utf8(&bytes) {
                    self.code_filename = path.into();
                    self.code_text = code.into();
                    self.code_output.clear();
                    self.open_or_focus(WindowId::CodeEditor, sh);
                }
            }
            "CSV" => {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    self.calc_path = String::from(path);
                    self.calc_cells.iter_mut().for_each(String::clear);
                    for (row, line) in txt.lines().take(super::v4::CALC_ROWS).enumerate() {
                        for (col, val) in line.split(',').take(super::v4::CALC_COLS).enumerate() {
                            self.calc_cells[row * super::v4::CALC_COLS + col] = val.trim().into();
                        }
                    }
                    self.open_or_focus(WindowId::CalcSheet, sh);
                }
            }
            "BMP" | "PNG" | "JPG" | "JPEG" | "QOI" | "PPM" => {
                self.open_photo_viewer(path, &bytes, sh)
            }
            "WAV" => self.play_audio_file(&entry.name, &bytes, sh),
            "URL" => {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    if let Some(url) = txt.lines().find_map(|l| l.strip_prefix("URL=")) {
                        self.show_toast("Atalho .URL", url.trim());
                        self.redraw_all(sh);
                    }
                }
            }
            "LNK" => {
                if let Some(pos) = bytes.windows(3).position(|w| w == b"C:\\" || w == b"c:\\") {
                    let end = bytes[pos..].iter().position(|&b| b == 0 || b < 0x20).unwrap_or(bytes.len() - pos).min(128);
                    let target = String::from_utf8_lossy(&bytes[pos..pos + end]).into_owned();
                    self.show_toast("Atalho .LNK", &target);
                    self.redraw_all(sh);
                } else {
                    self.show_toast("Atalho .LNK", "Alvo nao encontrado no arquivo .LNK");
                    self.redraw_all(sh);
                }
            }
            "DEB" => {
                match crate::fs::deb::install_deb(&bytes) {
                    Ok(rep) => {
                        let msg = crate::fs::deb::format_report(&rep);
                        if let Some(first_bin) = rep.executables.first() {
                            let _ = crate::subsystems::linux::spawn_linux_path(first_bin, false);
                        }
                        self.dialog = Some(super::WinMessageBox {
                            title: format!("Instalador .deb - {}", rep.package),
                            text: msg,
                            flags: 0,
                        });
                        self.redraw_all(sh);
                    }
                    Err(e) => {
                        self.show_toast("Instalador .deb", e);
                        self.redraw_all(sh);
                    }
                }
            }
            "ELF" | "EXE" => {
                return ClickAction::RunApp {
                    name: entry.name.clone(),
                    bytes,
                    is_windows: ext == "EXE",
                };
            }
            _ => {
                self.notepad.load_file(path, &bytes);
                self.open_or_focus(WindowId::Notepad, sh);
            }
        }
        ClickAction::None
    }
    pub(super) fn save_code(&mut self, path: &str) -> Result<(), &'static str> {
        let upper = path.to_ascii_uppercase();
        if !upper.starts_with("C:/") && !upper.starts_with("C:\\") {
            return Err("Informe o caminho em C:");
        }
        if !upper.ends_with(".BAS") && !upper.ends_with(".BAT") {
            return Err("Use .BAS ou .BAT");
        }
        let (dir, name) = fat32::file_location(path)?;
        fat32::save_file_exact(dir, name, self.code_text.as_bytes())?;
        self.code_filename = path.into();
        self.code_output = format!("Salvo em {}", path);
        self.clear_draft();
        Ok(())
    }

    // ---- #2 FERRAMENTA DE CAPTURA DE TELA REAL (.BMP 24-BIT -> C:\YASMIN\CAPTURA.BMP) ----

    pub fn start_snip(&mut self, sh: &Shell) {
        self.snipping = true;
        self.snip_anchor = None;
        self.menu_open = false;
        self.redraw_all(sh);
    }
    pub fn cancel_snip(&mut self, sh: &Shell) -> bool {
        if !self.snipping {
            return false;
        }
        self.snipping = false;
        self.snip_anchor = None;
        self.redraw_all(sh);
        true
    }
    pub(super) fn draw_snip(&mut self) {
        if !self.snipping {
            return;
        }
        if let Some((ax, ay)) = self.snip_anchor {
            let (ex, ey) = self.snip_end;
            let (x, y) = (ax.min(ex), ay.min(ey));
            let (w, h) = (ax.abs_diff(ex) + 1, ay.abs_diff(ey) + 1);
            for (rx, ry, rw, rh) in [
                (x, y, w, 1),
                (x, y + h - 1, w, 1),
                (x, y, 1, h),
                (x + w - 1, y, 1, h),
            ] {
                self.fill_rect(rx, ry, rw, rh, (255, 148, 0));
            }
            let dim = format!("{} x {} px", w, h);
            let dw = (self.font.measure_width(&dim, 11) + 14).max(76);
            let dx = (x + w).min(self.width.saturating_sub(dw + 4));
            let dy = (y + h + 4).min(self.bar_y.saturating_sub(24));
            self.fill_rect_alpha(dx, dy, dw, 20, (16, 24, 36), 215);
            self.fill_rect_alpha(dx, dy, dw, 1, (255, 176, 64), 200);
            self.draw_text_bold(dx + 7, dy + 3, &dim, 11, (255, 246, 224), dw.saturating_sub(12));
        } else {
            let hint = "Arraste para recortar   •   Esc para cancelar";
            let hw = self.font.measure_width(hint, 12);
            let hx = (self.width.saturating_sub(hw)) / 2;
            self.fill_rect_alpha(hx.saturating_sub(14), 12, hw + 28, 28, (14, 22, 34), 205);
            self.fill_rect_alpha(hx.saturating_sub(14), 12, hw + 28, 1, (112, 186, 246), 190);
            self.draw_text_bold(hx, 19, hint, 12, (244, 250, 255), hw + 8);
        }
    }
    pub fn snip_mouse(&mut self, ms: &crate::drivers::mouse::MouseSnapshot, sh: &Shell) -> bool {
        if !self.snipping {
            return false;
        }
        if ms.right_pressed {
            return self.cancel_snip(sh);
        }
        let (x, y) = (ms.x.min(self.width - 1), ms.y.min(self.height - 1));
        if ms.left_pressed {
            self.snip_anchor = Some((x, y));
        }
        self.snip_end = (x, y);
        if ms.left_released {
            let anchor = self.snip_anchor;
            self.cancel_snip(sh);
            if let Some((ax, ay)) = anchor {
                self.capture_region(
                    sh,
                    ax.min(x),
                    ay.min(y),
                    ax.abs_diff(x) + 1,
                    ay.abs_diff(y) + 1,
                    1,
                );
            }
        } else if ms.moved || ms.left_pressed {
            self.redraw_all(sh);
        }
        true
    }
    pub fn capture_screenshot_bmp(&mut self, sh: &Shell) {
        self.capture_region(
            sh,
            0,
            0,
            (self.width / 2).max(1),
            (self.height / 2).max(1),
            2,
        );
    }
    fn capture_region(
        &mut self,
        sh: &Shell,
        left: usize,
        top: usize,
        dst_w: usize,
        dst_h: usize,
        step: usize,
    ) {
        if !fat32::is_mounted() {
            self.show_toast("Captura de Tela", "Disco C:\\ nao montado para salvar CAPTURA.BMP.");
            self.redraw_all(sh);
            return;
        }
        let row_bytes = dst_w * 3;
        let pad = (4 - (row_bytes % 4)) % 4;
        let stride = row_bytes + pad;
        let img_size = stride * dst_h;
        let file_size = 54 + img_size;

        let mut bmp = Vec::new();
        if bmp.try_reserve_exact(file_size).is_err() {
            self.show_toast("Captura", "Memoria insuficiente");
            self.redraw_all(sh);
            return;
        }
        // Header BITMAPFILEHEADER (14 bytes)
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(file_size as u32).to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&54u32.to_le_bytes());
        // Header BITMAPINFOHEADER (40 bytes)
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(dst_w as i32).to_le_bytes());
        bmp.extend_from_slice(&(dst_h as i32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes()); // planes
        bmp.extend_from_slice(&24u16.to_le_bytes()); // 24-bit BGR
        bmp.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        bmp.extend_from_slice(&(img_size as u32).to_le_bytes());
        bmp.extend_from_slice(&2835u32.to_le_bytes());
        bmp.extend_from_slice(&2835u32.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());

        // Pixels bottom-up em BGR
        for y in (0..dst_h).rev() {
            let sy = top + y * step;
            let row_off = sy * self.width;
            for x in 0..dst_w {
                let sx = left + x * step;
                let px = self.back_buf[row_off + sx];
                let r = ((px >> 16) & 0xFF) as u8;
                let g = ((px >> 8) & 0xFF) as u8;
                let b = (px & 0xFF) as u8;
                bmp.push(b);
                bmp.push(g);
                bmp.push(r);
            }
            for _ in 0..pad {
                bmp.push(0);
            }
        }

        let result = (|| -> Result<String, &'static str> {
            let dt = rtc::read_datetime();
            let folder = format!("{:04}{:02}{:02}", dt.year, dt.month, dt.day);
            let base = fat32::directory("C:/YASMIN")?;
            if fat32::find_entry(base, &folder).is_none() {
                fat32::create_dir(base, &folder)?;
            }
            let path = format!("C:/YASMIN/{}", folder);
            let dir = fat32::directory(&path)?;
            for i in 0..=255 {
                let name = format!(
                    "{:02}{:02}{:02}{:02X}.BMP",
                    dt.hour, dt.minute, dt.second, i
                );
                if fat32::find_entry(dir, &name).is_none() {
                    fat32::save_file_exact(dir, &name, &bmp)?;
                    return Ok(format!("{}/{} ({}x{})", path, name, dst_w, dst_h));
                }
            }
            Err("Limite de capturas neste segundo")
        })();
        match result {
            Ok(msg) => self.show_toast("Captura salva", &msg),
            Err(e) => self.show_toast("Captura", e),
        }
        self.redraw_all(sh);
    }

    // ---- #4 YASMIN CODE (IDE COM SYNTAX HIGHLIGHTING + BOTAO EXECUTAR) ----

    pub fn is_code_editor_active(&self) -> bool {
        !self.menu_open && self.dialog.is_none() && self.top_visible_window() == Some(WindowId::CodeEditor)
    }

    pub fn handle_code_editor_key(&mut self, ev: KeyEvent, sh: &mut Shell) -> Option<ClickAction> {
        if !self.is_code_editor_active() { return None; }
        match ev {
            KeyEvent::SaveAs => Some(self.handle_code_editor_click(114, 10, sh)),
            KeyEvent::NewCode => {
                self.flush_draft();
                if self.draft_dirty || self.has_draft() {
                    self.code_output = String::from("Salve o programa atual antes de criar outro.");
                } else {
                    self.code_filename = String::from("C:/YASMIN/NOVO.BAS");
                    self.code_text.clear();
                    self.code_output = String::from("Novo programa BASIC");
                }
                self.redraw_all(sh);
                Some(ClickAction::None)
            }
            KeyEvent::RunCode => Some(self.handle_code_editor_click(12, 10, sh)),
            KeyEvent::Char(c) if c == '\x03' => {
                // Ctrl+C -> copia todo o codigo para o Clipboard Global!
                clipboard::set_text(&self.code_text);
                self.code_output = String::from("[Clipboard] Codigo copiado (Ctrl+C)!");
                self.redraw_all(sh);
                Some(ClickAction::None)
            }
            KeyEvent::Char(c) if c == '\x16' => {
                // Ctrl+V -> cola do Clipboard Global!
                let clip = clipboard::get_text();
                if !clip.is_empty() && self.code_text.len() + clip.len() < 2048 {
                    self.code_text.push_str(&clip); self.draft_dirty = true;
                    self.code_output = String::from("[Clipboard] Texto colado (Ctrl+V)!");
                    self.redraw_all(sh);
                }
                Some(ClickAction::None)
            }
            KeyEvent::Char(c) if !c.is_control() => {
                if self.code_text.len() + c.len_utf8() <= 2048 {
                    self.code_text.push(c); self.draft_dirty = true;
                    self.redraw_all(sh);
                }
                Some(ClickAction::None)
            }
            KeyEvent::Enter => {
                if self.code_text.len() < 2048 {
                    self.code_text.push('\n'); self.draft_dirty = true;
                    self.redraw_all(sh);
                }
                Some(ClickAction::None)
            }
            KeyEvent::Backspace => {
                self.code_text.pop(); self.draft_dirty = true;
                self.redraw_all(sh);
                Some(ClickAction::None)
            }
            _ => None,
        }
    }

    pub(super) fn draw_code_editor_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Barra de ferramentas superior estilo VS Code / Vista
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 34, (32, 38, 48));
        self.fill_rect(bx + 1, by + 35, bw.saturating_sub(2), 1, (64, 78, 98));
        let (mx, my) = (self.cursor_x, self.cursor_y);
        let hov = |x: usize, w: usize| mx >= x && mx < x + w && my >= by + 6 && my < by + 30;

        // Botao Executar (Verde)
        self.fill_rect(bx + 10, by + 6, 94, 24, if hov(bx + 10, 94) { (46, 178, 92) } else { (34, 152, 76) });
        self.draw_text_bold(bx + 20, by + 11, "> Executar", 11, (255, 255, 255), 82);

        // Botao Salvar
        self.fill_rect(bx + 112, by + 6, 74, 24, if hov(bx + 112, 74) { (62, 118, 188) } else { (46, 96, 158) });
        self.draw_text_bold(bx + 116, by + 11, "Salvar como", 11, (255, 255, 255), 60);

        // Botao Copiar (Clipboard)
        self.fill_rect(bx + 194, by + 6, 74, 24, if hov(bx + 194, 74) { (96, 112, 138) } else { (74, 86, 108) });
        self.draw_text_bold(bx + 208, by + 11, "Copiar", 11, (238, 246, 255), 60);

        // Botao Colar
        self.fill_rect(bx + 276, by + 6, 66, 24, if hov(bx + 276, 66) { (96, 112, 138) } else { (74, 86, 108) });
        self.draw_text_bold(bx + 292, by + 11, "Colar", 11, (238, 246, 255), 54);

        // Nome do arquivo a direita
        let fname=self.code_filename.clone();
        self.draw_text_aa(bx + 354, by + 11, &fname, 11, (164, 206, 244), bw.saturating_sub(364));

        // Area de codigo escura + gutter de numeracao de linhas
        let code_y = by + 36;
        let out_h = 54usize;
        let code_h = bh.saturating_sub(36 + out_h + 2);
        self.fill_rect(bx + 1, code_y, 34, code_h, (24, 28, 36));
        self.fill_rect(bx + 35, code_y, bw.saturating_sub(36), code_h, (18, 22, 30));

        let text_clone = self.code_text.clone();
        let line_count = text_clone.split('\n').count();
        let mut cy = code_y + 8;
        for (idx, line) in text_clone.split('\n').enumerate() {
            if cy + 16 > code_y + code_h { break; }
            let is_active_line = idx + 1 == line_count;
            if is_active_line {
                self.fill_rect(bx + 35, cy.saturating_sub(1), bw.saturating_sub(36), 17, (28, 36, 48));
            }
            let lnum = format!("{:2}", idx + 1);
            let num_col = if is_active_line { (222, 234, 252) } else { (108, 124, 148) };
            self.draw_text_aa(bx + 8, cy, &lnum, 11, num_col, 24);

            // Syntax Highlighting por linha
            let trim = line.trim();
            let up = trim.to_ascii_uppercase();
            let col = if up.starts_with("REM ") || trim.starts_with('#') || trim.starts_with("//") {
                (118, 142, 118) // Comentario verde-cinza
            } else if up.starts_with("PRINT ") || up.starts_with("ECHO ") {
                (116, 224, 168) // Saida ciano-verde
            } else if up.starts_with("FOR ") || up.starts_with("NEXT") || up.starts_with("LET ") || up.starts_with("BEEP") {
                (198, 142, 255) // Palavras-chave roxo Yasmin
            } else {
                (232, 242, 255) // Texto normal
            };
            self.draw_text_aa(bx + 44, cy, line, 11, col, bw.saturating_sub(54));
            cy += 17;
        }

        // Console de Saida no rodape
        let oy = code_y + code_h;
        self.fill_rect(bx + 1, oy, bw.saturating_sub(2), 1, (64, 78, 98));
        self.fill_rect(bx + 1, oy + 1, bw.saturating_sub(2), out_h, (12, 16, 24));
        self.draw_text_bold(bx + 10, oy + 6, "SAIDA (Yasmin BASIC / Batch):", 10, (132, 188, 242), 260);
        let out_txt = self.code_output.clone();
        self.draw_text_aa(bx + 10, oy + 24, &out_txt, 11, (112, 244, 158), bw.saturating_sub(20));
    }

    pub(super) fn handle_code_editor_click(
        &mut self,
        lx: usize,
        ly: usize,
        sh: &mut Shell,
    ) -> ClickAction {
        if ly >= 6 && ly <= 30 {
            if lx >= 10 && lx <= 104 {
                // Executar codigo no Shell!
                let is_basic = self.code_filename.to_ascii_uppercase().ends_with(".BAS");
                let code = self.code_text.clone();
                let res = sh.run_inline_code(&code, is_basic);
                crate::serial_println!("[Yasmin Code] {}", res);
                self.code_output = res;
                self.system_sound(crate::drivers::audio::SystemSound::Confirm);
                self.redraw_all(sh);
            } else if lx >= 112 && lx <= 186 {
                self.open_picker(WindowId::CodeEditor,true,sh);
                self.redraw_all(sh);
            } else if lx >= 194 && lx <= 268 {
                clipboard::set_text(&self.code_text);
                self.code_output = String::from("Codigo copiado para a Area de Transferencia!");
                self.redraw_all(sh);
            } else if lx >= 276 && lx <= 342 {
                let clip = clipboard::get_text();
                if !clip.is_empty() && self.code_text.len() + clip.len() < 2048 {
                    self.code_text.push_str(&clip); self.draft_dirty = true;
                    self.code_output = String::from("Colado da Area de Transferencia!");
                }
                self.redraw_all(sh);
            }
        }
        ClickAction::None
    }

    // ---- #5 RELOGIO, CRONOMETRO & ALARME AERO ----

    pub fn tick_clock_app(&mut self, sh: &Shell) {
        let now = idt::ticks();
        if self.focus_active && now.saturating_sub(self.focus_start_ticks) >= 25 * 60 * 100 {
            self.focus_active = false;
            self.dnd_mode = self.focus_saved_dnd;
            self.notify("Foco concluído", "Sua sessão de 25 minutos terminou.", crate::drivers::audio::SystemSound::Alarm);
            self.redraw_all(sh);
        }
        if self.timer_running && self.timer_target_ticks > 0 && now >= self.timer_target_ticks {
            self.timer_running = false;
            self.timer_target_ticks = 0;
            self.notify("Alarme & Temporizador", "Tempo esgotado! Alarme disparado.", crate::drivers::audio::SystemSound::Alarm);
            if self.z_order.contains(&WindowId::ClockApp) {
                self.redraw_all(sh);
            }
        }
    }

    pub(super) fn start_focus_session(&mut self, sh: &Shell) {
        if self.focus_active {
            self.focus_active = false;
            self.dnd_mode = self.focus_saved_dnd;
            self.show_toast("Foco", "Sessão encerrada.");
        } else {
            self.focus_saved_dnd = self.dnd_mode;
            self.dnd_mode = true;
            self.focus_active = true;
            self.focus_start_ticks = idt::ticks();
            self.show_toast("Foco", "Sessão de 25 minutos iniciada. Não Perturbe ativado.");
        }
        self.redraw_all(sh);
    }

    pub(super) fn draw_clock_app_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 54, (28, 72, 134), (16, 40, 82));
        let dt = rtc::read_datetime();
        let clk = format!("{:02}:{:02}:{:02}  |  {:02}/{:02}/{}", dt.hour, dt.minute, dt.second, dt.day, dt.month, dt.year);
        self.draw_text_bold(bx + 18, by + 12, "Relogio, Cronometro & Alarme Aero", 13, (255, 255, 255), bw - 32);
        self.draw_text_aa(bx + 18, by + 32, &clk, 12, (196, 228, 255), bw - 32);

        let bg = if self.dark_theme { (20, 26, 36) } else { (244, 248, 254) };
        let card = if self.dark_theme { (28, 36, 50) } else { (232, 240, 250) };
        let sw_fg = if self.dark_theme { (224, 238, 255) } else { (20, 48, 86) };
        let tm_fg = if self.dark_theme { (206, 152, 255) } else { (86, 32, 134) };
        let sep = if self.dark_theme { (58, 76, 98) } else { (206, 220, 236) };

        self.fill_rect(bx + 1, by + 55, bw.saturating_sub(2), bh.saturating_sub(56), bg);
        self.fill_rect(bx + 12, by + 64, bw.saturating_sub(24), 76, card);

        // Secao 1: Cronometro
        let sw_ticks = if self.sw_running {
            self.sw_accum_ticks + idt::ticks().saturating_sub(self.sw_start_ticks)
        } else {
            self.sw_accum_ticks
        };
        let sw_sec = sw_ticks / 100;
        let sw_cs = sw_ticks % 100;
        let sw_str = format!("Cronometro: {:02}:{:02}.{:02}", sw_sec / 60, sw_sec % 60, sw_cs);
        self.draw_text_bold(bx + 18, by + 72, &sw_str, 16, sw_fg, bw - 36);

        let sw_lbl = if self.sw_running { "Pausar" } else { "Iniciar" };
        let sw_col = if self.sw_running { (186, 98, 28) } else { (34, 146, 74) };
        self.fill_rect(bx + 18, by + 104, 96, 28, sw_col);
        self.draw_text_bold(bx + 40, by + 111, sw_lbl, 12, (255, 255, 255), 80);

        self.fill_rect(bx + 124, by + 104, 86, 28, (92, 112, 136));
        self.draw_text_bold(bx + 148, by + 111, "Zerar", 12, (255, 255, 255), 60);

        // Divisor
        self.fill_rect(bx + 16, by + 148, bw.saturating_sub(32), 1, sep);

        // Secao 2: Temporizador / Alarme
        let rem_sec = if self.timer_running {
            self.timer_target_ticks.saturating_sub(idt::ticks()) / 100
        } else {
            self.timer_preset_secs
        };
        let tm_str = format!("Temporizador: {:02}:{:02} {}", rem_sec / 60, rem_sec % 60, if self.timer_running { "(ATIVO)" } else { "(Pronto)" });
        self.draw_text_bold(bx + 18, by + 164, &tm_str, 15, tm_fg, bw - 36);

        self.fill_rect(bx + 18, by + 196, 68, 28, (54, 108, 174));
        self.draw_text_bold(bx + 34, by + 203, "+10s", 12, (255, 255, 255), 50);

        self.fill_rect(bx + 94, by + 196, 68, 28, (54, 108, 174));
        self.draw_text_bold(bx + 110, by + 203, "+30s", 12, (255, 255, 255), 50);

        self.fill_rect(bx + 170, by + 196, 118, 28, (132, 46, 168));
        self.draw_text_bold(bx + 184, by + 203, "Ligar Alarme", 12, (255, 255, 255), 104);

        // Secao 3: Relogio Mundial + Pomodoro + Clima ao Vivo
        self.fill_rect(bx + 16, by + 236, bw.saturating_sub(32), 1, (206, 220, 236));
        let world = format!(
            "SP {:02}:{:02}  |  NY {:02}:{:02}  |  LON {:02}:{:02}  |  TOK {:02}:{:02}",
            dt.hour, dt.minute,
            (dt.hour + 22) % 24, dt.minute,
            (dt.hour + 3) % 24, dt.minute,
            (dt.hour + 12) % 24, dt.minute
        );
        self.draw_text_bold(bx + 18, by + 242, &world, 10, (54, 78, 112), bw - 36);
        let wtxt = format!("Clima ({}): {}", self.weather_city, self.weather_text);
        self.draw_text_bold(bx + 18, by + 260, &wtxt, 11, (24, 68, 116), bw - 128);
        self.fill_rect(bx + bw.saturating_sub(108), by + 256, 92, 22, (44, 128, 184));
        self.draw_text_bold(bx + bw.saturating_sub(96), by + 260, "Pomodoro 25m", 10, (255, 255, 255), 82);
    }

    pub(super) fn handle_clock_app_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 104 && ly <= 132 {
            if lx >= 18 && lx <= 114 {
                if self.sw_running {
                    self.sw_accum_ticks += idt::ticks().saturating_sub(self.sw_start_ticks);
                    self.sw_running = false;
                } else {
                    self.sw_start_ticks = idt::ticks();
                    self.sw_running = true;
                }
                self.redraw_all(sh);
            } else if lx >= 124 && lx <= 210 {
                self.sw_running = false;
                self.sw_accum_ticks = 0;
                self.redraw_all(sh);
            }
        } else if ly >= 196 && ly <= 224 {
            if lx >= 18 && lx <= 86 {
                self.timer_preset_secs = (self.timer_preset_secs + 10).min(3600);
                self.redraw_all(sh);
            } else if lx >= 94 && lx <= 162 {
                self.timer_preset_secs = (self.timer_preset_secs + 30).min(3600);
                self.redraw_all(sh);
            } else if lx >= 170 && lx <= 288 {
                let secs = self.timer_preset_secs.max(10);
                self.timer_target_ticks = idt::ticks() + secs * 100;
                self.timer_running = true;
                self.system_sound(crate::drivers::audio::SystemSound::Confirm);
                self.redraw_all(sh);
            }
        } else if ly >= 246 && ly <= 280 && lx >= bw.saturating_sub(112) {
            self.timer_preset_secs = 25 * 60;
            self.timer_target_ticks = idt::ticks() + 25 * 60 * 100;
            self.timer_running = true;
            self.system_sound(crate::drivers::audio::SystemSound::Confirm);
            self.redraw_all(sh);
        }
        ClickAction::None
    }

    pub fn refresh_weather(&mut self) {
        let path = format!("/{}?format=%C+%t", self.weather_city);
        self.weather_text = crate::net::http_get("wttr.in",80,&path).ok()
            .and_then(|resp|resp.lines().last().map(|line|String::from(line.trim())))
            .filter(|line|line.len()<=80 && line.ends_with("°C"))
            .unwrap_or_else(||String::from("Sem leitura"));
    }
}
