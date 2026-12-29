use super::*;
use crate::drivers::keyboard::KeyEvent;
use crate::fs::vfs;

pub(super) struct Picker {
    app: WindowId,
    save: bool,
    external: Option<(usize, u64, u8)>,
    dir: String,
    name: String,
    replace_text: bool,
    confirm: bool,
    entries: Vec<DirEntry>,
    offset: usize,
    message: String,
}

impl Picker {
    fn accepts(&self, name: &str) -> bool {
        let upper = name.to_ascii_uppercase();
        if let Some((_, _, mode)) = self.external {
            return if mode == 2 {
                upper.ends_with(".BMP")
            } else {
                upper.ends_with(".TXT")
            };
        }
        match self.app {
            WindowId::CodeEditor => upper.ends_with(".BAS") || upper.ends_with(".BAT"),
            WindowId::CalcSheet => upper.ends_with(".CSV"),
            WindowId::WordPad => upper.ends_with(".MD"),
            _ => upper.ends_with(".TXT") || upper.ends_with(".MD"),
        }
    }
    fn refresh(&mut self) -> Result<(), &'static str> {
        let dir = fat32::directory(&self.dir)?;
        let mut entries = fat32::list_dir(dir).ok_or("Pasta indisponivel")?;
        entries.retain(|e| e.name != "." && e.name != ".." && (e.is_dir || self.accepts(&e.name)));
        entries.sort_by(|a, b| (!a.is_dir, &a.name).cmp(&(!b.is_dir, &b.name)));
        self.entries = entries;
        self.offset = 0;
        self.confirm = false;
        Ok(())
    }
}

fn cycle<T>(active: &mut T, others: &mut Vec<T>, index: &mut usize) {
    if others.is_empty() {
        return;
    }
    let next = others.remove((*index) % others.len());
    let old = core::mem::replace(active, next);
    others.insert((*index).min(others.len()), old);
    *index = (*index + 1) % (others.len() + 1);
}

impl Desktop {
    pub fn take_job<'a>(&'a mut self, pid: u64, active: &'a mut Shell) -> &'a mut Shell {
        for tab in &mut self.terminal_tabs {
            if let Some(i) = tab.jobs.iter().position(|p| *p == pid) {
                tab.jobs.swap_remove(i);
                return tab;
            }
        }
        active.jobs.retain(|p| *p != pid);
        active
    }
    pub(super) fn open_picker(&mut self, app: WindowId, save: bool, sh: &Shell) {
        let current = match app {
            WindowId::CodeEditor => &self.code_filename,
            WindowId::CalcSheet => &self.calc_path,
            WindowId::WordPad => &self.wordpad_path,
            _ => &self.notepad.filename,
        };
        let comps = vfs::normalize_components("/", current);
        let (name, dir) = comps
            .split_last()
            .map(|(n, d)| (n.clone(), vfs::components_to_dos(d)))
            .unwrap_or(("NOTA.TXT".into(), "C:\\".into()));
        let mut p = Picker {
            app,
            save,
            external: None,
            dir,
            name,
            replace_text: true,
            confirm: false,
            entries: Vec::new(),
            offset: 0,
            message: String::new(),
        };
        if let Err(e) = p.refresh() {
            p.message = e.into();
        }
        self.picker = Some(p);
        self.redraw_all(sh);
    }
    pub fn poll_picker(&mut self, sh: &Shell) {
        if !app_host::has_picker_request()
            || self.screen_mode != ScreenMode::Desktop
            || self.picker.is_some()
            || self.dialog.is_some()
        {
            return;
        }
        app_host::clear_picker_pending();
        for slot in 0..app_host::MAX_APP_WINDOWS {
            if let Some((pid, mode)) = app_host::with_slot_mut(slot, |s| {
                if s.active {
                    s.picker_request.take().map(|m| (s.pid, m))
                } else {
                    None
                }
            })
            .flatten()
            {
                let mut p = Picker {
                    app: WindowId::App(slot),
                    save: mode != 0,
                    external: Some((slot, pid, mode)),
                    dir: "C:\\YASMIN".into(),
                    name: if mode == 2 { "DESENHO.BMP" } else { "NOTA.TXT" }.into(),
                    replace_text: true,
                    confirm: false,
                    entries: Vec::new(),
                    offset: 0,
                    message: String::new(),
                };
                if let Err(e) = p.refresh() {
                    p.message = e.into();
                }
                self.picker = Some(p);
                self.redraw_all(sh);
                break;
            }
        }
    }
    pub(super) fn cancel_picker(&mut self) {
        if let Some(p) = self.picker.take() {
            Self::reply_picker(&p, String::new());
        }
    }
    fn reply_picker(p: &Picker, path: String) {
        if let Some((slot, pid, _)) = p.external {
            app_host::with_slot_mut(slot, |s| {
                if s.active && s.pid == pid {
                    s.picker_result = Some(path);
                }
            });
        }
    }
    fn submit_picker(&mut self, mut p: Picker, sh: &Shell) {
        let result = (|| -> Result<bool, &'static str> {
            if !p.accepts(&p.name) || p.name.contains(['/', '\\', ':']) {
                return Err("Nome ou extensao invalida");
            }
            let path = format!("{}\\{}", p.dir.trim_end_matches('\\'), p.name);
            let (dir, name) = fat32::file_location(&path)?;
            let entry = fat32::find_entry(dir, name);
            if p.external.is_some() {
                if !p.save && entry.is_none() {
                    return Err("Arquivo inexistente");
                }
                if entry.as_ref().is_some_and(|e| e.is_dir) {
                    return Err("Escolha um arquivo");
                }
                if p.save && entry.is_some() && !p.confirm {
                    p.confirm = true;
                    p.message = "Substituir o arquivo existente?".into();
                    return Ok(false);
                }
                Self::reply_picker(&p, path);
                return Ok(true);
            }
            if !p.save {
                let e = entry.ok_or("Arquivo inexistente")?;
                if p.app == WindowId::WordPad {
                    let bytes = fat32::read_complete(&e, 65536)?;
                    let text = core::str::from_utf8(&bytes).map_err(|_| "Texto invalido")?;
                    self.wordpad_lines = text.split('\n').map(String::from).collect();
                    self.wordpad_path = path;
                } else if p.app == WindowId::Notepad {
                    let data = fat32::read_complete(&e, 64 * 1024)?;
                    core::str::from_utf8(&data).map_err(|_| "Texto invalido")?;
                    self.notepad.load_file(&path, &data);
                } else {
                    self.open_document(&path, &e, sh);
                }
            } else {
                if entry.is_some() && !p.confirm {
                    p.confirm = true;
                    p.message = "Substituir o arquivo? Enter confirma. Esc cancela.".into();
                    return Ok(false);
                }
                match p.app {
                    WindowId::CodeEditor => self.save_code(&path)?,
                    WindowId::WordPad => {
                        fat32::save_file_exact(
                            dir,
                            name,
                            self.wordpad_lines.join("\n").as_bytes(),
                        )?;
                        self.wordpad_path = path;
                    }
                    WindowId::CalcSheet => {
                        let mut data = String::new();
                        for row in self.calc_cells.chunks(super::v4::CALC_COLS) {
                            data.push_str(&row.join(","));
                            data.push('\n');
                        }
                        fat32::save_file_exact(dir, name, data.as_bytes())?;
                        self.calc_path = path;
                    }
                    _ => {
                        fat32::save_file_exact(
                            dir,
                            name,
                            self.notepad.lines.join("\n").as_bytes(),
                        )?;
                        self.notepad.filename = path;
                    }
                }
            }
            Ok(true)
        })();
        match result {
            Ok(true) => {}
            Ok(false) => self.picker = Some(p),
            Err(e) => {
                p.message = e.into();
                self.picker = Some(p);
            }
        }
        self.redraw_all(sh);
    }
    pub fn files_key(&mut self, key: KeyEvent, sh: &mut Shell) -> bool {
        if let Some(mut p) = self.picker.take() {
            match key {
                KeyEvent::Escape => {
                    Self::reply_picker(&p, String::new());
                    self.redraw_all(sh);
                    return true;
                }
                KeyEvent::Enter => {
                    self.submit_picker(p, sh);
                    return true;
                }
                KeyEvent::Up => p.offset = p.offset.saturating_sub(1),
                KeyEvent::Down => p.offset = (p.offset + 1).min(p.entries.len().saturating_sub(7)),
                KeyEvent::Char(c) if !c.is_control() => {
                    if p.replace_text {
                        p.name.clear();
                    }
                    if p.name.len() < 64 {
                        p.name.push(c);
                    }
                    p.replace_text = false;
                    p.confirm = false;
                }
                KeyEvent::Backspace => {
                    if p.replace_text {
                        p.name.clear();
                    } else {
                        p.name.pop();
                    }
                    p.replace_text = false;
                    p.confirm = false;
                }
                _ => {}
            }
            self.picker = Some(p);
            self.redraw_all(sh);
            return true;
        }
        if matches!(key, KeyEvent::Escape) && self.copy_job.is_some() {
            self.copy_job = None;
            self.copy_minimized = false;
            crate::serial_println!("[Explorer] Copia cancelada");
            self.show_toast("Copia", "Copia cancelada");
            self.redraw_all(sh);
            return true;
        }
        if self.menu_open || self.dialog.is_some() {
            return false;
        }
        let Some(app) = self.top_visible_window() else {
            return false;
        };
        if app == WindowId::Personalize && self.personalize_hex_key(key, sh) {
            return true;
        }
        if app == WindowId::Explorer && self.context_menu.is_none() {
            match key {
                KeyEvent::CtrlC => {
                    let Some(index) = self.explorer.view.selected else {
                        return false;
                    };
                    let Some(entry) = self.explorer.entries.get(index).cloned() else {
                        return false;
                    };
                    if entry.name == ".." {
                        return false;
                    }
                    self.file_clipboard = Some((self.explorer.cwd_cluster, entry));
                    self.show_toast("Explorador", "Arquivo copiado. Ctrl+V para colar.");
                    self.redraw_all(sh);
                    return true;
                }
                KeyEvent::CtrlV if self.file_clipboard.is_some() => {
                    self.begin_copy(sh);
                    return true;
                }
                _ => {}
            }
        }
        if app==WindowId::Explorer && self.context_menu.is_none() && self.explorer_search_key(key,sh) {return true;}
        if matches!(
            app,
            WindowId::CodeEditor | WindowId::CalcSheet | WindowId::Notepad | WindowId::WordPad
        ) && matches!(key, KeyEvent::OpenFile | KeyEvent::SaveAs)
        {
            self.open_picker(app, matches!(key, KeyEvent::SaveAs), sh);
            return true;
        }
        match (app, key) {
            (WindowId::Explorer, KeyEvent::NewTab) => {
                self.explorer_tabs
                    .insert(self.explorer_tab, self.explorer.clone());
                self.explorer_tab += 1;
            }
            (WindowId::Explorer, KeyEvent::NextTab) => cycle(
                &mut self.explorer,
                &mut self.explorer_tabs,
                &mut self.explorer_tab,
            ),
            (WindowId::Explorer, KeyEvent::CloseTab) if !self.explorer_tabs.is_empty() => {
                self.explorer_tab = self.explorer_tab.min(self.explorer_tabs.len() - 1);
                self.explorer = self.explorer_tabs.remove(self.explorer_tab);
            }
            (WindowId::Console, KeyEvent::NewTab) => {
                let new = sh.fresh_tab();
                self.terminal_tabs
                    .insert(self.terminal_tab, core::mem::replace(sh, new));
                self.terminal_tab += 1;
            }
            (WindowId::Console, KeyEvent::NextTab) => {
                cycle(sh, &mut self.terminal_tabs, &mut self.terminal_tab)
            }
            (WindowId::Console, KeyEvent::CloseTab) if !self.terminal_tabs.is_empty() => {
                if sh.jobs.is_empty() {
                    self.terminal_tab = self.terminal_tab.min(self.terminal_tabs.len() - 1);
                    *sh = self.terminal_tabs.remove(self.terminal_tab);
                } else {
                    self.show_toast("Terminal", "A aba ainda possui processos ativos");
                }
            }
            _ => return false,
        }
        if app == WindowId::Explorer {
            self.explorer.refresh();
        }
        self.redraw_all(sh);
        true
    }
    pub fn copy_active(&self) -> bool {
        self.copy_job.is_some()
    }
    pub(super) fn begin_copy(&mut self, sh: &Shell) {
        if self.copy_active() {
            self.show_toast("Copia", "Ha uma copia em andamento");
        } else if let Some((dir, e)) = self.file_clipboard.clone() {
            match fat32::CopyJob::start(dir, &self.explorer.cwd_path, e) {
                Ok(job) => {
                    self.copy_minimized = false;
                    self.copy_job = Some(job);
                }
                Err(e) => self.show_toast("Copia", e),
            }
        }
        self.redraw_all(sh);
    }
    fn copy_window_rect(&self) -> (usize, usize, usize, usize) {
        let w = 388usize.min(self.width.saturating_sub(24));
        let h = 138usize;
        let x = self.width.saturating_sub(w + 18);
        let y = self.bar_y.saturating_sub(h + 12);
        (x, y, w, h)
    }
    fn copy_pill_rect(&self) -> (usize, usize, usize, usize) {
        let w = 136usize;
        let h = 28usize;
        let x = self.width.saturating_sub(340).max(8);
        let y = self.bar_y + self.bar_h.saturating_sub(h) / 2;
        (x, y, w, h)
    }
    pub fn copy_step(&mut self, sh: &Shell) {
        let Some(job) = self.copy_job.as_mut() else {
            return;
        };
        match job.step() {
            Ok(false) => {
                if self.copy_minimized {
                    let (px, py, pw, ph) = self.copy_pill_rect();
                    self.draw_files_overlay();
                    self.present_rect(px, py, pw, ph);
                } else {
                    let (cx, cy, cw, ch) = self.copy_window_rect();
                    self.draw_files_overlay();
                    self.present_rect(cx, cy, cw, ch);
                }
                return;
            }
            Ok(true) => {
                crate::serial_println!("[Explorer] Copia concluida: {} bytes", job.written);
                self.explorer.refresh();
                self.show_toast("Copia", "Arquivo copiado com sucesso");
            }
            Err(e) => self.show_toast("Copia", e),
        }
        self.copy_job = None;
        self.copy_minimized = false;
        self.redraw_all(sh);
    }
    pub(super) fn picker_scroll(&mut self, delta: i8, sh: &Shell) -> bool {
        let Some(p) = self.picker.as_mut() else {
            return false;
        };
        p.offset = p
            .offset
            .saturating_add_signed(delta as isize)
            .min(p.entries.len().saturating_sub(7));
        self.redraw_all(sh);
        true
    }
    fn picker_origin(&self) -> (usize, usize) {
        (
            self.width.saturating_sub(436) / 2,
            self.bar_y.saturating_sub(322) / 2,
        )
    }
    pub(super) fn draw_files_overlay(&mut self) {
        if let Some((name, dest, written, total)) = self
            .copy_job
            .as_ref()
            .map(|j| (String::from(j.name()), String::from(j.dest_path()), j.written, j.total()))
        {
            let pct = if total > 0 {
                (written.min(total) as u64 * 100 / total as u64) as usize
            } else {
                0
            };
            if self.copy_minimized {
                let (px, py, pw, ph) = self.copy_pill_rect();
                self.fill_rect_alpha(px, py, pw, ph, (132, 86, 232), 230);
                self.fill_rect_alpha(px + 1, py + 1, pw - 2, ph - 2, (34, 24, 58), 236);
                let fill_w = (pw.saturating_sub(8) * pct) / 100;
                self.fill_rect(px + 4, py + ph - 5, pw.saturating_sub(8), 3, (56, 44, 82));
                if fill_w > 0 {
                    self.fill_rect(px + 4, py + ph - 5, fill_w, 3, (176, 134, 255));
                }
                let txt = if total > 0 {
                    format!("Copiando {}%", pct)
                } else {
                    String::from("Copiando...")
                };
                self.draw_text_bold(px + 10, py + 6, &txt, 11, (248, 242, 255), pw - 16);
            } else {
                let (x, y, w, h) = self.copy_window_rect();
                crate::gui::gfx::draw_soft_shadow(
                    self.back_buf,
                    self.width,
                    self.height,
                    x as i32,
                    y as i32,
                    w as i32,
                    h as i32,
                    self.bar_y,
                    true,
                );
                let (border, body, title_bg, ink, muted) = if self.dark_theme {
                    ((152, 112, 242), (24, 20, 36), (48, 32, 86), (246, 242, 255), (192, 182, 214))
                } else {
                    ((124, 78, 224), (246, 244, 252), (92, 56, 174), (26, 20, 44), (84, 74, 108))
                };
                self.fill_rect_alpha(x, y, w, h, border, 238);
                self.fill_rect_alpha(x + 1, y + 1, w - 2, h - 2, body, 246);
                self.fill_rect(x + 1, y + 1, w - 2, 28, title_bg);
                self.fill_rect_alpha(x + 1, y + 1, w - 2, 1, (226, 210, 255), 180);
                self.draw_text_shadow_bold(x + 12, y + 7, "Copiando arquivo...", 12, (255, 255, 255), w - 90);

                // Minimize & Close/Cancel buttons in titlebar
                let min_x = x + w - 54;
                let cls_x = x + w - 28;
                self.fill_rect_alpha(min_x, y + 5, 22, 18, (255, 255, 255), 40);
                self.draw_text_bold(min_x + 7, y + 4, "_", 12, (255, 255, 255), 12);
                self.fill_rect_alpha(cls_x, y + 5, 22, 18, (186, 54, 68), 205);
                self.draw_text_bold(cls_x + 7, y + 6, "x", 11, (255, 255, 255), 12);

                let status = if total > 0 {
                    format!("{} ({}%)", name, pct)
                } else {
                    name
                };
                self.draw_text_bold(x + 14, y + 38, &status, 12, ink, w - 28);
                self.draw_text_aa(
                    x + 14,
                    y + 56,
                    &format!("Destino: {}  •  0/1 itens", dest),
                    11,
                    muted,
                    w - 28,
                );

                // Purple progress bar (determinate or indeterminate pulse)
                let bx = x + 14;
                let by = y + 76;
                let bw = w - 28;
                self.fill_rect(bx, by, bw, 12, if self.dark_theme { (48, 38, 68) } else { (222, 214, 240) });
                if total > 0 {
                    let fill_w = ((bw as u64 * written.min(total) as u64) / total as u64) as usize;
                    if fill_w > 0 {
                        self.fill_vgrad(bx, by, fill_w, 12, (168, 124, 255), (108, 62, 206));
                    }
                } else {
                    let seg_w = bw / 3;
                    let phase = (crate::arch::idt::ticks() as usize * 3) % (bw + seg_w);
                    let sx = bx + phase.saturating_sub(seg_w);
                    let ex = (bx + phase).min(bx + bw);
                    if ex > sx {
                        self.fill_vgrad(sx, by, ex - sx, 12, (186, 146, 255), (118, 68, 214));
                    }
                }

                let kb_w = written.div_ceil(1024);
                let kb_t = total.div_ceil(1024);
                let bytes_lbl = if total > 0 {
                    format!("{} KB / {} KB", kb_w, kb_t)
                } else {
                    format!("{} KB copiados", kb_w)
                };
                self.draw_text_aa(bx, y + 98, &bytes_lbl, 11, muted, 160);

                // Action buttons: Minimizar / Cancelar
                let mbtn_x = x + w - 178;
                let cbtn_x = x + w - 92;
                let btn_y = y + 96;
                crate::gui::gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, mbtn_x, btn_y, 78, 26, false, false, false);
                self.draw_text_bold(mbtn_x + 11, btn_y + 6, "Minimizar", 11, ink, 64);
                crate::gui::gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, cbtn_x, btn_y, 78, 26, true, false, true);
                self.draw_text_shadow_bold(cbtn_x + 15, btn_y + 6, "Cancelar", 11, (255, 255, 255), 60);
            }
        }
        let Some(p) = self.picker.take() else {
            return;
        };
        let (x, y) = self.picker_origin();
        self.fill_rect(x, y, 436, 322, (235, 242, 249));
        self.fill_rect(x, y, 436, 32, (39, 76, 123));
        self.draw_text_bold(
            x + 12,
            y + 8,
            if p.save {
                "Salvar como"
            } else {
                "Abrir arquivo"
            },
            14,
            (255, 255, 255),
            300,
        );
        self.draw_text_bold(x + 12, y + 40, "Subir", 12, (26, 63, 95), 48);
        self.draw_text_aa(x + 70, y + 40, &p.dir, 12, (22, 42, 60), 284);
        self.draw_text_bold(x + 359, y + 40, "^     v", 12, (26, 63, 95), 70);
        for (i, e) in p.entries.iter().skip(p.offset).take(7).enumerate() {
            let yy = y + 62 + i * 22;
            self.fill_rect(x + 8, yy, 420, 21, (255, 255, 255));
            self.draw_text_aa(
                x + 16,
                yy + 3,
                &format!("{}{}", if e.is_dir { "[Pasta] " } else { "" }, e.name),
                12,
                (21, 51, 81),
                400,
            );
        }
        self.draw_text_aa(
            x + 12,
            y + 223,
            &format!("Nome: {}", p.name),
            13,
            (18, 48, 74),
            410,
        );
        self.draw_text_aa(x + 12, y + 251, &p.message, 11, (135, 58, 48), 414);
        self.draw_text_bold(x + 214, y + 287, "Cancelar", 13, (65, 78, 94), 84);
        self.draw_text_bold(
            x + 319,
            y + 287,
            if p.confirm {
                "Substituir"
            } else if p.save {
                "Salvar"
            } else {
                "Abrir"
            },
            13,
            (24, 77, 132),
            108,
        );
        self.picker = Some(p);
    }
    pub(super) fn files_click(&mut self, mx: usize, my: usize, sh: &mut Shell) -> bool {
        if self.copy_job.is_some() {
            if self.copy_minimized {
                let (px, py, pw, ph) = self.copy_pill_rect();
                if mx >= px && mx < px + pw && my >= py && my < py + ph {
                    self.copy_minimized = false;
                    self.redraw_all(sh);
                    return true;
                }
            } else {
                let (x, y, w, h) = self.copy_window_rect();
                if mx >= x && mx < x + w && my >= y && my < y + h {
                    let min_x = x + w - 54;
                    let cls_x = x + w - 28;
                    let mbtn_x = x + w - 178;
                    let cbtn_x = x + w - 92;
                    let btn_y = y + 96;
                    if (mx >= min_x && mx < min_x + 22 && my >= y + 5 && my < y + 23)
                        || (mx >= mbtn_x && mx < mbtn_x + 78 && my >= btn_y && my < btn_y + 26)
                    {
                        self.copy_minimized = true;
                        self.redraw_all(sh);
                        return true;
                    }
                    if (mx >= cls_x && mx < cls_x + 22 && my >= y + 5 && my < y + 23)
                        || (mx >= cbtn_x && mx < cbtn_x + 78 && my >= btn_y && my < btn_y + 26)
                    {
                        self.copy_job = None;
                        self.copy_minimized = false;
                        crate::serial_println!("[Explorer] Copia cancelada");
                        self.show_toast("Copia", "Copia cancelada");
                        self.redraw_all(sh);
                        return true;
                    }
                    return true;
                }
            }
        }
        let Some(mut p) = self.picker.take() else {
            return false;
        };
        let (x, y) = self.picker_origin();
        if mx >= x && mx < x + 436 && my >= y && my < y + 322 {
            let (dx, dy) = (mx - x, my - y);
            if dy >= 278 && dx >= 310 {
                self.submit_picker(p, sh);
                return true;
            }
            if dy >= 278 && dx >= 202 {
                Self::reply_picker(&p, String::new());
                self.redraw_all(sh);
                return true;
            }
            if (34..60).contains(&dy) {
                if dx < 62 {
                    let c = vfs::normalize_components(&p.dir, "..");
                    p.dir = vfs::components_to_dos(&c);
                    let _ = p.refresh();
                }
                if dx >= 350 {
                    p.offset = if dx < 390 {
                        p.offset.saturating_sub(1)
                    } else {
                        (p.offset + 1).min(p.entries.len().saturating_sub(7))
                    };
                }
            } else if (62..216).contains(&dy) {
                if let Some(e) = p.entries.get(p.offset + (dy - 62) / 22) {
                    if e.is_dir {
                        p.dir = vfs::components_to_dos(&vfs::normalize_components(&p.dir, &e.name));
                        let _ = p.refresh();
                    } else {
                        p.name = e.name.clone();
                        p.replace_text = true;
                        p.confirm = false;
                    }
                }
            } else if (217..249).contains(&dy) {
                p.replace_text = true;
            }
        }
        self.picker = Some(p);
        self.redraw_all(sh);
        true
    }
}
