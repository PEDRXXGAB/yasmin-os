//! Yasmin Media Player v2

use alloc::format;
use alloc::string::String;
use super::Desktop;
use crate::arch::idt;
use crate::drivers::audio;
use crate::fs::fat32;
use crate::shell::Shell;

impl Desktop {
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
        self.draw_text_aa(bx + 16, cy + 8, &st, 11, (194, 224, 248), bw - 32);

        // Barra de progresso da faixa (WMP 11)
        let bar_w = bw.saturating_sub(32);
        self.fill_rect(bx + 16, cy + 26, bar_w, 5, (32, 46, 66));
        let prog_w = if self.media_playing {
            ((t * 3) % bar_w.max(1)).max(16).min(bar_w)
        } else {
            0
        };
        if prog_w > 0 {
            self.fill_rect(bx + 16, cy + 26, prog_w, 5, (78, 182, 252));
        }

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
