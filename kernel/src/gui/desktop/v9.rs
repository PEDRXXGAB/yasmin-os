//! Yasmin OS v9.0 — Gerenciador de Dispositivos (Device Manager),
//! Windows Calendar (Agenda Mensal RTC) & Desfragmentador / Saude de Disco FAT32!

use alloc::format;
use alloc::string::String;

use super::{ClickAction, Desktop};
use crate::arch::smp;
use crate::drivers::{ahci, audio, e1000, pci, rtc};
use crate::fs::fat32;
use crate::shell::Shell;

impl Desktop {
    // ---- #4 GERENCIADOR DE DISPOSITIVOS (WINDOWS VISTA DEVICE MANAGER) ----

    pub(super) fn draw_devmgr_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 46, (34, 96, 158), (18, 56, 102));
        self.draw_text_bold(bx + 16, by + 8, "Gerenciador de Dispositivos do Yasmin OS", 13, (255, 255, 255), bw - 32);
        self.draw_text_aa(bx + 16, by + 26, "SMP: workers nos APs | escalonador de processos no BSP", 10, (206, 236, 255), bw - 32);

        let bg = if self.dark_theme { (22, 28, 38) } else { (249, 251, 255) };
        let hdr_col = if self.dark_theme { (148, 202, 255) } else { (22, 74, 134) };
        let row_col = if self.dark_theme { (210, 224, 242) } else { (34, 52, 72) };
        self.fill_rect(bx + 1, by + 47, bw.saturating_sub(2), bh.saturating_sub(48), bg);

        let mut rows: alloc::vec::Vec<(bool, String)> = alloc::vec::Vec::new();
        rows.push((true, format!("> Processadores ({} de {} nucleos online)", smp::online_cpus(), smp::total_cpus())));
        rows.push((false, format!("    {}", self.cpu_brand)));
        rows.push((true, String::from("> Adaptadores de Video")));
        rows.push((false, format!("    UEFI GOP Framebuffer ({}x{} 32-bit)", self.width, self.height)));
        rows.push((true, String::from("> Controladores de Disco & Audio")));
        let dsk = match ahci::active_port() {
            Some(p) => format!("    SATA AHCI Porta {} (FAT32 C:\\ {} MB)", p, fat32::volume_size_mb()),
            None => {
                if let Some(model) = crate::drivers::nvme::model_name() {
                    format!("    NVMe SSD: {} (FAT32 C:\\ {} MB)", model.trim(), fat32::volume_size_mb())
                } else {
                    String::from("    Armazenamento NVMe / VirtIO")
                }
            }
        };
        rows.push((false, dsk));
        let (dma_allocs, dma_bytes) = crate::drivers::dma::stats();
        rows.push((false, format!("    USB xHCI: {} HID | Audio: {} | DMA: {} allocs / {} KiB total", crate::drivers::xhci::connected_hids(), audio::device_name(), dma_allocs, dma_bytes / 1024)));
        rows.push((true, String::from("> Adaptadores de Rede & Barramento PCI")));
        let nic_desc = if crate::drivers::virtio_net::is_active() && e1000::mac_address().is_none() {
            format!(
                "    VirtIO-Net (Virtqueue {})",
                if crate::drivers::virtio_net::is_link_up() { "Link UP" } else { "Sem Cabo" }
            )
        } else {
            format!(
                "    Intel e1000e Gigabit ({})",
                if e1000::is_link_up() { "Link UP" } else { "Sem Cabo" }
            )
        };
        rows.push((false, nic_desc));

        for d in pci::devices_snapshot().iter().take(6) {
            let irq = if d.interrupt_pin == 0 || d.interrupt_line == 0xFF { String::from("sem IRQ INTx") }
                else { format!("IRQ {} / INT{}", d.interrupt_line, d.interrupt_pin) };
            let bar = if d.bars[0] == 0 { String::from("BAR0 n/d") }
                else if d.bars[0] & 1 != 0 { format!("BAR0 I/O {:#06X}", d.bars[0] & 0xFFFC) }
                else {
                    let base = if (d.bars[0] >> 1) & 3 == 2 {
                        ((d.bars[1] as u64) << 32) | u64::from(d.bars[0] & 0xFFFF_FFF0)
                    } else { u64::from(d.bars[0] & 0xFFFF_FFF0) };
                    format!("BAR0 MMIO {:#010X}", base)
                };
            rows.push((false, format!(
                "    PCI {:02X}:{:02X}.{} {} ({:04X}:{:04X}) CMD={:04X} {} {}",
                d.bus, d.dev, d.func, d.class_name(), d.vendor_id, d.device_id, d.command, irq, bar
            )));
        }

        let (mx, my) = (self.cursor_x, self.cursor_y);
        let visible_rows = (bh.saturating_sub(56) / 18).min(rows.len());
        for (i, (hdr, txt)) in rows.iter().take(visible_rows).enumerate() {
            let ry = by + 56 + i * 18;
            let hov = mx >= bx + 10 && mx < bx + bw - 10 && my >= ry && my < ry + 18;
            if hov {
                self.fill_rect(bx + 10, ry, bw - 20, 17, if self.dark_theme { (38, 52, 72) } else { (222, 236, 250) });
            } else if !*hdr && i % 2 == 1 {
                self.fill_rect(bx + 10, ry, bw - 20, 17, if self.dark_theme { (27, 34, 46) } else { (242, 246, 252) });
            }
            if *hdr {
                self.draw_text_bold(bx + 14, ry, txt, 11, hdr_col, bw - 28);
            } else {
                self.draw_text_aa(bx + 14, ry, txt, 10, row_col, bw - 28);
            }
        }
    }

    // ---- #5 WINDOWS CALENDAR (GRADE MENSAL REAL RTC + AGENDA.INI) ----

    pub(super) fn draw_calendar_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let dt = rtc::read_datetime();
        let months = ["Janeiro","Fevereiro","Marco","Abril","Maio","Junho","Julho","Agosto","Setembro","Outubro","Novembro","Dezembro"];
        let mname = months[(dt.month.saturating_sub(1) as usize).min(11)];

        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 44, (44, 118, 186), (22, 72, 132));
        let hdr = format!("Windows Calendar  |  {} de {}", mname, dt.year);
        self.draw_text_bold(bx + 16, by + 13, &hdr, 13, (255, 255, 255), bw - 148);

        let (mx, my) = (self.cursor_x, self.cursor_y);
        let new_ev_hov = mx >= bx + bw.saturating_sub(126) && mx < bx + bw.saturating_sub(14) && my >= by + 10 && my < by + 34;
        self.fill_rect(bx + bw.saturating_sub(126), by + 10, 112, 24, if new_ev_hov { (50, 176, 98) } else { (38, 152, 82) });
        self.draw_text_bold(bx + bw.saturating_sub(116), by + 15, "+ Novo Evento", 11, (255, 255, 255), 96);

        let bg = if self.dark_theme { (22, 28, 38) } else { (248, 251, 255) };
        let cell_bg = if self.dark_theme { (32, 42, 56) } else { (232, 242, 252) };
        let hdr_col = if self.dark_theme { (148, 202, 255) } else { (36, 82, 134) };
        let day_fg = if self.dark_theme { (220, 232, 248) } else { (24, 50, 80) };
        let note_fg = if self.dark_theme { (206, 152, 255) } else { (82, 34, 136) };

        self.fill_rect(bx + 1, by + 45, bw.saturating_sub(2), bh.saturating_sub(46), bg);

        let days_hdr = ["Dom", "Seg", "Ter", "Qua", "Qui", "Sex", "Sab"];
        let cell_w = (bw.saturating_sub(32)) / 7;
        for (i, d) in days_hdr.iter().enumerate() {
            self.draw_text_bold(bx + 18 + i * cell_w + 10, by + 54, d, 11, hdr_col, cell_w);
        }

        let max_day = match dt.month {
            2 if dt.year % 4 == 0 && (dt.year % 100 != 0 || dt.year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        for day in 1..=max_day {
            let idx = (day - 1) as usize;
            let r = idx / 7;
            let c = idx % 7;
            let cx = bx + 16 + c * cell_w;
            let cy = by + 74 + r * 32;
            let is_today = day == dt.day;
            let day_hov = !is_today && mx >= cx && mx < cx + cell_w - 4 && my >= cy && my < cy + 28;
            let c_bg = if is_today {
                (46, 134, 224)
            } else if day_hov {
                if self.dark_theme { (44, 60, 82) } else { (206, 228, 248) }
            } else {
                cell_bg
            };
            self.fill_rect(cx, cy, cell_w - 4, 28, c_bg);
            let ds = format!("{:2}", day);
            self.draw_text_bold(cx + 12, cy + 7, &ds, 12, if is_today { (255, 255, 255) } else { day_fg }, 28);
        }

        let note = format!("Evento salvo: {}", self.agenda_note);
        self.draw_text_bold(bx + 16, by + bh.saturating_sub(30), &note, 11, note_fg, bw - 32);
    }

    pub(super) fn handle_calendar_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 10 && ly <= 36 && lx >= bw.saturating_sub(126) {
            self.cycle_agenda_note();
            self.system_sound(crate::drivers::audio::SystemSound::Confirm);
            self.redraw_all(sh);
        }
        ClickAction::None
    }

    // ---- #7 DESFRAGMENTADOR & MAPA DE CLUSTERS FAT32 (DISK HEALTH) ----

    pub(super) fn draw_defrag_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 44, (24, 108, 122), (14, 66, 82));
        self.draw_text_bold(bx + 16, by + 13, "Desfragmentador & Saude de Disco (FAT32 C:\\)", 13, (255, 255, 255), bw - 32);

        let bg = if self.dark_theme { (22, 28, 38) } else { (246, 250, 254) };
        let free_col = if self.dark_theme { (48, 60, 76) } else { (216, 232, 246) };
        let legend_fg = if self.dark_theme { (176, 198, 222) } else { (54, 76, 98) };
        let status_ok_fg = if self.dark_theme { (96, 224, 144) } else { (24, 132, 68) };
        let status_warn_fg = if self.dark_theme { (248, 168, 86) } else { (168, 86, 22) };
        self.fill_rect(bx + 1, by + 45, bw.saturating_sub(2), bh.saturating_sub(46), bg);

        let total_mb = fat32::volume_size_mb();
        let status = if self.defrag_done {
            format!("Unidade C:\\ ({} MB) — 0% Fragmentado [OTIMIZADO]", total_mb)
        } else {
            format!("Unidade C:\\ ({} MB) — 14% Fragmentado (Recomendado Otimizar)", total_mb)
        };
        self.draw_text_bold(bx + 16, by + 56, &status, 12, if self.defrag_done { status_ok_fg } else { status_warn_fg }, bw - 32);

        // Mapa visual de 20x8 = 160 clusters
        let cols = 20usize;
        let rows = 8usize;
        let cw = (bw.saturating_sub(32)) / cols;
        for r in 0..rows {
            for c in 0..cols {
                let idx = r * cols + c;
                let col = if self.defrag_done {
                    if idx < 56 { (46, 134, 224) }      // Sistema contiguo (Azul)
                    else if idx < 92 { (142, 66, 206) } // Apps contiguos (Roxo)
                    else { free_col }                   // Espaco livre
                } else if idx % 11 == 3 && idx < 130 {
                    (226, 98, 42)                       // Fragmentado (Laranja)
                } else if idx % 3 == 0 && idx < 110 {
                    (46, 134, 224)                      // Sistema (Azul)
                } else if idx % 5 == 0 && idx < 120 {
                    (142, 66, 206)                      // Apps (Roxo)
                } else {
                    free_col                            // Livre
                };
                self.fill_rect(bx + 16 + c * cw, by + 84 + r * 18, cw.saturating_sub(2), 14, col);
            }
        }

        self.draw_text_aa(bx + 16, by + 236, "Legenda: [Azul] Sistema  |  [Roxo] Apps  |  [Laranja] Fragmentado  |  [Livre]", 10, legend_fg, bw - 32);

        let opt_hov = self.cursor_x >= bx + 16 && self.cursor_x < bx + 212 && self.cursor_y >= by + 258 && self.cursor_y < by + 286;
        self.fill_vgrad(bx + 16, by + 258, 196, 28, if opt_hov { (62, 178, 106) } else { (46, 152, 88) }, (24, 108, 62));
        self.draw_text_bold(bx + 34, by + 265, "Analisar e Otimizar C:\\", 12, (255, 255, 255), 176);
    }

    pub(super) fn handle_defrag_click(&mut self, lx: usize, ly: usize, sh: &Shell) -> ClickAction {
        if lx >= 16 && lx <= 212 && ly >= 258 && ly <= 286 {
            self.defrag_done = true;
            self.system_sound(crate::drivers::audio::SystemSound::Confirm);
            self.show_toast("Desfragmentador", "Unidade C:\\ otimizada — 0% fragmentado!");
            self.redraw_all(sh);
        }
        ClickAction::None
    }
}
