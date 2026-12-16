use core::fmt::Write;

use super::{DESKTOP_ICONS, Desktop, WindowId, WindowRect};
use crate::drivers::rtc;
use crate::gui::{gfx, qoi};
use crate::serial::StackStr;

impl Desktop {
    pub(super) const TRAY_W:usize=150;
    pub(super) fn icon_metrics(&self)->(usize,usize,usize) {
        [(80,64,34),(92,78,46),(108,94,58)][self.visual.icon_size as usize]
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

    pub(super) fn draw_desktop_icons(&mut self) {
        if self.visual.hide_icons{return;}
        let (w,h,size)=self.icon_metrics();
        for (i, label) in DESKTOP_ICONS.iter().enumerate() {
            if (self.aero.icon_hidden & (1u32 << i)) != 0 { continue; }
            let r = self.icon_rect(i);
            let is_sel = (self.aero.selected_icons & (1u32 << i)) != 0;
            if self.hover_icon == Some(i) || is_sel {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, r.x, r.y, r.w, r.h, is_sel);
            }
            let icon=match i {
                0=>&self.theme.computer,1=>&self.theme.logo_orb,2=>&self.theme.browser,
                3=>&self.theme.winapp,4=>&self.theme.console,5=>&self.theme.recycle,_=>&self.theme.firefox,
            };
            qoi::blit_fit(self.back_buf,self.width,self.height,icon,r.x+(r.w-size)/2,r.y+4,size,size);
            let tw = self.font.measure_width(label, 11);
            let tx = r.x + r.w.saturating_sub(tw) / 2;
            self.draw_text_shadow(tx, r.y + size + 7, label, 11, (254, 255, 255), r.w);
        }
        // Atalhos personalizados adicionados pelo usuario na Area de Trabalho
        let customs = self.aero.custom_icons.clone();
        for (ci, (label, _, cx, cy)) in customs.iter().enumerate() {
            let base_idx = DESKTOP_ICONS.len();
            let is_sel = (self.aero.selected_icons & (1u32 << (base_idx + ci))) != 0;
            if self.hover_icon == Some(base_idx + ci) || is_sel {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, *cx, *cy, w, h, is_sel);
            }
            qoi::blit_fit(self.back_buf, self.width, self.height, &self.theme.logo_orb, *cx+(w-size)/2, *cy+4, size, size);
            let tw = self.font.measure_width(label, 11);
            let tx = *cx + w.saturating_sub(tw) / 2;
            self.draw_text_shadow(tx, *cy + size+7, label, 11, (254, 255, 255), w);
        }
        self.draw_desktop_marquee();
    }

    // ---- BARRA DE TAREFAS ESTILO WINDOWS VISTA AERO ----

    fn draw_taskbar_glass(&mut self, x: usize, end: usize) {
        let width = end.min(self.width).saturating_sub(x);
        if width == 0 { return; }
        let y = self.bar_y;
        let h = self.bar_h;
        self.restore_wallpaper_rect(x,y,width,h);
        self.blur_rect(x,y,width,h,self.aero.blur.min(10));
        let glass = self.glass_tint_colors().0;
        let split = h * 44 / 100;
        for row in 1..h-1 {
            let (color,alpha) = if row < split {
                let light = gfx::lerp_rgb((119,137,151),glass,49);
                (gfx::lerp_rgb(light,(47,58,69),(row * 255 / split) as u32),146)
            } else {
                (gfx::lerp_rgb((19,28,39),(5,10,16),((row-split)*255/(h-split)) as u32),193)
            };
            self.fill_rect_alpha(x,y+row,width,1,color,self.glass_alpha(alpha));
        }
        self.fill_rect_alpha(x,y,width,1,(220,236,247),156);
        self.fill_rect_alpha(x,y+split,width,1,(5,11,18),91);
        self.fill_rect_alpha(x,y+h-1,width,1,(1,5,9),204);
    }

    pub(super) fn glass_alpha(&self, base:u32)->u8 {
        let transparency=if self.visual.contrast{self.aero.transparency.min(42)}else{self.aero.transparency};
        (255-(255-base)*transparency/100) as u8
    }

    fn sync_taskbar_order(&mut self) {
        let previous = self.taskbar_order.len();
        self.taskbar_order.retain(|id| self.z_order.contains(id));
        if self.taskbar_order.len() != previous {
            self.taskbar_hover = None;
        }
        for &id in &self.z_order {
            if !self.taskbar_order.contains(&id) {
                self.taskbar_order.push(id);
            }
        }
    }

    pub(super) fn taskbar_button_rect(&self, idx: usize) -> WindowRect {
        let count=self.taskbar_order.len().max(1);
        let stride=(self.width.saturating_sub(Self::TRAY_W+211)/count).min(171);
        let btn_w=stride.saturating_sub(2);
        WindowRect {
            x: 154 + idx * stride,
            y: self.bar_y + 2,
            w: btn_w,
            h: self.bar_h.saturating_sub(4),
        }
    }

    pub(super) fn draw_taskbar_full(&mut self) {
        self.sync_taskbar_order();
        self.draw_taskbar_glass(0, self.width);

        let y=self.bar_y;
        self.fill_rect_alpha(48,y+3,1,self.bar_h-6,(3,8,13),112);
        self.fill_rect_alpha(49,y+3,1,self.bar_h-6,(226,241,251),60);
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
        let open_list = self.taskbar_order.clone();
        for (i, id) in open_list.iter().enumerate() {
            let br = self.taskbar_button_rect(i);
            if br.w<8 {continue;}
            let is_act = active == Some(*id) && self.win_workspace[id.index()] == self.active_workspace;
            let is_min = self.minimized[id.index()];
            let (wi, hi) = (br.w as i32, br.h as i32);
            let split = (hi * 44) / 100;
            let hovered = self.taskbar_hover == Some(i);
            for ly in 0..hi {
                let top = ly < split;
                for lx in 0..wi {
                    let cov = gfx::rrect_coverage(lx, ly, wi, hi, 3, 2);
                    if cov == 0 { continue; }
                    let edge = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1;
                    let (c,ba)=if edge {
                        ((3,7,12),if is_act {229u32}else{154})
                    }else if ly==1 || lx==1 || lx==wi-2 || ly==hi-2 {
                        ((216,235,253),if hovered {151}else if is_act{119}else{57})
                    }else if hovered {
                        let f=lx.abs_diff(wi/2)*255/(wi/2) as u32;
                        (gfx::lerp_rgb(if top{(157,202,236)}else{(62,135,199)},(30,52,73),f),186)
                    }else if top{
                        ((211,230,243),if is_act{48}else if is_min{22}else{58})
                    }else{
                        ((4,9,19),if is_act{145}else if is_min{76}else{44})
                    };
                    self.blend_px(br.x + lx as usize, br.y + ly as usize, c.0, c.1, c.2, ((cov as u32 * ba) / 255) as u8);
                }
            }
            if is_act {
                self.fill_rect_alpha(br.x + 4, br.y + 1, br.w.saturating_sub(8), 1, (185, 226, 251), 176);
                self.fill_rect_alpha(br.x + 3, br.y + br.h - 3, br.w.saturating_sub(6), 1, (93, 162, 218), 96);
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
        if !self.menu_open { self.start_orb(0); }

        self.draw_taskbar_tray_content();
    }

    pub(super) fn draw_taskbar_tray_inner(&mut self, _uptime_secs: u64, _used_kb: u64) {
        self.draw_taskbar_glass(self.width.saturating_sub(Self::TRAY_W),self.width);
        self.draw_taskbar_tray_content();
    }

    fn draw_taskbar_tray_content(&mut self) {
        let dt = rtc::read_datetime();
        let mut tray=StackStr::<8>::new();
        let _=write!(tray,"{:02}:{:02}",dt.hour,dt.minute);
        let s=tray.as_str();
        let tray_w=Self::TRAY_W;
        let x0=self.width-tray_w;
        self.fill_rect_alpha(x0,self.bar_y+2,1,self.bar_h-2,(216,239,255),96);

        let (bx,by)=(x0+4,self.bar_y+10);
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
        self.tray_notif_icon(x0 + 80, ny + 4);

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
