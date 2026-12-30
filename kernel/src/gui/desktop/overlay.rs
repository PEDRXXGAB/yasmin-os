use alloc::{boxed::Box,format};
use alloc::string::String;
use alloc::vec::Vec;

use super::{Desktop, DesktopShell, WindowId, WindowRect};
use crate::fs::fat32;
use crate::drivers::keyboard::KeyEvent;
use crate::gui::{gfx, qoi};
use crate::shell::Shell;

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ContextAction {
    RefreshDesktop,
    DesktopView,
    DesktopGrid,
    DesktopSize,
    DesktopVisibility,
    DesktopArrange,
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
    ExplorerInspectArchive(usize),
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
    ExplorerOpenTerminalHere(Option<usize>),
    ExplorerCompareParent,
    ExplorerToggleFolderColor(usize),
    ExplorerBatchRename,
    PowerUser(usize),
    SnapLayout(WindowId, usize),
    WindowSystem(WindowId, usize),
    TaskbarPin(WindowId),
    TaskbarNewWindow(WindowId),
    TaskbarCloseAll(WindowId),
    TaskbarRecent(usize),
    ProductivityInsert(usize),
    KeyboardLayout(bool),
    Widget(usize),
    WindowMinimize(WindowId),
    WindowToggleMax(WindowId),
    WindowClose(WindowId),
    HyperOpenApp(u8),
    HyperTogglePin(u8),
    HyperAppInfo(u8),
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
    opened: u64,
    submenu: Option<Box<ContextMenuState>>,
}

#[derive(Clone)]
pub struct AltTabState {
    pub items: Vec<WindowId>,
    pub selected: usize,
}

impl Desktop {
    pub fn show_productivity_panel(&mut self, sh: &Shell) {
        let mut items = alloc::vec![
            ContextItem { label: String::from("😀  😄  😂  🥰  😊  👍  ❤️"), action: ContextAction::ProductivityInsert(0) },
            ContextItem { label: String::from("©  ™  €  °  ±  →  ✓  §  •"), action: ContextAction::ProductivityInsert(1) },
        ];
        for (index, text) in crate::gui::clipboard::history().iter().enumerate() {
            let label: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(28).collect();
            items.push(ContextItem { label: format!("Recente: {}", label), action: ContextAction::PasteHistory(index) });
        }
        self.open_context_menu(self.width / 2, self.bar_y, items, sh);
    }

    pub fn show_keyboard_layout_menu(&mut self, sh: &Shell) {
        let items = alloc::vec![
            ContextItem { label: String::from(if self.keyboard_abnt2 { "✓ PT-BR (ABNT2)" } else { "PT-BR (ABNT2)" }), action: ContextAction::KeyboardLayout(true) },
            ContextItem { label: String::from(if self.keyboard_abnt2 { "EN-US (Internacional)" } else { "✓ EN-US (Internacional)" }), action: ContextAction::KeyboardLayout(false) },
        ];
        self.open_context_menu(self.width.saturating_sub(270), self.bar_y, items, sh);
    }

    pub fn show_widgets_menu(&mut self, sh: &Shell) {
        let items = alloc::vec![
            ContextItem { label: String::from("Clima"), action: ContextAction::Widget(0) },
            ContextItem { label: String::from("Calendário"), action: ContextAction::Widget(1) },
            ContextItem { label: String::from("Notas"), action: ContextAction::Widget(2) },
            ContextItem { label: String::from("Saúde do Sistema / Yasmin Guard"), action: ContextAction::Widget(3) },
            ContextItem { label: String::from("Notícias"), action: ContextAction::Widget(4) },
        ];
        self.open_context_menu(8, self.bar_y, items, sh);
    }

    pub fn open_snap_layouts(&mut self, id: WindowId, sh: &Shell) {
        let items = alloc::vec![
            ContextItem { label: String::from("Duas colunas 50/50"), action: ContextAction::SnapLayout(id, 0) },
            ContextItem { label: String::from("Duas colunas 2/3 + 1/3"), action: ContextAction::SnapLayout(id, 1) },
            ContextItem { label: String::from("Três colunas"), action: ContextAction::SnapLayout(id, 2) },
            ContextItem { label: String::from("Grade 2 × 2"), action: ContextAction::SnapLayout(id, 3) },
        ];
        let r = self.rects[id.index()];
        let maximize = Self::caption_rects(r)[1];
        self.open_context_menu(maximize.x.saturating_sub(108), maximize.y + maximize.h + 2, items, sh);
    }

    pub fn open_window_system_menu(&mut self, id: WindowId, x: usize, y: usize, sh: &Shell) {
        let items = alloc::vec![
            ContextItem { label: String::from("Restaurar"), action: ContextAction::WindowSystem(id, 0) },
            ContextItem { label: String::from("Mover"), action: ContextAction::WindowSystem(id, 1) },
            ContextItem { label: String::from("Redimensionar"), action: ContextAction::WindowSystem(id, 2) },
            ContextItem { label: String::from("Minimizar"), action: ContextAction::WindowSystem(id, 3) },
            ContextItem { label: String::from("Maximizar"), action: ContextAction::WindowSystem(id, 4) },
            ContextItem { label: String::from("Sempre no topo"), action: ContextAction::WindowSystem(id, 5) },
            ContextItem { label: String::from("Mover para Área de Trabalho 1"), action: ContextAction::WindowSystem(id, 6) },
            ContextItem { label: String::from("Mover para Área de Trabalho 2"), action: ContextAction::WindowSystem(id, 7) },
            ContextItem { label: String::from("Mover para Área de Trabalho 3"), action: ContextAction::WindowSystem(id, 8) },
            ContextItem { label: String::from("Mover para Área de Trabalho 4"), action: ContextAction::WindowSystem(id, 9) },
            ContextItem { label: String::from("Fechar"), action: ContextAction::WindowSystem(id, 10) },
        ];
        self.open_context_menu(x, y, items, sh);
    }

    pub fn open_power_user_menu(&mut self, sh: &Shell) {
        let items = alloc::vec![
            ContextItem { label: String::from("Apps Instalados"), action: ContextAction::PowerUser(0) },
            ContextItem { label: String::from("Gerenciador de Dispositivos"), action: ContextAction::PowerUser(1) },
            ContextItem { label: String::from("Gerenciador de Discos"), action: ContextAction::PowerUser(2) },
            ContextItem { label: String::from("Gerenciador de Tarefas"), action: ContextAction::PowerUser(3) },
            ContextItem { label: String::from("Terminal (Admin)"), action: ContextAction::PowerUser(4) },
            ContextItem { label: String::from("Configurações"), action: ContextAction::PowerUser(5) },
            ContextItem { label: String::from("Executar"), action: ContextAction::PowerUser(6) },
            ContextItem { label: String::from("Desligar"), action: ContextAction::PowerUser(7) },
            ContextItem { label: String::from("Reiniciar"), action: ContextAction::PowerUser(8) },
            ContextItem { label: String::from("Suspender (S3)"), action: ContextAction::PowerUser(9) },
            ContextItem { label: String::from("Ejetar D:\\ com segurança"), action: ContextAction::PowerUser(11) },
            ContextItem { label: String::from("Modo Recuperação (fsck / OTA)"), action: ContextAction::PowerUser(12) },
            ContextItem { label: String::from("Área de Trabalho"), action: ContextAction::PowerUser(10) },
        ];
        self.open_context_menu(8, self.bar_y, items, sh);
    }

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
        let w = 245usize.min(self.width.saturating_sub(8));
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
            opened: crate::arch::idt::ticks(),
            submenu: None,
        });
        self.redraw_all(sh);
    }

    pub fn close_context_menu(&mut self, sh: &Shell) {
        if self.context_menu.take().is_some() {
            self.redraw_all(sh);
        }
    }

    pub(super) fn context_animating(&mut self)->bool {
        let now=crate::arch::idt::ticks();
        !self.visual.reduce_motion && self.context_menu.as_ref().is_some_and(|menu|
            now.saturating_sub(menu.opened)<=10 || menu.submenu.as_ref().is_some_and(|m|now.saturating_sub(m.opened)<=10))
    }

    pub(super) fn draw_context_menu(&mut self) {
        let Some(cm)=self.context_menu.clone() else{return;};
        self.paint_context(&cm);
        if let Some(ref sub)=cm.submenu{self.paint_context(sub);}
    }

    fn paint_context(&mut self,cm:&ContextMenuState){
        let (x,y,w,h)=(cm.x,cm.y,cm.w,cm.h);
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        let elapsed=crate::arch::idt::ticks().saturating_sub(cm.opened);
        let fade=if self.visual.reduce_motion{255}else{(105+elapsed*16).min(255) as u8};
        gfx::draw_soft_shadow(self.back_buf,self.width,self.height,x as i32,y as i32,w as i32,h as i32,self.bar_y,true);
        let (fg, bg) = if self.is_hyper() {
            // #90: Sleek rounded Material You context menu for Hyper
            self.fill_aurora_round_rect(x, y + 2, w, h, (0, 0, 0), 86, 12);
            self.fill_aurora_round_rect(x, y, w, h, pal.border, 235, 12);
            self.fill_aurora_round_rect(x + 1, y + 1, w.saturating_sub(2), h.saturating_sub(2), pal.surface, 248, 11);
            (pal.text, pal.surface)
        } else if aurora {
            self.fill_rect(x, y, w, h, pal.border);
            self.fill_rect(x + 1, y + 1, w.saturating_sub(2), h.saturating_sub(2), pal.surface);
            self.fill_rect(x + 1, y + 1, w.saturating_sub(2), 2, pal.accent);
            (pal.text, pal.surface)
        } else {
            self.blur_rect(x+2,y+2,w-4,h-4,self.aero.blur);
            let (tint,light)=self.glass_tint_colors();
            self.fill_rect_alpha(x,y,w,h,(36,62,89),fade);
            self.fill_rect_alpha(x+1,y+1,w-2,h-2,light,fade);
            let bg = if self.dark_theme { (26, 34, 46) } else { (250, 253, 255) };
            let fg = if self.dark_theme { (228, 238, 250) } else { (18, 36, 54) };
            self.fill_rect_alpha(x+5,y+5,w-10,h-10,bg,if self.visual.contrast{255}else{fade.max(210)});
            self.fill_rect_alpha(x+5,y+5,24,h-10,tint,72);
            self.fill_rect_alpha(x+30,y+6,1,h-12,(112,151,180),130);
            (fg, bg)
        };
        let _ = bg;
        for (i,item) in cm.items.iter().enumerate(){
            let row=y+5+i*26;
            if i > 0 {
                let sep = if aurora { pal.border } else { (140, 168, 194) };
                self.fill_rect_alpha(x + 34, row, w.saturating_sub(42), 1, sep, if aurora { 120 } else { 45 });
            }
            if cm.hover==Some(i){
                if self.is_hyper() {
                    self.fill_aurora_round_rect(x + 5, row, w.saturating_sub(10), 25, pal.accent_soft, 235, 8);
                } else if aurora {
                    self.fill_rect(x + 4, row, w.saturating_sub(8), 25, pal.accent_soft);
                    self.fill_rect(x + 4, row, 2, 25, pal.accent);
                } else {
                    gfx::draw_yasmin_pill(self.back_buf,self.width,self.height,x+6,row,w-12,25,true,true,self.dark_theme);
                }
            }
            let icon=match item.action{
                ContextAction::OpenExplorer|ContextAction::NewFolderDesktop|ContextAction::ExplorerNewFolder=>&self.theme.folder,
                ContextAction::OpenConsole=>&self.theme.console_mini,
                ContextAction::OpenPersonalize|ContextAction::DesktopView|ContextAction::DesktopGrid|ContextAction::DesktopSize=>&self.theme.control_mini,
                ContextAction::ExplorerDeleteEntry(_)|ContextAction::WindowClose(_)=>&self.theme.recycle,
                _=>&self.theme.file,
            };
            qoi::blit_fit(self.back_buf,self.width,self.height,icon,x+9,row+5,15,15);
            let shortcut = match item.action {
                ContextAction::ExplorerCopyEntry(_) => Some("Ctrl+C"),
                ContextAction::ExplorerPaste => Some("Ctrl+V"),
                ContextAction::ExplorerDeleteEntry(_) => Some("Del"),
                ContextAction::OpenExplorer => Some("Win+E"),
                ContextAction::OpenConsole => Some("Ctrl+T"),
                ContextAction::WindowClose(_) => Some("Alt+F4"),
                _ => None,
            };
            let label_max = if shortcut.is_some() { w.saturating_sub(96) } else { w.saturating_sub(58) };
            self.draw_text_aa(x + 37, row + 5, &item.label, 12, fg, label_max);
            if let Some(sc) = shortcut {
                let sw = self.font.measure_width(sc, 10);
                let sc_col = if self.dark_theme { (138, 162, 188) } else { (104, 126, 148) };
                self.draw_text_aa(x + w.saturating_sub(sw + 12), row + 6, sc, 10, sc_col, sw + 4);
            }
            if item.action==ContextAction::DesktopView {
                self.draw_text_bold(x+w-21,row+4,"›",14,if self.dark_theme { (186, 218, 252) } else { (25, 67, 101) },14);
            }
        }
    }

    fn menu_row(menu:&ContextMenuState,x:usize,y:usize)->Option<usize>{
        if !(menu.x..menu.x+menu.w).contains(&x) || !(menu.y+5..menu.y+menu.h-5).contains(&y){return None;}
        let idx=(y-menu.y-5)/26;
        (idx<menu.items.len()).then_some(idx)
    }

    pub(super) fn hit_context_menu(&self,x:usize,y:usize)->Option<ContextAction>{
        let m=self.context_menu.as_ref()?;
        if let Some(action)=m.submenu.as_ref().and_then(|s|Self::menu_row(s,x,y).map(|i|s.items[i].action)){
            return Some(action);
        }
        Self::menu_row(m,x,y).map(|i|m.items[i].action)
    }

    pub(super) fn context_hover(&mut self,x:usize,y:usize,sh:&Shell){
        let Some(m)=self.context_menu.as_mut() else{return;};
        if let Some(sub)=m.submenu.as_mut(){
            if let Some(i)=Self::menu_row(sub,x,y){
                if sub.hover!=Some(i){sub.hover=Some(i);self.redraw_all(sh);}
                return;
            }
        }
        let row=Self::menu_row(m,x,y);
        if m.hover==row{return;}
        m.hover=row;
        if row.is_some_and(|i|m.items[i].action==ContextAction::DesktopView){
            let items=alloc::vec![
                ContextItem{label:format!("Ícones  ·  {}",["Pequenos","Médios","Grandes"][self.visual.icon_size as usize]),action:ContextAction::DesktopSize},
                ContextItem{label:if self.visual.grid{"Grade  ·  Ligada"}else{"Grade  ·  Desligada"}.into(),action:ContextAction::DesktopGrid},
                ContextItem{label:"Organizar ícones na grade".into(),action:ContextAction::DesktopArrange},
                ContextItem{label:if self.visual.hide_icons{"Mostrar ícones"}else{"Ocultar ícones"}.into(),action:ContextAction::DesktopVisibility},
            ];
            let w=214;
            let h=items.len()*26+10;
            let sx=if m.x+m.w+w<self.width {m.x+m.w-1}else{m.x.saturating_sub(w-1)};
            let sy=(m.y+row.unwrap_or(0)*26).min(self.bar_y.saturating_sub(h+4));
            m.submenu=Some(Box::new(ContextMenuState{x:sx,y:sy,w,h,items,hover:None,
                opened:crate::arch::idt::ticks(),submenu:None}));
        } else if row.is_some(){m.submenu=None;}
        self.redraw_all(sh);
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
        let orb_top = self.height.saturating_sub(self.theme.start_orb.height);
        if my >= self.bar_y && my >= orb_top && mx < 48 {
            self.open_power_user_menu(sh);
            return None;
        }
        // #28: Right-click on a Hyper App Drawer icon opens Open / Pin / Info context menu
        if self.is_hyper() && self.menu_open && self.handle_hyper_drawer_right_click(mx, my, sh) {
            return None;
        }
        self.menu_open = false;

        // Right-click the desktop indicators to open the workspace overview (Aero/Aurora only).
        if !self.is_hyper() && my >= self.bar_y {
            let first=self.width.saturating_sub(self.tray_width()+52);
            if !(self.is_aurora() && self.width < 800) && (first..first+48).contains(&mx){
                self.context_menu=None;
                self.visual.overview=!self.visual.overview;
                self.redraw_all(sh);
                return None;
            }
            if self.handle_tray_icon_click(mx, sh) {
                return None;
            }
            let open_list = self.taskbar_order.clone();
            for (i, id) in open_list.iter().enumerate() {
                if self.taskbar_button_rect(i).contains(mx, my) {
                    let mut items = alloc::vec![
                        ContextItem {
                            label: String::from(if self.minimized[id.index()] { "Restaurar" } else { "Minimizar" }),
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
                        ContextItem {
                            label: if self.taskbar_pinned[id.index()] { String::from("Desafixar da barra") } else { String::from("Fixar na barra") },
                            action: ContextAction::TaskbarPin(*id),
                        },
                        ContextItem { label: String::from("Nova janela / aba"), action: ContextAction::TaskbarNewWindow(*id) },
                        ContextItem { label: String::from("Fechar todas as janelas"), action: ContextAction::TaskbarCloseAll(*id) },
                    ];
                    if *id == WindowId::Explorer {
                        for (recent_index, path) in self.explorer.recent_paths().iter().enumerate() {
                            items.push(ContextItem {
                                label: format!("Abrir pasta recente: {}", path),
                                action: ContextAction::TaskbarRecent(recent_index),
                            });
                        }
                    } else if *id == WindowId::Notepad {
                        items.push(ContextItem {
                            label: format!("Arquivo atual: {}", self.notepad.filename),
                            action: ContextAction::TaskbarNewWindow(WindowId::Notepad),
                        });
                    }
                    self.open_context_menu(mx, my, items, sh);
                    return None;
                }
            }
            return None;
        }

        // 2. Clique direito dentro de uma janela visivel (Z-order frente -> tras)
        let (window_order, window_count) = self.snapshot_z_order();
        let rev_order: Vec<WindowId> = window_order[..window_count].iter().rev().copied().collect();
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
                self.open_window_system_menu(id, mx, my, sh);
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
                        if entry.is_dir && entry.name != ".." {
                            items.push(ContextItem {
                                label: if self.explorer.custom_folder_colors.iter().any(|name| name == &entry.name) {
                                    String::from("Restaurar cor da pasta")
                                } else {
                                    String::from("Destacar pasta em azul")
                                },
                                action: ContextAction::ExplorerToggleFolderColor(idx),
                            });
                        }
                        if !entry.is_dir && entry.name != ".." {
                            let lower = entry.name.to_ascii_lowercase();
                            if lower.ends_with(".zip") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
                                items.push(ContextItem {
                                    label: format!("Explorar '{}'", entry.name),
                                    action: ContextAction::ExplorerInspectArchive(idx),
                                });
                            }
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
                        items.push(ContextItem {
                            label: String::from("Abrir terminal nesta pasta"),
                            action: ContextAction::ExplorerOpenTerminalHere(Some(idx)),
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
                if self.file_clipboard.is_some() {
                    items.push(ContextItem { label: "Colar arquivo aqui".into(), action: ContextAction::ExplorerPaste });
                }
                items.push(ContextItem { label: String::from("Abrir terminal nesta pasta"), action: ContextAction::ExplorerOpenTerminalHere(None) });
                items.push(ContextItem { label: String::from("Comparar com pasta anterior"), action: ContextAction::ExplorerCompareParent });
                items.push(ContextItem { label: String::from("Renomear arquivos em lote (BATCHnnn)"), action: ContextAction::ExplorerBatchRename });
                self.open_context_menu(mx, my, items, sh);
                return None;
            }
            return None;
        }

        // 3. Clique direito sobre um icone da Area de Trabalho -> Remover ou Abrir!
        if !self.visual.hide_icons && let Some(idx) = (0..self.icon_positions.len()).find(|&i| {
            (self.aero.icon_hidden & (1u32 << i)) == 0 && self.icon_rect(i).contains(mx, my)
        }) {
            let items = alloc::vec![
                ContextItem { label: String::from("Remover da Area de Trabalho"), action: ContextAction::RemoveDesktopIcon(idx) },
                ContextItem { label: String::from("Restaurar Icones Padrao"), action: ContextAction::RestoreDesktopIcons },
            ];
            self.open_context_menu(mx, my, items, sh);
            return None;
        }
        let (icon_w, icon_h, _) = self.icon_metrics();
        if !self.visual.hide_icons && let Some(ci) = self.aero.custom_icons.iter().position(|(_, _, cx, cy)| {
            super::WindowRect { x: *cx, y: *cy, w: icon_w, h: icon_h }.contains(mx, my)
        }) {
            let items = alloc::vec![
                ContextItem { label: String::from("Remover Atalho"), action: ContextAction::RemoveDesktopIcon(self.icon_positions.len() + ci) },
            ];
            self.open_context_menu(mx, my, items, sh);
            return None;
        }

        // Desktop commands and the Display submenu.
        let items = alloc::vec![
            ContextItem { label: "Exibir".into(), action: ContextAction::DesktopView },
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
            ContextAction::DesktopView => {}
            ContextAction::DesktopSize => {
                self.visual.icon_size=(self.visual.icon_size+1)%3;
                if self.visual.grid { self.arrange_icons(); }
                self.save_theme_to_disk();self.redraw_all(sh);
            }
            ContextAction::DesktopGrid => {
                self.visual.grid=!self.visual.grid;
                if self.visual.grid{self.arrange_icons();}
                self.save_theme_to_disk();self.redraw_all(sh);
            }
            ContextAction::DesktopArrange => {self.arrange_icons();self.save_theme_to_disk();self.redraw_all(sh);}
            ContextAction::DesktopVisibility => {
                self.visual.hide_icons=!self.visual.hide_icons;
                self.save_theme_to_disk();self.redraw_all(sh);
            }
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
            ContextAction::PowerUser(action) => match action {
                0 => self.open_puter_registry(super::puter_registry::RegistryTab::InstalledApps, sh),
                1 => self.open_or_focus(WindowId::DevMgr, sh),
                2 => self.open_or_focus(WindowId::DiskManager, sh),
                3 => self.open_or_focus(WindowId::TaskManager, sh),
                4 => self.open_or_focus(WindowId::Console, sh),
                5 => self.open_or_focus(WindowId::ControlPanel, sh),
                6 => self.open_or_focus(WindowId::RunDialog, sh),
                7 => return super::ClickAction::Shutdown,
                8 => return super::ClickAction::Reboot,
                9 => return super::ClickAction::Suspend,
                11 => {
                    match crate::fs::extra_fs::eject_drive_d() {
                        Ok(v) => self.show_toast("Ejeção Segura", &format!("D:\\ ({}) ejetado com segurança!", v.label)),
                        Err(e) => self.show_toast("Ejeção Segura", e),
                    }
                    self.redraw_all(sh);
                }
                12 => {
                    let _ = self.execute_run_dialog("recovery", sh);
                }
                _ => {
                    self.toggle_show_desktop(sh);
                    self.context_menu = None;
                }
            },
            ContextAction::SnapLayout(id, layout) => {
                let index = id.index();
                if self.maximized[index] {
                    self.saved_rects[index] = self.rects[index];
                }
                self.maximized[index] = false;
                let work_w = self.width.saturating_sub(self.sidebar_w);
                let work_h = self.bar_y;
                let (x, width, height) = match layout {
                    0 => (4, work_w / 2, work_h.saturating_sub(8)),
                    1 => (4, work_w * 2 / 3, work_h.saturating_sub(8)),
                    2 => (4, work_w / 3, work_h.saturating_sub(8)),
                    _ => (4, work_w / 2, work_h / 2),
                };
                self.rects[index] = WindowRect {
                    x,
                    y: 4,
                    w: width.saturating_sub(6).max(160),
                    h: height.saturating_sub(6).max(100),
                };
                self.open_or_focus(id, sh);
                self.redraw_all(sh);
            }
            ContextAction::WindowSystem(id, action) => {
                let index = id.index();
                match action {
                    0 => {
                        if self.maximized[index] {
                            self.toggle_maximize(id, sh);
                        } else {
                            self.open_or_focus(id, sh);
                        }
                    }
                    1 => {
                        let rect = self.rects[index];
                        return super::ClickAction::StartDrag(
                            id,
                            rect.w / 2,
                            15,
                        );
                    }
                    2 => return super::ClickAction::StartResize(
                        id,
                        super::ResizeEdge::BottomRight,
                        self.cursor_x,
                        self.cursor_y,
                        self.rects[index],
                    ),
                    3 => self.minimize_window(id, sh),
                    4 => {
                        if !self.maximized[index] {
                            self.toggle_maximize(id, sh);
                        }
                    }
                    5 => {
                        self.always_on_top[index] = !self.always_on_top[index];
                        self.redraw_all(sh);
                    }
                    6..=9 => {
                        let workspace = (action - 6) as u8;
                        self.win_workspace[index] = workspace;
                        self.select_workspace(workspace, sh);
                    }
                    _ => {
                        self.close_window(id, sh);
                    }
                }
            }
            ContextAction::TaskbarPin(id) => {
                let index = id.index();
                self.taskbar_pinned[index] = !self.taskbar_pinned[index];
                if self.taskbar_pinned[index] && !self.taskbar_order.contains(&id) {
                    self.taskbar_order.push(id);
                } else if !self.taskbar_pinned[index] && !self.z_order.contains(&id) {
                    self.taskbar_order.retain(|item| *item != id);
                }
                self.redraw_all(sh);
            }
            ContextAction::TaskbarNewWindow(id) => {
                self.open_or_focus(id, sh);
                if matches!(id, WindowId::Explorer | WindowId::Console) {
                    self.files_key(KeyEvent::NewTab, sh);
                }
            }
            ContextAction::TaskbarCloseAll(id) => {
                self.close_window(id, sh);
            }
            ContextAction::TaskbarRecent(index) => {
                if self.explorer.open_recent_path(index) {
                    self.open_or_focus(WindowId::Explorer, sh);
                    self.redraw_all(sh);
                }
            }
            ContextAction::ProductivityInsert(index) => {
                let text = match index {
                    0 => "😀 😄 😂 🥰 😊 👍 ❤️",
                    _ => "© ™ € ° ± → ✓ § •",
                };
                crate::gui::clipboard::set_text(text);
                self.handle_clipboard_paste(sh);
            }
            ContextAction::KeyboardLayout(abnt2) => {
                self.keyboard_abnt2 = abnt2;
                crate::drivers::keyboard::set_abnt2(abnt2);
                crate::set_language(!abnt2);
                self.context_menu = None;
                self.show_toast("Idioma e teclado", if abnt2 { "PT-BR (ABNT2)" } else { "EN-US (Internacional)" });
                self.redraw_all(sh);
            }
            ContextAction::Widget(widget) => {
                self.context_menu = None;
                match widget {
                    0 => { self.refresh_weather(); self.open_or_focus(WindowId::ClockApp, sh); }
                    1 => self.open_or_focus(WindowId::CalendarApp, sh),
                    2 => self.open_or_focus(WindowId::StickyNote, sh),
                    3 => self.open_or_focus(WindowId::SysMonitor, sh),
                    _ => { self.refresh_news_rss(); self.open_or_focus(WindowId::NewsApp, sh); }
                }
                self.redraw_all(sh);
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
            ContextAction::OpenBrowser => return self.launch_internet(sh),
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
            ContextAction::ExplorerOpenTerminalHere(index) => {
                if self.explorer.cwd_path.starts_with("C:") {
                    sh.cwd_path = index
                        .and_then(|index| self.explorer.entries.get(index))
                        .filter(|entry| entry.is_dir)
                        .map(|entry| format!("{}\\{}", self.explorer.cwd_path.trim_end_matches('\\'), entry.name))
                        .unwrap_or_else(|| self.explorer.cwd_path.clone());
                    self.open_or_focus(WindowId::Console, sh);
                }
            }
            ContextAction::ExplorerCompareParent => {
                let current: Vec<String> = self.explorer.entries.iter()
                    .filter(|entry| entry.name != "..")
                    .map(|entry| entry.name.clone())
                    .collect();
                let parent = fat32::find_entry(self.explorer.cwd_cluster, "..");
                if let Some(parent) = parent {
                    let parent_entries = fat32::list_dir(parent.first_cluster).unwrap_or_default();
                    let parent_path = self.explorer.cwd_path
                        .trim_end_matches('\\')
                        .rfind('\\')
                        .map(|position| {
                            if position == 2 {
                                String::from("C:\\")
                            } else {
                                self.explorer.cwd_path[..position].into()
                            }
                        })
                        .unwrap_or_else(|| String::from("C:\\"));
                    let only_here: Vec<&str> = current.iter()
                        .filter(|name| !parent_entries.iter().any(|entry| entry.name.eq_ignore_ascii_case(name)))
                        .map(String::as_str)
                        .collect();
                    let only_parent: Vec<&str> = parent_entries.iter()
                        .filter(|entry| entry.name != ".." && !current.iter().any(|name| name.eq_ignore_ascii_case(&entry.name)))
                        .map(|entry| entry.name.as_str())
                        .collect();
                    let text = format!(
                        "Pasta atual: {}\nItens exclusivos: {}\n{}\n\nPasta anterior: {}\nItens exclusivos: {}\n{}",
                        self.explorer.cwd_path,
                        only_here.len(),
                        only_here.join("\n"),
                        parent_path,
                        only_parent.len(),
                        only_parent.join("\n")
                    );
                    self.dialog = Some(crate::subsystems::windows::WinMessageBox {
                        title: "Comparar pastas".into(),
                        text,
                        flags: 0,
                    });
                    self.redraw_all(sh);
                }
            }
            ContextAction::ExplorerToggleFolderColor(index) => {
                if let Some(entry) = self.explorer.entries.get(index).filter(|entry| entry.is_dir && entry.name != "..") {
                    let name = entry.name.clone();
                    if let Some(position) = self.explorer.custom_folder_colors.iter().position(|item| item == &name) {
                        self.explorer.custom_folder_colors.remove(position);
                    } else {
                        self.explorer.custom_folder_colors.push(name);
                    }
                    self.redraw_all(sh);
                }
            }
            ContextAction::ExplorerBatchRename => {
                if self.explorer.cwd_path.starts_with("D:") {
                    self.show_toast("Renomear em lote", "A unidade atual não permite gravação.");
                    return super::ClickAction::None;
                }
                let entries = self.explorer.entries.clone();
                let original_names: Vec<String> = entries.iter().map(|entry| entry.name.to_ascii_uppercase()).collect();
                let mut renamed = 0usize;
                let mut sequence = 1usize;
                for entry in entries.iter().filter(|entry| !entry.is_dir && entry.name != "..") {
                    if sequence > 999 {
                        break;
                    }
                    let extension = entry.name.rsplit_once('.')
                        .map(|(_, extension)| extension)
                        .filter(|extension| !extension.is_empty() && extension.len() <= 3 && extension.is_ascii());
                    let new_name = extension
                        .map(|extension| format!("BATCH{:03}.{}", sequence, extension))
                        .unwrap_or_else(|| format!("BATCH{:03}", sequence));
                    sequence += 1;
                    if original_names.iter().any(|name| name == &new_name.to_ascii_uppercase()) {
                        continue;
                    }
                    let short_name = entry.name.rsplit_once('.')
                        .map_or(entry.name.as_str(), |(base, extension)| {
                            if base.len() <= 8 && extension.len() <= 3 { entry.name.as_str() } else { "" }
                        });
                    if short_name.is_empty() || short_name.len() > 12 || !short_name.is_ascii() {
                        continue;
                    }
                    if fat32::rename_file(self.explorer.cwd_cluster, short_name, &new_name).is_ok() {
                        renamed += 1;
                    }
                }
                self.explorer.refresh();
                self.show_toast("Renomear em lote", &format!("{} arquivo(s) renomeado(s).", renamed));
                self.redraw_all(sh);
            }
            ContextAction::ExplorerInspectArchive(idx) => {
                if let Some(entry) = self.explorer.entries.get(idx).cloned() {
                    let body = fat32::read_complete(&entry, 4 * 1024 * 1024)
                        .map(|bytes| crate::fs::archive::format_archive_listing(&entry.name, &bytes))
                        .unwrap_or_else(|e| format!("Falha ao ler '{}': {}", entry.name, e));
                    self.dialog = Some(crate::subsystems::windows::WinMessageBox {
                        title: format!("Conteúdo de {}", entry.name),
                        text: body,
                        flags: 0,
                    });
                    self.redraw_all(sh);
                }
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
            ContextAction::HyperOpenApp(kind) => {
                self.menu_open = false;
                self.start_search.clear();
                return self.launch_hyper_app(kind, sh);
            }
            ContextAction::HyperTogglePin(kind) => {
                self.toggle_hyper_dock_pin(kind, sh);
            }
            ContextAction::HyperAppInfo(kind) => {
                self.show_hyper_app_info(kind);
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
            let items: Vec<WindowId> = self.z_order.iter().rev().copied()
                .filter(|id| self.win_workspace[id.index()] == self.active_workspace)
                .collect();
            if items.is_empty() { return; }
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
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        if self.is_hyper() {
            // #108: Rounded central capsule Alt+Tab switcher for Hyper
            self.fill_aurora_round_rect(px, py + 4, pw, ph, (0, 0, 0), 96, 20);
            self.fill_aurora_round_rect(px, py, pw, ph, pal.border, 235, 20);
            self.fill_aurora_round_rect(px + 1, py + 1, pw.saturating_sub(2), ph.saturating_sub(2), pal.window_bg, 248, 19);
            self.fill_aurora_round_rect(px + 12, py + ph.saturating_sub(26), pw.saturating_sub(24), 20, pal.surface_alt, 230, 10);
        } else if aurora {
            self.fill_rect(px, py, pw, ph, pal.border);
            self.fill_rect(px + 1, py + 1, pw.saturating_sub(2), ph.saturating_sub(2), pal.window_bg);
            self.fill_rect(px + 1, py + 1, pw.saturating_sub(2), 2, pal.accent);
            self.fill_rect(px + 1, py + ph.saturating_sub(28), pw.saturating_sub(2), 27, pal.header);
            self.fill_rect(px + 1, py + ph.saturating_sub(28), pw.saturating_sub(2), 1, pal.border);
        } else {
            self.blur_rect(px, py, pw, ph, 7);

            let (wi, hi) = (pw as i32, ph as i32);
            for ly in 0..hi {
                for lx in 0..wi {
                    let cov = gfx::rrect_coverage(lx, ly, wi, hi, 8, 2);
                    if cov == 0 { continue; }
                    let outer = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1 || cov < 200;
                    let inner = lx == 1 || lx == wi - 2 || ly == 1 || ly == hi - 2;
                    let (c, ba) = if outer {
                        ((16, 38, 56), 196u32)
                    } else if inner {
                        ((240, 250, 255), 210u32)
                    } else {
                        ((216, 236, 250), 178u32)
                    };
                    self.blend_px(px + lx as usize, py + ly as usize, c.0, c.1, c.2, ((cov as u32 * ba) / 255) as u8);
                }
            }
            // Crystalline top highlight line (Aero #12)
            self.fill_rect_alpha(px + 8, py + 1, pw.saturating_sub(16), 1, (255, 255, 255), 185);
        }

        let start_x = px + (pw.saturating_sub(cols * tile_w)) / 2;
        let ty = py + 16;
        let first = at.selected.saturating_sub(cols / 2).min(at.items.len().saturating_sub(cols));
        for (i, &wid) in at.items.iter().skip(first).take(cols).enumerate() {
            let tx = start_x + i * tile_w + 4;
            let tw = tile_w - 8;
            let is_sel = first + i == at.selected;
            if self.is_hyper() {
                self.fill_aurora_round_rect(tx, ty, tw, tile_h, if is_sel { pal.accent } else { pal.border }, 255, 14);
                self.fill_aurora_round_rect(tx + 1, ty + 1, tw.saturating_sub(2), tile_h.saturating_sub(2), if is_sel { pal.accent_soft } else { pal.surface }, 255, 13);
            } else if aurora {
                self.fill_rect(tx, ty, tw, tile_h, if is_sel { pal.accent } else { pal.border });
                self.fill_rect(tx + 1, ty + 1, tw.saturating_sub(2), tile_h.saturating_sub(2), if is_sel { pal.accent_soft } else { pal.surface });
            } else if is_sel {
                gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, tx, ty, tw, tile_h, true, true, self.dark_theme);
                self.fill_rect_alpha(tx + 1, ty + 1, tw.saturating_sub(2), 1, (226, 212, 255), 220);
            } else {
                self.fill_rect_alpha(tx, ty, tw, tile_h, (255, 255, 255), 115);
            }
            let ix = (tx + tw / 2 - 12) as i32;
            let iy = (ty + 14) as i32;
            if let Some((pw_t, ph_t)) = self.thumbnail_dimensions(wid, tw.saturating_sub(12), 46) {
                let px_t = tx + (tw.saturating_sub(pw_t)) / 2;
                let py_t = ty + 8 + (46usize.saturating_sub(ph_t)) / 2;
                self.fill_rect_alpha(px_t.saturating_sub(1), py_t.saturating_sub(1), pw_t + 2, ph_t + 2, (18, 36, 56), 170);
                self.blit_preview(wid, super::WindowRect { x: px_t, y: py_t, w: pw_t, h: ph_t }, 240);
            } else {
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
            }
            let lbl = wid.taskbar_label();
            let short: String = lbl.chars().take(13).collect();
            let label_ink = if aurora { pal.text } else { (16, 36, 56) };
            self.draw_text_aa(tx + 8, ty + 62, &short, 11, label_ink, tw.saturating_sub(14));
        }

        let sel_title = at.items[at.selected].taskbar_label();
        let hdr = format!("Alternar para: {}", sel_title);
        let tw = self.font.measure_width_ex(&hdr, 13, true);
        let hx = px + pw.saturating_sub(tw) / 2;
        self.draw_text_bold(hx, py + ph - 28, &hdr, 13, if aurora { pal.text } else { (14, 42, 72) }, pw.saturating_sub(24));
    }

    // ---- SELETOR INSTANTANEO DE INTERFACE (Ctrl+Alt+S) ----

    pub fn open_shell_switcher(&mut self, sh: &Shell) {
        if self.shell_switcher_open {
            self.shell_switcher_open = false;
            self.redraw_all(sh);
            return;
        }
        self.menu_open = false;
        self.context_menu = None;
        self.tray_popup = None;
        self.shell_switcher_sel = if self.tablet_mode {
            3
        } else {
            match self.desktop_shell {
                DesktopShell::Aero => 0,
                DesktopShell::Aurora => 1,
                DesktopShell::Hyper => 2,
            }
        };
        self.shell_switcher_open = true;
        self.redraw_all(sh);
    }

    fn apply_shell_switcher_choice(&mut self, idx: usize, sh: &Shell) {
        self.shell_switcher_open = false;
        match idx {
            0 => {
                if self.tablet_mode {
                    self.set_tablet_mode(false, sh);
                }
                self.set_desktop_shell(DesktopShell::Aero, sh);
                self.show_toast("Seletor de Interface", "Aero (Windows Vista) ativado!");
            }
            1 => {
                if self.tablet_mode {
                    self.set_tablet_mode(false, sh);
                }
                self.set_desktop_shell(DesktopShell::Aurora, sh);
                self.show_toast("Seletor de Interface", "Aurora (KDE Plasma / Breeze) ativado!");
            }
            2 => {
                if self.tablet_mode {
                    self.set_tablet_mode(false, sh);
                }
                self.set_desktop_shell(DesktopShell::Hyper, sh);
                self.show_toast("Seletor de Interface", "Hyper (Googlebook / Material You) ativado!");
            }
            _ => {
                self.set_tablet_mode(true, sh);
                self.show_toast("Seletor de Interface", "Modo Tablet (Live Tiles) ativado!");
            }
        }
    }

    pub fn handle_shell_switcher_key(&mut self, key: crate::drivers::keyboard::KeyEvent, sh: &Shell) -> bool {
        if !self.shell_switcher_open {
            return false;
        }
        use crate::drivers::keyboard::KeyEvent;
        match key {
            KeyEvent::Escape | KeyEvent::ShellSwitcher => {
                self.shell_switcher_open = false;
                self.redraw_all(sh);
            }
            KeyEvent::Tab | KeyEvent::Down => {
                self.shell_switcher_sel = (self.shell_switcher_sel + 1) % 4;
                self.redraw_all(sh);
            }
            KeyEvent::ShiftTab | KeyEvent::Up => {
                self.shell_switcher_sel = (self.shell_switcher_sel + 3) % 4;
                self.redraw_all(sh);
            }
            KeyEvent::Enter => {
                let sel = self.shell_switcher_sel;
                self.apply_shell_switcher_choice(sel, sh);
            }
            KeyEvent::Char('1') => self.apply_shell_switcher_choice(0, sh),
            KeyEvent::Char('2') => self.apply_shell_switcher_choice(1, sh),
            KeyEvent::Char('3') => self.apply_shell_switcher_choice(2, sh),
            KeyEvent::Char('4') => self.apply_shell_switcher_choice(3, sh),
            _ => {}
        }
        true
    }

    pub fn handle_shell_switcher_click(&mut self, mx: usize, my: usize, sh: &Shell) -> bool {
        if !self.shell_switcher_open {
            return false;
        }
        let pw = 720usize.min(self.width.saturating_sub(40));
        let ph = 248usize;
        let px = self.width.saturating_sub(pw) / 2;
        let py = self.height.saturating_sub(ph) / 2;
        if mx < px || mx >= px + pw || my < py || my >= py + ph {
            self.shell_switcher_open = false;
            self.redraw_all(sh);
            return true;
        }
        let gap = 14usize;
        let cw = (pw.saturating_sub(40 + gap * 3)) / 4;
        let ch = 142usize;
        let cy = py + 56;
        for i in 0..4 {
            let cx = px + 20 + i * (cw + gap);
            if mx >= cx && mx < cx + cw && my >= cy && my < cy + ch {
                self.apply_shell_switcher_choice(i, sh);
                return true;
            }
        }
        true
    }

    pub(super) fn draw_shell_switcher_overlay(&mut self) {
        if !self.shell_switcher_open {
            return;
        }
        // Soft dimmed backdrop
        self.fill_rect_alpha(0, 0, self.width, self.height, (8, 12, 22), 140);

        let pw = 720usize.min(self.width.saturating_sub(40));
        let ph = 248usize;
        let px = self.width.saturating_sub(pw) / 2;
        let py = self.height.saturating_sub(ph) / 2;

        // Rounded obsidian glass panel
        self.fill_aurora_round_rect(px.saturating_sub(2), py.saturating_sub(2), pw + 4, ph + 4, (124, 96, 245), 190, 18);
        self.fill_aurora_round_rect(px, py, pw, ph, (20, 24, 38), 242, 16);
        self.fill_rect_alpha(px + 18, py + 1, pw.saturating_sub(36), 1, (255, 255, 255), 80);

        self.draw_text_shadow_bold(
            px + 22,
            py + 16,
            "Seletor Instantâneo de Interface  •  Ctrl+Alt+S",
            14,
            (242, 246, 255),
            pw.saturating_sub(44),
        );

        let items: [(&str, &str, (u8, u8, u8), (u8, u8, u8)); 4] = [
            ("[1] Aero", "Windows Vista Glass", (24, 124, 178), (44, 186, 152)),
            ("[2] Aurora", "KDE Plasma 6 / Breeze", (28, 42, 74), (62, 134, 214)),
            ("[3] Hyper", "Googlebook Material You", (52, 34, 96), (132, 92, 236)),
            ("[4] Tablet", "Tela Inicial Live Tiles", (24, 72, 126), (92, 168, 234)),
        ];

        let active_idx = if self.tablet_mode {
            3
        } else {
            match self.desktop_shell {
                DesktopShell::Aero => 0,
                DesktopShell::Aurora => 1,
                DesktopShell::Hyper => 2,
            }
        };

        let gap = 14usize;
        let cw = (pw.saturating_sub(40 + gap * 3)) / 4;
        let ch = 142usize;
        let cy = py + 56;

        for (i, (title, sub, c1, c2)) in items.iter().enumerate() {
            let cx = px + 20 + i * (cw + gap);
            let is_sel = i == self.shell_switcher_sel;
            let is_active = i == active_idx;
            let border = if is_sel { (148, 122, 255) } else { (58, 68, 92) };
            let bg = if is_sel { (38, 44, 70) } else { (28, 33, 50) };

            self.fill_aurora_round_rect(cx, cy, cw, ch, border, 255, 12);
            self.fill_aurora_round_rect(cx + 2, cy + 2, cw.saturating_sub(4), ch.saturating_sub(4), bg, 255, 10);

            // Live-styled miniature preview
            let mx = cx + 10;
            let my = cy + 10;
            let mw = cw.saturating_sub(20);
            let mh = 72usize;
            self.fill_vgrad(mx, my, mw, mh, *c1, *c2);

            match i {
                0 => {
                    // Aero: mini window + bottom taskbar + right sidebar
                    self.fill_rect_alpha(mx + 8, my + 10, mw.saturating_sub(34), 38, (235, 246, 255), 220);
                    self.fill_rect_alpha(mx + mw.saturating_sub(20), my + 4, 16, mh.saturating_sub(18), (18, 34, 52), 180);
                    self.fill_rect_alpha(mx, my + mh.saturating_sub(11), mw, 11, (16, 26, 42), 230);
                }
                1 => {
                    // Aurora: dark Breeze window + floating bottom panel
                    self.fill_rect_alpha(mx + 12, my + 8, mw.saturating_sub(24), 40, (34, 38, 46), 235);
                    self.fill_rect_alpha(mx + 8, my + mh.saturating_sub(12), mw.saturating_sub(16), 9, (22, 26, 34), 235);
                }
                2 => {
                    // Hyper: top bar + centered floating dock
                    self.fill_rect_alpha(mx, my, mw, 9, (18, 18, 28), 220);
                    let dw = mw.saturating_sub(32);
                    self.fill_aurora_round_rect(mx + 16, my + mh.saturating_sub(13), dw, 10, (24, 24, 36), 235, 5);
                }
                _ => {
                    // Tablet: 2x2 live tiles grid
                    let tw = (mw.saturating_sub(18)) / 2;
                    let th = (mh.saturating_sub(18)) / 2;
                    self.fill_rect_alpha(mx + 6, my + 6, tw, th, (42, 138, 214), 235);
                    self.fill_rect_alpha(mx + 12 + tw, my + 6, tw, th, (124, 72, 214), 235);
                    self.fill_rect_alpha(mx + 6, my + 12 + th, tw, th, (38, 168, 124), 235);
                    self.fill_rect_alpha(mx + 12 + tw, my + 12 + th, tw, th, (218, 118, 48), 235);
                }
            }

            self.draw_text_bold(cx + 10, cy + 90, title, 12, (245, 248, 255), cw.saturating_sub(20));
            self.draw_text_aa(cx + 10, cy + 108, sub, 9, (176, 188, 214), cw.saturating_sub(20));
            if is_active {
                self.draw_text_bold(cx + 10, cy + 123, "● ATUAL", 9, (108, 224, 152), cw.saturating_sub(20));
            }
        }

        self.draw_text_aa(
            px + 22,
            py + ph.saturating_sub(28),
            "Teclas 1–4 ou Clique para trocar na hora  •  Tab / Enter  •  Esc para fechar",
            10,
            (168, 182, 210),
            pw.saturating_sub(44),
        );
    }

    // ---- HUD DE DESEMPENHO FLUTUANTE (Win+G) ----

    pub fn toggle_perf_hud(&mut self, sh: &Shell) {
        self.perf_hud_open = !self.perf_hud_open;
        self.redraw_all(sh);
    }

    pub(super) fn draw_perf_hud_overlay(&mut self) {
        if !self.perf_hud_open {
            return;
        }
        let pw = 256usize;
        let ph = 132usize;
        let px = 16usize;
        let py: usize = if self.is_hyper() { 40 } else { 16 };

        self.fill_aurora_round_rect(px.saturating_sub(1), py.saturating_sub(1), pw + 2, ph + 2, (108, 92, 231), 190, 12);
        self.fill_aurora_round_rect(px, py, pw, ph, (14, 18, 28), 220, 11);

        let cpu = crate::arch::cpu_meter::current_percent();
        let cpus = crate::arch::smp::online_cpus();
        let (used_mb, total_mb) = crate::memory::pmm::current_stats()
            .map(|m| (m.allocated_by_kernel_bytes / (1024 * 1024), m.total_usable_bytes / (1024 * 1024)))
            .unwrap_or((0, 0));
        let (rx, tx) = crate::net::status().map(|s| (s.rx_packets, s.tx_packets)).unwrap_or((0, 0));
        let (slab_h, slab_m, _) = crate::memory::heap::slab_stats();
        let huge = crate::memory::vmm::huge_pages_mapped();
        let (pc_n, pc_h, pc_m, _) = crate::fs::vfs::page_cache_stats();
        let tickless = if crate::arch::apic::is_tickless_idle() { "IDLE" } else { "100Hz" };

        self.draw_text_shadow_bold(px + 12, py + 9, "Yasmin HUD  •  Win+G", 11, (164, 148, 255), pw - 24);
        self.draw_text_aa(px + 12, py + 29, &format!("CPU: {}%  ({} núcleos)  [{}]", cpu, cpus, tickless), 10, (112, 238, 152), pw - 24);
        self.draw_text_aa(px + 12, py + 46, &format!("RAM: {} / {} MB", used_mb, total_mb), 10, (118, 198, 255), pw - 24);
        self.draw_text_aa(px + 12, py + 63, &format!("Rede: RX {} / TX {} pkt", rx, tx), 10, (242, 206, 118), pw - 24);
        self.draw_text_aa(px + 12, py + 80, &format!("Slab: {}/{} hits  •  2MiB: {}", slab_h, slab_h + slab_m, huge), 9, (196, 208, 228), pw - 24);
        self.draw_text_aa(px + 12, py + 97, &format!("PageCache: {} blk ({}/{} hits)", pc_n, pc_h, pc_h + pc_m), 9, (184, 198, 218), pw - 24);
        self.draw_text_aa(px + 12, py + 113, &format!("Perfil: {:?}", crate::sched::performance_profile()), 9, (152, 168, 194), pw - 24);
    }

}
