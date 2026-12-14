use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use super::{Desktop, WindowId, WindowRect};
use crate::drivers::{keyboard::{self, KeyEvent}, rtc};
use crate::fs::{fat32, installer};
use crate::gui::{gfx, qoi};
use crate::serial::StackStr;
use crate::shell::Shell;
use crate::subsystems::windows::WinMessageBox;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScreenMode {
    Desktop,
    LockScreen,
    Oobe,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SnapZone {
    Left,
    Right,
    Top,
}

#[derive(Clone)]
pub struct InstalledApp {
    pub name: String,
    pub exe_name: String,
}

impl Desktop {
    // ---- AERO SNAP (ARRASTAR PARA ESQUERDA, DIREITA OU TOPO) ----

    pub fn update_drag_snap(&mut self, mx: usize, my: usize) {
        let work_w = self.width.saturating_sub(self.sidebar_w);
        let new_zone = if my <= 6 {
            Some(SnapZone::Top)
        } else if mx <= 8 {
            Some(SnapZone::Left)
        } else if mx >= work_w.saturating_sub(8) {
            Some(SnapZone::Right)
        } else {
            None
        };
        if new_zone != self.snap_preview {
            self.snap_preview = new_zone;
        }
    }

    pub fn finish_drag_snap(&mut self, id: WindowId, sh: &Shell) {
        let Some(zone) = self.snap_preview.take() else { return; };
        let idx = id.index();
        if !self.maximized[idx] {
            self.saved_rects[idx] = self.rects[idx];
        }
        let work_w = self.width.saturating_sub(self.sidebar_w);
        match zone {
            SnapZone::Top => {
                self.rects[idx] = WindowRect {
                    x: 0,
                    y: 0,
                    w: self.width,
                    h: self.bar_y,
                };
                self.maximized[idx] = true;
            }
            SnapZone::Left => {
                self.maximized[idx] = false;
                self.rects[idx] = WindowRect {
                    x: 4,
                    y: 4,
                    w: (work_w / 2).saturating_sub(6),
                    h: self.bar_y.saturating_sub(8),
                };
            }
            SnapZone::Right => {
                self.maximized[idx] = false;
                let half = work_w / 2;
                self.rects[idx] = WindowRect {
                    x: half + 2,
                    y: 4,
                    w: work_w.saturating_sub(half + 6),
                    h: self.bar_y.saturating_sub(8),
                };
            }
        }
        self.redraw_all(sh);
    }

    pub(super) fn draw_snap_preview(&mut self) {
        let Some(zone) = self.snap_preview else { return; };
        let work_w = self.width.saturating_sub(self.sidebar_w);
        let (x, y, w, h) = match zone {
            SnapZone::Top => (4, 4, work_w.saturating_sub(8), self.bar_y.saturating_sub(8)),
            SnapZone::Left => (4, 4, (work_w / 2).saturating_sub(6), self.bar_y.saturating_sub(8)),
            SnapZone::Right => {
                let half = work_w / 2;
                (half + 2, 4, work_w.saturating_sub(half + 6), self.bar_y.saturating_sub(8))
            }
        };
        self.fill_rect_alpha(x, y, w, h, (164, 218, 255), 68);
        self.fill_rect_alpha(x, y, w, 2, (240, 250, 255), 210);
        self.fill_rect_alpha(x, y + h.saturating_sub(2), w, 2, (240, 250, 255), 210);
        self.fill_rect_alpha(x, y, 2, h, (240, 250, 255), 210);
        self.fill_rect_alpha(x + w.saturating_sub(2), y, 2, h, (240, 250, 255), 210);
    }

    // ---- TELA DE LOGIN E BLOQUEIO (WIN+L) ----

    pub(super) fn menu_apps(&self) -> Vec<InstalledApp> {
        let mut apps = self.installed_apps.clone();
        if let Ok(mask) = crate::packages::installed() {
            for (i, (id, file, _)) in crate::packages::CATALOG.iter().enumerate() {
                if mask & (1 << i) != 0
                    && !apps.iter().any(|a| a.exe_name.eq_ignore_ascii_case(file))
                {
                    apps.push(InstalledApp {
                        name: String::from(*id),
                        exe_name: String::from(*file),
                    });
                }
            }
        }
        apps
    }
    pub fn lock_session(&mut self, sh: &Shell) {
        self.save_theme_to_disk();
        self.cancel_picker();
        self.flush_draft();
        self.draft_checked = false;
        self.snipping = false;
        crate::gui::clipboard::clear();
        self.menu_open = false;
        self.all_programs_open = false;
        self.context_menu = None;
        self.alt_tab = None;
        self.flip3d = None;
        self.login_input.clear();
        self.login_error = false;
        self.screen_mode = ScreenMode::LockScreen;
        self.redraw_all(sh);
    }

    pub(super) fn draw_lock_screen(&mut self) {
        self.restore_wallpaper_rect(0, 0, self.width, self.height);
        self.fill_rect_alpha(0, 0, self.width, self.height, (6, 12, 22), 145);

        let dt = rtc::read_datetime();
        let mut clock_s = StackStr::<16>::new();
        let _ = write!(clock_s, "{:02}:{:02}", dt.hour, dt.minute);
        let cw = self.font.measure_width_ex(clock_s.as_str(), 44, true);
        self.draw_text_shadow_bold((self.width.saturating_sub(cw)) / 2, 46, clock_s.as_str(), 44, (248, 252, 255), 220);

        let mut date_s = StackStr::<32>::new();
        let _ = write!(date_s, "{}, {:02} de {} de {}", rtc::weekday_pt(dt.year, dt.month, dt.day), dt.day, rtc::month_short(dt.month), dt.year);
        let dw = self.font.measure_width(date_s.as_str(), 14);
        self.draw_text_shadow((self.width.saturating_sub(dw)) / 2, 102, date_s.as_str(), 14, (214, 232, 248), 320);

        let (cw_box, ch_box) = (380usize, 290usize);
        let cx = (self.width.saturating_sub(cw_box)) / 2;
        let cy = (self.height.saturating_sub(ch_box)) / 2 + 24;
        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, cx as i32, cy as i32, cw_box as i32, ch_box as i32, self.height, true);
        self.blur_rect(cx, cy, cw_box, ch_box, 7);
        self.fill_rect_alpha(cx, cy, cw_box, ch_box, (18, 30, 46), 178);
        self.fill_rect_alpha(cx, cy, cw_box, 1, (224, 244, 255), 175);
        self.fill_rect_alpha(cx, cy + ch_box - 1, cw_box, 1, (14, 24, 36), 220);

        // Quadro do avatar com logo original roxo/rosa do Yasmin OS
        let av_x = cx + (cw_box - 82) / 2;
        let av_y = cy + 26;
        self.fill_vgrad(av_x, av_y, 82, 82, (236, 246, 255), (124, 152, 182));
        self.fill_rect(av_x + 3, av_y + 3, 76, 76, (22, 28, 42));
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_big, (av_x + 7) as i32, (av_y + 7) as i32);

        let uname = self.user_name.clone();
        let uw = self.font.measure_width_ex(&uname, 18, true);
        self.draw_text_shadow_bold(cx + (cw_box.saturating_sub(uw)) / 2, av_y + 92, &uname, 18, (255, 255, 255), cw_box - 24);

        let sub = if self.user_pass.is_empty() {
            "Sessão bloqueada (sem senha)"
        } else {
            "Digite sua senha para desbloquear"
        };
        let sw = self.font.measure_width(sub, 12);
        self.draw_text_aa(cx + (cw_box.saturating_sub(sw)) / 2, av_y + 118, sub, 12, (194, 222, 244), cw_box - 24);

        // Campo de senha + Botao Entrar (ou botao direto se sem senha!)
        let inp_x = cx + 46;
        let inp_y = av_y + 146;
        let inp_w = 216usize;
        if self.user_pass.is_empty() {
            let bx = cx + (cw_box - 180) / 2;
            self.fill_rect(bx, inp_y, 180, 32, (28, 92, 156));
            self.fill_vgrad(bx + 1, inp_y + 1, 178, 30, (88, 168, 236), (34, 108, 184));
            self.draw_text_shadow_bold(bx + 36, inp_y + 8, "Desbloquear", 13, (255, 255, 255), 150);
        } else {
            self.fill_rect(inp_x, inp_y, inp_w, 28, (96, 134, 170));
            self.fill_rect(inp_x + 1, inp_y + 1, inp_w - 2, 26, (255, 255, 255));
            let mut dots = String::new();
            for _ in 0..self.login_input.chars().count().min(20) {
                dots.push('*');
            }
            if dots.is_empty() {
                self.draw_text_aa(inp_x + 10, inp_y + 7, "Senha...", 12, (132, 150, 168), inp_w - 16);
            } else {
                self.draw_text_bold(inp_x + 10, inp_y + 7, &dots, 14, (24, 38, 56), inp_w - 16);
            }

            let btn_x = inp_x + inp_w + 8;
            self.fill_rect(btn_x, inp_y, 70, 28, (28, 92, 156));
            self.fill_vgrad(btn_x + 1, inp_y + 1, 68, 26, (88, 168, 236), (34, 108, 184));
            self.draw_text_shadow_bold(btn_x + 15, inp_y + 7, "Entrar", 12, (255, 255, 255), 60);
        }

        if self.login_error {
            let err = "Senha incorreta. Clique em 'Redefinir Senha' se esqueceu.";
            let ew = self.font.measure_width(err, 11);
            self.draw_text_bold(cx + (cw_box.saturating_sub(ew)) / 2, inp_y + 38, err, 11, (255, 148, 142), cw_box - 16);
        }

        // Botao inferior esquerdo: Trocar Usuario (Pedro Admin / Convidado)
        let sw_x = 20usize;
        let sw_y = self.height.saturating_sub(42);
        self.fill_rect_alpha(sw_x, sw_y, 206, 28, (20, 32, 48), 195);
        let sw_lbl = if self.user_name.eq_ignore_ascii_case("Convidado") {
            "Trocar para Pedro (Admin)"
        } else {
            "Trocar para Convidado"
        };
        self.draw_text_shadow(sw_x + 14, sw_y + 7, sw_lbl, 12, (226, 242, 255), 186);

        // Botao inferior direito: Redefinir Senha / OOBE
        let ob_x = self.width.saturating_sub(204);
        let ob_y = self.height.saturating_sub(42);
        self.fill_rect_alpha(ob_x, ob_y, 184, 28, (20, 32, 48), 195);
        self.draw_text_shadow(ob_x + 16, ob_y + 7, "Redefinir Senha / OOBE", 12, (226, 242, 255), 165);
    }

    pub fn handle_lock_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        if self.screen_mode != ScreenMode::LockScreen { return false; }
        match ev {
            KeyEvent::Char(c) if !c.is_control() => {
                if self.login_input.len() < 24 {
                    self.login_input.push(c);
                    self.login_error = false;
                    self.redraw_all(sh);
                }
            }
            KeyEvent::Backspace => {
                self.login_input.pop();
                self.login_error = false;
                self.redraw_all(sh);
            }
            KeyEvent::Enter => {
                self.try_unlock(sh);
            }
            _ => {}
        }
        true
    }

    fn try_unlock(&mut self, sh: &Shell) {
        if self.user_pass.is_empty() || self.user_name.eq_ignore_ascii_case("Convidado") || self.login_input == self.user_pass {
            self.login_input.clear();
            self.login_error = false;
            if fat32::is_mounted() {
                let root = fat32::root_cluster();
                let udir = match fat32::find_entry(root, "USERS") {
                    Some(d) if d.is_dir => d.first_cluster,
                    _ => {
                        let _ = fat32::create_dir(root, "USERS");
                        fat32::find_entry(root, "USERS").map(|d| d.first_cluster).unwrap_or(root)
                    }
                };
                let up_name: String = self.user_name.chars().take(8).collect::<String>().to_ascii_uppercase();
                if !up_name.is_empty() && fat32::find_entry(udir, &up_name).is_none() {
                    let _ = fat32::create_dir(udir, &up_name);
                }
            }
            self.load_saved_theme_from_disk();self.load_shortcuts();
            self.screen_mode = ScreenMode::Desktop;
            self.redraw_all(sh);
        } else {
            self.login_input.clear();
            self.login_error = true;
            self.redraw_all(sh);
        }
    }

    pub(super) fn handle_lock_click(&mut self, mx: usize, my: usize, sh: &Shell) {
        let (cw_box, ch_box) = (380usize, 290usize);
        let cx = (self.width.saturating_sub(cw_box)) / 2;
        let cy = (self.height.saturating_sub(ch_box)) / 2 + 24;
        let inp_y = cy + 26 + 146;
        if self.user_pass.is_empty() {
            let bx = cx + (cw_box - 180) / 2;
            if mx >= bx && mx < bx + 180 && my >= inp_y && my < inp_y + 32 {
                self.try_unlock(sh);
                return;
            }
        } else {
            let btn_x = cx + 46 + 216 + 8;
            if mx >= btn_x && mx < btn_x + 70 && my >= inp_y && my < inp_y + 28 {
                self.try_unlock(sh);
                return;
            }
        }
        let sw_x = 20usize;
        let sw_y = self.height.saturating_sub(42);
        if mx >= sw_x && mx < sw_x + 206 && my >= sw_y && my < sw_y + 28 {
            if self.user_name.eq_ignore_ascii_case("Convidado") {
                self.user_name = String::from("Pedro");
            } else {
                self.user_name = String::from("Convidado");
            }
            self.login_input.clear();
            self.login_error = false;
            self.redraw_all(sh);
            return;
        }
        let ob_x = self.width.saturating_sub(204);
        let ob_y = self.height.saturating_sub(42);
        if mx >= ob_x && mx < ob_x + 184 && my >= ob_y && my < ob_y + 28 {
            self.oobe_step = 1;
            self.screen_mode = ScreenMode::Oobe;
            self.redraw_all(sh);
        }
    }

    // ---- OOBE DE INSTALACAO (ESTILO WINDOWS 11 + UBUNTU) ----

    pub(super) fn load_oobe_and_apps_from_disk(&mut self) {
        if !fat32::is_mounted() {
            // Boot Live ISO em PC real sem disco FAT32 montado: abre o OOBE sempre!
            self.boot_count = 1;
            self.screen_mode = ScreenMode::Oobe;
            return;
        }
        let root = fat32::root_cluster();
        let Some(ydir) = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir) else {
            self.boot_count = 1;
            self.screen_mode = ScreenMode::Oobe;
            return;
        };

        let oobe_entry = fat32::find_entry(ydir.first_cluster, "OOBE.CFG")
            .or_else(|| fat32::find_entry(ydir.first_cluster, "OOBE.INI"));
        if let Some(oobe) = oobe_entry {
            if let Ok(bytes) = fat32::read_file(&oobe, 1024) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    let mut boot_count = 0usize;
                    for line in txt.lines() {
                        let l = line.trim();
                        if let Some(v) = l.strip_prefix("USER=") {
                            if !v.is_empty() { self.user_name = String::from(v); }
                        } else if let Some(v) = l.strip_prefix("PASS=") {
                            self.user_pass = String::from(v);
                        } else if let Some(v) = l.strip_prefix("ABNT2=") {
                            let abnt = v != "0";
                            self.oobe_abnt2 = abnt;
                            keyboard::set_abnt2(abnt);
                        } else if let Some(v) = l.strip_prefix("BOOTS=") {
                            if let Ok(n) = v.parse::<usize>() { boot_count = n; }
                        }
                    }
                    self.boot_count = boot_count.saturating_add(1);
                    self.save_oobe_config();
                    // Apos 5 inicializacoes, a Central de Boas-Vindas some automaticamente!
                    if self.boot_count > 5 {
                        self.z_order.retain(|&w| w != WindowId::SysMonitor);
                    }
                    if !self.user_pass.is_empty() {
                        self.screen_mode = ScreenMode::LockScreen;
                    } else {
                        self.screen_mode = ScreenMode::Desktop;
                    }
                }
            }
        } else {
            // Primeira inicializacao do sistema: abre o OOBE automaticamente!
            self.boot_count = 1;
            self.screen_mode = ScreenMode::Oobe;
        }

        self.load_shortcuts();
    }
    pub(super) fn profile_dir(&self)->Result<u32,&'static str>{
        let user:String=self.user_name.chars().take(8).collect();
        fat32::directory(&format!("C:/USERS/{}",user))
    }
    fn load_shortcuts(&mut self){
        self.installed_apps.clear();
        let entry=self.profile_dir().ok().and_then(|d|fat32::find_entry(d,"APPS.INI")).or_else(||{
            if self.user_name.eq_ignore_ascii_case("Convidado"){None}else{fat32::directory("C:/YASMIN").ok().and_then(|d|fat32::find_entry(d,"APPS.INI"))}
        });
        if let Some(apps) = entry {
            if let Ok(bytes) = fat32::read_file(&apps, 4096) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    self.installed_apps.clear();
                    for line in txt.lines() {
                        let l = line.trim();
                        if let Some((disp, exe)) = l.split_once('=') {
                            if !disp.is_empty() && !exe.is_empty() {
                                self.installed_apps.push(InstalledApp {
                                    name: String::from(disp.trim()),
                                    exe_name: String::from(exe.trim()),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    fn save_oobe_config(&self) {
        if !fat32::is_mounted() { return; }
        let root = fat32::root_cluster();
        let dir = match fat32::find_entry(root, "YASMIN") {
            Some(d) if d.is_dir => d.first_cluster,
            _ => {
                let _ = fat32::create_dir(root, "YASMIN");
                fat32::find_entry(root, "YASMIN").map(|d| d.first_cluster).unwrap_or(root)
            }
        };
        let content = format!(
            "USER={}\nPASS={}\nABNT2={}\nBOOTS={}\n",
            self.user_name,
            self.user_pass,
            if self.oobe_abnt2 { 1 } else { 0 },
            self.boot_count.max(1)
        );
        let _ = fat32::save_file_exact(dir, "OOBE.CFG", content.as_bytes());
        if let Some(udir) = fat32::find_entry(root, "USERS").filter(|e| e.is_dir) {
            let uname: String = self.user_name.chars().take(8).collect();
            let _ = fat32::create_dir(udir.first_cluster, &uname.to_uppercase());
        }
    }

    pub(super) fn draw_oobe_screen(&mut self) {
        self.restore_wallpaper_rect(0, 0, self.width, self.height);
        self.fill_rect_alpha(0, 0, self.width, self.height, (10, 16, 28), 155);

        let (ow, oh) = (740usize.min(self.width.saturating_sub(40)), 470usize.min(self.height.saturating_sub(40)));
        let ox = (self.width.saturating_sub(ow)) / 2;
        let oy = (self.height.saturating_sub(oh)) / 2;

        gfx::draw_soft_shadow(self.back_buf, self.width, self.height, ox as i32, oy as i32, ow as i32, oh as i32, self.height, true);
        self.fill_rect(ox, oy, ow, oh, (68, 96, 128));
        self.fill_rect(ox + 1, oy + 1, ow - 2, oh - 2, (248, 251, 255));

        // Coluna esquerda moderna estilo Ubuntu / Windows 11
        let side_w = 226usize;
        self.fill_vgrad(ox + 1, oy + 1, side_w, oh - 2, (48, 24, 92), (24, 62, 118));
        qoi::blit_rgba(self.back_buf, self.width, self.height, &self.theme.logo_big, (ox + 78) as i32, (oy + 32) as i32);
        self.draw_text_shadow_bold(ox + 56, oy + 110, "Yasmin OS", 18, (255, 255, 255), 140);
        self.draw_text_aa(ox + 44, oy + 134, "Configuração Inicial", 12, (212, 224, 248), 160);

        let steps = [
            "1. Idioma e Teclado",
            "2. Conta e Senha",
            "3. Tema e Wallpaper",
            "4. Disco UEFI e Fim",
        ];
        for (i, st) in steps.iter().enumerate() {
            let sy = oy + 184 + i * 38;
            if i == self.oobe_step {
                self.fill_rect_alpha(ox + 14, sy, side_w - 28, 30, (255, 255, 255), 48);
                self.draw_text_shadow_bold(ox + 24, sy + 7, st, 12, (255, 255, 255), side_w - 40);
            } else if i < self.oobe_step {
                self.draw_text_aa(ox + 24, sy + 7, st, 12, (152, 242, 188), side_w - 40);
            } else {
                self.draw_text_aa(ox + 24, sy + 7, st, 12, (172, 192, 222), side_w - 40);
            }
        }

        // Conteudo principal a direita
        let cx = ox + side_w + 30;
        let cw = ow.saturating_sub(side_w + 56);
        let cy = oy + 32;

        match self.oobe_step {
            0 => {
                self.draw_text_bold(cx, cy, "Bem-vindo ao Yasmin OS!", 20, (22, 48, 82), cw);
                self.draw_text_aa(cx, cy + 32, "Escolha o layout de idioma e teclado do seu computador:", 13, (78, 98, 120), cw);

                let opts = [
                    ("Português (Brasil - ABNT2)", "Inclui Ç, acentos e dead keys", true),
                    ("English (United States - QWERTY)", "Layout padrão internacional US", false),
                ];
                for (i, (t, sub, is_abnt)) in opts.iter().enumerate() {
                    let by = cy + 78 + i * 74;
                    let sel = self.oobe_abnt2 == *is_abnt;
                    self.fill_rect(cx, by, cw, 58, if sel { (32, 124, 212) } else { (198, 214, 228) });
                    self.fill_rect(cx + 2, by + 2, cw - 4, 54, if sel { (234, 246, 255) } else { (255, 255, 255) });
                    self.draw_text_bold(cx + 16, by + 10, t, 13, (18, 56, 98), cw - 30);
                    self.draw_text_aa(cx + 16, by + 30, sub, 11, (84, 106, 128), cw - 30);
                }
            }
            1 => {
                self.draw_text_bold(cx, cy, "Crie sua conta local", 20, (22, 48, 82), cw);
                self.draw_text_aa(cx, cy + 32, "Clique em um campo e digite. A senha ativa a Tela de Bloqueio (Win+L):", 12, (78, 98, 120), cw);

                self.draw_text_bold(cx, cy + 72, "Nome de usuário:", 12, (32, 62, 92), 200);
                self.fill_rect(cx, cy + 92, cw, 32, if self.oobe_focus_pass { (186, 204, 222) } else { (32, 124, 212) });
                self.fill_rect(cx + 2, cy + 94, cw - 4, 28, (255, 255, 255));
                let uname = self.user_name.clone();
                self.draw_text_bold(cx + 10, cy + 101, &uname, 13, (20, 42, 68), cw - 20);

                self.draw_text_bold(cx, cy + 144, "Senha (opcional):", 12, (32, 62, 92), 200);
                self.fill_rect(cx, cy + 164, cw, 32, if self.oobe_focus_pass { (32, 124, 212) } else { (186, 204, 222) });
                self.fill_rect(cx + 2, cy + 166, cw - 4, 28, (255, 255, 255));
                let mut mask = String::new();
                for _ in 0..self.user_pass.chars().count() { mask.push('*'); }
                if mask.is_empty() {
                    self.draw_text_aa(cx + 10, cy + 173, "Deixe vazio para entrar direto ou digite uma senha", 12, (140, 156, 174), cw - 20);
                } else {
                    self.draw_text_bold(cx + 10, cy + 173, &mask, 14, (20, 42, 68), cw - 20);
                }
            }
            2 => {
                self.draw_text_bold(cx, cy, "Personalize seu desktop", 20, (22, 48, 82), cw);
                self.draw_text_aa(cx, cy + 32, "Escolha o plano de fundo inicial do Yasmin OS:", 13, (78, 98, 120), cw);
                let themes = [
                    ("Yasmin OS (Padrão)", (46, 22, 74), (218, 96, 172)),
                    ("Yasmin Roxo/Rosa", (68, 22, 124), (226, 98, 184)),
                    ("Oceano Profundo", (8, 46, 98), (28, 152, 212)),
                    ("Grafite Escuro", (28, 34, 43), (28, 34, 43)),
                ];
                let tw = (cw.saturating_sub(14)) / 2;
                for (i, (lbl, c1, c2)) in themes.iter().enumerate() {
                    let px = cx + (i % 2) * (tw + 14);
                    let py = cy + 72 + (i / 2) * 116;
                    let sel = self.active_wallpaper == i;
                    self.fill_rect(px, py, tw, 102, if sel { (32, 124, 212) } else { (194, 212, 228) });
                    self.fill_rect(px + 2, py + 2, tw - 4, 98, (255, 255, 255));
                    self.fill_vgrad(px + 6, py + 6, tw - 12, 66, *c1, *c2);
                    self.draw_text_bold(px + 10, py + 78, lbl, 11, (20, 48, 78), tw - 20);
                }
            }
            _ => {
                self.draw_text_bold(cx, cy, "Pronto para usar!", 20, (22, 48, 82), cw);
                self.draw_text_aa(cx, cy + 32, "Se desejar, instale o Boot UEFI + Limine direto no SSD/HD agora:", 12, (78, 98, 120), cw);

                let ib_y = cy + 76;
                self.fill_rect(cx, ib_y, 290, 36, (34, 134, 86));
                self.fill_vgrad(cx + 1, ib_y + 1, 288, 34, (74, 184, 122), (34, 134, 86));
                self.draw_text_shadow_bold(cx + 22, ib_y + 10, "Instalar Boot UEFI no Disco (HD/SSD)", 12, (255, 255, 255), 260);

                if !self.oobe_status.is_empty() {
                    let st = self.oobe_status.clone();
                    self.draw_text_bold(cx, ib_y + 50, &st, 12, (26, 122, 68), cw);
                }

                let summary = format!("Usuário: {}  |  Teclado: {}", self.user_name, if self.oobe_abnt2 { "ABNT2" } else { "US" });
                self.draw_text_aa(cx, cy + 168, &summary, 12, (48, 74, 102), cw);
                self.draw_text_aa(cx, cy + 190, "Clique em 'Concluir' para abrir o Desktop Aero do Yasmin OS.", 12, (78, 98, 120), cw);
            }
        }

        // Botoes Voltar / Avancar-Concluir
        let by = oy + oh - 52;
        if self.oobe_step > 0 {
            self.fill_rect(cx, by, 104, 32, (186, 204, 222));
            self.fill_rect(cx + 1, by + 1, 102, 30, (252, 254, 255));
            self.draw_text_bold(cx + 28, by + 9, "Voltar", 12, (32, 62, 92), 80);
        }
        let nx = ox + ow - 148;
        self.fill_rect(nx, by, 122, 32, (24, 96, 174));
        self.fill_vgrad(nx + 1, by + 1, 120, 30, (66, 152, 232), (24, 96, 174));
        let nlbl = if self.oobe_step >= 3 { "Concluir" } else { "Avançar" };
        self.draw_text_shadow_bold(nx + 32, by + 9, nlbl, 12, (255, 255, 255), 100);
    }

    pub fn handle_oobe_key(&mut self, ev: KeyEvent, sh: &Shell) -> bool {
        if self.screen_mode != ScreenMode::Oobe { return false; }
        if self.oobe_step == 1 {
            match ev {
                KeyEvent::Char(c) if !c.is_control() => {
                    let target = if self.oobe_focus_pass { &mut self.user_pass } else { &mut self.user_name };
                    if target.len() < 20 {
                        target.push(c);
                        self.redraw_all(sh);
                    }
                }
                KeyEvent::Backspace => {
                    let target = if self.oobe_focus_pass { &mut self.user_pass } else { &mut self.user_name };
                    target.pop();
                    self.redraw_all(sh);
                }
                KeyEvent::Tab => {
                    self.oobe_focus_pass = !self.oobe_focus_pass;
                    self.redraw_all(sh);
                }
                KeyEvent::Enter => {
                    self.oobe_step = 2;
                    self.redraw_all(sh);
                }
                _ => {}
            }
        }
        true
    }

    pub(super) fn handle_oobe_click(&mut self, mx: usize, my: usize, sh: &Shell) {
        let (ow, oh) = (740usize.min(self.width.saturating_sub(40)), 470usize.min(self.height.saturating_sub(40)));
        let ox = (self.width.saturating_sub(ow)) / 2;
        let oy = (self.height.saturating_sub(oh)) / 2;
        let side_w = 226usize;
        let cx = ox + side_w + 30;
        let cw = ow.saturating_sub(side_w + 56);
        let cy = oy + 32;
        let by = oy + oh - 52;

        if self.oobe_step > 0 && mx >= cx && mx < cx + 104 && my >= by && my < by + 32 {
            self.oobe_step -= 1;
            self.redraw_all(sh);
            return;
        }
        let nx = ox + ow - 148;
        if mx >= nx && mx < nx + 122 && my >= by && my < by + 32 {
            if self.oobe_step < 3 {
                self.oobe_step += 1;
                self.redraw_all(sh);
            } else {
                if self.user_name.trim().is_empty() {
                    self.user_name = String::from("Pedro");
                }
                self.save_oobe_config();
                self.save_theme_config(self.active_wallpaper, None, self.glass_tint);
                self.screen_mode = ScreenMode::Desktop;
                self.redraw_all(sh);
            }
            return;
        }

        match self.oobe_step {
            0 => {
                for (i, is_abnt) in [true, false].iter().enumerate() {
                    let oy_item = cy + 78 + i * 74;
                    if mx >= cx && mx < cx + cw && my >= oy_item && my < oy_item + 58 {
                        self.oobe_abnt2 = *is_abnt;
                        keyboard::set_abnt2(*is_abnt);
                        self.redraw_all(sh);
                        return;
                    }
                }
            }
            1 => {
                if mx >= cx && mx < cx + cw && my >= cy + 92 && my < cy + 124 {
                    self.oobe_focus_pass = false;
                    self.redraw_all(sh);
                } else if mx >= cx && mx < cx + cw && my >= cy + 164 && my < cy + 196 {
                    self.oobe_focus_pass = true;
                    self.redraw_all(sh);
                }
            }
            2 => {
                let tw = (cw.saturating_sub(14)) / 2;
                let map_idx = [0usize, 1, 2, 7];
                for (i, &preset) in map_idx.iter().enumerate() {
                    let px = cx + (i % 2) * (tw + 14);
                    let py = cy + 72 + (i / 2) * 116;
                    if mx >= px && mx < px + tw && my >= py && my < py + 102 {
                        self.apply_wallpaper_preset_buf(preset);
                        self.redraw_all(sh);
                        return;
                    }
                }
            }
            _ => {
                let ib_y = cy + 76;
                if mx >= cx && mx < cx + 290 && my >= ib_y && my < ib_y + 36 {
                    match installer::install_system_layout() {
                        Ok(_) => self.oobe_status = String::from("Boot UEFI + Sistema gravados com sucesso no disco!"),
                        Err(e) => self.oobe_status = format!("Aviso: {}", e),
                    }
                    self.redraw_all(sh);
                }
            }
        }
    }

    // ---- INSTALADOR DE PROGRAMAS WINDOWS (.EXE) NO SISTEMA ----

    pub(super) fn install_windows_exe(&mut self, name: &str, bytes: &[u8], sh: &Shell) {
        if !fat32::is_mounted() { return; }
        let root = fat32::root_cluster();
        let wdir = match fat32::find_entry(root, "WINDOWS") {
            Some(d) if d.is_dir => d.first_cluster,
            _ => {
                let _ = fat32::create_dir(root, "WINDOWS");
                fat32::find_entry(root, "WINDOWS").map(|d| d.first_cluster).unwrap_or(root)
            }
        };
        let upper = name.to_uppercase();
        let saved_name = fat32::save_file_exact(wdir, &upper, bytes).unwrap_or_else(|_| upper.clone());
        let display = saved_name.strip_suffix(".EXE").unwrap_or(&saved_name).to_string();

        if !self.installed_apps.iter().any(|a| a.exe_name.eq_ignore_ascii_case(&saved_name)) {
            self.installed_apps.push(InstalledApp {
                name: display.clone(),
                exe_name: saved_name.clone(),
            });
        }

        let Ok(ydir)=self.profile_dir() else {self.show_toast("Atalhos","Perfil indisponivel");return;};
        let mut ini = String::new();
        for app in &self.installed_apps {
            let _ = writeln!(ini, "{}={}", app.name, app.exe_name);
        }
        let _ = fat32::save_file_exact(ydir, "APPS.INI", ini.as_bytes());

        self.dialog = Some(WinMessageBox {
            title: String::from("Instalador de Programas - Yasmin OS"),
            text: format!(
                "O programa '{}' ({}) foi instalado em C:\\WINDOWS\\!\nAgora você pode executá-lo pelo Menu Iniciar -> Todos os Programas.",
                display, saved_name
            ),
            flags: 0,
        });
        self.redraw_all(sh);
    }
}
