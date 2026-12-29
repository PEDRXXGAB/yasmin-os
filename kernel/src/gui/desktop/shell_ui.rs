use core::fmt::Write;

use super::{DESKTOP_ICONS, Desktop, WindowId, WindowRect};
use crate::drivers::rtc;
use crate::gui::{gfx, qoi};
use crate::serial::StackStr;

impl Desktop {
    pub(super) fn tray_width(&self) -> usize {
        if self.is_aurora() { 128 + self.scale_px(42) } else { 150 }
    }
    pub(super) fn icon_metrics(&self)->(usize,usize,usize) {
        [(80,64,34),(92,78,46),(108,94,58)][self.visual.icon_size as usize]
    }

    pub(super) fn fill_aurora_round_rect(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        color: (u8, u8, u8),
        alpha: u8,
        radius: i32,
    ) {
        if w == 0 || h == 0 { return; }
        for py in 0..h {
            for px in 0..w {
                let coverage = gfx::rrect_coverage(px as i32, py as i32, w as i32, h as i32, radius, radius);
                if coverage != 0 {
                    self.blend_px(x + px, y + py, color.0, color.1, color.2,
                        (u16::from(alpha) * u16::from(coverage) / 255) as u8);
                }
            }
        }
    }

    pub(super) fn aurora_control_pressed(&self, rect: WindowRect) -> bool {
        self.is_aurora() && self.pointer_pressed && rect.contains(self.cursor_x, self.cursor_y)
    }

    pub(super) fn icon_rect(&self, idx: usize) -> WindowRect {
        let (ix, iy) = self.icon_positions[idx.min(self.icon_positions.len() - 1)];
        let (w,h,_)=self.icon_metrics();
        WindowRect { x: ix, y: iy, w, h }
    }

    pub fn move_desktop_icon(&mut self, idx: usize, nx: usize, ny: usize) {
        if idx < self.icon_positions.len() {
            let (w,h,_)=self.icon_metrics();
            let nx=if self.visual.grid{10+(nx.saturating_sub(10)+w/2)/w*w}else{nx};
            let ny=if self.visual.grid{12+(ny.saturating_sub(12)+h/2)/h*h}else{ny};
            self.icon_positions[idx]=(nx.min(self.width.saturating_sub(self.sidebar_w+w)),ny.min(self.bar_y.saturating_sub(h)));
        }
    }

    pub(super) fn draw_linux_app_badge(
        &mut self,
        x: usize,
        y: usize,
        size: usize,
        top: (u8, u8, u8),
        bot: (u8, u8, u8),
        monogram: &str,
    ) {
        let pad = (size / 10).max(2);
        let bx = x + pad;
        let by = y + pad;
        let bs = size.saturating_sub(pad * 2).max(16);
        self.fill_rect_alpha(bx + 2, by + 3, bs, bs, (4, 8, 16), 120);
        for row in 0..bs {
            let c = gfx::lerp_rgb(top, bot, (row * 255 / bs.max(1)) as u32);
            self.fill_rect_alpha(bx, by + row, bs, 1, c, 245);
        }
        self.fill_rect_alpha(bx + 1, by + 1, bs.saturating_sub(2), bs / 2, (255, 255, 255), 54);
        self.fill_rect_alpha(bx, by, bs, 1, (230, 240, 255), 210);
        self.fill_rect_alpha(bx, by + bs - 1, bs, 1, (16, 24, 38), 200);
        self.fill_rect_alpha(bx, by, 1, bs, (210, 226, 246), 180);
        self.fill_rect_alpha(bx + bs - 1, by, 1, bs, (16, 24, 38), 180);
        let fs: u16 = if bs >= 40 { 15 } else { 12 };
        let tw = self.font.measure_width(monogram, fs);
        let tx = bx + bs.saturating_sub(tw) / 2;
        let ty = by + bs.saturating_sub((fs + 2) as usize) / 2;
        self.draw_text_shadow(tx, ty, monogram, fs, (255, 255, 255), bs);
    }

    pub(super) fn draw_desktop_icons(&mut self) {
        if self.visual.hide_icons{return;}
        let (w,h,size)=self.icon_metrics();
        for (i, label) in DESKTOP_ICONS.iter().enumerate() {
            if (self.aero.icon_hidden & (1u32 << i)) != 0 { continue; }
            let r = self.icon_rect(i);
            let is_sel = (self.aero.selected_icons & (1u32 << i)) != 0;
            let is_hov = self.hover_icon == Some(i);
            if is_hov || is_sel {
                if self.is_aurora() {
                    let pal = self.ui_palette();
                    self.fill_aurora_round_rect(
                        r.x, r.y, r.w, r.h,
                        if is_sel { pal.accent } else { pal.accent_soft },
                        if is_sel { 90 } else { 76 }, super::aurora::metrics::SURFACE_RADIUS,
                    );
                } else {
                    gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, r.x, r.y, r.w, r.h, is_sel, is_hov, self.dark_theme);
                }
            }
            let (ix, iy) = if self.is_aurora() {
                let tile = size + super::aurora::metrics::SPACE_2;
                let tx = r.x + r.w.saturating_sub(tile) / 2;
                let ty = r.y + 1;
                let pal = self.ui_palette();
                self.fill_aurora_round_rect(tx + 1, ty + 2, tile, tile, (0, 0, 0), 52, super::aurora::metrics::SURFACE_RADIUS);
                self.fill_aurora_round_rect(tx, ty, tile, tile, pal.border, 194, super::aurora::metrics::SURFACE_RADIUS);
                self.fill_aurora_round_rect(tx + 1, ty + 1, tile.saturating_sub(2), tile.saturating_sub(2), pal.surface, 226, super::aurora::metrics::SURFACE_RADIUS);
                (tx + 4, ty + 4)
            } else {
                (r.x + (r.w - size) / 2, r.y + 4)
            };
            match i {
                0 => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_orb, ix, iy, size, size),
                1 => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.winapp, ix, iy, size, size),
                2 => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.computer, ix, iy, size, size),
                3 => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.console, ix, iy, size, size),
                4 => self.draw_linux_app_badge(ix, iy, size, (132, 68, 186), (74, 34, 118), "GP"),
                5 => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.writer, ix, iy, size, size),
                6 => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.recycle, ix, iy, size, size),
                7 => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.firefox, ix, iy, size, size),
                8 => self.draw_linux_app_badge(ix, iy, size, (22, 142, 168), (12, 68, 92), "AI"),
                9 => self.draw_linux_app_badge(ix, iy, size, (46, 134, 218), (20, 68, 136), "qB"),
                10 => self.draw_linux_app_badge(ix, iy, size, (34, 98, 188), (18, 46, 108), "TB"),
                11 => self.draw_linux_app_badge(ix, iy, size, (238, 122, 24), (176, 62, 12), "VLC"),
                _ => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.browser, ix, iy, size, size),
            }
            let tw = self.font.measure_width(label, super::aurora::metrics::FONT_CAPTION);
            let tx = r.x + r.w.saturating_sub(tw) / 2;
            // Dual soft shadow for crisp Aero/Aurora desktop label legibility
            self.draw_text_alpha(tx + 1, r.y + size + 8, label, super::aurora::metrics::FONT_CAPTION, (4, 8, 16), 175, r.w);
            self.draw_text_alpha(tx, r.y + size + 8, label, super::aurora::metrics::FONT_CAPTION, (4, 8, 16), 115, r.w);
            self.draw_text_shadow(tx, r.y + size + 7, label, super::aurora::metrics::FONT_CAPTION, (254, 255, 255), r.w);
        }
        // Atalhos personalizados adicionados pelo usuario na Area de Trabalho (zero-alloc when empty)
        if !self.aero.custom_icons.is_empty() {
            let customs = self.aero.custom_icons.clone();
            for (ci, (label, _, cx, cy)) in customs.iter().enumerate() {
                let base_idx = DESKTOP_ICONS.len();
                let is_sel = (self.aero.selected_icons & (1u32 << (base_idx + ci))) != 0;
                let is_hov = self.hover_icon == Some(base_idx + ci);
                if is_hov || is_sel {
                    if self.is_aurora() {
                        let pal = self.ui_palette();
                        self.fill_aurora_round_rect(*cx, *cy, w, h, if is_sel { pal.accent } else { pal.accent_soft }, if is_sel { 90 } else { 76 }, 9);
                    } else {
                        gfx::draw_yasmin_pill(self.back_buf, self.width, self.height, *cx, *cy, w, h, is_sel, is_hov, self.dark_theme);
                    }
                }
                let icon_x = *cx + (w - size) / 2;
                let icon_y = *cy + 4;
                if self.is_aurora() {
                    let tile = size + 8;
                    let tx = *cx + w.saturating_sub(tile) / 2;
                    let ty = *cy + 1;
                    let pal = self.ui_palette();
                    self.fill_aurora_round_rect(tx + 1, ty + 2, tile, tile, (0, 0, 0), 52, 9);
                    self.fill_aurora_round_rect(tx, ty, tile, tile, pal.border, 194, 9);
                    self.fill_aurora_round_rect(tx + 1, ty + 1, tile.saturating_sub(2), tile.saturating_sub(2), pal.surface, 226, 8);
                }
                qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_orb, icon_x, icon_y, size, size);
                let tw = self.font.measure_width(label, super::aurora::metrics::FONT_CAPTION);
                let tx = *cx + w.saturating_sub(tw) / 2;
                self.draw_text_alpha(tx + 1, *cy + size + 8, label, super::aurora::metrics::FONT_CAPTION, (8, 16, 26), 140, w);
                self.draw_text_shadow(tx, *cy + size+7, label, super::aurora::metrics::FONT_CAPTION, (254, 255, 255), w);
            }
        }
        self.draw_desktop_marquee();
    }

    // ---- BARRA DE TAREFAS ESTILO WINDOWS VISTA AERO ----

    fn draw_taskbar_glass(&mut self, x: usize, end: usize) {
        let width = end.min(self.width).saturating_sub(x);
        if width == 0 { return; }
        let y = self.bar_y;
        let h = self.bar_h;
        self.restore_wallpaper_rect(x, y, width, h);
        if self.is_aurora() {
            let pal = self.ui_palette();
            // Plasma 6 behavior: auto-dock flat when a window is maximized
            let floating = self.aurora_floating_panel && width >= self.width && !self.has_maximized_window();
            if floating {
                // Plasma 6 floating rounded panel (fast path: fill interior band without per-pixel rrect_coverage)
                let px = 8usize;
                let pw = self.width.saturating_sub(16);
                let ph = h.saturating_sub(2);
                self.fill_rect_alpha(px + 2, y.saturating_sub(2), pw.saturating_sub(4), 2, (0, 0, 0), 42);
                let rad = 8usize;
                if pw > rad * 2 + 2 && ph > 4 {
                    // Fast solid interior (middle rows)
                    self.fill_rect_alpha(px + rad, y + 2, pw - rad * 2, ph.saturating_sub(3), pal.panel_bg, pal.panel_alpha);
                    self.fill_rect_alpha(px + rad, y, pw - rad * 2, 1, pal.border, 215);
                    self.fill_rect_alpha(px + rad, y + ph - 1, pw - rad * 2, 1, pal.border, 215);
                    self.fill_rect_alpha(px + rad, y + 1, pw - rad * 2, 1, (255, 255, 255), if self.dark_theme { 36 } else { 118 });
                }
                for j in 0..ph {
                    for i in 0..pw {
                        if i >= rad && i + rad < pw {
                            continue;
                        }
                        let cov = gfx::rrect_coverage(i as i32, j as i32, pw as i32, ph as i32, 8, 8);
                        if cov == 0 { continue; }
                        let edge = i == 0 || i + 1 == pw || j == 0 || j + 1 == ph || cov < 180;
                        let c = if edge { pal.border } else { pal.panel_bg };
                        let a = if edge { 215u32 } else { pal.panel_alpha as u32 };
                        self.blend_px(px + i, y + j, c.0, c.1, c.2, (a * cov as u32 / 255) as u8);
                    }
                }
            } else {
                self.fill_rect_alpha(x, y, width, h, pal.panel_bg, pal.panel_alpha);
                self.fill_rect_alpha(x, y, width, 1, pal.border, 195);
                self.fill_rect_alpha(x, y + 1, width, 1, (255, 255, 255), if self.dark_theme { 28 } else { 110 });
            }
            return;
        }
        self.blur_rect(x, y, width, h, self.aero.blur.min(10));
        let glass = self.glass_tint_colors().0;
        let split = h * 46 / 100;
        // Faixa superior espelhada estilo Windows Vista Aero Ultimate (vidro obsidian brilhante)
        for row in 2..h.saturating_sub(1) {
            let (color, alpha) = if row < split {
                let top_sheen = gfx::lerp_rgb((98, 112, 120), glass, 24);
                (gfx::lerp_rgb(top_sheen, (44, 52, 58), ((row - 2) * 255 / split.max(1)) as u32), 175)
            } else {
                (gfx::lerp_rgb((12, 16, 20), (2, 4, 6), ((row - split) * 255 / (h - split).max(1)) as u32), 228)
            };
            self.fill_rect_alpha(x, y + row, width, 1, color, self.glass_alpha(alpha));
        }
        // Reflexos superiores e divisor central do vidro
        self.fill_rect_alpha(x, y, width, 1, (165, 178, 188), 190);
        self.fill_rect_alpha(x, y + 1, width, 1, (228, 240, 248), 115);
        self.fill_rect_alpha(x, y + split, width, 1, (4, 7, 10), 165);
        self.fill_rect_alpha(x, y + h - 1, width, 1, (28, 36, 44), 180);
        // Area da bandeja do sistema (notification area) levemente mais destacada com brilho azul-vidro
        let tray_x = self.width.saturating_sub(self.tray_width());
        if end > tray_x {
            let tx = x.max(tray_x);
            let tw = end.min(self.width).saturating_sub(tx);
            if tw > 0 {
                for row in 2..split {
                    self.fill_rect_alpha(tx, y + row, tw, 1, (112, 148, 168), 38);
                }
                for row in split..h.saturating_sub(1) {
                    self.fill_rect_alpha(tx, y + row, tw, 1, (20, 34, 42), 52);
                }
                if tx == tray_x {
                    self.fill_rect_alpha(tray_x, y + 3, 1, h.saturating_sub(6), (4, 8, 12), 148);
                    self.fill_rect_alpha(tray_x + 1, y + 3, 1, h.saturating_sub(6), (200, 226, 240), 54);
                }
            }
        }
    }

    pub(super) fn glass_alpha(&self, base:u32)->u8 {
        let transparency=if self.visual.contrast{self.aero.transparency.min(42)}else{self.aero.transparency};
        (255-(255-base)*transparency/100) as u8
    }

    pub(super) fn sync_taskbar_order(&mut self) {
        let previous = self.taskbar_order.len();
        self.taskbar_order.retain(|id| self.z_order.contains(id) || self.taskbar_pinned[id.index()]);
        if self.taskbar_order.len() != previous {
            self.taskbar_hover = None;
        }
        for &id in &self.z_order {
            if !self.taskbar_order.contains(&id) {
                self.taskbar_order.push(id);
            }
        }
    }

    fn draw_taskbar_window_icon(&mut self, id: WindowId, rect: WindowRect) {
        if !self.is_aurora() {
            let (bix, biy) = ((rect.x + 6) as i32, (rect.y + 4) as i32);
            match id {
                WindowId::SysMonitor => qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.computer, rect.x + 5, rect.y + 4, 18, 18),
                WindowId::Explorer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, bix, biy),
                WindowId::Notepad | WindowId::WordPad | WindowId::CodeEditor | WindowId::PhotoViewer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, bix, biy),
                WindowId::Console => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console_mini, bix, biy + 1),
                WindowId::Personalize => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, bix, biy + 1),
                WindowId::ControlPanel | WindowId::Updater | WindowId::Osk | WindowId::TaskManager | WindowId::DiskManager | WindowId::Firewall | WindowId::ClockApp | WindowId::WeiBench | WindowId::RegEdit | WindowId::HexView | WindowId::DevMgr | WindowId::DefragApp | WindowId::RestoreApp | WindowId::ResMon | WindowId::SchedulerApp | WindowId::Magnifier | WindowId::RunDialog | WindowId::UsersApp => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, bix, biy + 1),
                WindowId::Store | WindowId::MediaPlayer | WindowId::CalcSheet | WindowId::Assistant | WindowId::MailApp | WindowId::VaultApp | WindowId::CalendarApp | WindowId::NewsApp | WindowId::StickyNote | WindowId::SlidesApp | WindowId::PdfReader => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, bix + 1, biy + 1),
                WindowId::App(slot) => {
                    let (title, is_win) = crate::gui::app_host::slot_title_and_kind(slot);
                    let upper = title.to_ascii_uppercase();
                    if upper.contains("FIREFOX") {
                        qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.firefox, rect.x + 5, rect.y + 4, 18, 18);
                    } else if upper.contains("NETSURF") {
                        qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.browser_mini, rect.x + 5, rect.y + 4, 18, 18);
                    } else if upper.contains("LIBREOFFICE") || upper.contains("WRITER") {
                        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, bix, biy);
                    } else if is_win {
                        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp_mini, bix, biy + 1);
                    } else {
                        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, bix + 1, biy + 1);
                    }
                }
            }
            return;
        }
        let icon: &qoi::RgbaImage = match id {
            WindowId::SysMonitor => &self.theme.computer,
            WindowId::Explorer => &self.theme.folder,
            WindowId::Notepad | WindowId::WordPad | WindowId::CodeEditor => &self.theme.file,
            WindowId::Console => &self.theme.console_mini,
            WindowId::Personalize => &self.theme.control_mini,
            WindowId::PhotoViewer => &self.theme.file,
            WindowId::ControlPanel | WindowId::Updater | WindowId::Osk | WindowId::TaskManager
            | WindowId::DiskManager | WindowId::Firewall | WindowId::ClockApp | WindowId::WeiBench
            | WindowId::RegEdit | WindowId::HexView | WindowId::DevMgr | WindowId::DefragApp
            | WindowId::RestoreApp | WindowId::ResMon | WindowId::SchedulerApp | WindowId::Magnifier
            | WindowId::RunDialog | WindowId::UsersApp => &self.theme.control_mini,
            WindowId::Store | WindowId::MediaPlayer | WindowId::CalcSheet | WindowId::Assistant
            | WindowId::MailApp | WindowId::VaultApp | WindowId::CalendarApp | WindowId::NewsApp
            | WindowId::StickyNote | WindowId::SlidesApp | WindowId::PdfReader => &self.theme.logo_mini,
            WindowId::App(slot) => {
                let (title, is_win) = crate::gui::app_host::slot_title_and_kind(slot);
                let upper = title.to_ascii_uppercase();
                if upper.contains("FIREFOX") {
                    &self.theme.firefox
                } else if upper.contains("NETSURF") {
                    &self.theme.browser_mini
                } else if upper.contains("LIBREOFFICE") || upper.contains("WRITER") {
                    &self.theme.file
                } else if is_win {
                    &self.theme.winapp_mini
                } else {
                    &self.theme.logo_mini
                }
            }
        };
        let size = super::aurora::metrics::ICON_TASKBAR.min(rect.h.saturating_sub(2));
        let x = if rect.w < 88 { rect.x + rect.w.saturating_sub(size) / 2 } else { rect.x + 6 };
        let y = rect.y + rect.h.saturating_sub(size) / 2;
        qoi::blit_fit(self.back_buf, self.width, self.height, icon, x, y, size, size);
    }

    pub(super) fn taskbar_button_rect(&self, idx: usize) -> WindowRect {
        let count=self.taskbar_order.len().max(1);
        let aurora = self.is_aurora();
        let start_x = if aurora {
            6 + self.bar_h.saturating_sub(4).max(22) + 12 + super::aurora::metrics::SPACE_2
        } else { 154 };
        let workspace_reserve = if aurora && self.width < 800 { 0 } else { 52 };
        let reserved = if aurora { self.tray_width() + workspace_reserve + start_x } else { self.tray_width() + 211 };
        let max_stride = if aurora { 184 } else { 171 };
        let stride=(self.width.saturating_sub(reserved)/count).min(max_stride);
        let btn_w=stride.saturating_sub(2);
        WindowRect {
            x: start_x + idx * stride,
            y: self.bar_y + 2,
            w: btn_w,
            h: self.bar_h.saturating_sub(4),
        }
    }

    pub(super) fn draw_taskbar_full(&mut self) {
        self.sync_taskbar_order();
        self.draw_taskbar_glass(0, self.width);

        let y=self.bar_y;
        let aurora = self.is_aurora();
        if !aurora {
            self.fill_rect_alpha(48,y+3,1,self.bar_h-6,(3,8,13),94);
            self.fill_rect_alpha(49,y+3,1,self.bar_h-6,(226,241,251),48);
            for (i,img) in [&self.theme.folder,&self.theme.console_mini,&self.theme.browser_mini].iter().enumerate(){
                qoi::blit_fit(self.back_buf,self.width,self.height,img,53+i*23,y+6,18,18);
            }
            for k in 0..3 {
                let x=123+3*k;
                self.fill_rect(x,y+6+3*k,12,10,(185,209,230));
                self.fill_vgrad(x+1,y+8+3*k,10,7,(107,203,249),(26,70,147));
            }
            self.fill_rect_alpha(148,y+5,1,20,(0,0,0),100);
            self.fill_rect_alpha(149,y+5,1,20,(255,255,255),72);
        }

        // Botoes de janelas abertas (Breeze no Aurora, vidro obsidian no Aero)
        let active = self.top_visible_window();
        // Zero-alloc stack snapshot instead of cloning taskbar_order every frame
        let mut open_buf = [WindowId::Explorer; super::TOTAL_WINDOW_SLOTS];
        let open_len = self.taskbar_order.len().min(super::TOTAL_WINDOW_SLOTS);
        open_buf[..open_len].copy_from_slice(&self.taskbar_order[..open_len]);
        let pal = self.ui_palette();
        for (i, id) in open_buf[..open_len].iter().enumerate() {
            let br = self.taskbar_button_rect(i);
            if br.w<8 {continue;}
            let is_act = active == Some(*id) && self.win_workspace[id.index()] == self.active_workspace;
            let is_min = self.minimized[id.index()];
            let hovered = self.taskbar_hover == Some(i);
            if aurora {
                let pressed = (is_act || hovered) && self.aurora_control_pressed(br);
                if is_act {
                    let selected = pal.selection();
                    let fill = if pressed { gfx::lerp_rgb(selected, pal.accent, 92) } else { selected };
                    self.fill_aurora_round_rect(br.x, br.y, br.w, br.h, fill, if self.dark_theme { 188 } else { 216 }, super::aurora::metrics::CONTROL_RADIUS);
                    self.fill_aurora_round_rect(br.x + 8, br.y + br.h - 3, br.w.saturating_sub(16), 2, pal.accent, 240, 1);
                } else if hovered {
                    let hover = pal.surface_hover();
                    let fill = if pressed { gfx::lerp_rgb(hover, pal.accent, 92) } else { hover };
                    self.fill_aurora_round_rect(br.x, br.y, br.w, br.h, fill, if pressed { 220 } else { 112 }, super::aurora::metrics::CONTROL_RADIUS);
                } else if !is_min {
                    self.fill_aurora_round_rect(br.x + 10, br.y + br.h - 2, br.w.saturating_sub(20), 1, pal.border, 185, 1);
                } else {
                    self.fill_rect_alpha(br.x + br.w / 2 - 4, br.y + br.h - 2, 8, 2, pal.text_muted, 160);
                }
            } else {
                let (wi, hi) = (br.w as i32, br.h as i32);
                let split = (hi * 46) / 100;
                for ly in 0..hi {
                    let top = ly < split;
                    for lx in 0..wi {
                        let cov = gfx::rrect_coverage(lx, ly, wi, hi, 3, 2);
                        if cov == 0 { continue; }
                        let edge = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1;
                        let (c,ba)=if edge {
                            ((4,10,16),if is_act {238u32}else if is_min {122}else{170})
                        }else if ly==1 || lx==1 || lx==wi-2 || ly==hi-2 {
                            ((220,244,255),if hovered {175}else if is_act{155}else if is_min {34}else{62})
                        }else if hovered {
                            let f=lx.abs_diff(wi/2)*255/(wi/2) as u32;
                            (gfx::lerp_rgb(if top{(162,214,244)}else{(56,128,188)},(28,50,68),f),198)
                        }else if is_act {
                            if top {
                                (gfx::lerp_rgb((146,198,218),(86,142,168),(ly*255/split.max(1)) as u32),125)
                            } else {
                                (gfx::lerp_rgb((42,86,108),(18,46,62),((ly-split)*255/(hi-split).max(1)) as u32),175)
                            }
                        }else if top{
                            ((110,124,134),if is_min{24}else{52})
                        }else{
                            ((12,18,24),if is_min{82}else{118})
                        };
                        self.blend_px(br.x + lx as usize, br.y + ly as usize, c.0, c.1, c.2, ((cov as u32 * ba) / 255) as u8);
                    }
                }
                if is_act {
                    self.fill_rect_alpha(br.x + 3, br.y + 1, br.w.saturating_sub(6), 1, (226, 212, 255), 215);
                    self.fill_rect_alpha(br.x + 4, br.y + br.h - 3, br.w.saturating_sub(8), 2, (164, 124, 255), 220);
                } else if hovered {
                    self.fill_rect_alpha(br.x + 4, br.y + br.h - 2, br.w.saturating_sub(8), 1, (194, 168, 255), 160);
                }
            }
            if *id == WindowId::Explorer {
                if let Some(job) = &self.copy_job {
                    let total = job.total().max(1);
                    let fill_w = ((br.w.saturating_sub(4) as u64 * job.written.min(total) as u64) / total as u64) as usize;
                    if fill_w > 0 {
                        self.fill_rect_alpha(br.x + 2, br.y + 2, fill_w, br.h.saturating_sub(4), (34, 198, 94), 135);
                        self.fill_rect_alpha(br.x + 2, br.y + br.h - 3, fill_w, 2, (96, 238, 144), 220);
                    }
                }
            }
            if br.w<26{continue;}
            self.draw_taskbar_window_icon(*id, br);
            let lbl = id.taskbar_label();
            if aurora && br.w >= 88 {
                self.draw_text_aa(br.x + 26, br.y + 5, &lbl, 12, if is_act { pal.text } else if is_min { pal.text_muted } else { pal.text }, br.w.saturating_sub(30));
            } else if !aurora {
                self.draw_text_shadow(br.x + 26, br.y + 5, &lbl, 12, (248, 253, 255), br.w.saturating_sub(30));
            }
        }

        let ws=self.width.saturating_sub(self.tray_width()+52);
        for i in 0..(if aurora && self.width < 800 { 0 } else { 4 }) {
            let x=ws+i*12;
            let active_ws = self.active_workspace as usize == i;
            if aurora {
                self.fill_aurora_round_rect(x, y + 10, 10, 9, if active_ws { pal.accent } else { pal.border }, 230, 3);
                self.fill_aurora_round_rect(x + 1, y + 11, 8, 7, if active_ws { pal.accent_soft } else { pal.surface }, 244, 2);
            } else {
                self.fill_rect_alpha(x,y+11,10,8,if active_ws { (216, 198, 255) } else { (225, 240, 252) },if active_ws { 200 } else { 135 });
                self.fill_vgrad(x+1,y+12,8,6,if active_ws { (168, 128, 255) } else { (98, 111, 126) },if active_ws { (96, 52, 196) } else { (12, 27, 42) });
            }
        }
        // The open menu paints the orb above its lower edge.
        if !self.menu_open { self.start_orb(0); }

        self.draw_taskbar_tray_content();
        self.last_tray_sig = self.compute_tray_sig();
    }

    pub(super) fn draw_taskbar_tray_inner(&mut self, _uptime_secs: u64, _used_kb: u64) {
        if self.is_aurora() && self.aurora_floating_panel && !self.has_maximized_window() {
            // Rebuild the rounded edge instead of painting a square tray over it.
            self.draw_taskbar_full();
            return;
        }
        self.draw_taskbar_glass(self.width.saturating_sub(self.tray_width()),self.width);
        self.draw_taskbar_tray_content();
        self.last_tray_sig = self.compute_tray_sig();
    }

    fn draw_taskbar_tray_content(&mut self) {
        let dt = rtc::read_datetime();
        let mut tray=StackStr::<8>::new();
        let _=write!(tray,"{:02}:{:02}",dt.hour,dt.minute);
        let s=tray.as_str();
        let tray_w=self.tray_width();
        let x0=self.width-tray_w;
        self.fill_rect_alpha(x0,self.bar_y+2,1,self.bar_h-2,(216,239,255),96);

        let (bx,by)=(x0+4,self.bar_y+10);
        for &(ix, iw) in &[(x0 + 2, 17usize), (x0 + 20, 17), (x0 + 39, 16), (x0 + 56, 17), (x0 + 74, 17)] {
            if self.cursor_x >= ix && self.cursor_x < ix + iw && self.cursor_y >= self.bar_y {
                self.fill_rect_alpha(ix, self.bar_y + 3, iw, self.bar_h.saturating_sub(6), (210, 236, 255), 64);
            }
        }
        if self.is_aurora() && self.cursor_x >= x0 + 92 && self.cursor_x < x0 + 112 && self.cursor_y >= self.bar_y {
            self.fill_rect_alpha(x0 + 92, self.bar_y + 3, 20, self.bar_h.saturating_sub(6), (210, 236, 255), 64);
        }
        self.fill_vgrad(bx,by,14,10,(240,250,255),(132,168,202));
        self.fill_rect(bx+14,by+3,2,4,(220,233,240));
        self.fill_rect(bx+1,by+1,12,8,(37,51,63));
        if let crate::drivers::wifi::Battery::Reading{percent,..}=self.network.radio.battery{
            let n=(percent as usize*12+50)/100;
            if n>0{self.fill_vgrad(bx+1,by+1,n,8,(208,250,113),if percent<=15{(221,70,31)}else{(48,151,40)});}
        }
        self.fill_rect_alpha(bx+1,by+1,12,3,(255,255,255),65);
        let ny=self.bar_y+10;
        self.tray_network_icon(x0+23,ny.saturating_sub(3));

        self.tray_bluetooth_icon(x0 + 47, ny + 4);
        qoi::blit_fit(self.back_buf,self.width,self.height,&self.theme.tray_audio,x0+56,ny-3,17,17);
        if crate::drivers::audio::is_muted() || crate::drivers::audio::volume()==0 {
            let x=(x0+66) as i32;
            let y=(ny+4) as i32;
            for (a,b) in [(0,5),(5,0)] {
                gfx::draw_line_buf(self.back_buf,self.width,self.height,x+a,y,x+b,y+5,(255,86,70),255);
            }
        }
        self.tray_notif_icon(x0 + 82, ny + 4);
        if self.is_aurora() {
            let qx = x0 + 96;
            let qy = ny + 2;
            let pal = self.ui_palette();
            for (row, knob) in [(0usize, 3usize), (4, 8), (8, 5)] {
                self.fill_rect(qx, qy + row, 10, 1, pal.text_muted);
                self.fill_aurora_round_rect(qx + knob, qy + row - 2, 4, 5, pal.accent, 255, 2);
            }
        }

        let mut date=StackStr::<12>::new();
        let _=write!(date,"{:02}/{:02}",dt.day,dt.month);
        let ds=date.as_str();

        let time_px = if self.is_aurora() { super::aurora::metrics::FONT_BODY } else { 12 };
        let date_px = if self.is_aurora() { super::aurora::metrics::FONT_TINY } else { 10 };
        let tw = self.font.measure_width(s, self.scale_px(time_px as usize) as u16);
        let dw = self.font.measure_width(ds, self.scale_px(date_px as usize) as u16);
        let text_x = self.width.saturating_sub(tw.max(dw) + if self.is_aurora() { 12 } else { 18 });
        let sd_x = self.width.saturating_sub(8);
        let clk_hov = self.cursor_x >= text_x.saturating_sub(6) && self.cursor_x < sd_x && self.cursor_y >= self.bar_y;
        if clk_hov {
            self.fill_rect_alpha(text_x.saturating_sub(6), self.bar_y + 2, sd_x.saturating_sub(text_x.saturating_sub(6)), self.bar_h.saturating_sub(4), (210, 236, 255), 52);
        }
        if self.is_aurora() {
            let pal = self.ui_palette();
            self.fill_rect_alpha(text_x.saturating_sub(7), self.bar_y + 5, 1, self.bar_h - 10, pal.border, 180);
            self.draw_text_aa(text_x, self.bar_y + 2, s, time_px, pal.text, tray_w);
            self.draw_text_aa(text_x + tw.saturating_sub(dw), self.bar_y + 16, ds, date_px, pal.text_muted, tray_w);
            let sd_hov = self.cursor_x >= sd_x && self.cursor_y >= self.bar_y;
            self.fill_rect_alpha(sd_x, self.bar_y + 1, 1, self.bar_h.saturating_sub(2), pal.border, 180);
            if sd_hov {
                self.fill_rect_alpha(sd_x + 1, self.bar_y + 1, 7, self.bar_h.saturating_sub(2), pal.accent, 140);
            }
        } else {
            self.fill_rect_alpha(text_x.saturating_sub(7), self.bar_y + 5, 1, self.bar_h - 10, (255,255,255), 72);
            self.draw_text_shadow(text_x, self.bar_y + 4, s, 12, (248, 253, 255), tray_w);
            self.draw_text_shadow(text_x + tw.saturating_sub(dw), self.bar_y + 17, ds, 10, (204, 222, 236), tray_w);

            // Botao "Mostrar Area de Trabalho" no extremo direito da barra (estilo Vista/Win7)
            let sd_hov = self.cursor_x >= sd_x && self.cursor_y >= self.bar_y;
            self.fill_rect_alpha(sd_x, self.bar_y + 1, 1, self.bar_h.saturating_sub(2), (214, 238, 255), if sd_hov { 205 } else { 118 });
            self.fill_rect_alpha(sd_x + 1, self.bar_y + 1, 7, self.bar_h.saturating_sub(2), (190, 224, 252), if sd_hov { 128 } else { 42 });
        }
    }

}
