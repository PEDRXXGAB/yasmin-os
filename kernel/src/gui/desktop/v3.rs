//! Yasmin OS v3.0 GUI Apps Nativos:
//! 1. Gerenciador de Tarefas Estilo Windows Vista (Ctrl+Shift+Esc)
//! 2. Yasmin Media Player v2 (Estilo WMP 11 Vista com Equalizador Animado)

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use super::{Desktop, WindowId};
use crate::arch::{cpu_meter, idt, smp};
use crate::drivers::audio;
use crate::fs::fat32;
use crate::memory::pmm;
use crate::sched::{self, ProcKind};
use crate::serial::StackStr;
use crate::shell::Shell;

impl Desktop {
    pub fn sample_process_cpu(&mut self, sh: &Shell) {
        let now = idt::ticks();
        let elapsed = now.saturating_sub(self.cpu_sample_tick).max(1);
        let next = sched::list_processes()
            .iter()
            .map(|p| {
                let prev = self
                    .cpu_sample
                    .iter()
                    .find(|s| s.0 == p.pid)
                    .map_or(0, |s| s.1);
                (
                    p.pid,
                    p.cpu_ticks,
                    (100 * p.cpu_ticks.saturating_sub(prev) / elapsed).min(100),
                )
            })
            .collect();
        self.cpu_sample = next;
        self.cpu_sample_tick = now;
        if self.top_visible_window() == Some(WindowId::TaskManager) {
            self.redraw_all(sh);
        }
    }
    fn cpu_pct(&self, pid: u64) -> u64 {
        self.cpu_sample
            .iter()
            .find(|s| s.0 == pid)
            .map_or(0, |s| s.2)
    }
    fn task_rows(&self) -> alloc::vec::Vec<sched::ProcSnapshot> {
        let mut rows = sched::list_processes();
        if self.cpu_sort {
            rows.sort_by_key(|p| core::cmp::Reverse(self.cpu_pct(p.pid)));
        }
        rows
    }

    // ---- #1 GERENCIADOR DE TAREFAS ESTILO WINDOWS VISTA ----

    pub(super) fn draw_taskmgr_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.draw_vista_command_bar(bx, by, bw, "Gerenciador de Tarefas   •   Processos Ring 3 & Desempenho SMP");
        let tab_y = by + 28;
        let tabs = ["Processos", "Desempenho (CPU & RAM)"];
        for (i, t) in tabs.iter().enumerate() {
            let tx = bx + 12 + i * 168;
            let active = self.taskmgr_tab == i;
            self.fill_rect(tx, tab_y + 4, 160, 24, if active { (88, 134, 178) } else { (186, 204, 220) });
            self.fill_vgrad(
                tx + 1,
                tab_y + 5,
                158,
                22,
                if active { (255, 255, 255) } else { (236, 244, 252) },
                if active { (238, 247, 255) } else { (216, 228, 240) },
            );
            self.draw_text_bold(tx + 12, tab_y + 9, t, 11, (20, 56, 94), 146);
        }
        self.fill_rect(bx + 1, tab_y + 28, bw.saturating_sub(2), 1, (164, 188, 212));

        let cy = tab_y + 36;
        if self.taskmgr_tab == 0 {
            // Cabecalho da tabela
            self.fill_vgrad(bx + 10, cy, bw.saturating_sub(20), 22, (242, 248, 254), (218, 232, 246));
            self.draw_text_bold(bx + 18, cy + 4, "PID", 11, (26, 58, 92), 46);
            self.draw_text_bold(bx + 68, cy + 4, "Processo", 11, (26, 58, 92), 160);
            self.draw_text_bold(bx + 180, cy + 4,"CPU %",11,(26,58,92),52);
            self.draw_text_bold(bx + 236, cy + 4, "Subsistema", 11, (26, 58, 92), 100);
            self.draw_text_bold(bx + 344, cy + 4, "RAM", 11, (26, 58, 92), 70);
            self.draw_text_bold(bx + 422, cy + 4, "Ação", 11, (26, 58, 92), 90);

            self.task_display.clear();
            let procs = self.task_rows();
            for (idx, p) in procs.iter().take(8).enumerate() {
                let ry = cy + 24 + idx * 24;
                if ry + 24 >= by + bh.saturating_sub(30) { break; }
                self.task_display.push((p.pid,p.name.clone()));
                let bg = if idx % 2 == 0 { (255, 255, 255) } else { (244, 249, 254) };
                self.fill_rect(bx + 10, ry, bw.saturating_sub(20), 23, bg);

                let mut pid_s = StackStr::<12>::new();
                let _ = write!(pid_s, "{}", p.pid);
                self.draw_text_aa(bx + 18, ry + 5, pid_s.as_str(), 11, (30, 52, 74), 44);
                self.draw_text_bold(bx + 68, ry + 5, &p.name, 11, (20, 44, 72), 108);
                self.draw_text_aa(bx+180,ry+5,&format!("{}%",self.cpu_pct(p.pid)),11,(36,72,108),52);

                let kind_s = match p.kind {
                    ProcKind::KernelDesktop => "Kernel Aero",
                    ProcKind::LinuxElf => "Linux ELF64",
                    ProcKind::WindowsPe => "Windows PE32+",
                };
                self.draw_text_aa(bx + 236, ry + 5, kind_s, 11, (48, 86, 124), 102);

                let mut ram_s = StackStr::<16>::new();
                let _ = write!(ram_s, "{} KB", (p.pages_mapped * 4).max(4));
                self.draw_text_aa(bx + 344, ry + 5, ram_s.as_str(), 11, (36, 72, 108), 72);

                if p.pid > 0 {
                    self.fill_vgrad(bx + 418, ry + 2, 92, 19, (226, 86, 76), (178, 42, 34));
                    self.draw_text_shadow_bold(bx + 428, ry + 5, "Finalizar", 10, (255, 255, 255), 76);
                } else {
                    self.draw_text_aa(bx + 422, ry + 5, "Sistema", 10, (112, 134, 154), 70);
                }
            }

            let fy = by + bh.saturating_sub(26);
            self.fill_vgrad(bx + 1, fy, bw.saturating_sub(2), 25, (238, 246, 254), (218, 234, 248));
            let mut st = StackStr::<80>::new();
            let _ = write!(st, "Processos: {}   •   CPU: {}%   •   Núcleos SMP: {}   •   Ctrl+Shift+Esc", procs.len(), cpu_meter::sample_percent(), smp::online_cpus());
            self.draw_text_aa(bx + 14, fy + 6, st.as_str(), 11, (28, 62, 96), bw - 28);
        } else {
            // Aba Desempenho: Grafico historico verde estilo Task Manager do Vista
            let cpu = cpu_meter::sample_percent() as usize;
            let (used_mb, total_mb) = pmm::current_stats()
                .map(|m| ((m.allocated_by_kernel_bytes / (1024 * 1024)).max(1), (m.total_usable_bytes / (1024 * 1024)).max(64)))
                .unwrap_or((16, 512));

            let gw = bw.saturating_sub(28);
            let gh = 112usize;
            self.fill_rect(bx + 14, cy + 4, gw, gh, (12, 24, 18));
            for gx in (0..gw).step_by(24) {
                self.fill_rect(bx + 14 + gx, cy + 4, 1, gh, (22, 58, 36));
            }
            for gy in (0..gh).step_by(22) {
                self.fill_rect(bx + 14, cy + 4 + gy, gw, 1, (22, 58, 36));
            }
            // Barras historicas da CPU
            let hist = self.cpu_history;
            let bars = hist.len();
            let bw_bar = (gw / bars.max(1)).max(3);
            for (i, &val) in hist.iter().enumerate() {
                let bh_px = ((val as usize).min(100) * (gh - 8)) / 100;
                let px = bx + 14 + i * bw_bar;
                if px + bw_bar <= bx + 14 + gw && bh_px > 0 {
                    self.fill_rect(px, cy + 4 + gh - bh_px, bw_bar.saturating_sub(1), bh_px, (52, 228, 108));
                }
            }
            let info1 = format!("Uso de CPU: {}%   |   Núcleos Online: {}   |   Uptime: {}s", cpu, smp::online_cpus(), idt::uptime_seconds());
            self.draw_text_bold(bx + 14, cy + gh + 16, &info1, 12, (22, 62, 102), bw - 28);

            let info2 = format!("Memória Física (RAM): {} MB em uso / {} MB total", used_mb, total_mb);
            self.draw_text_aa(bx + 14, cy + gh + 40, &info2, 12, (36, 76, 114), bw - 28);

            // Barra de RAM
            let rbw = bw.saturating_sub(28);
            self.fill_rect(bx + 14, cy + gh + 62, rbw, 18, (176, 198, 218));
            self.fill_rect(bx + 15, cy + gh + 63, rbw - 2, 16, (238, 245, 252));
            let rfill = ((used_mb as usize) * (rbw - 2) / (total_mb as usize).max(1)).clamp(8, rbw - 2);
            self.fill_vgrad(bx + 15, cy + gh + 63, rfill, 16, (82, 186, 250), (32, 118, 196));
        }
    }

    pub(super) fn handle_taskmgr_click(
        &mut self,
        mx: usize,
        my: usize,
        bx: usize,
        by: usize,
        sh: &Shell,
    ) {
        let tab_y = by + 28;
        if my >= tab_y + 4 && my < tab_y + 28 {
            if mx >= bx + 12 && mx < bx + 172 {
                self.taskmgr_tab = 0;
                self.redraw_all(sh);
                return;
            } else if mx >= bx + 180 && mx < bx + 340 {
                self.taskmgr_tab = 1;
                self.redraw_all(sh);
                return;
            }
        }
        if self.taskmgr_tab == 0 {
            let cy = tab_y + 36;
            if (cy..cy+22).contains(&my) && (bx+176..bx+234).contains(&mx) {self.cpu_sort=!self.cpu_sort;self.redraw_all(sh);return;}
            for (idx,(pid,name)) in self.task_display.iter().enumerate() {
                let ry=cy+24+idx*24;
                if *pid>0 && (ry..ry+23).contains(&my) && (bx+416..bx+512).contains(&mx) {
                    let message=if sched::kill_pid(*pid) {format!("Processo {} (PID {}) encerrado.",name,pid)} else {String::from("Processo ja encerrado")};
                    self.show_toast("Gerenciador de Tarefas",&message);
                    self.redraw_all(sh);
                    return;
                }
            }
        }
    }

    // ---- #6 YASMIN MEDIA PLAYER v2 (ESTILO WMP 11 VISTA) ----

    pub(super) fn draw_media_player_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        // Topo preto/azul brilhante estilo Windows Media Player 11 (Vista)
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 40, (24, 44, 72), (8, 18, 32));
        self.draw_text_shadow_bold(bx + 16, by + 11, "Yasmin Media Player 11", 15, (236, 248, 255), bw - 32);

        // Area visualizadora: Equalizador de Audio OU Player de Video/Animacao Aurora!
        let vx = bx + 12;
        let vy = by + 48;
        let vw = bw.saturating_sub(24);
        let vh = bh.saturating_sub(148).max(80);
        self.fill_rect(vx, vy, vw, vh, (10, 16, 28));
        let t = idt::ticks() as usize;
        if self.media_video_mode {
            // Modo Video / Animacao Visual (Ondas Aurora 30 FPS)
            for row in (0..vh).step_by(4) {
                let wave = ((t * 3 + row * 2) % 180) as i32;
                let intensity = if wave < 90 { wave } else { 180 - wave } as u8;
                let r = (30 + intensity).min(240);
                let g = (40 + (intensity / 2)).min(220);
                let b = (110 + intensity).min(255);
                self.fill_rect(vx, vy + row, vw, 4, (r, g, b));
            }
            let cx = vx + 30 + ((t * 4) % vw.saturating_sub(60).max(1));
            let cy = vy + vh / 2;
            self.fill_rect(cx.saturating_sub(14), cy.saturating_sub(14), 28, 28, (255, 236, 138));
            self.draw_text_shadow_bold(vx + 12, vy + vh - 24, "Modo Vídeo / Animação Aurora (MJPEG/GIF Engine)", 11, (255, 255, 255), vw - 24);
        } else {
            let n_bars = 16usize;
            let bar_w = (vw.saturating_sub(24)) / n_bars;
            for i in 0..n_bars {
                let h_pct = if self.media_playing {
                    20 + ((t * (3 + (i % 5)) + i * 29) % 75)
                } else {
                    12 + (i % 4) * 5
                };
                let bh_bar = (vh.saturating_sub(24) * h_pct) / 100;
                let px = vx + 12 + i * bar_w;
                let py = vy + vh - 12 - bh_bar;
                let top_c = if i % 3 == 0 { (92, 224, 255) } else if i % 3 == 1 { (216, 114, 255) } else { (94, 242, 164) };
                self.fill_vgrad(px, py, bar_w.saturating_sub(4), bh_bar, top_c, (24, 88, 164));
            }
        }

        let track_lbl = format!("Faixa: {}  |  Dispositivo: {}", self.media_track, audio::device_name());
        self.draw_text_aa(vx + 10, vy + 8, &track_lbl, 11, (198, 228, 252), vw - 20);

        // Barra inferior de controles estilo WMP 11
        let cy = by + bh.saturating_sub(88);
        self.fill_vgrad(bx + 1, cy, bw.saturating_sub(2), 87, (22, 34, 52), (10, 18, 30));

        let vol = audio::volume();
        let st = format!("Volume: {}%  |  Estado: {}", vol, if self.media_playing { "Reproduzindo (AC'97 DMA)" } else { "Pronto" });
        self.draw_text_aa(bx + 16, cy + 10, &st, 11, (194, 224, 248), bw - 32);

        let btns = ["Tocar WAV", "Vídeo/Anim", "Mudo", "Vol -", "Vol +"];
        let mut xcur = bx + 16;
        for (i, b) in btns.iter().enumerate() {
            let w_b = if i == 0 { 104 } else if i == 1 { 104 } else { 66 };
            let (c1, c2) = if i == 0 { ((76, 178, 248), (28, 106, 186)) } else { ((58, 86, 116), (32, 52, 74)) };
            self.fill_vgrad(xcur, cy + 38, w_b, 30, c1, c2);
            self.draw_text_shadow_bold(xcur + 10, cy + 46, b, 11, (255, 255, 255), w_b - 12);
            xcur += w_b + 8;
        }
    }

    pub(super) fn handle_media_player_click(&mut self, mx: usize, my: usize, bx: usize, by: usize, bh: usize, sh: &Shell) {
        let cy = by + bh.saturating_sub(88);
        if my < cy + 38 || my >= cy + 68 { return; }
        let widths = [104usize, 104, 66, 66, 66];
        let mut xcur = bx + 16;
        for (i, &w_b) in widths.iter().enumerate() {
            if mx >= xcur && mx < xcur + w_b {
                match i {
                    0 => {
                        let root = fat32::root_cluster();
                        if let Some(yd) = fat32::find_entry(root, "YASMIN").filter(|e| e.is_dir) {
                            if let Some(wav) = fat32::find_entry(yd.first_cluster, "VISTA.WAV") {
                                if let Ok(bytes) = fat32::read_file(&wav, 512 * 1024) {
                                    self.media_track = String::from("C:\\YASMIN\\VISTA.WAV");
                                    self.media_playing = true;
                                    let _ = audio::play_wav(&bytes);
                                }
                            }
                        }
                    }
                    1 => {
                        self.media_video_mode = !self.media_video_mode;
                        self.media_playing = true;
                        self.media_track = String::from(if self.media_video_mode { "Vídeo Demo Aurora" } else { "C:\\YASMIN\\VISTA.WAV" });
                    }
                    2 => audio::toggle_mute(),
                    3 => audio::set_volume(audio::volume().saturating_sub(15)),
                    _ => audio::set_volume((audio::volume() + 15).min(100)),
                }
                if i>=3 {self.save_theme_to_disk();}
                self.redraw_all(sh);
                return;
            }
            xcur += w_b + 8;
        }
    }
}
