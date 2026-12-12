//! Yasmin OS v4.0 — Suíte de Escritório & Administração:
//! 1. Yasmin Calc (Planilha Eletrônica estilo Excel 2007 compatível com .CSV e fórmulas =SOMA/=MEDIA)
//! 2. Gerenciador de Discos e Partições GPT Gráfico (Disk Manager)

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use super::{Desktop, WindowId};
use crate::drivers::{ahci, keyboard::KeyEvent, nvme};
use crate::fs::{extra_fs, fat32, installer, partition};
use crate::serial::StackStr;
use crate::shell::Shell;

pub const CALC_COLS: usize = 5;
pub const CALC_ROWS: usize = 8;

pub fn default_calc_cells() -> Vec<String> {
    let mut c = alloc::vec![String::new(); CALC_COLS * CALC_ROWS];
    let init: &[(usize, usize, &str)] = &[
        (0, 0, "Item"), (1, 0, "Qtd"), (2, 0, "Unit"), (3, 0, "Total"), (4, 0, "Status"),
        (0, 1, "SSD NVMe"), (1, 1, "1"), (2, 1, "350"), (3, 1, "=B2*C2"), (4, 1, "OK"),
        (0, 2, "RAM 16GB"), (1, 2, "2"), (2, 2, "180"), (3, 2, "=B3*C3"), (4, 2, "OK"),
        (0, 3, "Fonte"), (1, 3, "1"), (2, 3, "290"), (3, 3, "=B4*C4"), (4, 3, "OK"),
        (0, 5, "SOMA:"), (3, 5, "=SOMA(D2:D4)"),
        (0, 6, "MEDIA:"), (3, 6, "=MEDIA(D2:D4)"),
    ];
    for &(col, row, val) in init {
        if col < CALC_COLS && row < CALC_ROWS {
            c[row * CALC_COLS + col] = String::from(val);
        }
    }
    c
}

fn parse_cell_ref(s: &str) -> Option<(usize, usize)> {
    let b = s.trim().as_bytes();
    if b.len() < 2 { return None; }
    let c = b[0].to_ascii_uppercase();
    if c < b'A' || c >= b'A' + (CALC_COLS as u8) { return None; }
    let col = (c - b'A') as usize;
    let row_1: usize = core::str::from_utf8(&b[1..]).ok()?.parse().ok()?;
    if row_1 == 0 || row_1 > CALC_ROWS { return None; }
    Some((col, row_1 - 1))
}

fn eval_cell_num(cells: &[String], col: usize, row: usize, depth: usize) -> i64 {
    if depth > 4 || col >= CALC_COLS || row >= CALC_ROWS { return 0; }
    let raw = cells[row * CALC_COLS + col].trim();
    if let Ok(n) = raw.parse::<i64>() { return n; }
    let Some(expr) = raw.strip_prefix('=') else { return 0; };
    let up = expr.trim().to_ascii_uppercase();

    if let Some(inner) = up.strip_prefix("SOMA(").and_then(|s| s.strip_suffix(')')) {
        if let Some((a, b)) = inner.split_once(':') {
            if let (Some((c1, r1)), Some((c2, r2))) = (parse_cell_ref(a), parse_cell_ref(b)) {
                let mut sum = 0i64;
                for r in r1.min(r2)..=r1.max(r2) {
                    for c in c1.min(c2)..=c1.max(c2) {
                        sum += eval_cell_num(cells, c, r, depth + 1);
                    }
                }
                return sum;
            }
        }
    }
    if let Some(inner) = up.strip_prefix("MEDIA(").and_then(|s| s.strip_suffix(')')) {
        if let Some((a, b)) = inner.split_once(':') {
            if let (Some((c1, r1)), Some((c2, r2))) = (parse_cell_ref(a), parse_cell_ref(b)) {
                let mut sum = 0i64;
                let mut cnt = 0i64;
                for r in r1.min(r2)..=r1.max(r2) {
                    for c in c1.min(c2)..=c1.max(c2) {
                        sum += eval_cell_num(cells, c, r, depth + 1);
                        cnt += 1;
                    }
                }
                return if cnt > 0 { sum / cnt } else { 0 };
            }
        }
    }
    for (op, sym) in [(0, '+'), (1, '-'), (2, '*'), (3, '/')] {
        if let Some((lhs, rhs)) = up.split_once(sym) {
            let lv = parse_cell_ref(lhs).map(|(c, r)| eval_cell_num(cells, c, r, depth + 1)).unwrap_or_else(|| lhs.trim().parse().unwrap_or(0));
            let rv = parse_cell_ref(rhs).map(|(c, r)| eval_cell_num(cells, c, r, depth + 1)).unwrap_or_else(|| rhs.trim().parse().unwrap_or(0));
            return match op {
                0 => lv + rv,
                1 => lv - rv,
                2 => lv * rv,
                _ => if rv != 0 { lv / rv } else { 0 },
            };
        }
    }
    0
}

impl Desktop {
    // ---- #1 YASMIN CALC (PLANILHA ELETRONICA ESTILO EXCEL) ----

    pub fn is_calc_active(&self) -> bool {
        !self.menu_open && self.dialog.is_none() && self.top_visible_window() == Some(WindowId::CalcSheet)
    }

    pub fn handle_calc_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        if !self.is_calc_active() { return false; }
        let idx = self.calc_sel.1 * CALC_COLS + self.calc_sel.0;
        if idx >= self.calc_cells.len() { return false; }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if self.calc_cells[idx].len() < 18 {
                    self.calc_cells[idx].push(c);
                    self.redraw_all(sh);
                }
                true
            }
            KeyEvent::Backspace => {
                self.calc_cells[idx].pop();
                self.redraw_all(sh);
                true
            }
            KeyEvent::Enter => {
                self.calc_sel.1 = (self.calc_sel.1 + 1) % CALC_ROWS;
                self.redraw_all(sh);
                true
            }
            KeyEvent::Tab => {
                self.calc_sel.0 = (self.calc_sel.0 + 1) % CALC_COLS;
                self.redraw_all(sh);
                true
            }
            _ => false,
        }
    }

    pub(super) fn draw_calc_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Barra verde estilo Microsoft Excel 2007/Vista
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 28, (32, 128, 72), (18, 92, 48));
        self.draw_text_shadow_bold(bx + 12, by + 7, "Yasmin Calc (Planilha .CSV)", 12, (255, 255, 255), 220);

        let btns = ["Salvar CSV", "Abrir CSV", "Limpar"];
        let mut cx = bx + bw.saturating_sub(268);
        for b in btns {
            self.fill_rect_alpha(cx, by + 4, 82, 22, (255, 255, 255), 42);
            self.draw_text_shadow(cx + 10, by + 8, b, 11, (255, 255, 255), 74);
            cx += 88;
        }

        // Barra de Formulas (fx)
        let fy = by + 30;
        let bg_bar = if self.dark_theme { (28, 36, 48) } else { (242, 247, 252) };
        let fg_txt = if self.dark_theme { (236, 244, 252) } else { (20, 42, 68) };
        self.fill_rect(bx + 1, fy, bw.saturating_sub(2), 26, bg_bar);
        let col_ch = (b'A' + self.calc_sel.0 as u8) as char;
        let sel_idx = self.calc_sel.1 * CALC_COLS + self.calc_sel.0;
        let raw_val = self.calc_cells.get(sel_idx).cloned().unwrap_or_default();
        let fx_str = format!("{}{}   fx: {}|", col_ch, self.calc_sel.1 + 1, raw_val);
        self.draw_text_bold(bx + 12, fy + 6, &fx_str, 12, fg_txt, bw - 24);

        // Grade de Celulas A..E x 1..8
        let gy = fy + 28;
        let row_hdr_w = 34usize;
        let col_w = (bw.saturating_sub(row_hdr_w + 16)) / CALC_COLS;
        let row_h = 26usize;

        // Cabecalho das Colunas
        let hdr_bg = if self.dark_theme { (38, 50, 66) } else { (226, 236, 246) };
        self.fill_rect(bx + 8, gy, row_hdr_w + col_w * CALC_COLS, row_h, hdr_bg);
        for c in 0..CALC_COLS {
            let mut cl = StackStr::<4>::new();
            let _ = cl.write_char((b'A' + c as u8) as char);
            let x = bx + 8 + row_hdr_w + c * col_w;
            self.draw_text_bold(x + col_w / 2 - 4, gy + 6, cl.as_str(), 12, fg_txt, col_w);
        }

        let cells_snap = self.calc_cells.clone();
        let cell_bg = if self.dark_theme { (20, 26, 36) } else { (255, 255, 255) };
        let grid_col = if self.dark_theme { (58, 72, 92) } else { (206, 218, 230) };

        for r in 0..CALC_ROWS {
            let ry = gy + (r + 1) * row_h;
            if ry + row_h > by + bh.saturating_sub(24) { break; }
            self.fill_rect(bx + 8, ry, row_hdr_w, row_h, hdr_bg);
            let mut rl = StackStr::<4>::new();
            let _ = write!(rl, "{}", r + 1);
            self.draw_text_bold(bx + 18, ry + 6, rl.as_str(), 11, fg_txt, 24);

            for c in 0..CALC_COLS {
                let x = bx + 8 + row_hdr_w + c * col_w;
                let selected = self.calc_sel == (c, r);
                self.fill_rect(x, ry, col_w, row_h, if selected { (34, 146, 82) } else { grid_col });
                self.fill_rect(x + 1, ry + 1, col_w - 2, row_h - 2, cell_bg);

                let raw = &cells_snap[r * CALC_COLS + c];
                let disp = if raw.trim_start().starts_with('=') {
                    format!("{}", eval_cell_num(&cells_snap, c, r, 0))
                } else {
                    raw.clone()
                };
                let tcol = if r == 0 || raw.trim_start().starts_with('=') {
                    if self.dark_theme { (114, 232, 168) } else { (18, 98, 52) }
                } else {
                    fg_txt
                };
                self.draw_text_aa(x + 6, ry + 6, &disp, 11, tcol, col_w.saturating_sub(10));
            }
        }

        let foot_y = by + bh.saturating_sub(22);
        self.fill_rect(bx + 1, foot_y, bw.saturating_sub(2), 21, bg_bar);
        self.draw_text_aa(bx + 12, foot_y + 4, "Clique em uma célula e digite valores ou fórmulas (=SOMA(D2:D4), =MEDIA(D2:D4), =B2*C2)", 10, fg_txt, bw - 24);
    }

    pub(super) fn handle_calc_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, bw: usize, sh: &Shell) {
        if my >= by && my < by + 30 {
            let start_x = bx + bw.saturating_sub(268);
            if mx >= start_x && mx < start_x + 82 {
                // Salvar CSV em C:\YASMIN\PLANILHA.CSV
                let mut csv = String::new();
                for r in 0..CALC_ROWS {
                    for c in 0..CALC_COLS {
                        if c > 0 { csv.push(','); }
                        csv.push_str(&self.calc_cells[r * CALC_COLS + c]);
                    }
                    csv.push('\n');
                }
                let root = fat32::root_cluster();
                let ydir = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir).map(|e| e.first_cluster).unwrap_or(root);
                let _ = fat32::save_file_exact(ydir, "PLANILHA.CSV", csv.as_bytes());
                self.show_toast("Yasmin Calc", "Planilha salva em C:\\YASMIN\\PLANILHA.CSV!");
                self.redraw_all(sh);
                return;
            } else if mx >= start_x + 88 && mx < start_x + 170 {
                // Abrir CSV
                let root = fat32::root_cluster();
                if let Some(yd) = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir) {
                    if let Some(f) = fat32::find_entry(yd.first_cluster, "PLANILHA.CSV") {
                        if let Ok(bytes) = fat32::read_file(&f, 8192) {
                            if let Ok(txt) = core::str::from_utf8(&bytes) {
                                for (r, line) in txt.lines().take(CALC_ROWS).enumerate() {
                                    for (c, val) in line.split(',').take(CALC_COLS).enumerate() {
                                        self.calc_cells[r * CALC_COLS + c] = val.trim().to_string();
                                    }
                                }
                                self.show_toast("Yasmin Calc", "C:\\YASMIN\\PLANILHA.CSV carregada!");
                            }
                        }
                    }
                }
                self.redraw_all(sh);
                return;
            } else if mx >= start_x + 176 && mx < start_x + 258 {
                for cell in self.calc_cells.iter_mut() { cell.clear(); }
                self.redraw_all(sh);
                return;
            }
        }

        let gy = by + 30 + 28;
        let row_hdr_w = 34usize;
        let col_w = (bw.saturating_sub(row_hdr_w + 16)) / CALC_COLS;
        let row_h = 26usize;
        if mx >= bx + 8 + row_hdr_w && my >= gy + row_h {
            let c = (mx - (bx + 8 + row_hdr_w)) / col_w.max(1);
            let r = (my - (gy + row_h)) / row_h;
            if c < CALC_COLS && r < CALC_ROWS {
                self.calc_sel = (c, r);
                self.redraw_all(sh);
            }
        }
    }

    // ---- #6 GERENCIADOR DE DISCOS E PARTICOES GPT ----

    pub(super) fn draw_disk_manager_content(&mut self, bx: usize, by: usize, bw: usize, _bh: usize) {
        self.draw_vista_command_bar(bx, by, bw, "Gerenciador de Discos   •   Tabela UEFI GPT & Controladoras");
        let bg = if self.dark_theme { (20, 26, 36) } else { (255, 255, 255) };
        let fg = if self.dark_theme { (232, 242, 252) } else { (22, 48, 76) };
        self.fill_rect(bx + 1, by + 28, bw.saturating_sub(2), 310, bg);

        let cy = by + 38;
        let ctrl_s = format!(
            "Controladoras: SATA AHCI={}  |  NVMe SSD={}  |  C:\\ Montado={}",
            ahci::active_port().is_some(),
            nvme::is_active(),
            fat32::is_mounted()
        );
        self.draw_text_bold(bx + 16, cy, &ctrl_s, 12, fg, bw - 32);

        let parts = partition::scan_disk();
        let map_y = cy + 28;
        let map_w = bw.saturating_sub(32);
        self.draw_text_bold(bx + 16, map_y, "Mapa Visual de Partições (Disco 0 — GPT):", 11, fg, map_w);

        let bar_y = map_y + 20;
        let mut xcur = bx + 16;
        let colors = [(46, 128, 206), (42, 158, 92), (146, 86, 204)];
        for (i, p) in parts.iter().take(3).enumerate() {
            let pw = if i == 0 { map_w / 3 } else { (map_w * 2) / 3 - 4 };
            let col = colors[i % colors.len()];
            self.fill_vgrad(xcur, bar_y, pw, 54, col, (col.0 / 2, col.1 / 2, col.2 / 2));
            let lbl = format!("{} ({} MB)", p.name, p.size_mb());
            self.draw_text_shadow_bold(xcur + 10, bar_y + 10, &lbl, 11, (255, 255, 255), pw - 14);
            self.draw_text_shadow(xcur + 10, bar_y + 30, if p.is_fat32 { "FAT32 Saudável" } else { p.type_name.as_str() }, 10, (230, 246, 255), pw - 14);
            xcur += pw + 4;
        }
        if parts.is_empty() {
            self.fill_rect(bx + 16, bar_y, map_w, 54, (72, 86, 102));
            self.draw_text_shadow(bx + 28, bar_y + 18, "Nenhuma partição GPT encontrada (Modo Live ISO).", 12, (255, 255, 255), map_w - 24);
        }

        let d_y = bar_y + 70;
        let d_sum = extra_fs::drive_d_summary();
        self.draw_text_bold(bx + 16, d_y, "Unidades Removíveis / Secundárias:", 11, fg, map_w);
        self.draw_text_aa(bx + 16, d_y + 20, &d_sum, 11, fg, map_w);

        let btn_y = d_y + 56;
        self.fill_vgrad(bx + 16, btn_y, 260, 32, (74, 168, 238), (28, 108, 182));
        self.draw_text_shadow_bold(bx + 32, btn_y + 9, "Instalar / Reparar Boot UEFI (GPT)", 12, (255, 255, 255), 240);
    }

    pub(super) fn handle_disk_manager_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, sh: &Shell) {
        let btn_y = by + 38 + 28 + 20 + 70 + 56;
        if mx >= bx + 16 && mx < bx + 276 && my >= btn_y && my < btn_y + 32 {
            match installer::install_system_layout() {
                Ok(logs) => self.show_toast("Disk Manager UEFI", &format!("Boot UEFI gravado ({} etapas OK)!", logs.len())),
                Err(e) => self.show_toast("Disk Manager", e),
            }
            self.redraw_all(sh);
        }
    }

    // ---- #5 YASMIN WORDPAD (EDITOR RICH TEXT FORMATADO .MD) ----

    pub fn is_wordpad_active(&self) -> bool {
        !self.menu_open && self.dialog.is_none() && self.top_visible_window() == Some(WindowId::WordPad)
    }

    pub fn handle_wordpad_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        if !self.is_wordpad_active() { return false; }
        if self.wordpad_lines.is_empty() { self.wordpad_lines.push(String::new()); }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if let Some(last) = self.wordpad_lines.last_mut() {
                    if last.len() < 64 { last.push(c); }
                }
                self.redraw_all(sh);
                true
            }
            KeyEvent::Backspace => {
                if let Some(last) = self.wordpad_lines.last_mut() {
                    if last.pop().is_none() && self.wordpad_lines.len() > 1 {
                        self.wordpad_lines.pop();
                    }
                }
                self.redraw_all(sh);
                true
            }
            KeyEvent::Enter => {
                if self.wordpad_lines.len() < 16 {
                    self.wordpad_lines.push(String::new());
                }
                self.redraw_all(sh);
                true
            }
            _ => false,
        }
    }

    pub(super) fn draw_wordpad_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Barra azul estilo WordPad Vista
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 30, (44, 108, 178), (24, 72, 134));
        self.draw_text_shadow_bold(bx + 12, by + 8, "Yasmin WordPad (Rich Text)", 12, (255, 255, 255), 210);

        let btns = ["+ Título H1", "Negrito", "Cor", "Salvar .MD"];
        let mut cx = bx + bw.saturating_sub(320);
        for b in btns {
            self.fill_rect_alpha(cx, by + 4, 74, 22, (255, 255, 255), 42);
            self.draw_text_shadow(cx + 8, by + 8, b, 10, (255, 255, 255), 66);
            cx += 78;
        }

        let paper_bg = if self.dark_theme { (20, 26, 36) } else { (255, 255, 255) };
        let fg_base = match self.wordpad_color {
            1 => (22, 94, 178),
            2 => (186, 42, 42),
            _ => if self.dark_theme { (236, 244, 252) } else { (24, 34, 48) },
        };
        self.fill_rect(bx + 1, by + 32, bw.saturating_sub(2), bh.saturating_sub(34), paper_bg);

        let lines = self.wordpad_lines.clone();
        let mut y = by + 44;
        for (i, line) in lines.iter().enumerate() {
            if y + 24 >= by + bh { break; }
            let is_last = i + 1 == lines.len();
            let disp = if is_last { format!("{}|", line) } else { line.clone() };
            if let Some(h1) = disp.strip_prefix("# ") {
                self.draw_text_bold(bx + 18, y, h1, 18, (22, 92, 168), bw - 36);
                y += 28;
            } else if let Some(btxt) = disp.strip_prefix("**") {
                self.draw_text_bold(bx + 18, y, btxt, 13, fg_base, bw - 36);
                y += 22;
            } else {
                self.draw_text_aa(bx + 18, y, &disp, 13, fg_base, bw - 36);
                y += 22;
            }
        }
    }

    pub(super) fn handle_wordpad_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, bw: usize, sh: &Shell) {
        if my >= by && my < by + 32 {
            let sx = bx + bw.saturating_sub(320);
            if mx >= sx && mx < sx + 74 {
                self.wordpad_lines.push(String::from("# Novo Título"));
            } else if mx >= sx + 78 && mx < sx + 152 {
                self.wordpad_lines.push(String::from("**Texto em Negrito"));
            } else if mx >= sx + 156 && mx < sx + 230 {
                self.wordpad_color = (self.wordpad_color + 1) % 3;
            } else if mx >= sx + 234 && mx < sx + 308 {
                let txt = self.wordpad_lines.join("\n");
                let root = fat32::root_cluster();
                let ydir = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir).map(|e| e.first_cluster).unwrap_or(root);
                let _ = fat32::save_file_exact(ydir, "DOCUMENTO.MD", txt.as_bytes());
                self.show_toast("Yasmin WordPad", "Salvo em C:\\YASMIN\\DOCUMENTO.MD!");
            }
            self.redraw_all(sh);
        }
    }
}
