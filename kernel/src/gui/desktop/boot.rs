use super::Desktop;
use crate::arch::idt;

const CREDIT: &str = "© Programado por Pedro Gabriel Pereira da Silva";
const BAR_WIDTH: usize = 168;
const BAR_HEIGHT: usize = 12;
const MIN_BOOT_TICKS: u64 = 5 * 100;

impl Desktop {
    fn boot_bar_origin(&self) -> (usize, usize) {
        ((self.width - BAR_WIDTH) / 2, self.height * 3 / 4)
    }

    fn boot_bar_fits(&self) -> bool {
        self.width >= 320 && self.height >= 160
    }

    pub fn show_boot(&mut self) {
        self.back_buf.fill(0);
        if self.boot_bar_fits() {
            let (_, y) = self.boot_bar_origin();
            let size = 12;
            let width = self.font.measure_width(CREDIT, size);
            self.draw_text_aa(
                self.width.saturating_sub(width) / 2,
                y + BAR_HEIGHT + 18,
                CREDIT,
                size,
                (216, 219, 216),
                width + 1,
            );
            self.draw_boot_bar(0);
        }
        self.present_pixels(0, 0, self.width, self.height);
    }

    fn draw_boot_bar(&mut self, tick: u64) {
        let (x, y) = self.boot_bar_origin();
        const INSET: usize = 2;
        const TRACK_WIDTH: usize = BAR_WIDTH - 2 * INSET;
        const BLOCK_WIDTH: usize = 7;
        const BLOCK_STEP: usize = 10;
        const BRIGHTNESS: [u8; 5] = [255, 225, 190, 150, 105];

        self.fill_rect(x, y, BAR_WIDTH, BAR_HEIGHT, (76, 65, 91));
        self.fill_rect(x + 1, y + 1, BAR_WIDTH - 2, BAR_HEIGHT - 2, (13, 8, 20));
        self.fill_rect(x + 1, y + BAR_HEIGHT - 1, BAR_WIDTH - 2, 1, (39, 30, 50));

        let train_width = (BRIGHTNESS.len() - 1) * BLOCK_STEP + BLOCK_WIDTH;
        let head = (tick / 2 % (TRACK_WIDTH + train_width) as u64) as isize + 1;
        for (index, opacity) in BRIGHTNESS.iter().copied().enumerate() {
            let right = head - (index * BLOCK_STEP) as isize;
            let left = (right - BLOCK_WIDTH as isize).max(0);
            let right = right.min(TRACK_WIDTH as isize);
            for column in left..right {
                let px = x + INSET + column as usize;
                self.fill_rect_alpha(px, y + 2, 1, 2, (228, 185, 255), opacity);
                self.fill_rect_alpha(px, y + 4, 1, 4, (171, 89, 248), opacity);
                self.fill_rect_alpha(px, y + 8, 1, 2, (102, 48, 165), opacity);
            }
        }
    }

    pub fn animate_boot(&mut self, start: u64) {
        if !self.boot_bar_fits() {
            return;
        }
        let (x, y) = self.boot_bar_origin();
        let mut last_frame = None;
        loop {
            let elapsed = idt::ticks().saturating_sub(start);
            if elapsed >= MIN_BOOT_TICKS {
                break;
            }
            let frame = elapsed / 2;
            if last_frame != Some(frame) {
                self.draw_boot_bar(elapsed);
                self.present_pixels(x, y, BAR_WIDTH, BAR_HEIGHT);
                last_frame = Some(frame);
            }
            x86_64::instructions::hlt();
        }
    }
}
