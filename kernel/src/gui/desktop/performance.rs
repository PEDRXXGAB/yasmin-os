//! Shared one-second samples for Task Manager and Resource Monitor.
use super::{Desktop, ScreenMode, WindowId};
use crate::{
    arch::{cpu_meter, idt, smp},
    drivers,
    gui::gfx,
    memory::pmm,
    net,
    sched::{self, ProcState},
    shell::Shell,
};
use alloc::{format, string::String, vec::Vec};

type Color = (u8, u8, u8);
const INK: Color = (20, 32, 46);
const BLUE: Color = (0, 63, 129);
const WHITE: Color = (255, 255, 255);
const EDGE: Color = (166, 178, 189);
const GREEN: Color = (60, 255, 42);
const CYAN: Color = (62, 204, 255);
const N: usize = 60;
const TABS: [&str; 3] = ["Aplicativos", "Processos", "Desempenho"];

#[derive(Clone, Copy, Default)]
struct Sample {
    cpu: u64,
    ram: u64,
    total: u64,
    free: u64,
    io: [u64; 4],
}
impl Sample {
    fn value(self, i: usize) -> u64 {
        match i {
            0 => self.cpu,
            1 => self.io[0] + self.io[1],
            2 => self.io[2] + self.io[3],
            _ => self.ram,
        }
    }
}
struct Row {
    pid: u64,
    name: String,
    cpu: u64,
    kb: usize,
    threads: usize,
    state: ProcState,
}
pub(super) struct Monitor {
    history: Vec<Sample>,
    valid: usize,
    tick: u64,
    counters: [u64; 4],
    prev: Vec<(u64, u64)>,
    rows: Vec<Row>,
    tab: usize,
    sort: usize,
    descending: bool,
    selected: Option<u64>,
    app: Option<WindowId>,
    offset: usize,
    resource: usize,
    network: bool,
}
impl Monitor {
    pub(super) fn new() -> Self {
        Self {
            history: alloc::vec![Sample::default(); N],
            valid: 0,
            tick: 0,
            counters: [0; 4],
            prev: Vec::new(),
            rows: Vec::new(),
            tab: 2,
            sort: 3,
            descending: true,
            selected: None,
            app: None,
            offset: 0,
            resource: 0,
            network: false,
        }
    }
    fn sort_rows(&mut self) {
        let key = self.sort;
        let desc = self.descending;
        self.rows.sort_unstable_by(|a, b| {
            let ord = match key {
                0 => a.name.cmp(&b.name),
                1 => a.pid.cmp(&b.pid),
                2 => a.threads.cmp(&b.threads),
                3 => a.cpu.cmp(&b.cpu),
                _ => a.kb.cmp(&b.kb),
            };
            (if desc { ord.reverse() } else { ord }).then(a.pid.cmp(&b.pid))
        });
    }
    fn sample(&mut self) {
        let now = idt::ticks();
        let elapsed = now.saturating_sub(self.tick).max(1);
        let mut s = Sample {
            cpu: cpu_meter::current_percent() as u64,
            ..Default::default()
        };
        if let Some(m) = pmm::current_stats() {
            s.total = m.total_usable_bytes;
            s.free = m.free_bytes.min(s.total);
            s.ram = (s.total - s.free) * 100 / s.total.max(1);
        }
        let (read, write) = drivers::sector_counts();
        let status = net::status();
        let online = status.is_some();
        let (rx, tx) = status.map_or((0, 0), |n| (n.rx_packets, n.tx_packets));
        let counters = [read, write, rx, tx];
        // PIT at 100 Hz, storage counts 512-byte sectors, network counts packets.
        for i in 0..4 {
            if self.valid > 0 && (i < 2 || (online && self.network)) {
                s.io[i] = counters[i]
                    .saturating_sub(self.counters[i])
                    .saturating_mul(if i < 2 { 50 } else { 100 })
                    / elapsed;
            }
        }
        self.network = online;
        self.counters = counters;
        self.history.rotate_left(1);
        self.history[N - 1] = s;
        self.valid = (self.valid + 1).min(N);
        let tasks = sched::list_processes();
        let mut next = Vec::with_capacity(tasks.len());
        self.rows.clear();
        for p in tasks {
            if p.state == ProcState::Zombie {
                continue;
            }
            let cpu = self
                .prev
                .iter()
                .find(|t| t.0 == p.pid)
                .map_or(0, |t| p.cpu_ticks.saturating_sub(t.1) * 100 / elapsed)
                .min(100);
            next.push((p.pid, p.cpu_ticks));
            let leader = p.pid == p.tgid;
            if let Some(r) = self.rows.iter_mut().find(|r| r.pid == p.tgid) {
                r.cpu += cpu;
                r.threads += 1;
                if leader {
                    r.name = p.name;
                    r.kb = p.pages_mapped * 4;
                    r.state = p.state;
                }
            } else {
                self.rows.push(Row {
                    pid: p.tgid,
                    name: p.name,
                    cpu,
                    kb: p.pages_mapped * 4,
                    threads: 1,
                    state: p.state,
                });
            }
        }
        // PID 0 also receives idle ticks. Exclude idle time from its estimate.
        let user: u64 = self.rows.iter().filter(|p| p.pid != 0).map(|p| p.cpu).sum();
        if let Some(r) = self.rows.iter_mut().find(|p| p.pid == 0) {
            r.cpu = s.cpu.saturating_sub(user);
        }
        self.prev = next;
        self.tick = now;
        self.sort_rows();
        if !self.rows.iter().any(|p| Some(p.pid) == self.selected) {
            self.selected = None;
        }
    }
}
impl Desktop {
    pub fn sample_process_cpu(&mut self, sh: &Shell) {
        self.performance.sample();
        if self.screen_mode == ScreenMode::Desktop
            && self.flip3d.is_none()
            && self.z_order.iter().any(|id| {
                matches!(id, WindowId::TaskManager | WindowId::ResMon)
                    && self.win_workspace[id.index()] == self.active_workspace
                    && !self.minimized[id.index()]
            })
        {
            self.redraw_all(sh);
        }
    }
    fn perf_center(&mut self, x: usize, y: usize, w: usize, text: &str, c: Color) {
        let tw = self.font.measure_width(text, 12);
        self.draw_text_aa(x + w.saturating_sub(tw) / 2, y, text, 12, c, w);
    }
    fn perf_frame(&mut self, x: usize, y: usize, w: usize, h: usize, c: Color) {
        self.fill_rect(x, y, w, 1, c);
        self.fill_rect(x, y + h - 1, w, 1, c);
        self.fill_rect(x, y, 1, h, c);
        self.fill_rect(x + w - 1, y, 1, h, c);
    }
    fn perf_button(&mut self, x: usize, y: usize, w: usize, label: &str, enabled: bool) {
        let (frame, top1, bot1, top2, bot2, fg) = if self.dark_theme {
            (
                if enabled { (88, 128, 168) } else { (60, 72, 88) },
                (48, 60, 78),
                (38, 48, 64),
                (32, 42, 56),
                (42, 54, 70),
                if enabled { (232, 242, 255) } else { (126, 140, 158) },
            )
        } else {
            (
                if enabled { (78, 119, 149) } else { EDGE },
                WHITE,
                (233, 241, 246),
                (211, 224, 233),
                (236, 243, 248),
                if enabled { INK } else { (136, 146, 154) },
            )
        };
        self.perf_frame(x, y, w, 25, frame);
        self.fill_vgrad(x + 1, y + 1, w - 2, 11, top1, bot1);
        self.fill_vgrad(x + 1, y + 12, w - 2, 12, top2, bot2);
        self.perf_center(x, y + 5, w, label, fg);
    }
    fn perf_group(&mut self, x: usize, y: usize, w: usize, h: usize, title: &str) {
        let (frame, bg, fg) = if self.dark_theme {
            ((66, 82, 102), (28, 36, 48), (220, 234, 250))
        } else {
            ((194, 199, 205), (248, 249, 250), INK)
        };
        self.perf_frame(x, y + 7, w, h - 7, frame);
        let tw = self.font.measure_width(title, 12).min(w - 22);
        self.fill_rect(x + 8, y + 5, tw + 8, 5, bg);
        self.draw_text_aa(x + 12, y, title, 12, fg, w - 20);
    }
    fn perf_chart(&mut self, x: usize, y: usize, w: usize, h: usize, i: usize, peak: u64) {
        let color = if i == 3 { CYAN } else { GREEN };
        self.fill_rect(x, y, w, h, (0, 5, 3));
        self.perf_frame(x, y, w, h, (92, 100, 102));
        let grid = if i == 3 { (0, 51, 61) } else { (0, 59, 17) };
        for k in 1..10 {
            self.fill_rect(x + 1, y + k * (h - 1) / 10, w - 2, 1, grid);
        }
        let phase = (self.performance.tick / 100) as usize % 3;
        for k in (phase..N).step_by(3) {
            self.fill_rect(x + w - 3 - k * (w - 5) / (N - 1), y + 1, 1, h - 2, grid);
        }
        let mut last = None;
        for k in 0..self.performance.valid {
            let v = self.performance.history[N - 1 - k].value(i);
            let px = x + w - 3 - k * (w - 5) / (N - 1);
            let py = y + h - 3 - (v.min(peak) * (h - 5) as u64 / peak.max(1)) as usize;
            if let Some((lx, ly)) = last {
                let top_y = py.min(ly).saturating_add(2);
                let bot_y = (y + h).saturating_sub(2);
                if bot_y > top_y && lx > px {
                    self.fill_rect_alpha(px, top_y, lx - px, bot_y - top_y, color, 28);
                }
                for dy in [1, 0] {
                    gfx::draw_line_buf(
                        self.back_buf,
                        self.width,
                        self.height,
                        px as i32,
                        (py + dy) as i32,
                        lx as i32,
                        (ly + dy) as i32,
                        color,
                        if dy == 0 { 255 } else { 110 },
                    );
                }
            } else {
                self.fill_rect(px - 2, py - 1, 3, 3, color);
            }
            last = Some((px, py));
        }
    }
    fn perf_meter(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        v: u64,
        i: usize,
        label: &str,
    ) {
        self.fill_rect(x, y, w, h, (0, 4, 3));
        let (lit, dim) = if i == 0 {
            (GREEN, (0, 58, 8))
        } else {
            (CYAN, (0, 43, 67))
        };
        let n = (h - 26) / 4;
        for k in 0..n {
            for dx in [w / 2 - 20, w / 2 + 1] {
                self.fill_rect(
                    x + dx,
                    y + h - 25 - k * 4,
                    19,
                    3,
                    if k * 100 < n * v as usize { lit } else { dim },
                );
            }
        }
        self.perf_center(x, y + h - 19, w, label, lit);
    }
    fn perf_table(&mut self, x: usize, y: usize, w: usize, h: usize, resource: bool) {
        let (tbl_bg, hdr_top, hdr_bot, hdr_act, hdr_fg, row_fg, frame_col, sel_top, sel_bot, sel_edge) = if self.dark_theme {
            ((22, 24, 34), (34, 36, 52), (26, 28, 42), (72, 50, 126), (186, 156, 255), (232, 234, 248), (62, 64, 88), (82, 54, 144), (58, 38, 106), (164, 124, 255))
        } else {
            (WHITE, WHITE, (238, 236, 248), (222, 210, 252), (96, 52, 198), INK, EDGE, (244, 238, 255), (222, 208, 252), (124, 78, 224))
        };
        self.fill_rect(x, y, w, h, tbl_bg);
        let cols = [0, w - 344, w - 288, w - 222, w - 160, w - 78, w];
        let cap = (h - 25) / 22;
        let offset = if resource {
            0
        } else {
            self.performance
                .offset
                .min(self.performance.rows.len().saturating_sub(cap))
        };
        if !resource {
            self.performance.offset = offset;
        }
        for (j, label) in [
            "Nome da imagem",
            "PID",
            "Threads",
            "CPU",
            "Mapeada",
            "Estado",
        ]
        .iter()
        .enumerate()
        {
            let cw = cols[j + 1] - cols[j];
            let active = j == self.performance.sort;
            self.fill_vgrad(
                x + cols[j],
                y,
                cw - 1,
                24,
                hdr_top,
                if active { hdr_act } else { hdr_bot },
            );
            self.draw_text_aa(x + cols[j] + 6, y + 5, label, 12, hdr_fg, cw - 7);
            if active {
                for k in 0..3 {
                    self.fill_rect(
                        x + cols[j + 1] - 10 + k,
                        y + 10
                            + if self.performance.descending {
                                k
                            } else {
                                2 - k
                            },
                        5 - k * 2,
                        1,
                        hdr_fg,
                    );
                }
            }
        }
        let rows: Vec<_> = self
            .performance
            .rows
            .iter()
            .skip(offset)
            .take(cap)
            .map(|r| {
                let state = match r.state {
                    ProcState::Running => "Ativo",
                    ProcState::Ready => "Pronto",
                    ProcState::Sleeping(_) => "Suspenso",
                    _ => "Espera",
                };
                (
                    r.pid,
                    [
                        if r.pid == 0 {
                            String::from("Sistema e área de trabalho")
                        } else {
                            r.name.clone()
                        },
                        format!("{}", r.pid),
                        format!("{}", r.threads),
                        format!("{}%", r.cpu),
                        if r.pid == 0 {
                            String::from("-")
                        } else {
                            format!("{} K", r.kb)
                        },
                        String::from(state),
                    ],
                )
            })
            .collect();
        let zebra = if self.dark_theme { (28, 30, 44) } else { (246, 246, 252) };
        for (k, (pid, fields)) in rows.iter().enumerate() {
            let ty = y + 25 + k * 22;
            let is_sel = !resource && Some(*pid) == self.performance.selected;
            if is_sel {
                self.fill_vgrad(x + 1, ty, w - 2, 22, sel_top, sel_bot);
                self.perf_frame(x + 1, ty, w - 2, 22, sel_edge);
                self.fill_rect(x + 2, ty + 3, 2, 16, sel_edge);
            } else if k % 2 == 1 {
                self.fill_rect(x + 1, ty, w - 2, 22, zebra);
            }
            for (j, field) in fields.iter().enumerate() {
                let cw = cols[j + 1] - cols[j];
                let tx = if (1..=4).contains(&j) {
                    let fw = self.font.measure_width(field, 12);
                    x + cols[j] + cw.saturating_sub(fw + 8)
                } else {
                    x + cols[j] + 6
                };
                self.draw_text_aa(tx, ty + 4, field, 12, row_fg, cw.saturating_sub(9));
            }
        }
        self.perf_frame(x, y, w, h, frame_col);
    }
    fn app_table(&mut self, x: usize, y: usize, w: usize, h: usize, sh: &Shell) -> usize {
        let (tbl_bg, hdr_top, hdr_bot, hdr_fg, row_fg, frame_col, sel_top, sel_bot, sel_edge) = if self.dark_theme {
            ((22, 24, 34), (34, 36, 52), (26, 28, 42), (186, 156, 255), (232, 234, 248), (62, 64, 88), (82, 54, 144), (58, 38, 106), (164, 124, 255))
        } else {
            (WHITE, WHITE, (238, 236, 248), (96, 52, 198), INK, EDGE, (244, 238, 255), (222, 208, 252), (124, 78, 224))
        };
        let windows: Vec<_> = self
            .z_order
            .iter()
            .copied()
            .filter(|id| self.win_workspace[id.index()] == self.active_workspace)
            .collect();
        let cap = (h - 25) / 22;
        self.performance.offset = self
            .performance
            .offset
            .min(windows.len().saturating_sub(cap));
        if !windows.iter().any(|id| Some(*id) == self.performance.app) {
            self.performance.app = None;
        }
        self.fill_rect(x, y, w, h, tbl_bg);
        self.fill_vgrad(x, y, w, 24, hdr_top, hdr_bot);
        self.draw_text_aa(x + 8, y + 5, "Tarefa", 12, hdr_fg, w - 145);
        self.draw_text_aa(x + w - 126, y + 5, "Status", 12, hdr_fg, 120);
        for (i, &id) in windows
            .iter()
            .skip(self.performance.offset)
            .take(cap)
            .enumerate()
        {
            let ty = y + 25 + i * 22;
            if Some(id) == self.performance.app {
                self.fill_vgrad(x + 1, ty, w - 2, 22, sel_top, sel_bot);
                self.perf_frame(x + 1, ty, w - 2, 22, sel_edge);
            }
            let title = self.window_title(id, sh);
            self.draw_text_aa(x + 8, ty + 4, &title, 12, row_fg, w - 145);
            self.draw_text_aa(
                x + w - 126,
                ty + 4,
                if self.minimized[id.index()] {
                    "Minimizado"
                } else {
                    "Em execução"
                },
                12,
                row_fg,
                120,
            );
        }
        self.perf_frame(x, y, w, h, frame_col);
        windows.len()
    }
    pub(super) fn draw_taskmgr_content(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        sh: &Shell,
    ) {
        let aurora = self.is_aurora() || self.is_hyper();
        let pal = self.ui_palette();
        let (outer_bg, panel_bg, edge_col, tab_top, tab_inact, tab_fg, mut_fg, stat_top, stat_bot) = if aurora {
            (pal.window_bg, pal.surface, pal.border, pal.surface, pal.header, pal.text, pal.text_muted, pal.surface, pal.surface_alt)
        } else if self.dark_theme {
            ((22, 28, 38), (28, 36, 48), (62, 78, 98), (38, 48, 64), (24, 30, 42), (222, 234, 248), (148, 172, 198), (32, 42, 56), (22, 28, 38))
        } else {
            ((239, 241, 243), (248, 249, 250), EDGE, WHITE, (217, 224, 230), INK, (72, 89, 103), WHITE, (222, 230, 238))
        };
        self.fill_rect(x, y, w, h, outer_bg);
        if w < 480 || h < 360 {
            self.perf_center(x, y + 12, w, "Amplie a janela para ver o desempenho.", if self.dark_theme { (148, 202, 255) } else { BLUE });
            return;
        }
        let s = self.performance.history[N - 1];
        let tab = self.performance.tab;
        self.fill_rect(x + 7, y + 31, w - 14, h - 60, panel_bg);
        self.perf_frame(x + 7, y + 31, w - 14, h - 60, edge_col);
        for (j, title) in TABS.iter().enumerate() {
            let tx = x + 7 + 108 * j;
            let active = tab == j;
            let top = if active { 5 } else { 8 };
            self.fill_vgrad(
                tx,
                y + top,
                109,
                32 - top,
                tab_top,
                if active { panel_bg } else { tab_inact },
            );
            self.perf_frame(tx, y + top, 109, 32 - top, edge_col);
            if active {
                let acc = if aurora { pal.accent } else if self.dark_theme { (168, 130, 255) } else { (112, 64, 216) };
                self.fill_rect(tx + 1, y + top + 1, 107, 2, acc);
                self.fill_rect(tx + 1, y + 31, 107, 1, panel_bg);
            }
            self.perf_center(tx, y + 12, 108, title, tab_fg);
        }
        if tab == 2 {
            let gh = (h - 196) / 2;
            for (j, (name, history, i, label)) in [
                (
                    "Uso da CPU",
                    "Histórico de uso da CPU",
                    0,
                    format!("{}%", s.cpu),
                ),
                (
                    "Memória",
                    "Histórico de uso da memória física",
                    3,
                    format!("{} MB", (s.total - s.free) >> 20),
                ),
            ]
            .iter()
            .enumerate()
            {
                let ty = y + 39 + j * gh;
                self.perf_group(x + 17, ty, 105, gh - 6, name);
                self.perf_group(x + 132, ty, w - 149, gh - 6, history);
                self.perf_meter(x + 26, ty + 20, 87, gh - 35, s.value(*i), *i, label);
                self.perf_chart(x + 141, ty + 20, w - 167, gh - 35, *i, 100);
            }
            let ty = y + h - 157;
            let up = idt::uptime_seconds();
            let threads: usize = self.performance.rows.iter().map(|p| p.threads).sum();
            let gw = (w - 44) / 2;
            for (j, (heading, lines)) in [
                (
                    "Memória física (MB)",
                    [
                        ("Total utilizável", format!("{}", s.total >> 20)),
                        ("Em uso", format!("{}", (s.total - s.free) >> 20)),
                        ("Disponível", format!("{}", s.free >> 20)),
                    ],
                ),
                (
                    "Sistema",
                    [
                        ("CPUs online", format!("{}", smp::online_cpus())),
                        ("Threads", format!("{}", threads)),
                        (
                            "Tempo de atividade",
                            format!("{:02}:{:02}:{:02}", up / 3600, up / 60 % 60, up % 60),
                        ),
                    ],
                ),
            ]
            .iter()
            .enumerate()
            {
                let tx = x + 17 + j * (gw + 10);
                self.perf_group(tx, ty, gw, 82, heading);
                for (k, (name, num)) in lines.iter().enumerate() {
                    let tw = self.font.measure_width(num, 12);
                    self.draw_text_aa(tx + 12, ty + 20 + k * 18, name, 12, tab_fg, gw - 90);
                    self.draw_text_aa(tx + gw - 12 - tw, ty + 20 + k * 18, num, 12, tab_fg, tw + 2);
                }
            }
            let (slab_h, slab_m, _) = crate::memory::heap::slab_stats();
            let huge = crate::memory::vmm::huge_pages_mapped();
            let (pc_n, pc_h, pc_m, _) = crate::fs::vfs::page_cache_stats();
            let health_line = format!(
                "Slab {}/{} • 2MiB:{} • Cache {}b ({}/{}) • {:?}",
                slab_h, slab_h + slab_m, huge, pc_n, pc_h, pc_h + pc_m,
                crate::sched::performance_profile()
            );
            self.draw_text_aa(
                x + 20,
                y + h - 60,
                &health_line,
                10,
                mut_fg,
                w - 225,
            );
            self.perf_button(x + w - 185, y + h - 66, 168, "Monitor de Recursos...", true);
        } else {
            let n = if tab == 0 {
                self.app_table(x + 16, y + 42, w - 32, h - 118, sh)
            } else {
                self.perf_table(x + 16, y + 42, w - 32, h - 118, false);
                self.performance.rows.len()
            };
            let start = self.performance.offset;
            let end = (start + (h - 143) / 22).min(n);
            self.draw_text_aa(
                x + 19,
                y + h - 60,
                &format!("Exibindo {} a {} de {}", (start + 1).min(n), end, n),
                12,
                tab_fg,
                w - 205,
            );
            self.perf_button(
                x + w - 185,
                y + h - 66,
                168,
                if tab == 0 {
                    "Alternar para"
                } else {
                    "Finalizar processo"
                },
                if tab == 0 {
                    self.performance.app.is_some()
                } else {
                    self.performance.selected.unwrap_or(0) > 0
                },
            );
        }
        self.fill_vgrad(x, y + h - 24, w, 24, stat_top, stat_bot);
        for (k, label) in [
            format!("Processos: {}", self.performance.rows.len()),
            format!("Uso da CPU: {}%", s.cpu),
            format!("Memória física: {}%", s.ram),
        ]
        .iter()
        .enumerate()
        {
            let tx = x + k * (w / 3);
            if k > 0 {
                self.fill_rect(tx, y + h - 22, 1, 19, edge_col);
            }
            self.draw_text_aa(tx + 10, y + h - 19, label, 12, tab_fg, w / 3 - 12);
        }
    }
    pub(super) fn draw_resmon_content(&mut self, x: usize, y: usize, w: usize, h: usize) {
        self.fill_rect(x, y, w, h, if self.dark_theme { (22, 28, 38) } else { (241, 245, 249) });
        if w < 480 || h < 360 {
            self.perf_center(x, y + 12, w, "Amplie a janela para ver os recursos.", if self.dark_theme { (148, 202, 255) } else { BLUE });
            return;
        }
        let s = self.performance.history[N - 1];
        self.fill_vgrad(x, y, w, 17, (104, 174, 193), (44, 126, 151));
        self.fill_vgrad(x, y + 17, w, 18, (10, 81, 105), (32, 116, 136));
        self.draw_text_bold(
            x + 14,
            y + 9,
            "Visão geral dos recursos",
            13,
            WHITE,
            w - 220,
        );
        self.perf_button(x + w - 181, y + 5, 170, "Gerenciador de Tarefas", true);
        let cw = (w - 16) / 4;
        let gh = (h / 3).min(210);
        let names = ["CPU", "Disco", "Rede", "Memória"];
        let units = ["%", " KiB/s", " pac/s", "%"];
        for i in 0..4 {
            let tx = x + 8 + i * cw;
            let active = i == self.performance.resource;
            self.fill_vgrad(
                tx,
                y + 45,
                cw - 5,
                gh,
                WHITE,
                if active {
                    (173, 220, 249)
                } else {
                    (219, 230, 240)
                },
            );
            self.perf_frame(
                tx,
                y + 45,
                cw - 5,
                gh,
                if active { (48, 139, 202) } else { EDGE },
            );
            let peak = if i == 0 || i == 3 {
                100
            } else {
                self.performance
                    .history
                    .iter()
                    .map(|s| s.value(i))
                    .max()
                    .unwrap_or(0)
                    .max(1)
            };
            self.draw_text_bold(tx + 7, y + 52, names[i], 12, BLUE, cw - 14);
            self.perf_chart(tx + 6, y + 72, cw - 17, gh - 56, i, peak);
            self.perf_center(
                tx,
                y + gh + 22,
                cw - 5,
                &format!("{}{}", s.value(i), units[i]),
                INK,
            );
        }
        let ty = y + gh + 55;
        let mut yy = ty;
        for i in 0..4 {
            let active = self.performance.resource == i;
            self.fill_vgrad(
                x + 9,
                yy,
                w - 18,
                27,
                WHITE,
                if active {
                    (153, 203, 240)
                } else {
                    (202, 220, 234)
                },
            );
            self.perf_frame(x + 9, yy, w - 18, 27, (149, 178, 203));
            self.draw_text_bold(x + 19, yy + 6, names[i], 12, BLUE, 75);
            let summary = match i {
                0 => format!(
                    "{}% em uso     •     {} processos",
                    s.cpu,
                    self.performance.rows.len()
                ),
                1 => format!(
                    "Leitura: {} KiB/s     •     Gravação: {} KiB/s",
                    s.io[0], s.io[1]
                ),
                2 if !self.performance.network => String::from("Sem interface de rede"),
                2 => format!(
                    "Recebidos: {} pac/s     •     Enviados: {} pac/s",
                    s.io[2], s.io[3]
                ),
                _ => format!(
                    "{}% em uso     •     {} MB disponíveis",
                    s.ram,
                    s.free >> 20
                ),
            };
            self.draw_text_aa(x + 105, yy + 6, &summary, 12, INK, w - 154);
            for k in 0..5 {
                for side in [0, 1] {
                    self.fill_rect(
                        x + w - 32 + 2 * k * side - k,
                        yy + 10 + if active { k } else { 4 - k },
                        2,
                        2,
                        BLUE,
                    );
                }
            }
            yy += 29;
            if active {
                let dh = h - gh - 181;
                if i == 0 || i == 3 {
                    self.perf_table(x + 10, yy, w - 20, dh, true);
                } else {
                    let j = (i - 1) * 2;
                    let c = self.performance.counters;
                    let details = if i == 1 {
                        [
                            format!("Lidos: {} KiB", c[0] / 2),
                            format!("Gravados: {} KiB", c[1] / 2),
                        ]
                    } else {
                        [
                            format!("Recebidos: {} pacotes", c[2]),
                            format!("Enviados: {} pacotes", c[3]),
                        ]
                    };
                    self.fill_rect(x + 10, yy, w - 20, dh, WHITE);
                    for k in 0..2 {
                        let peak = self
                            .performance
                            .history
                            .iter()
                            .map(|s| s.io[j + k])
                            .max()
                            .unwrap_or(0);
                        let cx = x + 20 + k * ((w - 40) / 2);
                        self.draw_text_aa(cx, yy + 7, &details[k], 12, INK, w / 2 - 28);
                        self.draw_text_aa(
                            cx,
                            yy + 28,
                            &format!("Pico (60 s): {}{}", peak, units[i]),
                            12,
                            BLUE,
                            w / 2 - 28,
                        );
                    }
                }
                yy += dh;
            }
        }
    }
    pub(super) fn monitor_scroll(&mut self, delta: i8, sh: &Shell) {
        if self.performance.tab == 2 {
            return;
        }
        self.performance.offset = self
            .performance
            .offset
            .saturating_add_signed(delta.signum() as isize);
        self.redraw_all(sh);
    }
    pub(super) fn monitor_click(
        &mut self,
        id: WindowId,
        mx: usize,
        my: usize,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
        sh: &Shell,
    ) {
        if w < 480 || h < 360 || mx < x || my < y || mx >= x + w || my >= y + h {
            return;
        }
        let (u, v) = (mx - x, my - y);
        let m = &mut self.performance;
        let mut header = None;
        if id == WindowId::ResMon {
            let gh = (h / 3).min(210);
            if (5..30).contains(&v) && (w - 181..w - 11).contains(&u) {
                self.open_or_focus(WindowId::TaskManager, sh);
                return;
            }
            let mut resource = None;
            if (45..45 + gh).contains(&v) && (8..w - 8).contains(&u) {
                resource = Some(((u - 8) / ((w - 16) / 4)).min(3));
            }
            let mut yy = gh + 55;
            for i in 0..4 {
                if (yy..yy + 27).contains(&v) {
                    resource = Some(i);
                }
                yy += 29;
                if i == m.resource {
                    if (i == 0 || i == 3) && (yy..yy + 24).contains(&v) {
                        header = Some(10);
                    }
                    yy += h - gh - 181;
                }
            }
            if let Some(i) = resource {
                m.resource = i;
                if i == 0 || i == 3 {
                    m.sort = if i == 0 { 3 } else { 4 };
                    m.descending = true;
                    m.sort_rows();
                }
            }
        } else if (5..32).contains(&v) && (7..331).contains(&u) {
            m.tab = (u - 7) / 108;
            m.offset = 0;
            m.selected = None;
            m.app = None;
        } else if (h - 66..h - 41).contains(&v) && (w - 185..w - 17).contains(&u) {
            if m.tab == 2 {
                self.open_or_focus(WindowId::ResMon, sh);
                return;
            }
            if m.tab == 0 {
                if let Some(id) = m.app.filter(|id| self.z_order.contains(id)) {
                    self.open_or_focus(id, sh);
                }
                return;
            }
            if let Some(pid) = m.selected.take().filter(|pid| *pid != 0) {
                for t in sched::list_processes() {
                    if t.tgid == pid && t.pid != pid {
                        sched::kill_pid(t.pid);
                    }
                }
                sched::kill_pid(pid);
            }
        } else if m.tab != 2 && (16..w - 16).contains(&u) {
            if m.tab == 1 && (42..66).contains(&v) {
                header = Some(16);
            } else if (67..67 + (h - 143) / 22 * 22).contains(&v) {
                let idx = m.offset + (v - 67) / 22;
                if m.tab == 0 {
                    m.app = self
                        .z_order
                        .iter()
                        .copied()
                        .filter(|id| self.win_workspace[id.index()] == self.active_workspace)
                        .nth(idx);
                } else {
                    m.selected = m.rows.get(idx).map(|p| p.pid);
                }
            }
        }
        if let Some(left) = header {
            if (left..w - left - 78).contains(&u) {
                let sort = [344, 288, 222, 160]
                    .iter()
                    .filter(|&&d| u >= w - left - d)
                    .count();
                m.descending = if m.sort == sort {
                    !m.descending
                } else {
                    sort >= 2
                };
                m.sort = sort;
                m.offset = 0;
                m.sort_rows();
            }
        }
        self.redraw_all(sh);
    }
}
