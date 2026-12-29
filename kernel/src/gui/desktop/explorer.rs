use super::overlay::{ContextAction, ContextItem};
use super::{
    Desktop, DirEntry, ExplorerState, KeyEvent, Shell, WinMessageBox, WindowId, WindowRect, fat32,
    gfx, qoi,
};
use alloc::{format, string::String, vec, vec::Vec};

#[derive(Clone, Default)]
pub(super) struct View {
    pub(super) history: Vec<String>,
    current: usize,
    query: String,
    searching: bool,
    editing_addr: bool,
    addr_input: String,
    addr_select_all: bool,
    addr_error: Option<String>,
    mode: u8,
    pub(super) selected: Option<usize>,
    click_tick: u64,
    column: usize,
    descending: bool,
    visible: Vec<usize>,
    hover: Option<usize>,
    hot_command: Option<usize>,
}

struct Crumb {
    x: usize,
    w: usize,
    name: String,
    path: String,
    ellipsis: bool,
}

fn normalize_explorer_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().replace('/', "\\");
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_uppercase();
        if drive != 'C' && drive != 'D' {
            return None;
        }
        let rest = trimmed[2..].trim_matches('\\');
        if rest.is_empty() {
            return Some(format!("{}:\\", drive));
        }
        let mut out = format!("{}:", drive);
        for seg in rest.split('\\').filter(|s| !s.is_empty() && *s != ".") {
            out.push('\\');
            out.push_str(seg);
        }
        return Some(out);
    }
    None
}
pub(super) struct FilePreview {
    directory: u32,
    entry: DirEntry,
    image: Option<qoi::RgbaImage>,
}

fn preview_size(bytes:&[u8], ext:&str)->Option<(u32,u32)> {
    let be=|i| Some(u32::from_be_bytes(bytes.get(i..i+4)?.try_into().ok()?));
    let le=|i| Some(u32::from_le_bytes(bytes.get(i..i+4)?.try_into().ok()?));
    match ext{
        "PNG"=>Some((be(16)?,be(20)?)),
        "QOI"=>Some((be(4)?,be(8)?)),
        "BMP"=>Some((le(18)?,(le(22)? as i32).unsigned_abs())),
        _=>None,
    }
}

fn kind(e: &DirEntry) -> &'static str {
    if e.is_dir {
        return "Pasta de arquivos";
    }
    match e
        .name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase()
        .as_str()
    {
        "ELF" => "Aplicativo Linux",
        "EXE" => "Aplicativo Windows",
        "TXT" => "Documento de texto",
        "ZIP" => "Pasta compactada",
        "JPG" | "JPEG" | "PNG" | "BMP" | "QOI" => "Imagem",
        "WAV" | "MP3" => "Arquivo de áudio",
        "INI" | "CFG" => "Configuração",
        "BAS" => "Código BASIC",
        "CSV" => "Planilha",
        _ => "Arquivo",
    }
}
impl ExplorerState {
    pub(super) fn recent_paths(&self) -> Vec<String> {
        self.view.history.iter()
            .rev()
            .filter(|path| *path != &self.cwd_path)
            .take(6)
            .cloned()
            .collect()
    }

    pub(super) fn open_recent_path(&mut self, index: usize) -> bool {
        let Some(path) = self.recent_paths().get(index).cloned() else {
            return false;
        };
        self.navigate(&path)
    }

    pub(super) fn sync_view(&mut self) {
        let v = &mut self.view;
        if v.history.get(v.current) != Some(&self.cwd_path) {
            v.history.truncate(v.current + 1);
            v.history.push(self.cwd_path.clone());
            if v.history.len() > 32 {
                v.history.remove(0);
            }
            v.current = v.history.len() - 1;
            v.query.clear();
            v.searching = false;
            v.editing_addr = false;
            v.addr_select_all = false;
            v.addr_error = None;
        }
        self.view.selected=None;
        self.filter_entries();
    }
    fn label(&self, e: &DirEntry) -> String {
        if e.name == ".." {
            return "Pasta superior".into();
        }
        if !e.is_dir && self.cwd_path.eq_ignore_ascii_case("C:\\RECYCLE") {
            crate::fs::recycle::label(e)
        } else {
            e.name.clone()
        }
    }
    fn filter_entries(&mut self) {
        let q = self.view.query.to_uppercase();
        let mut ids: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| q.is_empty() || self.label(e).to_uppercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
        let v = &mut self.view;
        if v.column != 0 {
            ids.sort_unstable_by(|&a, &b| {
                let (a, b) = (&self.entries[a], &self.entries[b]);
                let cmp = match v.column {
                    2 => kind(a).cmp(kind(b)),
                    3 => a.size.cmp(&b.size),
                    _ => a.name.cmp(&b.name),
                }
                .then(a.name.cmp(&b.name));
                (b.name == "..")
                    .cmp(&(a.name == ".."))
                    .then(b.is_dir.cmp(&a.is_dir))
                    .then(if v.descending { cmp.reverse() } else { cmp })
            });
        }
        v.selected = v.selected.filter(|id| ids.contains(id));
        v.click_tick = 0;
        v.visible = ids;
        v.hover = None;
        self.scroll_offset = 0;
    }
    fn navigate(&mut self, path: &str) -> bool {
        if path.starts_with("D:") {
            self.cwd_path = path.into();
            self.refresh();
            return true;
        }
        let Ok(dir) = fat32::directory(&path.replace('\\', "/")) else {
            return false;
        };
        self.cwd_path = path.into();
        self.cwd_cluster = dir;
        self.refresh();
        true
    }
    fn step(&mut self, delta: isize) {
        let old = self.view.current;
        let pos = old.saturating_add_signed(delta);
        if pos == old { return; }
        if let Some(path) = self.view.history.get(pos).cloned() {
            self.view.current = pos;
            if !self.navigate(&path) {
                self.view.current = old;
            } else if !self.view.query.is_empty() {
                self.view.query.clear();
                self.filter_entries();
            }
        }
    }
}
const COMMANDS: [(&str, usize); 6] = [
    ("Organizar", 87),
    ("Modos de Exibição", 136),
    ("Nova pasta", 89),
    ("Atualizar", 74),
    ("Lixeira", 63),
    ("Unidades", 78),
];
const LINKS: [&str; 6] = [
    "Computador",
    "Linux",
    "Windows",
    "Yasmin OS",
    "Lixeira",
    "Unidade (D:)",
];
struct Layout {
    x: usize,
    y: usize,
    w: usize,
    nav: usize,
    list: usize,
    width: usize,
    top: usize,
    foot: usize,
    cols: usize,
    row: usize,
    rows: usize,
    details: usize,
}
impl Layout {
    fn new(x: usize, y: usize, w: usize, h: usize, mode: u8) -> Self {
        let details = if w >= 690 && h >= 285 { 181 } else { 0 };
        let nav = 162.min(w / 3);
        let list = x + nav + 2;
        let width = w.saturating_sub(nav + 19 + details);
        let foot = y + h.saturating_sub(if h >= 385 { 74 } else { 51 });
        let top = y + if mode == 0 { 55 } else { 34 };
        let (cols,mut row): (usize, usize) = match mode { 1=>((width/150).max(1),27),2=>((width/112).max(1),86),_=>(1,26) };
        if mode == 2 { row = row.min(foot.saturating_sub(top).max(1)); }
        let rows = foot.saturating_sub(top) / row;
        Self {
            x,
            y,
            w,
            nav,
            list,
            width,
            top,
            foot,
            cols,
            row,
            rows,
            details,
        }
    }
    fn limit(&self, n: usize) -> usize {
        n.div_ceil(self.cols).saturating_sub(self.rows)
    }
    fn cell(&self, i: usize) -> WindowRect {
        let w = self.width / self.cols;
        WindowRect {
            x: self.list + (i % self.cols) * w,
            y: self.top + i / self.cols * self.row,
            w,
            h: self.row,
        }
    }
    fn command(&self, i: usize) -> WindowRect {
        let x = self.x + 5 + COMMANDS[..i].iter().map(|c| c.1).sum::<usize>();
        WindowRect {
            x,
            y: self.y + 3,
            w: COMMANDS[i].1,
            h: 24,
        }
    }
    fn link(&self, i: usize) -> WindowRect {
        WindowRect {
            x: self.x + 5,
            y: self.y + 66 + i * 28,
            w: self.nav - 9,
            h: 27,
        }
    }
    fn tree_item(&self, i: usize) -> Option<WindowRect> {
        let header = self.y + 247;
        let y = header + 30 + i * 24;
        (header + 95 < self.foot && y + 23 < self.foot).then_some(WindowRect {
            x: self.x + 2, y, w: self.nav.saturating_sub(2), h: 24,
        })
    }
    fn column(&self, i: usize) -> WindowRect {
        let points = [0, self.width * 48 / 100, self.width * 78 / 100, self.width];
        WindowRect {
            x: self.list + points[i],
            y: self.y + 30,
            w: points[i + 1] - points[i],
            h: 24,
        }
    }
}
impl Desktop {
    fn explorer_layout(&self, r: WindowRect) -> Layout {
        let top = self.window_top_chrome_h(WindowId::Explorer);
        Layout::new(
            r.x + 8,
            r.y + top,
            r.w.saturating_sub(16),
            r.h.saturating_sub(top + 8),
            self.explorer.view.mode,
        )
    }
    pub(super) fn select_explorer_entry(&mut self,idx:usize)->bool {
        let v=&mut self.explorer.view;
        v.searching = false;
        v.editing_addr = false;
        v.addr_select_all = false;
        v.addr_error = None;
        let now=crate::arch::idt::ticks();
        let open=v.selected==Some(idx) && v.click_tick!=0 && now.saturating_sub(v.click_tick)<=48;
        v.selected=Some(idx);
        v.click_tick=if open {0}else{now};
        open
    }

    pub(super) fn explorer_entry_at(&self, r: WindowRect, x: usize, y: usize) -> Option<usize> {
        let l = self.explorer_layout(r);
        if l.w < 310 || l.foot < l.y + 119 { return None; }
        let cw = l.width / l.cols;
        if cw == 0
            || x < l.list
            || x >= l.list + cw * l.cols
            || y < l.top
            || y >= l.top + l.rows * l.row
        {
            return None;
        }
        let n = (self.explorer.scroll_offset + (y - l.top) / l.row) * l.cols + (x - l.list) / cw;
        self.explorer.view.visible.get(n).copied()
    }
    pub(super) fn explorer_hover(&mut self, x: usize, y: usize, sh: &Shell) {
        let id = self.explorer_entry_at(self.rects[0], x, y);
        let layout = self.explorer_layout(self.rects[0]);
        let hot = (0..COMMANDS.len()).find(|&i| layout.command(i).contains(x, y));
        if self.explorer.view.hover != id || hot != self.explorer.view.hot_command {
            self.explorer.view.hot_command = hot;
            self.explorer.view.hover = id;
            self.redraw_all(sh);
        }
    }
    pub(super) fn explorer_scroll(&mut self, delta: i8, sh: &Shell) {
        let max = self
            .explorer_layout(self.rects[0])
            .limit(self.explorer.view.visible.len());
        self.explorer.scroll_offset = self
            .explorer
            .scroll_offset
            .saturating_add_signed(delta.signum() as isize)
            .min(max);
        self.explorer.view.hover = None;
        self.redraw_all(sh);
    }
    fn open_address_edit(&mut self) {
        let current = self.explorer.cwd_path.clone();
        let v = &mut self.explorer.view;
        v.searching = false;
        v.editing_addr = true;
        v.addr_input = current;
        v.addr_select_all = true;
        v.addr_error = None;
    }
    pub(super) fn explorer_search_key(&mut self, key: KeyEvent, sh: &mut Shell) -> bool {
        if matches!(key, KeyEvent::FocusAddress) {
            self.open_address_edit();
            self.redraw_all(sh);
            return true;
        }
        if self.explorer.view.editing_addr {
            match key {
                KeyEvent::Char(c) if !c.is_control() => {
                    let v = &mut self.explorer.view;
                    if v.addr_select_all {
                        v.addr_input.clear();
                        v.addr_select_all = false;
                    }
                    if v.addr_input.len() < 128 {
                        v.addr_input.push(c);
                    }
                    v.addr_error = None;
                }
                KeyEvent::Backspace => {
                    let v = &mut self.explorer.view;
                    if v.addr_select_all {
                        v.addr_input.clear();
                        v.addr_select_all = false;
                    } else {
                        v.addr_input.pop();
                    }
                    v.addr_error = None;
                }
                KeyEvent::Escape => {
                    let v = &mut self.explorer.view;
                    v.editing_addr = false;
                    v.addr_select_all = false;
                    v.addr_error = None;
                }
                KeyEvent::Enter => {
                    let raw = self.explorer.view.addr_input.clone();
                    if let Some(norm) = normalize_explorer_path(&raw) {
                        if self.explorer.navigate(&norm) {
                            let v = &mut self.explorer.view;
                            v.editing_addr = false;
                            v.addr_select_all = false;
                            v.addr_error = None;
                        } else {
                            self.explorer.view.addr_error = Some("Pasta não encontrada".into());
                            self.explorer.view.addr_select_all = false;
                        }
                    } else {
                        self.explorer.view.addr_error = Some("Caminho inválido (use C:\\...)".into());
                        self.explorer.view.addr_select_all = false;
                    }
                }
                _ => return true,
            }
            self.redraw_all(sh);
            return true;
        }
        if !self.explorer.view.searching {
            return self.explorer_selection_key(key, sh);
        }
        let v = &mut self.explorer.view;
        match key {
            KeyEvent::Char(c) if !c.is_control() => {
                if v.query.len() < 40 {
                    v.query.push(c);
                }
            }
            KeyEvent::Backspace => {
                v.query.pop();
            }
            KeyEvent::Escape => {
                v.query.clear();
                v.searching = false;
            }
            KeyEvent::Enter => v.searching = false,
            _ => return false,
        }
        self.explorer.filter_entries();
        self.redraw_all(sh);
        true
    }
    fn explorer_selection_key(&mut self, key: KeyEvent, sh: &mut Shell) -> bool {
        if matches!(key, KeyEvent::Enter) {
            if let Some(index) = self.explorer.view.selected {
                self.execute_context_action(ContextAction::ExplorerOpenEntry(index), sh);
                return true;
            }
            return false;
        }
        if !matches!(key, KeyEvent::Up | KeyEvent::Down) {
            return false;
        }

        let layout = self.explorer_layout(self.rects[0]);
        let explorer = &mut self.explorer;
        let view = &mut explorer.view;
        if view.visible.is_empty() || layout.rows == 0 {
            return true;
        }

        let last = view.visible.len() - 1;
        let selected = view
            .selected
            .and_then(|id| view.visible.iter().position(|&entry| entry == id));
        let first_visible = (explorer.scroll_offset * layout.cols).min(last);
        let next = match (key, selected) {
            (KeyEvent::Up, Some(index)) if index >= layout.cols => index - layout.cols,
            (KeyEvent::Down, Some(index)) if index / layout.cols < last / layout.cols => {
                (index + layout.cols).min(last)
            }
            (_, Some(index)) => index,
            (_, None) => first_visible,
        };

        view.selected = Some(view.visible[next]);
        view.click_tick = 0;
        view.hover = None;
        let row = next / layout.cols;
        let first_row_for_selection = (row + 1).saturating_sub(layout.rows);
        explorer.scroll_offset = explorer.scroll_offset.clamp(first_row_for_selection, row);
        self.redraw_all(sh);
        true
    }

    pub(super) fn explorer_title(&self) -> String {
        let name = self
            .explorer
            .cwd_path
            .rsplit('\\')
            .next()
            .filter(|n| !n.is_empty())
            .unwrap_or("Computador");
        if self.explorer_tabs.is_empty() {
            name.into()
        } else {
            format!(
                "{}   •   Aba {} de {}",
                name,
                self.explorer_tab + 1,
                self.explorer_tabs.len() + 1
            )
        }
    }
    fn crumbs(&mut self, r: WindowRect) -> Vec<Crumb> {
        let path = &self.explorer.cwd_path;
        let mut parts = vec![(String::from("Computador"), String::from("C:\\"))];
        let mut full = String::from(&path[..2]);
        parts.push((
            if path.starts_with('D') {
                "Unidade (D:)".into()
            } else {
                "Disco Local (C:)".into()
            },
            format!("{}\\", full),
        ));
        for part in path[2..].split('\\').filter(|s| !s.is_empty()) {
            full.push('\\');
            full.push_str(part);
            parts.push((String::from(part), full.clone()));
        }
        let sx = r.x + r.w - 10 - 196.min(r.w / 4);
        let ax = r.x + 69;
        let avail = (sx.saturating_sub(35)).saturating_sub(ax + 26);
        let px = self.scale_px(12) as u16;
        let ell_w = self.font.measure_width("...", px) + 18;
        let total = parts.len();
        let mut space = avail;
        let mut rows = Vec::new();
        for (name, path) in parts.into_iter().rev() {
            let width = self.font.measure_width(&name, px) + 20;
            if width > space && !rows.is_empty() {
                break;
            }
            rows.push(Crumb {
                x: 0,
                w: width.min(space.max(24)),
                name,
                path,
                ellipsis: false,
            });
            space = space.saturating_sub(width);
        }
        let hidden = rows.len() < total;
        if hidden {
            while rows.len() > 1 && rows.iter().map(|c| c.w).sum::<usize>() + ell_w > avail {
                rows.pop();
            }
            if let Some(last) = rows.first_mut() {
                last.w = last.w.min(avail.saturating_sub(ell_w));
            }
            rows.push(Crumb {
                x: 0,
                w: ell_w.min(avail),
                name: String::from("..."),
                path: self.explorer.cwd_path.clone(),
                ellipsis: true,
            });
        }
        rows.reverse();
        let mut x = ax + 25;
        for row in &mut rows {
            row.x = x;
            x += row.w;
        }
        rows
    }
    // Keep the insertion point visible without splitting UTF-8 characters.
    fn explorer_edit_tail<'a>(&mut self, text: &'a str, width: usize) -> &'a str {
        let px = self.scale_px(12) as u16;
        let mut used = 0;
        let mut start = text.len();
        for (index, ch) in text.char_indices().rev() {
            used += self.font.get_glyph_ex(ch, px, false).advance.max(0) as usize;
            if used > width { break; }
            start = index;
        }
        &text[start..]
    }

    pub(super) fn draw_explorer_navigation(&mut self, r: WindowRect) {
        let y = r.y + self.window_top_chrome_h(WindowId::Explorer) - 32;
        let sx = r.x + r.w - 10 - 196.min(r.w / 4);
        let ax = r.x + 69;
        let active = self.explorer.view.searching;
        let editing_addr = self.explorer.view.editing_addr;
        let addr_sel = self.explorer.view.addr_select_all;
        let addr_input = self.explorer.view.addr_input.clone();
        let q = self.explorer.view.query.clone();
        let can_back = self.explorer.view.current > 0;
        let can_forward = self.explorer.view.current + 1 < self.explorer.view.history.len();
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        for i in 0..2 {
            let bx = r.x + 9 + 28 * i;
            let enabled = if i == 0 { can_back } else { can_forward };
            let hot = enabled && (bx..bx + 26).contains(&self.cursor_x) && (y.saturating_sub(1)..y + 25).contains(&self.cursor_y);
            if aurora {
                let pressed = hot && self.aurora_control_pressed(WindowRect { x: bx, y: y.saturating_sub(1), w: 26, h: 26 });
                if hot || !enabled {
                    let fill = if !enabled { pal.surface_alt } else if pressed { gfx::lerp_rgb(pal.accent_soft, pal.accent, 92) } else { pal.accent_soft };
                    self.fill_aurora_round_rect(bx, y.saturating_sub(1), 26, 26, fill, if enabled { 210 } else { 128 }, 6);
                }
            } else if hot {
                self.fill_rect_alpha(bx, y.saturating_sub(1), 26, 26, (148, 214, 255), 96);
            }
        }
        for (i, icon) in [&self.theme.nav_back, &self.theme.nav_fwd]
            .iter()
            .enumerate()
        {
            let bx = r.x + 9 + 28 * i;
            qoi::blit_fit(
                self.back_buf,
                self.width,
                self.height,
                icon,
                bx,
                y - 1,
                26,
                26,
            );
        }
        if aurora {
            for (i, enabled) in [can_back, can_forward].into_iter().enumerate() {
                if !enabled {
                    let bx = r.x + 9 + 28 * i;
                    self.fill_rect_alpha(bx, y.saturating_sub(1), 26, 26, pal.window_bg, 112);
                }
            }
        }
        for (x, w, focus) in [(ax, sx - ax - 6, editing_addr), (sx, r.x + r.w - sx - 10, active)] {
            if aurora {
                let inset = if focus { 2 } else { 1 };
                self.fill_rect(x, y, w, 24, if focus { pal.border_focus } else { pal.border });
                self.fill_rect(x + inset, y + inset, w.saturating_sub(inset * 2), 24 - inset * 2, pal.surface);
            } else {
                let border_col = if focus {
                    (124, 78, 224)
                } else {
                    (27, 60, 87)
                };
                let bg_col = if self.dark_theme && focus {
                    (28, 24, 42)
                } else {
                    (248, 253, 255)
                };
                self.fill_rect_alpha(x, y, w, 24, border_col, 210);
                self.fill_rect_alpha(x + 1, y + 1, w - 2, 22, bg_col, 240);
                if focus {
                    self.fill_rect_alpha(x + 1, y + 21, w - 2, 2, (152, 108, 242), 180);
                } else {
                    self.fill_rect_alpha(x + 2, y + 2, w - 4, 1, (124, 152, 165), 100);
                }
            }
        }
        qoi::blit_fit(
            self.back_buf,
            self.width,
            self.height,
            &self.theme.computer,
            ax + 4,
            y + 3,
            18,
            18,
        );
        if editing_addr {
            let max_w = sx.saturating_sub(ax + 64);
            let tx = ax + 26;
            let text_col = if aurora { pal.text } else if self.dark_theme { (245, 242, 255) } else { (20, 18, 36) };
            let shown = if addr_sel {
                let tw = self.font.measure_width(&addr_input, self.scale_px(12) as u16).min(max_w);
                self.fill_rect_alpha(tx - 2, y + 3, tw + 4, 18, if aurora { pal.selection() } else { (124, 78, 224) }, 255);
                addr_input.clone()
            } else {
                format!("{}|", addr_input)
            };
            let draw_col = if addr_sel && !aurora { (255, 255, 255) } else { text_col };
            let visible = self.explorer_edit_tail(&shown, max_w);
            self.draw_text_aa(tx, y + 5, visible, 12, draw_col, max_w);
        } else {
            let crumbs = self.crumbs(r);
            let last_idx = crumbs.len().saturating_sub(1);
            for (ci, c) in crumbs.iter().enumerate() {
                if c.w < 18 {
                    continue;
                }
                let hot = (c.x..c.x + c.w.saturating_sub(4)).contains(&self.cursor_x)
                    && (y + 2..y + 22).contains(&self.cursor_y);
                if hot || c.ellipsis {
                    self.fill_rect_alpha(
                        c.x.saturating_sub(2),
                        y + 2,
                        c.w.saturating_sub(6),
                        20,
                        if aurora { pal.accent_soft } else { (124, 78, 224) },
                        if hot { 110 } else { 52 },
                    );
                }
                self.draw_text_aa(c.x, y + 5, &c.name, 12, if aurora { pal.text } else { (17, 36, 52) }, c.w.saturating_sub(14));
                if ci < last_idx {
                    for d in 0..4 {
                        self.fill_rect(c.x + c.w - 11 + d, y + 9 + d, 1, 7 - 2 * d, if aurora { pal.text_muted } else { (76, 62, 112) });
                    }
                }
            }
        }
        let end = r.x + r.w - 25;
        self.fill_rect(sx - 31, y + 2, 1, 20, (167, 188, 201));
        for j in 0usize..11 {
            for i in 0usize..11 {
                let d = i.abs_diff(5).pow(2) + j.abs_diff(5).pow(2);
                if (15..=27).contains(&d) {
                    let (r, g, b) = if aurora { pal.text_muted } else { (35, 106, 153) };
                    self.put_px(sx - 24 + i, y + 7 + j, r, g, b);
                    if q.is_empty() {
                        let (r, g, b) = if aurora { pal.text_muted } else { (43, 110, 155) };
                        self.put_px(end - 6 + i, y + 5 + j, r, g, b);
                    }
                }
            }
        }
        for i in 0..5 {
            let (r, g, b) = if aurora { pal.text_muted } else { (30, 104, 151) };
            self.fill_rect(sx - 17 + i, y + 11 - i, 5 - i, 1, (r, g, b));
            if q.is_empty() {
                let (r, g, b) = if aurora { pal.text_muted } else { (41, 103, 144) };
                self.fill_rect(end + 3 + i, y + 14 + i, 2, 2, (r, g, b));
            }
        }
        if !q.is_empty() {
            self.draw_text_bold(end - 2, y + 4, "×", 15, if aurora { pal.text } else { (43, 91, 134) }, 14);
        }
        let text = if q.is_empty() && !active {
            String::from("Pesquisar")
        } else if active {
            format!("{}|", q)
        } else {
            q
        };
        let visible = if active { self.explorer_edit_tail(&text, end - sx - 15) } else { text.as_str() };
        self.draw_text_aa(
            sx + 7,
            y + 5,
            visible,
            12,
            if aurora { if active { pal.text } else { pal.text_muted } }
            else if active { (12, 37, 60) } else { (77, 102, 120) },
            end - sx - 15,
        );
    }
    pub(super) fn draw_explorer_addr_error(&mut self, r: WindowRect) {
        if !self.explorer.view.editing_addr {
            return;
        }
        let Some(err) = self.explorer.view.addr_error.clone() else {
            return;
        };
        let sx = r.x + r.w - 10 - 196.min(r.w / 4);
        let ax = r.x + 69;
        let max_w = sx.saturating_sub(ax + 6);
        let ew = (self.font.measure_width(&err, 11) + 26).min(max_w);
        let ex = ax;
        let ey = r.y + self.window_top_chrome_h(WindowId::Explorer) - 7;
        self.fill_rect_alpha(ex, ey, ew, 22, (192, 56, 70), 242);
        self.fill_rect_alpha(ex + 1, ey + 1, ew - 2, 20, (56, 16, 24), 246);
        self.draw_text_bold(ex + 7, ey + 4, "!", 12, (255, 192, 198), 10);
        self.draw_text_aa(ex + 18, ey + 5, &err, 11, (255, 234, 238), ew - 22);
    }

    pub(super) fn explorer_navigation_click(&mut self, x: usize, y: usize, r: WindowRect, sh: &Shell) {
        let top = r.y + self.window_top_chrome_h(WindowId::Explorer) - 32;
        if !(top - 1..top + 25).contains(&y) { return; }
        let back = (r.x + 9..r.x + 35).contains(&x);
        let forward = (r.x + 37..r.x + 63).contains(&x);
        let view = &self.explorer.view;
        if (back && view.current == 0) || (forward && view.current + 1 >= view.history.len()) {
            return;
        }
        let sx = r.x + r.w - 10 - 196.min(r.w / 4);
        let ax = r.x + 69;
        self.explorer.view.searching = false;
        if (sx..r.x + r.w - 10).contains(&x) {
            self.explorer.view.editing_addr = false;
            self.explorer.view.addr_error = None;
            if x >= r.x + r.w - 36 && !self.explorer.view.query.is_empty() {
                self.explorer.view.query.clear();
                self.explorer.filter_entries();
            } else {
                self.explorer.view.searching = true;
            }
        } else if back {
            self.explorer.view.editing_addr = false;
            self.explorer.view.addr_error = None;
            self.explorer.step(-1);
        } else if forward {
            self.explorer.view.editing_addr = false;
            self.explorer.view.addr_error = None;
            self.explorer.step(1);
        } else if (sx - 31..sx - 6).contains(&x) {
            self.explorer.view.editing_addr = false;
            self.explorer.view.addr_error = None;
            self.explorer.refresh();
        } else if (ax..sx - 31).contains(&x) {
            if self.explorer.view.editing_addr {
                self.explorer.view.addr_select_all = false;
            } else {
                let mut hit = None;
                for c in self.crumbs(r) {
                    if (c.x..c.x + c.w).contains(&x) {
                        hit = Some(c);
                        break;
                    }
                }
                if let Some(c) = hit {
                    if c.ellipsis {
                        self.open_address_edit();
                    } else {
                        self.explorer.navigate(&c.path);
                    }
                } else {
                    self.open_address_edit();
                }
            }
        }
        self.redraw_all(sh);
    }
    // Render larger folders directly at the requested size, including the paper insert.
    fn folder_symbol(&mut self, x: usize, y: usize, s: usize, custom_color: bool) {
        let unit = |a: usize| a * s / 64;
        let gold = if custom_color { (43, 105, 171) } else { (182, 126, 37) };
        self.fill_rect_alpha(
            x + unit(4),
            y + unit(53),
            unit(56),
            unit(3),
            (41, 54, 67),
            55,
        );
        self.fill_rect(x + unit(3), y + unit(9), unit(24), unit(42), gold);
        self.fill_rect(
            x + unit(4),
            y + unit(10),
            unit(22),
            unit(40),
            if custom_color { (139, 202, 255) } else { (255, 216, 101) },
        );
        self.fill_rect(x + unit(3), y + unit(14), unit(54), unit(40), gold);
        self.fill_vgrad(
            x + unit(4),
            y + unit(15),
            unit(52),
            unit(38),
            if custom_color { (197, 228, 255) } else { (255, 229, 123) },
            if custom_color { (66, 145, 218) } else { (215, 140, 33) },
        );
        self.fill_rect(
            x + unit(8),
            y + unit(19),
            unit(45),
            unit(29),
            (169, 170, 150),
        );
        self.fill_vgrad(
            x + unit(9),
            y + unit(20),
            unit(43),
            unit(27),
            (255, 255, 255),
            (202, 220, 237),
        );
        for j in unit(25)..unit(54) {
            let left = x + unit(4) + (unit(54) - j) / 6;
            let c = if j == unit(25) || j + 1 == unit(54) {
                gold
            } else {
                gfx::lerp_rgb(
                    if custom_color { (218, 239, 255) } else { (255, 246, 188) },
                    if custom_color { (94, 167, 232) } else { (242, 176, 53) },
                    ((j - unit(25)) * 255 / unit(29)) as u32,
                )
            };
            self.fill_rect(left, y + j, unit(52), 1, gold);
            self.fill_rect(left + 1, y + j, unit(52) - 2, 1, c);
        }
    }
    fn file_symbol(&mut self, e: &DirEntry, x: usize, y: usize, s: usize) {
        if e.is_dir && s >= 36 {
            let custom_color = self.explorer.custom_folder_colors.iter().any(|name| name == &e.name);
            self.folder_symbol(x, y, s, custom_color);
            return;
        }
        let icon = if e.is_dir {
            &self.theme.folder
        } else if e.name.ends_with(".ELF") {
            &self.theme.logo_orb
        } else if e.name.ends_with(".EXE") {
            &self.theme.winapp
        } else {
            &self.theme.notepad
        };
        qoi::blit_fit(self.back_buf, self.width, self.height, icon, x, y, s, s);
    }
    fn draw_file_preview(&mut self,e:&DirEntry,x:usize,y:usize,w:usize,h:usize)->bool {
        if e.is_dir || e.size>768*1024 || w==0 || h==0{return false;}
        let suffix = e.name.rsplit('.').next().unwrap_or_default();
        let Some(ext) = ["QOI", "BMP", "PNG"].into_iter().find(|s| suffix.eq_ignore_ascii_case(s)) else {
            return false;
        };
        let dir=self.explorer.cwd_cluster;
        let index=if let Some(index)=self.file_previews.iter().position(|p|
            p.directory==dir && p.entry.name==e.name && p.entry.first_cluster==e.first_cluster
            && p.entry.size==e.size && p.entry.modified==e.modified
        ){index}else{
            let image=fat32::read_complete(e,768*1024).ok().and_then(|bytes|{
                let (w,h)=preview_size(&bytes,ext)?;
                if w==0 || h==0 || w>640||h>640{return None;}
                let decoded=qoi::decode_image_auto(&bytes)?;
                let tw=decoded.width.min(180);
                let th=(decoded.height*tw/decoded.width).max(1);
                let mut pixels=vec![0;tw*th];
                for (y,row) in pixels.chunks_exact_mut(tw).enumerate(){
                    for (x,p) in row.iter_mut().enumerate(){
                        *p=decoded.pixels[y*decoded.height/th*decoded.width+x*decoded.width/tw];
                    }
                }
                Some(qoi::RgbaImage{width:tw,height:th,pixels})
            });
            if self.file_previews.len()>=32{self.file_previews.remove(0);}
            self.file_previews.push(FilePreview { directory:dir, entry:e.clone(), image });
            self.file_previews.len()-1
        };
        let Some(image)=self.file_previews[index].image.as_ref() else{return false;};
        qoi::blit_fit(self.back_buf,self.width,self.height,image,x,y,w,h);
        true
    }

    fn draw_file_details(&mut self,l:&Layout){
        let x=l.list+l.width+17;
        let y=l.y+30;
        let w=l.details;
        let body=l.foot-y;
        let pal = self.ui_palette();
        let (top_bg, bottom_bg, edge, title, ink, secondary, preview) = if self.is_aurora() || self.is_hyper() {
            (pal.sidebar, pal.sidebar, pal.border, pal.text, pal.text, pal.text_muted, pal.surface)
        } else {
            ((244,250,255), (219,233,246), (158,187,212), (19,65,112),
             (31,55,80), (70,95,120), (252,254,255))
        };
        self.fill_vgrad(x, y, w, body, top_bg, bottom_bg);
        self.fill_rect(x, y, 1, body, edge);
        self.draw_text_bold(x+12, y+9, "Prévia e detalhes", 13, title, w-24);
        let Some(entry)=self.explorer.view.selected.and_then(|i|self.explorer.entries.get(i)).cloned() else {
            self.draw_text_aa(x+12,y+47,"Selecione um item.",12,secondary,w-24);
            return;
        };
        let preview_h=body.saturating_sub(149).clamp(44,115);
        self.fill_rect(x+11,y+35,w-22,preview_h,edge);
        self.fill_rect(x+12,y+36,w-24,preview_h-2,preview);
        if !self.draw_file_preview(&entry,x+15,y+38,w-30,preview_h-6) {
            let size=preview_h.saturating_sub(12).min(54);
            self.file_symbol(&entry,x+(w-size)/2,y+35+(preview_h-size)/2,size);
        }
        let top=y+preview_h+45;
        self.draw_text_bold(x+12,top,&self.explorer.label(&entry),12,ink,w-24);
        self.draw_text_aa(x+12,top+22,kind(&entry),11,ink,w-24);
        if !entry.is_dir{
            self.draw_text_aa(x+12,top+43,&format!("Tamanho  {} bytes",entry.size),11,ink,w-24);
        }
        let day=entry.modified&31;
        let month=(entry.modified>>5)&15;
        let year=(entry.modified>>9)+1980;
        let date=if day>0&&(1..=12).contains(&month){format!("{day:02}/{month:02}/{year}")}else{"data indisponível".into()};
        self.draw_text_aa(x+12,top+64,&date,11,ink,w-24);
    }

    pub(super) fn draw_explorer_content(&mut self, x: usize, y: usize, w: usize, h: usize) {
        if w<310 || h<170{return;}
        let mode = self.explorer.view.mode;
        let l = Layout::new(x, y, w, h, mode);
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        let white = if aurora { pal.surface } else { (253, 254, 255) };
        let ink = if aurora { pal.text } else { (21, 42, 65) };
        let muted = if aurora { pal.text_muted } else { (73, 101, 125) };
        let blue = if aurora { pal.text } else { (23, 77, 141) };
        self.fill_rect(x + 1, y + 1, w - 2, h - 2, white);
        if aurora {
            self.fill_rect(x + 1, y + 1, w - 2, 29, pal.header);
            self.fill_rect(x + 1, y + 29, w - 2, 1, pal.border);
        } else {
            self.fill_vgrad(x + 1, y + 1, w - 2, 14, (79, 152, 181), (36, 108, 137));
            self.fill_vgrad(x + 1, y + 15, w - 2, 15, (7, 78, 108), (33, 123, 148));
        }
        let cmd_ink = if aurora { pal.text } else { white };
        for (i, (label, _)) in COMMANDS.iter().enumerate() {
            let b = l.command(i);
            if b.x + b.w > x + w - 8 {
                break;
            }
            if self.is_hyper() && i == 1 {
                // #94: Pill-styled view mode switcher in Hyper command bar
                self.fill_aurora_round_rect(b.x, b.y + 1, b.w, b.h.saturating_sub(2), if self.explorer.view.hot_command == Some(i) { pal.accent } else { pal.accent_soft }, 240, 10);
            } else if self.explorer.view.hot_command == Some(i) {
                self.fill_rect_alpha(b.x, b.y, b.w, b.h, if aurora { pal.accent_soft } else { white }, if aurora { 180 } else { 44 });
            }
            if i == 1 {
                for k in 0..3 {
                    self.fill_rect(b.x + 6, b.y + 6 + k * 4, 13, 3, cmd_ink);
                    self.fill_rect(b.x + 7, b.y + 6 + k * 4, 3, 3, if aurora { pal.accent } else { (113, 190, 232) });
                }
            }
            if aurora {
                self.draw_text_aa(
                    b.x + if i == 1 { 24 } else { 10 },
                    b.y + 5,
                    if i==1 { ["Detalhes", "Lista", "Miniaturas"][mode as usize] } else { label },
                    12,
                    cmd_ink,
                    b.w - 12,
                );
            } else {
                self.draw_text_shadow(
                    b.x + if i == 1 { 24 } else { 10 },
                    b.y + 5,
                    if i==1 { ["Detalhes", "Lista", "Miniaturas"][mode as usize] } else { label },
                    12,
                    white,
                    b.w - 12,
                );
            }
            if i == 0 {
                for d in 0..4 {
                    self.fill_rect(b.x + b.w - 17 + d, b.y + 10 + d, 7 - 2 * d, 1, cmd_ink);
                }
            }
        }
        let top = y + 30;
        let (nav_top, nav_bot, nav_div, hdr_top, hdr_bot) = if aurora {
            (pal.sidebar, pal.sidebar, pal.border, pal.sidebar, pal.sidebar)
        } else if self.dark_theme {
            ((24, 34, 46), (18, 26, 36), (48, 72, 92), (32, 50, 68), (22, 36, 50))
        } else {
            ((240, 248, 254), (218, 234, 247), (176, 202, 222), (244, 251, 255), (214, 234, 248))
        };
        self.fill_vgrad(
            x + 1,
            top,
            l.nav,
            l.foot - top,
            nav_top,
            nav_bot,
        );
        self.fill_rect(x + l.nav + 1, top, 1, l.foot - top, nav_div);
        self.fill_vgrad(
            x + 2,
            top + 2,
            l.nav - 2,
            27,
            hdr_top,
            hdr_bot,
        );
        self.draw_text_bold(x + 12, top + 8, if aurora { "Locais" } else { "Links Favoritos" }, 12, blue, l.nav - 16);
        let path = self.explorer.cwd_path.clone();
        for (i, label) in LINKS.iter().enumerate() {
            let r = l.link(i);
            if r.y + r.h >= l.foot {
                break;
            }
            let selected = match i {
                0 => path == "C:\\",
                1 => path.starts_with("C:\\LINUX"),
                2 => path.starts_with("C:\\WINDOWS"),
                3 => path.starts_with("C:\\YASMIN"),
                4 => path.starts_with("C:\\RECYCLE"),
                _ => path.starts_with("D:"),
            };
            if selected {
                if aurora {
                    self.fill_rect(r.x, r.y, r.w, r.h, pal.accent_soft);
                    self.fill_rect(r.x, r.y, 2, r.h, pal.accent);
                } else {
                    gfx::draw_vista_selection_pill(
                        self.back_buf,
                        self.width,
                        self.height,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        true,
                    );
                }
            }
            let icon = match i {
                0 => &self.theme.computer,
                1 => &self.theme.folder,
                2 => &self.theme.winapp,
                3 => &self.theme.logo_orb,
                4 => &self.theme.recycle,
                _ => &self.theme.drive,
            };
            qoi::blit_fit(
                self.back_buf,
                self.width,
                self.height,
                icon,
                r.x + 8,
                r.y + 3,
                21,
                21,
            );
            self.draw_text_aa(r.x + 35, r.y + 6, label, 12, ink, r.w - 39);
        }
        let tree = top + 217;
        if tree + 95 < l.foot {
            self.fill_vgrad(x + 2, tree, l.nav - 2, 26, hdr_top, hdr_bot);
            self.draw_text_bold(x + 12, tree + 6, "Pastas", 12, blue, l.nav - 20);
            for (i, label) in ["Computador", "Disco Local (C:)", "Usuários", "Yasmin OS"]
                .iter()
                .enumerate()
            {
                let Some(item) = l.tree_item(i) else { break; };
                let ty = item.y;
                let tx = x + 10 + i.min(2) * 13;
                for d in 0..4 {
                    self.fill_rect(tx + d, ty + 9 + d, 7 - 2 * d, 1, muted);
                }
                let icon = match i {
                    0 => &self.theme.computer,
                    1 => &self.theme.drive,
                    _ => &self.theme.folder,
                };
                qoi::blit_fit(
                    self.back_buf,
                    self.width,
                    self.height,
                    icon,
                    tx + 10,
                    ty + 2,
                    19,
                    19,
                );
                self.draw_text_aa(tx + 32, ty + 5, label, 12, ink, x + l.nav - tx - 34);
            }
            // #96: "Espaço em C:\" mini card at bottom of sidebar in Hyper
            if self.is_hyper() && tree + 150 < l.foot {
                let sy = l.foot.saturating_sub(42);
                let sw = l.nav.saturating_sub(16);
                let disk_ok = crate::drivers::has_storage();
                self.fill_aurora_round_rect(x + 8, sy, sw, 34, pal.surface_alt, 235, 9);
                self.draw_text_bold(x + 16, sy + 5, "Disco C:\\", 9, ink, sw - 16);
                self.fill_aurora_round_rect(x + 16, sy + 20, sw - 16, 6, pal.border, 220, 3);
                self.fill_aurora_round_rect(x + 16, sy + 20, if disk_ok { (sw - 16) * 38 / 100 } else { 8 }, 6, pal.accent, 255, 3);
            }
        }
        if mode == 0 {
            self.fill_vgrad(
                l.list,
                top,
                l.width + 16,
                24,
                if aurora { pal.header } else { (254, 255, 255) },
                if aurora { pal.header } else { (235, 243, 250) },
            );
            self.fill_rect(l.list, top + 24, l.width + 16, 1, if aurora { pal.border } else { (201, 216, 228) });
            for (i, label) in ["Nome", "Tipo", "Tamanho"].iter().enumerate() {
                let b = l.column(i);
                self.fill_rect(b.x + b.w - 1, b.y + 2, 1, 20, if aurora { pal.border } else { (209, 222, 232) });
                self.draw_text_aa(b.x + 8, b.y + 5, label, 12, muted, b.w - 10);
                if self.explorer.view.column == i + 1 {
                    for d in 0..4 {
                        self.fill_rect(
                            b.x + b.w / 2 + d,
                            b.y + if self.explorer.view.descending {
                                2 + d
                            } else {
                                5 - d
                            },
                            7 - 2 * d,
                            1,
                            muted,
                        );
                    }
                }
            }
        }
        let n = self.explorer.view.visible.len();
        let count = n - self
            .explorer
            .view
            .visible
            .first()
            .is_some_and(|&i| self.explorer.entries[i].name == "..")
            as usize;
        let limit = l.limit(n);
        self.explorer.scroll_offset = self.explorer.scroll_offset.min(limit);
        let offset = self.explorer.scroll_offset;
        if n == 0 {
            let (msg, hint) = if path.starts_with("D:") {
                (crate::fs::extra_fs::drive_d_summary(), "Insira ou selecione uma unidade removível.")
            } else if !self.explorer.view.query.is_empty() {
                ("Nenhum resultado nesta pasta.".into(), "Limpe a busca acima para exibir todos os itens.")
            } else {
                ("Esta pasta está vazia.".into(), "Clique com o botão direito para criar uma nova pasta.")
            };
            if self.is_hyper() {
                // #100: Illustrated minimalist empty folder card
                let cx = l.list + l.width / 2;
                let cy = l.top + (l.foot.saturating_sub(l.top)) / 3;
                self.fill_aurora_round_rect(cx.saturating_sub(28), cy.saturating_sub(24), 56, 48, pal.surface_alt, 235, 14);
                self.folder_symbol(cx.saturating_sub(18), cy.saturating_sub(16), 36, false);
                let mw = self.font.measure_width(&msg, 13);
                self.draw_text_bold(cx.saturating_sub(mw / 2).max(l.list + 8), cy + 32, &msg, 13, ink, l.width.saturating_sub(16));
                let hw = self.font.measure_width(hint, 11);
                self.draw_text_aa(cx.saturating_sub(hw / 2).max(l.list + 8), cy + 52, hint, 11, muted, l.width.saturating_sub(16));
            } else {
                self.draw_text_bold(l.list + 16, l.top + 18, &msg, 13, ink, l.width - 25);
                self.draw_text_aa(l.list + 16, l.top + 40, hint, 11, muted, l.width - 25);
            }
        }
        for i in 0..l.rows * l.cols {
            let Some(&id) = self.explorer.view.visible.get(offset * l.cols + i) else {
                break;
            };
            let e = self.explorer.entries[id].clone();
            let label = self.explorer.label(&e);
            let b = l.cell(i);
            let is_sel = self.explorer.view.selected == Some(id);
            let is_hov = self.explorer.view.hover == Some(id);
            // #99: Subtle zebra row striping in list/details mode for Hyper
            if self.is_hyper() && mode != 2 && !is_sel && !is_hov && (i & 1) == 1 {
                self.fill_rect_alpha(b.x + 2, b.y, b.w - 4, b.h - 1, pal.surface_alt, 90);
            }
            if aurora && (is_sel || is_hov) {
                let fill = if is_sel { pal.selection() } else { pal.surface_hover() };
                self.fill_aurora_round_rect(b.x + 2, b.y, b.w - 4, b.h - 1, fill, 255,
                    super::aurora::metrics::CONTROL_RADIUS);
                if is_sel {
                    self.fill_rect(b.x + 2, b.y + 5, 3, b.h - 10, pal.accent);
                }
            } else if is_sel || is_hov {
                gfx::draw_vista_selection_pill(
                    self.back_buf,
                    self.width,
                    self.height,
                    b.x + 2,
                    b.y,
                    b.w - 4,
                    b.h - 1,
                    is_sel,
                );
            }
            if mode==2 {
                let image_h = b.h.saturating_sub(25);
                if !self.draw_file_preview(&e, b.x + 6, b.y + 3, b.w - 12, image_h) {
                    let size = image_h.min(54);
                    self.file_symbol(&e, b.x + (b.w - size) / 2, b.y + 3 + (image_h - size) / 2, size);
                }
                let tw = self.font.measure_width(&label, self.scale_px(11) as u16).min(b.w - 8);
                self.draw_text_aa(b.x + (b.w - tw) / 2, b.y + b.h - 18, &label, 11, ink, b.w - 8);
            } else if mode==1 {
                self.file_symbol(&e,b.x+6,b.y+3,20);
                self.draw_text_aa(b.x+31,b.y+6,&label,12,ink,b.w-35);
            } else {
                self.file_symbol(&e, b.x + 7, b.y + 3, 20);
                self.draw_text_aa(b.x + 32, b.y + 6, &label, 13, ink, l.column(0).w.saturating_sub(36));
                let t = l.column(1);
                self.draw_text_aa(t.x + 8, b.y + 6, kind(&e), 12, muted, t.w - 14);
                if !e.is_dir {
                    let s = l.column(2);
                    let size = format!("{} KB", e.size.div_ceil(1024));
                    let sw = self.font.measure_width(&size, self.scale_px(12) as u16).min(s.w - 10);
                    self.draw_text_aa(s.x + s.w - sw - 7, b.y + 6, &size, 12, muted, sw + 3);
                }
            }
        }
        if limit > 0 {
            let ht = l.foot - l.top;
            let th = (ht * l.rows / (limit + l.rows)).max(20);
            let sy = l.top + (ht - th) * offset / limit;
            if aurora {
                self.fill_rect(l.list + l.width, l.top, 15, ht, pal.surface_alt);
                self.fill_aurora_round_rect(l.list + l.width + 4, sy, 7, th, pal.text_muted, 200, 3);
            } else {
                self.fill_rect(l.list + l.width, l.top, 15, ht, (235, 241, 247));
                self.fill_rect(l.list + l.width, sy, 15, th, (138, 168, 194));
                self.fill_vgrad(
                    l.list + l.width + 1,
                    sy + 1,
                    13,
                    th - 2,
                    (235, 248, 255),
                    (161, 200, 230),
                );
                for d in 0..3 {
                    self.fill_rect(l.list + l.width + 4, sy + th / 2 + d * 2 - 2, 7, 1, muted);
                }
            }
        }
        if l.details>0 { self.draw_file_details(&l); }
        let fy = l.foot;
        let fh = y + h - fy;
        self.fill_rect(x + 1, fy, w - 2, 1, if aurora { pal.border } else { (155, 188, 211) });
        self.fill_vgrad(
            x + 1,
            fy + 2,
            w - 2,
            fh - 3,
            if aurora { pal.header } else { (235, 247, 254) },
            if aurora { pal.header } else { (180, 214, 240) },
        );
        let sz = (fh - 8).min(58);
        let mid = fy + fh / 2;
        if let Some(e) = self
            .explorer
            .view
            .selected
            .or(self.explorer.view.hover)
            .and_then(|id| self.explorer.entries.get(id))
            .cloned()
        {
            self.file_symbol(&e, x + 12, mid - sz / 2, sz);
            self.draw_text_bold(
                x + sz + 24,
                mid - 18,
                &self.explorer.label(&e),
                14,
                ink,
                w - 100,
            );
            let text = if e.is_dir {
                kind(&e).into()
            } else {
                format!("{}   •   {} bytes", kind(&e), e.size)
            };
            self.draw_text_aa(x + sz + 24, mid + 3, &text, 12, blue, w - 100);
        } else {
            if path.len() == 3 {
                qoi::blit_fit(
                    self.back_buf,
                    self.width,
                    self.height,
                    &self.theme.drive,
                    x + 12,
                    mid - sz / 2,
                    sz,
                    sz,
                );
            } else {
                self.folder_symbol(x + 12, mid - sz / 2, sz, false);
            }
            self.draw_text_bold(
                x + sz + 24,
                mid - 18,
                &format!("{} {}", count, if count == 1 { "item" } else { "itens" }),
                14,
                ink,
                w - 100,
            );
            self.draw_text_aa(x + sz + 24, mid + 3, &path, 12, blue, w - 100);
        }
    }
    pub(super) fn explorer_click(&mut self, r: WindowRect, x: usize, y: usize, sh: &Shell) {
        let l = self.explorer_layout(r);
        if l.w < 310 || l.foot < l.y + 119 { return; }
        self.explorer.view.searching = false;
        self.explorer.view.editing_addr = false;
        self.explorer.view.addr_error = None;
        self.explorer.view.hover = None;
        self.explorer.view.click_tick = 0;
        if (l.list..l.list + l.width).contains(&x) && (l.top..l.foot).contains(&y) {
            self.explorer.view.selected = None;
        }
        for i in 0..COMMANDS.len() {
            let b = l.command(i);
            if b.x + b.w > l.x + l.w - 8 || !b.contains(x, y) {
                continue;
            }
            match i {
                0 => {
                    let mut items = vec![ContextItem {
                        label: "Atualizar".into(),
                        action: ContextAction::ExplorerRefresh,
                    }];
                    if !self.explorer.cwd_path.starts_with("D:") {
                        items.push(ContextItem {
                            label: "Nova pasta".into(),
                            action: ContextAction::ExplorerNewFolder,
                        });
                        if self.file_clipboard.is_some() {
                            items.push(ContextItem {
                                label: "Colar".into(),
                                action: ContextAction::ExplorerPaste,
                            });
                        }
                    }
                    self.open_context_menu(b.x, b.y + 25, items, sh);
                    return;
                }
                1 => {
                    self.explorer.view.mode = (self.explorer.view.mode+1)%3;
                    self.explorer.scroll_offset = 0;
                }
                2 if self.explorer.cwd_path.starts_with("D:") => {
                    self.show_toast("Unidade D:", "Volume sem acesso a arquivos")
                }
                2 => self.explorer_new_folder(),
                3 => self.explorer.refresh(),
                4 => self.explorer.open_recycle_bin(),
                _ => {
                    let space = fat32::volume_space_bytes()
                        .map(|(used, free)| format!(
                            "\nEspaço usado: {} MB\nEspaço livre: {} MB",
                            used / (1024 * 1024),
                            free / (1024 * 1024)
                        ))
                        .unwrap_or_else(|| String::from("\nEspaço disponível indisponível"));
                    self.dialog = Some(WinMessageBox {
                        title: "Unidades".into(),
                        text: format!(
                            "Disco Local (C:)   {}   FAT32\n{}{}",
                            fat32::volume_label().unwrap_or_default(),
                            crate::fs::extra_fs::drive_d_summary(),
                            space
                        ),
                        flags: 0,
                    })
                }
            }
            self.redraw_all(sh);
            return;
        }
        for i in 0..LINKS.len() {
            let b = l.link(i);
            if b.y + b.h < l.foot && b.contains(x, y) {
                match i {
                    0 => self.explorer.go_root(),
                    1 => self.explorer.open_root_subdir("LINUX"),
                    2 => self.explorer.open_root_subdir("WINDOWS"),
                    3 => self.explorer.open_root_subdir("YASMIN"),
                    4 => self.explorer.open_recycle_bin(),
                    _ => {
                        self.explorer.navigate("D:\\");
                    }
                }
                self.redraw_all(sh);
                return;
            }
        }
        if let Some(i) = (0..4).find(|&i| l.tree_item(i).is_some_and(|b| b.contains(x, y))) {
            match i {
                0 | 1 => self.explorer.go_root(),
                2 => self.explorer.open_root_subdir("USERS"),
                _ => self.explorer.open_root_subdir("YASMIN"),
            }
        } else if x >= l.list + l.width && x < l.list+l.width+16 && y >= l.top && y < l.foot {
            let max = l.limit(self.explorer.view.visible.len());
            let track = (l.foot - l.top).saturating_sub(1).max(1);
            self.explorer.scroll_offset = (y - l.top) * max / track;
        } else if self.explorer.view.mode == 0 {
            for i in 0..3 {
                if l.column(i).contains(x, y) {
                    let v = &mut self.explorer.view;
                    v.descending = v.column == i + 1 && !v.descending;
                    v.column = i + 1;
                    self.explorer.filter_entries();
                    break;
                }
            }
        }
        self.redraw_all(sh);
    }
    pub(super) fn explorer_new_folder(&mut self) {
        let dir = self.explorer.cwd_cluster;
        for i in 1..1000 {
            let name = format!("PASTA{}", i);
            if fat32::find_entry(dir, &name).is_some() {
                continue;
            }
            if fat32::create_dir(dir, &name).is_err() {
                self.show_toast("Explorador", "Não foi possível criar a pasta.");
            } else {
                self.explorer.view.query.clear();
                self.explorer.refresh();
            }
            return;
        }
    }
}
