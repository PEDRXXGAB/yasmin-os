use core::fmt::Write;

use super::{DESKTOP_ICONS, Desktop, WindowId, WindowRect, clock_vec};
use crate::arch::{cpu_meter, smp};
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
                _ => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.recycle, ix, iy),
            }
            let tw = self.font.measure_width(label, 11);
            let tx = r.x + r.w.saturating_sub(tw) / 2;
            self.draw_text_shadow(tx, r.y + 53, label, 11, (254, 255, 255), r.w);
        }
        // Atalhos personalizados adicionados pelo usuario na Area de Trabalho
        let customs = self.aero.custom_icons.clone();
        for (ci, (label, _, cx, cy)) in customs.iter().enumerate() {
            let is_sel = (self.aero.selected_icons & (1u32 << (6 + ci))) != 0;
            if self.hover_icon == Some(6 + ci) || is_sel {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, *cx, *cy, 92, 78, is_sel);
            }
            qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_orb, (*cx + 25) as i32, (*cy + 6) as i32);
            let tw = self.font.measure_width(label, 11);
            let tx = *cx + 92usize.saturating_sub(tw) / 2;
            self.draw_text_shadow(tx, *cy + 53, label, 11, (254, 255, 255), 92);
        }
        self.draw_desktop_marquee();
    }

    // ---- SIDEBAR VISTA ULTRASUTIL + GADGETS 4x SUPERSAMPLED ----

    pub(super) fn clock_rect(&self) -> WindowRect {
        let sx = self.width.saturating_sub(self.sidebar_w);
        WindowRect { x: sx + 18, y: 12, w: 116, h: 116 }
    }

    pub(super) fn perf_rect(&self) -> WindowRect {
        let sx = self.width.saturating_sub(self.sidebar_w);
        WindowRect { x: sx + 12, y: 266, w: 128, h: 96 }
    }

    fn draw_sidebar_bg_rect(&mut self, x: usize, y: usize, w: usize, h: usize) {
        self.restore_wallpaper_rect(x, y, w, h);
        self.fill_rect_alpha(x, y, w, h, (8, 22, 34), 26);
    }

    pub(super) fn draw_sidebar_full(&mut self) {
        if self.sidebar_w == 0 { return; }
        let sx = self.width - self.sidebar_w;

        // Vidro bem sutil e elegante (deixa o Aurora real brilhar atraves da Sidebar igual ao Vista!)
        self.fill_rect_alpha(sx, 0, self.sidebar_w, self.bar_y, (8, 22, 34), 26);
        self.fill_rect_alpha(sx, 0, 1, self.bar_y, (16, 36, 52), 75);
        self.fill_rect_alpha(sx + 1, 0, 1, self.bar_y, (235, 248, 255), 55);

        self.draw_analog_clock_gadget(0);

        // Calendario Vista vidro escuro translucido (igual ao Windows Vista / 6801!)
        let cal_x = sx + 19;
        let cal_y = 140usize;
        if cal_y + 118 < self.bar_y {
            self.draw_sidebar_bg_rect(cal_x, cal_y, 114, 116);
            qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.calendar_bg, cal_x as i32, cal_y as i32);
            let dt = rtc::read_datetime();
            let mut my_hdr = StackStr::<16>::new();
            let _ = write!(my_hdr, "{} {}", rtc::month_short(dt.month), dt.year);
            let mut day_str = StackStr::<8>::new();
            let _ = write!(day_str, "{:02}", dt.day);
            let wd = rtc::weekday_pt(dt.year, dt.month, dt.day);

            let wdw = self.font.measure_width(wd, 11);
            self.draw_text_shadow(cal_x + 114usize.saturating_sub(wdw) / 2, cal_y + 15, wd, 11, (206, 224, 240), 96);
            let dw = self.font.measure_width_ex(day_str.as_str(), 40, true);
            self.draw_text_shadow_bold(cal_x + 114usize.saturating_sub(dw) / 2, cal_y + 34, day_str.as_str(), 40, (255, 255, 255), 86);
            let hw = self.font.measure_width(my_hdr.as_str(), 11);
            self.draw_text_shadow(cal_x + 114usize.saturating_sub(hw) / 2, cal_y + 88, my_hdr.as_str(), 11, (192, 214, 234), 96);
        }

        self.draw_perf_gadget();

        // Gadget de Rede & Sistema (vidro escuro translucido estilo Vista, sem nota desenhada!)
        let net_x = sx + 12;
        let net_y = 374usize;
        let (net_w, net_h) = (128usize, 96usize);
        if net_y + net_h < self.bar_y {
            self.draw_sidebar_bg_rect(net_x, net_y, net_w, net_h);
            qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.meter_bg, net_x as i32, net_y as i32);
            self.draw_text_bold(net_x + 14, net_y + 14, "Yasmin OS v1.5", 11, (214, 236, 255), 100);
            self.draw_text_aa(net_x + 14, net_y + 33, "Rede: Online (DHCP)", 10, (148, 242, 186), 100);
            self.draw_text_aa(net_x + 14, net_y + 50, "IP: 10.0.2.15", 10, (218, 234, 248), 100);
            self.draw_text_aa(net_x + 14, net_y + 67, "TLS 1.3 • UEFI GPT", 10, (176, 208, 232), 100);
        }
    }

    pub(super) fn draw_analog_clock_gadget(&mut self, _uptime_secs: u64) {
        if self.sidebar_w == 0 { return; }
        let cr = self.clock_rect();
        self.draw_sidebar_bg_rect(cr.x, cr.y, cr.w, cr.h);
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.clock_face, cr.x as i32, cr.y as i32);

        let cx = (cr.x + cr.w / 2) as i32;
        let cy = (cr.y + cr.h / 2) as i32;

        let dt = rtc::read_datetime();
        let sec_step = (dt.second as usize) % 60;
        let min_step = (dt.minute as usize) % 60;
        let hr_step = ((dt.hour as usize) % 12) * 5 + (min_step / 12);

        let (hx, hy) = clock_vec(hr_step);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, cx + 1, cy + 2, cx + 1 + (hx * 21) / 100, cy + 2 + (hy * 21) / 100, (0, 0, 0), 55);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, cx, cy, cx + (hx * 21) / 100, cy + (hy * 21) / 100, (24, 30, 38), 255);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, cx + 1, cy, cx + 1 + (hx * 21) / 100, cy + (hy * 21) / 100, (24, 30, 38), 235);

        let (mx, my) = clock_vec(min_step);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, cx + 1, cy + 2, cx + 1 + (mx * 32) / 100, cy + 2 + (my * 32) / 100, (0, 0, 0), 45);
        gfx::draw_line_buf(self.back_buf, self.width, self.height, cx, cy, cx + (mx * 32) / 100, cy + (my * 32) / 100, (34, 42, 52), 255);

        let (sx, sy) = clock_vec(sec_step);
        gfx::draw_line_buf(
            self.back_buf, self.width, self.height,
            cx - (sx * 8) / 100, cy - (sy * 8) / 100,
            cx + (sx * 36) / 100, cy + (sy * 36) / 100,
            (212, 36, 32), 255,
        );

        for dy in -3i32..=3 {
            for dx in -3i32..=3 {
                if dx * dx + dy * dy <= 9 {
                    let c = if dx < 0 && dy < 0 { (222, 230, 240) } else { (42, 50, 62) };
                    self.put_px((cx + dx) as usize, (cy + dy) as usize, c.0, c.1, c.2);
                }
            }
        }
    }

    pub(super) fn draw_perf_gadget(&mut self) {
        if self.sidebar_w == 0 { return; }
        let pr = self.perf_rect();
        if pr.y + pr.h >= self.bar_y { return; }
        self.draw_sidebar_bg_rect(pr.x, pr.y, pr.w, pr.h);
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.meter_bg, pr.x as i32, pr.y as i32);

        let cpu_pct = cpu_meter::current_percent();
        let cores = smp::online_cpus();
        let mb = pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / (1024 * 1024)).max(1);

        let mut hdr = StackStr::<24>::new();
        let _ = write!(hdr, "CPU: {}% ({}x)", cpu_pct, cores);
        self.draw_text_bold(pr.x + 14, pr.y + 13, hdr.as_str(), 12, (180, 238, 255), 102);

        let bw = pr.w - 30;
        self.fill_rect(pr.x + 14, pr.y + 30, bw + 2, 10, (56, 86, 110));
        self.fill_rect(pr.x + 15, pr.y + 31, bw, 8, (8, 14, 22));
        let cpu_fill = ((cpu_pct as usize * bw) / 100).max(4).min(bw);
        let (ct, cb) = if cpu_pct > 65 { ((250, 134, 96), (206, 54, 42)) } else { ((128, 230, 255), (30, 136, 206)) };
        self.fill_vgrad(pr.x + 15, pr.y + 31, cpu_fill, 8, ct, cb);

        let mut rtxt = StackStr::<24>::new();
        let _ = write!(rtxt, "RAM: {} MB", mb);
        self.draw_text_bold(pr.x + 14, pr.y + 46, rtxt.as_str(), 12, (138, 255, 174), 100);
        self.fill_rect(pr.x + 14, pr.y + 63, bw + 2, 10, (56, 86, 110));
        self.fill_rect(pr.x + 15, pr.y + 64, bw, 8, (8, 14, 22));
        self.fill_vgrad(pr.x + 15, pr.y + 64, 12, 8, (138, 248, 158), (30, 178, 66));
        let mut ptxt = StackStr::<28>::new();
        let _ = write!(ptxt, "SMP • {} proc Ring 3", crate::sched::active_user_count());
        self.draw_text_aa(pr.x + 14, pr.y + 76, ptxt.as_str(), 10, (176, 206, 228), 102);
    }

    // ---- BARRA DE TAREFAS PRETA PIANO BRILHANTE (30px) + ORB 3D SEM CORTE ----

    fn draw_taskbar_glass(&mut self, x0: usize, x1: usize) {
        let xe = x1.min(self.width);
        self.restore_wallpaper_rect(x0, self.bar_y, xe.saturating_sub(x0), self.bar_h);
        self.blur_rect(x0,self.bar_y,xe.saturating_sub(x0),self.bar_h,self.aero.blur);
        let split=self.bar_h*46/100;
        for dy in 0..self.bar_h {
            let top=dy<split;
            let (c,opacity)=match dy {
                0=>((7,13,19),190),
                1=>((233,248,255),134),
                _ if top=>(gfx::lerp_rgb((153,167,183),(62,72,82),((dy-2)*255/split) as u32),self.glass_alpha(105)),
                _=>(gfx::lerp_rgb((1,6,12),(15,23,31),((dy-split)*255/(self.bar_h-split)) as u32),self.glass_alpha(161)),
            };
            self.fill_rect_alpha(x0,self.bar_y+dy,xe.saturating_sub(x0),1,c,opacity);
        }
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
                WindowId::ControlPanel | WindowId::Updater | WindowId::Osk | WindowId::TaskManager | WindowId::DiskManager | WindowId::Firewall | WindowId::ClockApp | WindowId::WeiBench | WindowId::RegEdit | WindowId::HexView | WindowId::DevMgr | WindowId::DefragApp => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, bix, biy + 1),
                WindowId::Store | WindowId::MediaPlayer | WindowId::CalcSheet | WindowId::Assistant | WindowId::MailApp | WindowId::VaultApp | WindowId::CalendarApp => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, bix + 1, biy + 1),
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

        // 1. Bateria ACPI (x0+6..x0+22)
        let (bx_bat, by_bat) = (x0 + 6, self.bar_y + 10);
        self.fill_rect(bx_bat, by_bat + 1, 11, 8, (186, 224, 248));
        self.fill_rect(bx_bat + 11, by_bat + 3, 2, 4, (186, 224, 248));
        let bat_col = match self.power_mode {
            0 => (246, 196, 68),  // Economia
            2 => (92, 212, 255),  // Alto Desempenho
            _ => (58, 214, 118),  // Moderado
        };
        self.fill_rect(bx_bat + 1, by_bat + 2, 9, 6, bat_col);

        // 2. Rede / Wi-Fi (x0+24..x0+40)
        let (nx, ny) = (x0 + 25, self.bar_y + 10);
        let net_ok = crate::net::status().is_some_and(|s| s.dhcp_ok && s.link_up) || self.wifi_connected.is_some();
        self.fill_rect(nx, ny, 10, 8, (136, 224, 255));
        self.fill_rect(nx + 1, ny + 1, 8, 5, if net_ok { (44, 198, 114) } else { (24, 114, 172) });
        self.fill_rect(nx + 4, ny + 8, 2, 2, (206, 236, 252));

        // 3. Bluetooth (x0+42..x0+56)
        let btx = x0 + 42;
        let bt_c = if self.bt_enabled { (96, 188, 255) } else { (120, 140, 158) };
        self.fill_rect(btx, ny, 11, 10, bt_c);
        self.draw_text_bold(btx + 2, ny.saturating_sub(1), "B", 10, (255, 255, 255), 10);

        // 4. Som (x0+58..x0+72)
        let vx = x0 + 59;
        self.fill_rect(vx, ny + 3, 3, 4, (224, 240, 252));
        self.fill_rect(vx + 3, ny + 1, 3, 8, (242, 250, 255));

        for d in 0..4 {
            self.fill_rect(vx+3+d,ny+3-d,1,4+2*d,(238,248,255));
            self.fill_rect(vx+8+d/2,ny+1+d,1,1,(211,251,255));
            self.fill_rect(vx+8+d/2,ny+8-d,1,1,(211,251,255));
        }
        // 5. Central de Notificacoes (x0+74..x0+92)
        let nfx = x0 + 75;
        self.fill_rect(nfx, ny + 1, 12, 8, (218, 238, 254));
        self.fill_rect(nfx + 2, ny + 3, 8, 4, (28, 66, 104));
        if !self.notif_history.is_empty() {
            self.fill_rect(nfx + 8, ny, 4, 4, (86, 214, 255));
        }

        let tw = self.font.measure_width(s, 12);
        let text_x = self.width.saturating_sub(tw + 12);
        self.draw_text_shadow(text_x, self.bar_y + 8, s, 12, (248, 253, 255), tray_w);
    }

}
