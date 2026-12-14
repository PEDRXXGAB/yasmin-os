use core::fmt::Write;

use super::{DESKTOP_ICONS, Desktop, START_LEFT_ITEMS, START_RIGHT_ITEMS, WindowId, WindowRect, clock_vec};
use crate::arch::{cpu_meter, smp};
use crate::drivers::rtc;
use crate::gui::{gfx, qoi};
use crate::memory::pmm;
use crate::serial::StackStr;

const START_LEFT_SUBS: [&str; 5] = [
    "Hardware e introdução",
    "Navegador HTTP/HTTPS Ring 3",
    "Apps Linux & Windows (.EXE)",
    "App Windows PE32+ nativo",
    "Shell do sistema (C:\\>)",
];

impl Desktop {
    pub(super) fn icon_rect(&self, idx: usize) -> WindowRect {
        let (ix, iy) = self.icon_positions[idx.min(self.icon_positions.len() - 1)];
        WindowRect { x: ix, y: iy, w: 92, h: 78 }
    }

    pub fn move_desktop_icon(&mut self, idx: usize, nx: usize, ny: usize) {
        if idx < self.icon_positions.len() {
            self.icon_positions[idx] = (
                nx.min(self.width.saturating_sub(100)),
                ny.min(self.bar_y.saturating_sub(84)),
            );
        }
    }

    pub(super) fn draw_desktop_icons(&mut self) {
        for (i, label) in DESKTOP_ICONS.iter().enumerate() {
            let r = self.icon_rect(i);
            if self.hover_icon == Some(i) {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, r.x, r.y, r.w, r.h, false);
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
        self.blur_rect(x0, self.bar_y, xe.saturating_sub(x0), self.bar_h, 4);
        let mid = (self.bar_h * 46) / 100;
        for y in self.bar_y..self.height {
            let ly = y - self.bar_y;
            for x in x0..xe {
                if ly == 0 {
                    self.blend_px(x, y, 4, 8, 12, 245);
                } else if ly == 1 {
                    self.blend_px(x, y, 228, 242, 255, 120);
                } else if ly < mid {
                    let t = ((ly - 2) * 255 / mid.max(1)) as u32;
                    let c = gfx::lerp_rgb((92, 102, 112), (38, 46, 52), t);
                    self.blend_px(x, y, c.0, c.1, c.2, 212);
                } else {
                    let t = ((ly - mid) * 255 / (self.bar_h - mid).max(1)) as u32;
                    let c = gfx::lerp_rgb((4, 7, 10), (20, 32, 42), t);
                    self.blend_px(x, y, c.0, c.1, c.2, 244);
                }
            }
        }
    }

    pub(super) fn taskbar_button_rect(&self, idx: usize) -> WindowRect {
        let count = self.z_order.len().max(5);
        let max_area = self.width.saturating_sub(458);
        let btn_w = (max_area / count).saturating_sub(4).clamp(64, 156);
        WindowRect {
            x: 150 + idx * (btn_w + 4),
            y: self.bar_y + 2,
            w: btn_w,
            h: self.bar_h.saturating_sub(4),
        }
    }

    pub(super) fn draw_taskbar_full(&mut self) {
        self.draw_taskbar_glass(0, self.width);

        // Quick Launch Vista (Pasta, Console, Navegador, WinFlip 3D)
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, 52, (self.bar_y + 5) as i32);
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console_mini, 76, (self.bar_y + 6) as i32);
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.browser_mini, 100, (self.bar_y + 6) as i32);
        // Mini icone Flip 3D (tres janelinhas em cascata azul/branca)
        self.fill_rect(125, self.bar_y + 7, 10, 10, (186, 224, 252));
        self.fill_rect(128, self.bar_y + 10, 10, 10, (94, 174, 236));
        self.fill_rect(131, self.bar_y + 13, 10, 10, (242, 250, 255));

        // Botoes de janelas abertas estilo preto-vidro brilhante do Vista!
        let active = self.top_visible_window();
        let open_list = self.z_order.clone();
        for (i, id) in open_list.iter().enumerate() {
            let br = self.taskbar_button_rect(i);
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
                    let (c, ba) = if edge {
                        ((196, 232, 252), if is_act { 170u32 } else { 70u32 })
                    } else if is_act {
                        if top {
                            ((114, 136, 154), 185u32)
                        } else {
                            let t = ((ly - split) * 255 / (hi - split).max(1)) as u32;
                            (gfx::lerp_rgb((16, 48, 72), (56, 142, 186), t), 222u32)
                        }
                    } else if is_min {
                        if top { ((42, 52, 62), 160u32) } else { ((8, 14, 20), 210u32) }
                    } else if top {
                        ((74, 88, 100), 175u32)
                    } else {
                        ((18, 28, 36), 215u32)
                    };
                    self.blend_px(br.x + lx as usize, br.y + ly as usize, c.0, c.1, c.2, ((cov as u32 * ba) / 255) as u8);
                }
            }
            // Mini icone real dentro do botao da barra!
            let (bix, biy) = ((br.x + 6) as i32, (br.y + 4) as i32);
            match id {
                WindowId::Explorer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, bix, biy),
                WindowId::Notepad | WindowId::WordPad | WindowId::CodeEditor => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, bix, biy),
                WindowId::Console => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console_mini, bix, biy + 1),
                WindowId::Personalize => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, bix, biy + 1),
                WindowId::PhotoViewer => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.file, bix, biy),
                WindowId::ControlPanel | WindowId::Updater | WindowId::Osk | WindowId::TaskManager | WindowId::DiskManager | WindowId::Firewall | WindowId::ClockApp | WindowId::WeiBench | WindowId::RegEdit | WindowId::HexView => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.control_mini, bix, biy + 1),
                WindowId::Store | WindowId::MediaPlayer | WindowId::CalcSheet | WindowId::Assistant | WindowId::MailApp | WindowId::VaultApp => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, bix + 1, biy + 1),
                WindowId::App(slot) if crate::gui::app_host::slot_title_and_kind(*slot).1 => {
                    qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp_mini, bix, biy + 1);
                }
                _ => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, bix + 1, biy + 1),
            }
            let lbl = id.taskbar_label();
            self.draw_text_shadow(br.x + 26, br.y + 6, &lbl, 12, (248, 253, 255), br.w.saturating_sub(30));
        }

        // Seletor de Areas de Trabalho Virtuais [1][2][3][4] na Barra de Tarefas
        let ws_x0 = self.width.saturating_sub(212 + 88);
        for wi in 0..4usize {
            let bx = ws_x0 + wi * 21;
            let active = self.active_workspace as usize == wi;
            self.fill_rect_alpha(bx, self.bar_y + 6, 19, 20, if active { (76, 168, 242) } else { (26, 42, 58) }, if active { 230 } else { 170 });
            let mut s = StackStr::<2>::new();
            let _ = write!(s, "{}", wi + 1);
            self.draw_text_shadow_bold(bx + 6, self.bar_y + 9, s.as_str(), 11, (255, 255, 255), 14);
        }

        // Start Orb 3D 40x40 saltado 10px acima da barra de 30px (ZERO corte embaixo!)
        let orb_y = self.height.saturating_sub(40) as i32;
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.start_orb, 4, orb_y);

        let kb = pmm::current_stats().map_or(0, |m| m.allocated_by_kernel_bytes / 1024);
        self.draw_taskbar_tray_inner(0, kb);
    }

    pub(super) fn draw_taskbar_tray_inner(&mut self, _uptime_secs: u64, used_kb: u64) {
        let dt = rtc::read_datetime();
        let mb = (used_kb / 1024).max(1);
        let mut tray = StackStr::<32>::new();
        let _ = write!(tray, "{} MB   {:02}:{:02}", mb, dt.hour, dt.minute);
        let s = tray.as_str();

        let tray_w = 212usize.min(self.width / 2);
        let x0 = self.width.saturating_sub(tray_w);
        self.restore_wallpaper_rect(x0, self.bar_y, tray_w, self.bar_h);
        self.blur_rect(x0, self.bar_y, tray_w, self.bar_h, 4);
        let mid = (self.bar_h * 46) / 100;
        for y in self.bar_y..self.height {
            let ly = y - self.bar_y;
            for x in x0..self.width {
                if x == x0 {
                    self.blend_px(x, y, 168, 214, 240, 105);
                } else if ly == 0 {
                    self.blend_px(x, y, 6, 12, 18, 245);
                } else if ly < mid {
                    self.blend_px(x, y, 62, 104, 130, 198);
                } else {
                    self.blend_px(x, y, 12, 46, 70, 236);
                }
            }
        }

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

        // 5. Central de Notificacoes (x0+74..x0+92)
        let nfx = x0 + 75;
        self.fill_rect(nfx, ny + 1, 12, 8, (218, 238, 254));
        self.fill_rect(nfx + 2, ny + 3, 8, 4, (28, 66, 104));
        if !self.notif_history.is_empty() {
            self.fill_rect(nfx + 8, ny, 4, 4, (86, 214, 255));
        }

        let tw = self.font.measure_width(s, 12);
        let text_x = self.width.saturating_sub(tw + 12);
        self.draw_text_shadow(text_x, self.bar_y + 9, s, 12, (248, 253, 255), tray_w);
    }

    // ---- MENU INICIAR WINDOWS VISTA 2 COLUNAS AUTENTICO ----

    pub(super) fn draw_start_menu_inner(&mut self) {
        let (mx, my, mw, mh) = (self.menu_x, self.menu_y, self.menu_w, self.menu_h);
        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, mx as i32, my as i32, mw as i32, mh as i32, self.bar_y, true);
        self.blur_rect(mx, my, mw, mh, 7);

        let (wi, hi) = (mw as i32, mh as i32);
        for ly in 0..hi {
            for lx in 0..wi {
                let cov = gfx::rrect_coverage(lx, ly, wi, hi, 7, 2);
                if cov == 0 { continue; }
                let outer = lx == 0 || lx == wi - 1 || ly == 0 || ly == hi - 1 || cov < 200;
                let inner = lx == 1 || lx == wi - 2 || ly == 1 || ly == hi - 2;
                let (c, ba) = if outer {
                    ((8, 16, 24), 240u32)
                } else if inner {
                    ((232, 246, 255), 185u32)
                } else {
                    let t = (ly * 255 / hi.max(1)) as u32;
                    (gfx::lerp_rgb((36, 48, 58), (12, 20, 28), t), 215u32)
                };
                self.blend_px(mx + lx as usize, my + ly as usize, c.0, c.1, c.2, ((cov as u32 * ba) / 255) as u8);
            }
        }

        // Coluna esquerda BRANCA arredondada
        let (lx, ly, lw, lh) = (mx + 8, my + 10, (mw * 57) / 100, mh - 50);
        self.fill_rect(lx, ly, lw, lh, (112, 138, 162));
        self.fill_rect(lx + 1, ly + 1, lw - 2, lh - 2, (255, 255, 255));

        if !self.start_search.is_empty() {
            let matches = self.search_start_matches();
            self.draw_text_bold(lx + 14, ly + 8, "Resultados da Pesquisa:", 11, (24, 66, 114), lw - 24);
            for (idx, (lbl, _)) in matches.iter().enumerate() {
                let iy = ly + 28 + idx * 34;
                if self.menu_hover == Some((false, 70 + idx)) {
                    gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, lx + 4, iy, lw - 8, 30, true);
                }
                qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp_mini, (lx + 10) as i32, (iy + 6) as i32);
                self.draw_text_bold(lx + 34, iy + 8, lbl, 11, (20, 42, 68), lw.saturating_sub(42));
            }
            if matches.is_empty() {
                self.draw_text_aa(lx + 14, ly + 36, "Nenhum item encontrado.", 11, (108, 124, 140), lw - 24);
            }
        } else if self.all_programs_open {
            self.draw_text_bold(lx + 14, ly + 8, "Programas Instalados:", 11, (24, 66, 114), lw - 24);
            let apps=self.menu_apps();
            let max_rows = 7usize;
            for idx in 0..apps.len().min(max_rows) {
                let iy = ly + 28 + idx * 32;
                let app_name = apps[idx].name.clone();
                if self.menu_hover == Some((false, 50 + idx)) {
                    gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, lx + 4, iy, lw - 8, 28, true);
                }
                qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp_mini, (lx + 10) as i32, (iy + 5) as i32);
                self.draw_text_bold(lx + 34, iy + 7, &app_name, 12, (20, 42, 68), lw.saturating_sub(42));
            }
            if apps.is_empty() {
                self.draw_text_aa(lx + 14, ly + 36, "Clique direito em um .EXE no", 11, (96, 116, 136), lw - 24);
                self.draw_text_aa(lx + 14, ly + 52, "Explorador para instalar aqui!", 11, (96, 116, 136), lw - 24);
            }
        } else {
            for (i, label) in START_LEFT_ITEMS.iter().enumerate() {
                let iy = ly + 7 + i * 48;
                if self.menu_hover == Some((false, i)) {
                    gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, lx + 4, iy, lw - 8, 42, true);
                }
                match i {
                    0 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_mini, (lx + 13) as i32, (iy + 12) as i32),
                    1 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.browser_mini, (lx + 12) as i32, (iy + 12) as i32),
                    2 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.folder, (lx + 11) as i32, (iy + 11) as i32),
                    3 => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.winapp_mini, (lx + 12) as i32, (iy + 12) as i32),
                    _ => qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.console_mini, (lx + 12) as i32, (iy + 12) as i32),
                }
                self.draw_text_bold(lx + 40, iy + 6, label, 12, (20, 42, 68), lw.saturating_sub(46));
                self.draw_text_aa(lx + 40, iy + 22, START_LEFT_SUBS[i], 11, (108, 124, 140), lw.saturating_sub(46));
            }
        }

        let ap_y = ly + lh - 25;
        self.fill_rect(lx + 10, ap_y - 4, lw - 20, 1, (218, 228, 238));
        let ap_lbl = if self.all_programs_open { "<  Voltar" } else { ">  Todos os Programas" };
        self.draw_text_bold(lx + 16, ap_y + 4, ap_lbl, 12, (22, 64, 108), lw - 24);

        let sr_y = my + mh - 32;
        self.fill_rect(lx, sr_y, lw, 23, (96, 130, 160));
        self.fill_rect(lx + 1, sr_y + 1, lw - 2, 21, (255, 255, 255));
        if self.start_search.is_empty() {
            self.draw_text_aa(lx + 8, sr_y + 5, "Pesquisar programas...", 12, (124, 144, 164), lw - 30);
        } else {
            let q = self.start_search.clone();
            self.draw_text_bold(lx + 8, sr_y + 5, &q, 12, (18, 42, 68), lw - 30);
        }
        gfx::draw_line_buf(self.back_buf, self.width, self.height, (lx + lw - 12) as i32, (sr_y + 13) as i32, (lx + lw - 8) as i32, (sr_y + 17) as i32, (48, 114, 178), 255);

        // Coluna direita VIDRO ESCURO + AVATAR 3D FLUTUANTE COM LOGO ROXO!
        let rx = lx + lw + 6;
        let rw = mw.saturating_sub(lw + 22);

        let av_x = rx + rw.saturating_sub(56) / 2;
        let av_y = my.saturating_sub(24);
        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, av_x as i32, av_y as i32, 56, 56, self.bar_y, true);
        self.fill_vgrad(av_x, av_y, 56, 56, (242, 248, 255), (126, 152, 176));
        self.fill_rect(av_x + 3, av_y + 3, 50, 50, (24, 34, 48));
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_orb, (av_x + 7) as i32, (av_y + 7) as i32);

        for (i, label) in START_RIGHT_ITEMS.iter().enumerate() {
            let iy = my + 44 + i * 38;
            if self.menu_hover == Some((true, i)) {
                gfx::draw_vista_selection_pill(self.back_buf, self.width, self.height, rx, iy, rw, 30, false);
            }
            let uname = self.user_name.clone();
            let txt = if i == 0 { uname.as_str() } else { *label };
            self.draw_text_shadow(rx + 10, iy + 8, txt, 12, (246, 252, 255), rw.saturating_sub(14));
        }

        let pwr_y = my + mh - 32;
        let lock_w = 50usize;
        let pwr_w = rw.saturating_sub(lock_w + 4);
        let pwr_hover = self.menu_hover == Some((true, 99));
        self.fill_rect(rx, pwr_y, pwr_w, 23, if pwr_hover { (248, 186, 152) } else { (114, 142, 166) });
        let (pt, pb) = if pwr_hover { ((238, 132, 68), (192, 66, 28)) } else { ((108, 86, 66), (48, 36, 24)) };
        self.fill_vgrad(rx + 1, pwr_y + 1, pwr_w.saturating_sub(2), 10, pt, pb);
        self.fill_vgrad(rx + 1, pwr_y + 11, pwr_w.saturating_sub(2), 11, pb, (24, 18, 14));
        self.draw_text_shadow_bold(rx + 14, pwr_y + 5, "Desligar", 11, (255, 250, 245), pwr_w.saturating_sub(18));

        let lk_x = rx + pwr_w + 4;
        let lk_hover = self.menu_hover == Some((true, 98));
        self.fill_rect(lk_x, pwr_y, lock_w, 23, if lk_hover { (168, 218, 252) } else { (102, 132, 158) });
        self.fill_vgrad(lk_x + 1, pwr_y + 1, lock_w - 2, 21, (54, 78, 102), (24, 38, 54));
        self.draw_text_shadow_bold(lk_x + 9, pwr_y + 5, "Bloq.", 11, (245, 252, 255), lock_w - 10);
    }

    pub(super) fn hit_start_menu(&self, mx: usize, my: usize) -> Option<(bool, usize)> {
        if !self.menu_open { return None; }
        let (lx, ly, lw, lh) = (self.menu_x + 8, self.menu_y + 10, (self.menu_w * 57) / 100, self.menu_h - 50);
        let (rx, rw) = (lx + lw + 6, self.menu_w.saturating_sub(lw + 22));
        let ap_y = ly + lh - 25;
        if mx >= lx + 4 && mx < lx + lw - 4 && my >= ap_y && my < ap_y + 24 {
            return Some((false, 90));
        }
        if mx >= lx + 4 && mx < lx + lw - 4 && my >= ly + 7 && my < ap_y {
            if !self.start_search.is_empty() {
                if my >= ly + 28 {
                    let idx = (my - (ly + 28)) / 34;
                    if idx < self.search_start_matches().len() {
                        return Some((false, 70 + idx));
                    }
                }
            } else if self.all_programs_open {
                if my >= ly + 28 {
                    let idx = (my - (ly + 28)) / 32;
                    if idx < self.menu_apps().len().min(7) {
                        return Some((false, 50 + idx));
                    }
                }
            } else {
                let idx = (my - (ly + 7)) / 48;
                if idx < START_LEFT_ITEMS.len() { return Some((false, idx)); }
            }
        }
        let pwr_y = self.menu_y + self.menu_h - 32;
        let lock_w = 50usize;
        let pwr_w = rw.saturating_sub(lock_w + 4);
        if mx >= rx && mx < rx + pwr_w && my >= pwr_y && my < pwr_y + 23 { return Some((true, 99)); }
        if mx >= rx + pwr_w + 4 && mx < rx + rw && my >= pwr_y && my < pwr_y + 23 { return Some((true, 98)); }
        if mx >= rx && mx < rx + rw && my >= self.menu_y + 44 {
            let idx = (my - (self.menu_y + 44)) / 38;
            if idx < START_RIGHT_ITEMS.len() { return Some((true, idx)); }
        }
        None
    }
}
