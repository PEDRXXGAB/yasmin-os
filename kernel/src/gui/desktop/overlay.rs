use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Desktop, WindowId};
use crate::fs::fat32;
use crate::fs::vfs;
use crate::gui::{gfx, qoi};
use crate::shell::Shell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ContextAction {
    RefreshDesktop,
    OpenExplorer,
    OpenConsole,
    OpenNotepad,
    OpenTaskMgr,
    OpenPersonalize,
    OpenBrowser,
    OpenCalcWin,
    OpenFlip3D,
    TakeScreenshot,
    NewFolderDesktop,
    AddShortcutCode(usize, usize),
    AddShortcutDevMgr(usize, usize),
    RemoveDesktopIcon(usize),
    RestoreDesktopIcons,
    ExplorerOpenEntry(usize),
    ExplorerInstallExe(usize),
    ExplorerCopyEntry(usize),
    ExplorerPaste,
    PasteHistory(usize),
    RecoverDraft,
    DiscardDraft,
    ExplorerRestoreEntry(usize),
    ExplorerEmptyRecycle,
    ExplorerProperties(usize),
    ExplorerDeleteEntry(usize),
    ExplorerNewFolder,
    ExplorerRefresh,
    WindowMinimize(WindowId),
    WindowToggleMax(WindowId),
    WindowClose(WindowId),
}

#[derive(Clone)]
pub struct ContextItem {
    pub label: String,
    pub action: ContextAction,
}

#[derive(Clone)]
pub struct ContextMenuState {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub items: Vec<ContextItem>,
    pub hover: Option<usize>,
}

#[derive(Clone)]
pub struct AltTabState {
    pub items: Vec<WindowId>,
    pub selected: usize,
}

impl Desktop {
    pub(super) fn restore_trash(&mut self, key: &str, sh: &Shell) {
        match crate::fs::recycle::restore(key) {
            Ok(()) => {
                if self.undo_trash.as_deref() == Some(key) {
                    self.undo_trash = None;
                }
                self.show_toast("Lixeira", "Arquivo restaurado");
            }
            Err(e) => self.show_toast("Lixeira", e),
        }
        self.explorer.refresh();
        self.redraw_all(sh);
    }
    pub fn menu_choice_key(
        &mut self,
        ev: crate::drivers::keyboard::KeyEvent,
        sh: &mut Shell,
    ) -> bool {
        use crate::drivers::keyboard::KeyEvent;
        let Some(menu) = self.context_menu.as_mut() else {
            return false;
        };
        if !matches!(
            menu.items.first().map(|item| item.action),
            Some(ContextAction::PasteHistory(_) | ContextAction::RecoverDraft)
        ) {
            return false;
        }
        match ev {
            KeyEvent::Down => {
                menu.hover = Some(menu.hover.map_or(0, |i| (i + 1).min(menu.items.len() - 1)))
            }
            KeyEvent::Up => menu.hover = Some(menu.hover.unwrap_or(1).saturating_sub(1)),
            KeyEvent::Enter => {
                let action = menu.items[menu.hover.unwrap_or(0)].action;
                if !matches!(
                    action,
                    ContextAction::PasteHistory(_)
                        | ContextAction::RecoverDraft
                        | ContextAction::DiscardDraft
                ) {
                    return false;
                }
                self.context_menu = None;
                self.execute_context_action(action, sh);
            }
            _ => return true,
        }
        self.redraw_all(sh);
        true
    }
    pub fn undo_trash(&mut self, sh: &Shell) {
        if let Some(key) = self.undo_trash.clone() {
            self.restore_trash(&key, sh);
        }
    }

    pub fn open_context_menu(&mut self, mx: usize, my: usize, items: Vec<ContextItem>, sh: &Shell) {
        if items.is_empty() {
            return;
        }
        let w = 218usize;
        let h = items.len() * 26 + 10;
        let x = mx.min(self.width.saturating_sub(w + 6));
        let y = my.min(self.bar_y.saturating_sub(h + 6));
        self.context_menu = Some(ContextMenuState {
            x,
            y,
            w,
            h,
            items,
            hover: None,
        });
        self.redraw_all(sh);
    }

    pub fn close_context_menu(&mut self, sh: &Shell) {
        if self.context_menu.take().is_some() {
            self.redraw_all(sh);
        }
    }

    pub(super) fn draw_context_menu(&mut self) {
        let Some(cm) = self.context_menu.clone() else { return; };
        gfx::draw_soft_shadow(
            self.back_buf,
            self.width,
            self.height,
            cm.x as i32,
            cm.y as i32,
            cm.w as i32,
            cm.h as i32,
            self.bar_y,
            true,
        );
        self.fill_rect(cm.x, cm.y, cm.w, cm.h, (132, 162, 188));
        self.fill_rect(cm.x + 1, cm.y + 1, cm.w.saturating_sub(2), cm.h.saturating_sub(2), (249, 251, 255));
        self.fill_rect(cm.x + 1, cm.y + 1, 24, cm.h.saturating_sub(2), (233, 242, 250));
        self.fill_rect(cm.x + 25, cm.y + 3, 1, cm.h.saturating_sub(6), (210, 224, 238));

        for (i, item) in cm.items.iter().enumerate() {
            let iy = cm.y + 5 + i * 26;
            if cm.hover == Some(i) {
                gfx::draw_vista_selection_pill(
                    self.back_buf,
                    self.width,
                    self.height,
                    cm.x + 4,
                    iy,
                    cm.w.saturating_sub(8),
                    24,
                    true,
                );
            }
            let dot_col = match item.action {
                ContextAction::ExplorerDeleteEntry(_) | ContextAction::WindowClose(_) => (196, 52, 46),
                ContextAction::OpenTaskMgr | ContextAction::OpenConsole => (36, 124, 186),
                _ => (62, 132, 188),
            };
            self.fill_rect(cm.x + 10, iy + 9, 6, 6, dot_col);
            self.draw_text_aa(cm.x + 31, iy + 5, &item.label, 12, (20, 38, 58), cm.w.saturating_sub(36));
        }
    }

    pub(super) fn hit_context_menu(&self, mx: usize, my: usize) -> Option<usize> {
        let cm = self.context_menu.as_ref()?;
        if mx >= cm.x && mx < cm.x + cm.w && my >= cm.y + 5 && my < cm.y + cm.h.saturating_sub(5) {
            let idx = (my - (cm.y + 5)) / 26;
            if idx < cm.items.len() {
                return Some(idx);
            }
        }
        None
    }

    pub fn handle_right_click(
        &mut self,
        mx: usize,
        my: usize,
        sh: &mut Shell,
    ) -> Option<super::ClickAction> {
        if self.picker.is_some() || self.dialog.is_some() || self.alt_tab.is_some() {
            return None;
        }
        self.menu_open = false;

        // 1. Clique direito na Barra de Tarefas (bandeja Audio/Rede ou botao de janela)
        if my >= self.bar_y {
            if self.handle_tray_icon_click(mx, sh) {
                return None;
            }
            let open_list = self.z_order.clone();
            for (i, id) in open_list.iter().enumerate() {
                if self.taskbar_button_rect(i).contains(mx, my) {
                    let items = alloc::vec![
                        ContextItem {
                            label: String::from("Restaurar / Focar"),
                            action: ContextAction::WindowMinimize(*id),
                        },
                        ContextItem {
                            label: String::from("Maximizar / Restaurar"),
                            action: ContextAction::WindowToggleMax(*id),
                        },
                        ContextItem {
                            label: String::from("Fechar Janela"),
                            action: ContextAction::WindowClose(*id),
                        },
                    ];
                    self.open_context_menu(mx, my, items, sh);
                    return None;
                }
            }
            return None;
        }

        // 2. Clique direito dentro de uma janela visivel (Z-order frente -> tras)
        let rev_order: Vec<WindowId> = self.z_order.iter().rev().copied().collect();
        for id in rev_order {
            if self.minimized[id.index()] {
                continue;
            }
            let r = self.rects[id.index()];
            if !r.contains(mx, my) {
                continue;
            }
            if self.top_visible_window() != Some(id) {
                self.open_or_focus(id, sh);
            }

            // Clique direito na barra de titulo
            if my < r.y + 31 {
                let items = alloc::vec![
                    ContextItem { label: String::from("Minimizar"), action: ContextAction::WindowMinimize(id) },
                    ContextItem { label: String::from("Maximizar / Restaurar"), action: ContextAction::WindowToggleMax(id) },
                    ContextItem { label: String::from("Fechar"), action: ContextAction::WindowClose(id) },
                ];
                self.open_context_menu(mx, my, items, sh);
                return None;
            }

            // Clique direito na lista de arquivos do Explorador C:\
            if id == WindowId::Explorer {
                if self.explorer.cwd_path.starts_with("D:"){return None;}
                if let Some(idx)=self.explorer_entry_at(r,mx,my) {
                    if let Some(entry) = self.explorer.entries.get(idx) {
                        let mut items = alloc::vec![
                            ContextItem {
                                label: if entry.is_dir {
                                    format!("Abrir '{}'", entry.name)
                                } else if entry.name.ends_with(".ELF") || entry.name.ends_with(".EXE") {
                                    format!("Executar '{}'", entry.name)
                                } else {
                                    format!("Editar '{}'", entry.name)
                                },
                                action: ContextAction::ExplorerOpenEntry(idx),
                            },
                        ];
                        if entry.name.ends_with(".EXE") || entry.name.ends_with(".exe") {
                            items.push(ContextItem {
                                label: format!("Instalar '{}' no Sistema", entry.name),
                                action: ContextAction::ExplorerInstallExe(idx),
                            });
                        }
                        if !entry.is_dir && entry.name != ".." {
                            items.push(ContextItem {
                                label: format!("Copiar '{}'", entry.name),
                                action: ContextAction::ExplorerCopyEntry(idx),
                            });
                            if self.explorer.cwd_path.eq_ignore_ascii_case("C:\\RECYCLE") {
                                items.push(ContextItem {
                                    label: String::from("Restaurar na pasta original"),
                                    action: ContextAction::ExplorerRestoreEntry(idx),
                                });
                            }
                            items.push(ContextItem {
                                label: if self.explorer.cwd_path.eq_ignore_ascii_case("C:\\RECYCLE") {
                                    format!("Excluir '{}' Permanentemente", entry.name)
                                } else {
                                    format!("Enviar '{}' para Lixeira", entry.name)
                                },
                                action: ContextAction::ExplorerDeleteEntry(idx),
                            });
                        }
                        items.push(ContextItem {
                            label: String::from("Propriedades"),
                            action: ContextAction::ExplorerProperties(idx),
                        });
                        if self.file_clipboard.is_some() {
                            items.push(ContextItem { label: String::from("Colar Arquivo Aqui"), action: ContextAction::ExplorerPaste });
                        }
                        if self.explorer.cwd_path.eq_ignore_ascii_case("C:\\RECYCLE") {
                            items.push(ContextItem { label: String::from("Esvaziar Lixeira"), action: ContextAction::ExplorerEmptyRecycle });
                        }
                        items.push(ContextItem { label: String::from("Atualizar Pasta"), action: ContextAction::ExplorerRefresh });
                        self.open_context_menu(mx, my, items, sh);
                        return None;
                    }
                }

                let mut items = alloc::vec![
                    ContextItem { label: String::from("Nova Pasta (NOVA)"), action: ContextAction::ExplorerNewFolder },
                    ContextItem { label: String::from("Atualizar"), action: ContextAction::ExplorerRefresh },
                ];
                if self.file_clipboard.is_some(){items.push(ContextItem{label:"Colar arquivo aqui".into(),action:ContextAction::ExplorerPaste});}
                self.open_context_menu(mx, my, items, sh);
                return None;
            }
            return None;
        }

        // 3. Clique direito sobre um icone da Area de Trabalho -> Remover ou Abrir!
        if let Some(idx) = (0..self.icon_positions.len()).find(|&i| {
            (self.aero.icon_hidden & (1u32 << i)) == 0 && self.icon_rect(i).contains(mx, my)
        }) {
            let items = alloc::vec![
                ContextItem { label: String::from("Remover da Area de Trabalho"), action: ContextAction::RemoveDesktopIcon(idx) },
                ContextItem { label: String::from("Restaurar Icones Padrao"), action: ContextAction::RestoreDesktopIcons },
            ];
            self.open_context_menu(mx, my, items, sh);
            return None;
        }
        if let Some(ci) = self.aero.custom_icons.iter().position(|(_, _, cx, cy)| {
            super::WindowRect { x: *cx, y: *cy, w: 92, h: 78 }.contains(mx, my)
        }) {
            let items = alloc::vec![
                ContextItem { label: String::from("Remover Atalho"), action: ContextAction::RemoveDesktopIcon(6 + ci) },
            ];
            self.open_context_menu(mx, my, items, sh);
            return None;
        }

        // 4. Clique direito na Area de Trabalho (papel de parede)
        let items = alloc::vec![
            ContextItem { label: String::from("Personalizar (Wallpaper e Cores)"), action: ContextAction::OpenPersonalize },
            ContextItem { label: String::from("+ Novo Atalho: Yasmin Code"), action: ContextAction::AddShortcutCode(mx, my) },
            ContextItem { label: String::from("+ Novo Atalho: Dispositivos"), action: ContextAction::AddShortcutDevMgr(mx, my) },
            ContextItem { label: String::from("Restaurar Icones Padrao"), action: ContextAction::RestoreDesktopIcons },
            ContextItem { label: String::from("Capturar Tela (PRINT.BMP)"), action: ContextAction::TakeScreenshot },
            ContextItem { label: String::from("Abrir Explorador (C:\\)"), action: ContextAction::OpenExplorer },
            ContextItem { label: String::from("Prompt de Comando"), action: ContextAction::OpenConsole },
            ContextItem { label: String::from("Atualizar Desktop"), action: ContextAction::RefreshDesktop },
        ];
        self.open_context_menu(mx, my, items, sh);
        None
    }

    pub(super) fn execute_context_action(
        &mut self,
        action: ContextAction,
        sh: &mut Shell,
    ) -> super::ClickAction {
        match action {
            ContextAction::RefreshDesktop => {
                self.explorer.refresh();
                self.redraw_all(sh);
            }
            ContextAction::OpenExplorer => {
                self.explorer.refresh();
                self.open_or_focus(WindowId::Explorer, sh);
            }
            ContextAction::OpenConsole => {
                self.open_or_focus(WindowId::Console, sh);
            }
            ContextAction::OpenNotepad => {
                if let Some(act) = self.try_launch_system_app("NOTEPAD.ELF") {
                    return act;
                }
                self.open_or_focus(WindowId::Notepad, sh);
            }
            ContextAction::OpenTaskMgr => {
                if let Some(act) = self.try_launch_system_app("MONITOR.ELF") {
                    return act;
                }
            }
            ContextAction::OpenPersonalize => {
                self.open_or_focus(WindowId::Personalize, sh);
            }
            ContextAction::OpenBrowser => {
                if let Some(act) = self.try_launch_system_app("BROWSER.ELF") {
                    return act;
                }
            }
            ContextAction::OpenCalcWin => {
                if let Some(act) = self.try_launch_system_app("CALCWIN.EXE") {
                    return act;
                }
            }
            ContextAction::OpenFlip3D => {
                self.step_flip3d(sh);
            }
            ContextAction::TakeScreenshot => {
                self.save_screenshot_bmp(sh);
            }
            ContextAction::NewFolderDesktop => {
                let _ = fat32::create_dir(fat32::root_cluster(), "NOVA");
                self.explorer.refresh();
                self.redraw_all(sh);
            }
            ContextAction::AddShortcutCode(x, y) => {
                self.add_desktop_shortcut("Yasmin Code", "@CODE", x, y, sh);
            }
            ContextAction::AddShortcutDevMgr(x, y) => {
                self.add_desktop_shortcut("Dispositivos", "@DEVMGR", x, y, sh);
            }
            ContextAction::RemoveDesktopIcon(idx) => {
                self.remove_desktop_icon(idx, sh);
            }
            ContextAction::RestoreDesktopIcons => {
                self.restore_desktop_icons(sh);
            }
            ContextAction::ExplorerNewFolder => {
                self.explorer_new_folder();
                self.redraw_all(sh);
            }
            ContextAction::ExplorerRefresh => {
                self.explorer.refresh();
                self.redraw_all(sh);
            }
            ContextAction::ExplorerOpenEntry(idx) => {
                if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                    if entry.is_dir {
                        self.explorer.enter_dir(&entry);
                        self.redraw_all(sh);
                    } else {
                            let path=format!("{}/{}",self.explorer.cwd_path.trim_end_matches(['\\','/']),entry.name);
                            return self.open_document(&path,&entry,sh);
                        }
                }
            }
            ContextAction::ExplorerInstallExe(idx) => {
                if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                    if let Ok(bytes) = fat32::read_file(&entry, 512 * 1024) {
                        self.install_windows_exe(&entry.name, &bytes, sh);
                    }
                }
            }
            ContextAction::ExplorerCopyEntry(idx) => {
                if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                    self.file_clipboard=Some((self.explorer.cwd_cluster,entry));
                }
            }
            ContextAction::PasteHistory(i) => {
                if let Some(text) = crate::gui::clipboard::history().get(i) {
                    crate::gui::clipboard::set_text(text);
                    self.handle_clipboard_paste(sh);
                }
            }
            ContextAction::RecoverDraft => self.recover_code(sh),
            ContextAction::DiscardDraft => { self.clear_draft(); self.redraw_all(sh); }
            ContextAction::ExplorerPaste => {
                self.begin_copy(sh);
            }
            ContextAction::ExplorerRestoreEntry(idx) => {
                if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                    self.restore_trash(&entry.name,sh);
                }
            }
            ContextAction::ExplorerEmptyRecycle => {
                let list = self.explorer.entries.clone();
                for e in list {
                    if !e.is_dir && e.name != "." && e.name != ".." {
                        let _ = fat32::remove(self.explorer.cwd_cluster, &e.name, false);
                    }
                }
                self.explorer.refresh();
                self.redraw_all(sh);
            }
            ContextAction::ExplorerProperties(idx) => {
                if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                    self.dialog = Some(crate::subsystems::windows::WinMessageBox {
                        title: format!("Propriedades de {}", entry.name),
                        text: format!(
                            "Nome: {}\nTipo: {}\nTamanho: {} bytes ({} KB)\nCluster FAT32: #{}\nVolume: C:\\ ({} MB)",
                            entry.name,
                            if entry.is_dir { "Pasta de Arquivos" } else { "Arquivo" },
                            entry.size,
                            entry.size.div_ceil(1024),
                            entry.first_cluster,
                            fat32::volume_size_mb()
                        ),
                        flags: 0,
                    });
                    self.redraw_all(sh);
                }
            }
            ContextAction::ExplorerDeleteEntry(idx) => {
                if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                    if self.explorer.cwd_path.eq_ignore_ascii_case("C:\\RECYCLE") {
                        if let Err(e) = fat32::remove(self.explorer.cwd_cluster,&entry.name,false) { self.show_toast("Lixeira",e); }
                    } else {
                        match crate::fs::recycle::trash(self.explorer.cwd_cluster,&self.explorer.cwd_path,&entry) {
                            Ok(key) => { self.undo_trash=Some(key); self.show_toast("Lixeira","Arquivo movido. Ctrl+Z para desfazer."); }
                            Err(e) => self.show_toast("Lixeira",e),
                        }
                    }
                    self.explorer.refresh();
                    self.redraw_all(sh);
                }
            }
            ContextAction::WindowMinimize(id) => {
                let idx = id.index();
                if self.minimized[idx] {
                    self.open_or_focus(id, sh);
                } else {
                    self.minimize_window(id,sh);
                }
            }
            ContextAction::WindowToggleMax(id) => {
                self.toggle_maximize(id, sh);
            }
            ContextAction::WindowClose(id) => {
                if let WindowId::App(slot) = id {
                    match crate::gui::app_host::request_close_slot(slot) {
                        Some(Ok(pid)) => crate::sched::wake_pid(pid),
                        Some(Err(pid)) => { let _ = crate::sched::kill_pid(pid); }
                        None => self.close_window(id, sh),
                    }
                } else {
                    self.close_window(id, sh);
                }
            }
        }
        super::ClickAction::None
    }

    pub fn try_launch_system_app(&self, name: &str) -> Option<super::ClickAction> {
        let root = fat32::root_cluster();
        for dir_name in ["LINUX", "WINDOWS"] {
            if let Some(dir) = fat32::find_entry(root, dir_name) {
                if dir.is_dir {
                    if let Some(entry) = fat32::find_entry(dir.first_cluster, name) {
                        if let Ok(bytes) = fat32::read_file(&entry, 8 * 1024 * 1024) {
                            let is_win = entry.name.ends_with(".EXE") || entry.name.ends_with(".exe");
                            return Some(super::ClickAction::RunApp {
                                name: entry.name,
                                bytes,
                                is_windows: is_win,
                            });
                        }
                    }
                }
            }
        }
        None
    }

    // ---- SELETOR ALT+TAB ESTILO WINDOWS VISTA AERO ----

    pub fn step_alt_tab(&mut self, sh: &Shell) {
        if self.z_order.is_empty() {
            return;
        }
        self.menu_open = false;
        self.context_menu = None;

        if let Some(ref mut at) = self.alt_tab {
            if !at.items.is_empty() {
                at.selected = (at.selected + 1) % at.items.len();
            }
        } else {
            let items: Vec<WindowId> = self.z_order.iter().rev().copied().collect();
            let selected = if items.len() > 1 { 1 } else { 0 };
            self.alt_tab = Some(AltTabState { items, selected });
        }
        self.redraw_all(sh);
    }

    pub fn commit_alt_tab(&mut self, sh: &Shell) {
        let Some(at) = self.alt_tab.take() else { return; };
        if let Some(&wid) = at.items.get(at.selected) {
            self.open_or_focus(wid, sh);
        } else {
            self.redraw_all(sh);
        }
    }

    pub fn cancel_alt_tab(&mut self, sh: &Shell) {
        if self.alt_tab.take().is_some() {
            self.redraw_all(sh);
        }
    }

    pub(super) fn draw_alt_tab_overlay(&mut self) {
        let Some(at) = self.alt_tab.clone() else { return; };
        if at.items.is_empty() {
            return;
        }
        let cols = at.items.len().min(6);
        let tile_w = 112usize;
        let tile_h = 84usize;
        let pw = (cols * tile_w + 36).min(self.width.saturating_sub(40));
        let ph = tile_h + 62;
        let px = (self.width.saturating_sub(pw)) / 2;
        let py = (self.bar_y.saturating_sub(ph)) / 2;

        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, px as i32, py as i32, pw as i32, ph as i32, self.bar_y, true);
        self.blur_rect(px, py, pw, ph, 7);

        let (wi, hi) = (pw as i32, ph as i32);
        for ly in 0..hi {
            for lx in 0..wi {
                let cov = gfx::rrect_coverage(lx, ly, wi, hi, 8, 2);
                if cov == 0 { continue; }
                let outer = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1 || cov < 200;
                let inner = lx == 1 || lx == wi - 2 || ly == 1 || ly == hi - 2;
                let (c, ba) = if outer {
                    ((16, 38, 56), 235u32)
                } else if inner {
                    ((240, 250, 255), 210u32)
                } else {
                    ((216, 236, 250), 178u32)
                };
                self.blend_px(px + lx as usize, py + ly as usize, c.0, c.1, c.2, ((cov as u32 * ba) / 255) as u8);
            }
        }

        let start_x = px + (pw.saturating_sub(cols * tile_w)) / 2;
        let ty = py + 16;
        for (i, &wid) in at.items.iter().take(cols).enumerate() {
            let tx = start_x + i * tile_w + 4;
            let tw = tile_w - 8;
            let is_sel = i == at.selected;
            if is_sel {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, tx, ty, tw, tile_h, true);
            } else {
                self.fill_rect_alpha(tx, ty, tw, tile_h, (255, 255, 255), 115);
            }
            let ix = (tx + tw / 2 - 12) as i32;
            let iy = (ty + 14) as i32;
            match wid {
                WindowId::Explorer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.computer, ix - 8, iy - 4),
                WindowId::Notepad => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.notepad, ix - 8, iy - 4),
                WindowId::Console => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console, ix - 8, iy - 4),
                WindowId::Personalize => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control, ix - 8, iy - 4),
                WindowId::PhotoViewer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.notepad, ix - 8, iy - 4),
                WindowId::App(slot) if crate::gui::app_host::slot_title_and_kind(slot).1 => {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp, ix - 8, iy - 4);
                }
                _ => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_orb, ix - 8, iy - 4),
            }
            let lbl = wid.taskbar_label();
            let short: String = lbl.chars().take(13).collect();
            self.draw_text_aa(tx + 8, ty + 62, &short, 11, (16, 36, 56), tw.saturating_sub(14));
        }

        let sel_title = at.items[at.selected].taskbar_label();
        let hdr = format!("Alternar para: {}", sel_title);
        let tw = self.font.measure_width_ex(&hdr, 13, true);
        let hx = px + pw.saturating_sub(tw) / 2;
        self.draw_text_bold(hx, py + ph - 28, &hdr, 13, (14, 42, 72), pw.saturating_sub(24));
    }

}
