use core::fmt::Write;

use super::{DESKTOP_ICONS, Desktop, WindowId, WindowRect};
use crate::drivers::rtc;
use crate::gui::{gfx, qoi};
use crate::memory::pmm;
use crate::serial::StackStr;

impl Desktop {
    pub(super) const TRAY_W:usize=150;
    pub(super) fn icon_rect(&self, idx: usize) -> WindowRect {
        let (ix, iy) = self.icon_positions[idx.min(self.icon_positions.len() - 1)];
        WindowRect { x: ix, y: iy, w: 92, h: 78 }
    }

    pub fn move_desktop_icon(&mut self, idx: usize, nx: usize, ny: usize) {
        if idx < self.icon_positions.len() {
            self.icon_positions[idx] = (
                nx.min(self.width.saturating_sub(self.sidebar_w+100)),
                ny.min(self.bar_y.saturating_sub(84)),
            );
        }
    }

    pub(super) fn draw_desktop_icons(&mut self) {
        for (i, label) in DESKTOP_ICONS.iter().enumerate() {
            if (self.aero.icon_hidden & (1u32 << i)) != 0 { continue; }
            let r = self.icon_rect(i);
            let is_sel = (self.aero.selected_icons & (1u32 << i)) != 0;
            if self.hover_icon == Some(i) || is_sel {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, r.x, r.y, r.w, r.h, is_sel);
            }
            let ix = (r.x + 23) as i32;
            let iy = (r.y + 4) as i32;
            match i {
                0 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.computer, ix, iy),
                1 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_orb, ix + 2, iy + 2),
                2 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.browser, ix, iy),
                3 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp, ix, iy),
                4 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console, ix, iy),
                5 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.recycle, ix, iy),
                _ => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.firefox, ix, iy),
            }
            let tw = self.font.measure_width(label, 11);
            let tx = r.x + r.w.saturating_sub(tw) / 2;
            self.draw_text_shadow(tx, r.y + 53, label, 11, (254, 255, 255), r.w);
        }
        // Atalhos personalizados adicionados pelo usuario na Area de Trabalho
        let customs = self.aero.custom_icons.clone();
        for (ci, (label, _, cx, cy)) in customs.iter().enumerate() {
            let base_idx = DESKTOP_ICONS.len();
            let is_sel = (self.aero.selected_icons & (1u32 << (base_idx + ci))) != 0;
            if self.hover_icon == Some(base_idx + ci) || is_sel {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, *cx, *cy, 92, 78, is_sel);
            }
            qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_orb, (*cx + 25) as i32, (*cy + 6) as i32);
            let tw = self.font.measure_width(label, 11);
            let tx = *cx + 92usize.saturating_sub(tw) / 2;
            self.draw_text_shadow(tx, *cy + 53, label, 11, (254, 255, 255), 92);
        }
        self.draw_desktop_marquee();
    }

    // ---- BARRA DE TAREFAS ESTILO WINDOWS VISTA AERO ----

    fn draw_taskbar_glass(&mut self, x0: usize, x1: usize) {
        let xe = x1.min(self.width);
        self.restore_wallpaper_rect(x0, self.bar_y, xe.saturating_sub(x0), self.bar_h);
        self.blur_rect(x0,self.bar_y,xe.saturating_sub(x0),self.bar_h,self.aero.blur);
        let split=self.bar_h*46/100;
        let (glass, glass_light) = self.glass_tint_colors();
        for dy in 0..self.bar_h {
            let top=dy<split;
            let (c,opacity)=match dy {
                0=>((232,248,255),if self.aero.transparency>70{150}else{210}),
                1=>((glass_light.0,glass_light.1,glass_light.2),self.glass_alpha(126)),
                _ if top=>(gfx::lerp_rgb(
                    (glass.0,glass.1,glass.2),
                    (31,54,72),
                    ((dy-2)*255/split) as u32,
                ),self.glass_alpha(118)),
                _=>(gfx::lerp_rgb(
                    (18,31,43),
                    (4,10,16),
                    ((dy-split)*255/(self.bar_h-split.max(1))) as u32,
                ),self.glass_alpha(178)),
            };
            self.fill_rect_alpha(x0,self.bar_y+dy,xe.saturating_sub(x0),1,c,opacity);
        }
        self.fill_rect_alpha(x0,self.bar_y,xe.saturating_sub(x0),1,(246,252,255),166);
        self.fill_rect_alpha(x0,self.bar_y+self.bar_h-1,xe.saturating_sub(x0),1,(0,5,10),180);
    }

    pub(super) fn glass_alpha(&self,base:u32)->u8{
        (255-(255-base)*self.aero.transparency/100) as u8
    }

    pub(super) fn taskbar_button_rect(&self, idx: usize) -> WindowRect {
        let count=self.z_order.len().max(1);
        let stride=(self.width.saturating_sub(Self::TRAY_W+208)/count).min(160);
        let btn_w=stride.saturating_sub(2);
        WindowRect {
            x: 154 + idx * stride,
            y: self.bar_y + 2,
            w: btn_w,
            h: self.bar_h.saturating_sub(4),
        }
    }

    pub(super) fn draw_taskbar_full(&mut self) {
        self.draw_taskbar_glass(0, self.width);

        let y=self.bar_y;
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

        // Botoes de janelas abertas estilo preto-vidro brilhante do Vista!
        let active = self.top_visible_window();
        let open_list = self.z_order.clone();
        for (i, id) in open_list.iter().enumerate() {
            let br = self.taskbar_button_rect(i);
            if br.w<8 {continue;}
            let is_act = active == Some(*id);
            let is_min = self.minimized[id.index()];
            let (wi, hi) = (br.w as i32, br.h as i32);
            let split = (hi * 46) / 100;
            for ly in 0..hi {
                let top = ly < split;
                for lx in 0..wi {
                    let cov = gfx::rrect_coverage(lx, ly, wi, hi, 3, 2);
                    if cov == 0 { continue; }
                    let edge = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1;
                    let hovered=self.taskbar_hover==Some(i);
                    let (c,ba)=if edge {
                        ((2,8,15),if is_act {218u32}else{148})
                    }else if ly==1 || lx==1 || lx==wi-2 || ly==hi-2 {
                        ((237,248,255),if hovered {165}else if is_act{106}else{62})
                    }else if hovered {
                        let f=lx.abs_diff(wi/2)*255/(wi/2) as u32;
                        (gfx::lerp_rgb(if top{(168,218,255)}else{(54,172,235)},(27,55,82),f),175)
                    }else if top{
                        ((215,230,245),if is_act{42}else if is_min{14}else{68})
                    }else{
                        ((4,9,19),if is_act{122}else if is_min{79}else{38})
                    };
                    self.blend_px(br.x + lx as usize, br.y + ly as usize, c.0, c.1, c.2, ((cov as u32 * ba) / 255) as u8);
                }
            }
            if is_act {
                self.fill_rect_alpha(br.x + 5, br.y + 1, br.w.saturating_sub(10), 1, (174, 226, 255), 220);
                self.fill_rect_alpha(br.x + 8, br.y, br.w.saturating_sub(16), 1, (238, 250, 255), 180);
            } else if is_min {
                self.fill_rect_alpha(br.x + br.w / 2 - 10, br.y + br.h - 3, 20, 2, (102, 136, 158), 150);
            }
            if br.w<26{continue;}
            // Mini icone real dentro do botao da barra!
            let (bix, biy) = ((br.x + 6) as i32, (br.y + 4) as i32);
            match id {
                WindowId::SysMonitor => qoi::blit_fit(self.back_buf,self.width,self.height,&self.theme.computer,br.x+5,br.y+4,18,18),
                WindowId::Explorer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, bix, biy),
                WindowId::Notepad | WindowId::WordPad | WindowId::CodeEditor => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, bix, biy),
                WindowId::Console => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console_mini, bix, biy + 1),
                WindowId::Personalize => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, bix, biy + 1),
                WindowId::PhotoViewer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, bix, biy),
                WindowId::ControlPanel | WindowId::Updater | WindowId::Osk | WindowId::TaskManager | WindowId::DiskManager | WindowId::Firewall | WindowId::ClockApp | WindowId::WeiBench | WindowId::RegEdit | WindowId::HexView | WindowId::DevMgr | WindowId::DefragApp | WindowId::RestoreApp | WindowId::ResMon | WindowId::SchedulerApp | WindowId::Magnifier | WindowId::RunDialog | WindowId::UsersApp => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, bix, biy + 1),
                WindowId::Store | WindowId::MediaPlayer | WindowId::CalcSheet | WindowId::Assistant | WindowId::MailApp | WindowId::VaultApp | WindowId::CalendarApp | WindowId::NewsApp | WindowId::StickyNote | WindowId::SlidesApp | WindowId::PdfReader => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, bix + 1, biy + 1),
                WindowId::App(slot) if crate::gui::app_host::slot_title_and_kind(*slot).1 => {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp_mini, bix, biy + 1);
                }
                _ => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, bix + 1, biy + 1),
            }
            let lbl = id.taskbar_label();
            self.draw_text_shadow(br.x + 26, br.y + 5, &lbl, 12, (248, 253, 255), br.w.saturating_sub(30));
        }

        let ws=self.width.saturating_sub(Self::TRAY_W+52);
        for i in 0..4{
            let x=ws+i*12;
            self.fill_rect_alpha(x,y+11,10,8,(225,240,252),135);
            self.fill_vgrad(x+1,y+12,8,6,if self.active_workspace as usize==i{(82,212,255)}else{(98,111,126)},(12,27,42));
        }
        // The open menu paints the orb above its lower edge.
        if !self.menu_open { self.start_orb(); }

        let kb = pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
        self.draw_taskbar_tray_inner(0, kb);
    }

    pub(super) fn draw_taskbar_tray_inner(&mut self, _uptime_secs: u64, _used_kb: u64) {
        let dt = rtc::read_datetime();
        let mut tray=StackStr::<8>::new();
        let _=write!(tray,"{:02}:{:02}",dt.hour,dt.minute);
        let s=tray.as_str();
        let tray_w=Self::TRAY_W;
        let x0=self.width-tray_w;
        self.draw_taskbar_glass(x0,self.width);
        self.fill_rect_alpha(x0,self.bar_y+2,1,self.bar_h-2,(216,239,255),96);

        let (bx,by)=(x0+4,self.bar_y+10);
        self.fill_rect(bx,by,14,10,(225,239,246));
        self.fill_rect(bx+14,by+3,2,4,(220,233,240));
        self.fill_rect(bx+1,by+1,12,8,(37,51,63));
        if let crate::drivers::wifi::Battery::Reading{percent,..}=self.network.radio.battery{
            let n=(percent as usize*12+50)/100;
            if n>0{self.fill_vgrad(bx+1,by+1,n,8,(208,250,113),if percent<=15{(221,70,31)}else{(48,151,40)});}
        }
        self.fill_rect_alpha(bx+1,by+1,12,3,(255,255,255),65);
        let ny=self.bar_y+10;
        self.tray_network_icon(x0+23,ny.saturating_sub(3));

        // 3. Bluetooth (x0+42..x0+56)
        let btx = x0 + 42;
        let bt_c = if self.bt_enabled { (96, 188, 255) } else { (120, 140, 158) };
        self.fill_rect(btx, ny, 11, 10, bt_c);
        self.draw_text_bold(btx + 2, ny.saturating_sub(1), "B", 10, (255, 255, 255), 10);

        // 4. Som (x0+58..x0+72)
        self.speaker(x0+57,ny-3,1,true);
        // 5. Central de Notificacoes (x0+74..x0+92)
        let nfx = x0 + 75;
        self.fill_rect(nfx, ny + 1, 12, 8, (218, 238, 254));
        self.fill_rect(nfx + 2, ny + 3, 8, 4, (28, 66, 104));
        if !self.notif_history.is_empty() {
            self.fill_rect(nfx + 8, ny, 4, 4, (86, 214, 255));
        }

        let mut date=StackStr::<12>::new();
        let _=write!(date,"{:02}/{:02}",dt.day,dt.month);
        let ds=date.as_str();

        let tw = self.font.measure_width(s, 12);
        let dw = self.font.measure_width(ds, 10);
        let text_x = self.width.saturating_sub(tw.max(dw) + 12);
        self.fill_rect_alpha(text_x.saturating_sub(7), self.bar_y + 5, 1, self.bar_h - 10, (255,255,255), 72);
        self.draw_text_shadow(text_x, self.bar_y + 4, s, 12, (248, 253, 255), tray_w);
        self.draw_text_shadow(text_x + tw.saturating_sub(dw), self.bar_y + 17, ds, 10, (204, 222, 236), tray_w);
    }

}
