use super::Desktop;
use crate::{
    arch::idt,
    gui::{gfx, qoi},
};

const CREDIT: &str = "by Pedro Gabriel Pereira da Silva";
const WIDTH: usize = 216;
const HEIGHT: usize = 18;
// O temporizador LAPIC do Yasmin OS gera 100 interrupções por segundo.
const MIN_BOOT_TICKS: u64 = 5 * 100;

impl Desktop {
    fn boot_bar_origin(&self) -> (usize, usize) {
        (self.width.saturating_sub(WIDTH) / 2, self.height / 2 + 72)
    }

    pub fn show_boot(&mut self) {
        self.back_buf.fill(0);
        if self.width < 280 || self.height < 400 {
            return;
        }
        let (x, y) = self.boot_bar_origin();
        if let Some(logo) = qoi::decode_rgba(include_bytes!("../../../assets/theme/logo_boot.qoi"))
        {
            qoi::blit_rgba(
                self.back_buf,
                self.width,
                self.height,
                &logo,
                ((self.width - logo.width) / 2) as i32,
                (y - logo.height - 40) as i32,
            );
        }
        let tw = self.font.measure_width(CREDIT, 17);
        self.draw_text_aa(
            self.width.saturating_sub(tw) / 2,
            y + HEIGHT + 24,
            CREDIT,
            17,
            (255, 255, 255),
            tw + 1,
        );
        for j in 0..HEIGHT {
            for i in 0..WIDTH {
                let edge = i.min(WIDTH - 1 - i).min(j).min(HEIGHT - 1 - j);
                let shade = match edge {
                    0 => 99,
                    1 => {
                        if j < HEIGHT / 2 {
                            201
                        } else {
                            147
                        }
                    }
                    2 => 53,
                    _ => 0,
                };
                let alpha =
                    gfx::rrect_coverage(i as i32, j as i32, WIDTH as i32, HEIGHT as i32, 5, 5);
                self.blend_px(x + i, y + j, shade, shade, shade, alpha);
            }
        }
        self.boot_blocks(0);
        self.present_pixels(0, 0, self.width, self.height);
    }

    // Indeterminate activity, not a percentage of the hardware detected.
    fn boot_blocks(&mut self, elapsed: u64) {
        let (x, y) = self.boot_bar_origin();
        const RUN: usize = WIDTH - 8;
        let head = ((elapsed * 3 + 45) % (RUN as u64 + 63)) as i32;
        self.fill_rect(x + 4, y + 4, RUN, HEIGHT - 8, (2, 7, 3));
        for i in 0..RUN {
            let distance = head - i as i32;
            if !(0..63).contains(&distance) || distance % 9 >= 7 {
                continue;
            }
            let light = [135, 228, 255, 225, 155, 84, 36][distance as usize / 9];
            for j in 0..10 {
                let (r, g, b) = match j {
                    0 => (96, 235, 79),
                    1..=3 => (166, 255, 134),
                    4 => (102, 241, 73),
                    5..=7 => (12, 185, 25),
                    _ => (53, 222, 38),
                };
                self.blend_px(x + 4 + i, y + 4 + j, r, g, b, light);
            }
        }
    }

    pub fn animate_boot(&mut self, start: u64) {
        if self.width < 280 || self.height < 400 {
            return;
        }
        let (x, y) = self.boot_bar_origin();
        let mut last = 0;
        loop {
            let elapsed = idt::ticks().saturating_sub(start);
            if elapsed >= MIN_BOOT_TICKS {
                break;
            }
            if elapsed >= last + 2 {
                self.boot_blocks(elapsed);
                self.present_pixels(x, y, WIDTH, HEIGHT);
                last = elapsed;
            }
            x86_64::instructions::hlt();
        }
    }
}
