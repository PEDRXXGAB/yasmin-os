use super::{Desktop, WindowId, WindowRect, rects_overlap};
use crate::gui::app_host::{self, MAX_APP_WINDOWS};
use crate::shell::Shell;

impl Desktop {
    /// Sincroniza aberturas, fechamentos e frames `dirty` de todas as janelas Ring 3 simultaneas!
    pub fn sync_app_windows(&mut self, sh: &Shell) {
        crate::perf::inc_sync_app_call();
        if !app_host::take_sync_flag() {
            crate::perf::inc_sync_app_noop();
            return;
        }

        let mut opened_slots = [false; MAX_APP_WINDOWS];
        let mut closed_slots = [false; MAX_APP_WINDOWS];
        let mut dirty_slots = [false; MAX_APP_WINDOWS];
        let mut dims = [(320usize, 240usize); MAX_APP_WINDOWS];

        for slot in 0..MAX_APP_WINDOWS {
            app_host::with_slot_mut(slot, |s| {
                if s.pending_close {
                    s.pending_close = false;
                    s.pixels.clear();
                    s.pixels.shrink_to_fit();
                    closed_slots[slot] = true;
                } else if s.active {
                    dims[slot] = (s.width, s.height);
                    if s.pending_open {
                        s.pending_open = false;
                        s.dirty = false;
                        opened_slots[slot] = true;
                    } else if s.dirty {
                        s.dirty = false;
                        dirty_slots[slot] = true;
                    }
                }
            });
        }

        let any_opened = opened_slots.iter().any(|&v| v);
        let any_closed = closed_slots.iter().any(|&v| v);
        let mut any_visible_dirty = false;
        for slot in 0..MAX_APP_WINDOWS {
            if dirty_slots[slot] {
                let wid = WindowId::App(slot);
                let idx = wid.index();
                if self.z_order.contains(&wid)
                    && !self.minimized[idx]
                    && self.win_workspace[idx] == self.active_workspace
                {
                    any_visible_dirty = true;
                } else {
                    dirty_slots[slot] = false;
                }
            }
        }
        if !any_opened && !any_closed && !any_visible_dirty {
            crate::perf::inc_sync_app_noop();
            return;
        }

        let mut need_full_redraw = false;

        for slot in 0..MAX_APP_WINDOWS {
            if closed_slots[slot] {
                let wid = WindowId::App(slot);
                self.begin_exit(wid,false);
                self.minimized[wid.index()] = false;
                self.maximized[wid.index()] = false;
                self.z_order.retain(|&w| w != wid);
                need_full_redraw = true;
            }
        }

        for slot in 0..MAX_APP_WINDOWS {
            if opened_slots[slot] {
                let (cw, ch) = dims[slot];
                let work_w = self.width.saturating_sub(self.sidebar_w);
                let win_w = (cw + 18).min(work_w.saturating_sub(20));
                let win_h = (ch + 40).min(self.bar_y.saturating_sub(20));
                // Posicionamento inteligente lado-a-lado estilo Windows Vista Aero!
                let (base_x, base_y) = match slot {
                    0 => (work_w.saturating_sub(win_w + 14), 16),
                    1 => (108, 16),
                    2 => (work_w.saturating_sub(win_w + 14), self.bar_y.saturating_sub(win_h + 12)),
                    _ => (150 + (slot * 42) % 240, 56 + (slot * 34) % 160),
                };
                let wx = base_x.min(work_w.saturating_sub(win_w + 8)).max(12);
                let wy = base_y.min(self.bar_y.saturating_sub(win_h + 8)).max(12);

                let wid = WindowId::App(slot);
                let idx = wid.index();
                self.clear_transition(wid);
                self.win_anim[idx]=if self.visual.reduce_motion{255}else{36};
                self.win_workspace[idx]=self.active_workspace;
                self.rects[idx] = WindowRect { x: wx, y: wy, w: win_w, h: win_h };
                self.saved_rects[idx] = self.rects[idx];
                if win_w < cw + 18 || win_h < ch + 40 {
                    self.sync_app_size(slot);
                }
                self.minimized[idx] = false;
                self.maximized[idx] = false;
                self.z_order.retain(|&w| w != wid);
                self.z_order.push(wid);
                need_full_redraw = true;
            }
        }

        if self.screen_mode != super::ScreenMode::Desktop {
            return;
        }
        if need_full_redraw
            || ((self.sidebar.gallery
                || self.menu_open
                || self.flip3d.is_some()
                || self.tray_popup.is_some()
                || self.peek_is_showing()
                || self.picker.is_some()
                || self.aero.exit.is_some())
                && any_visible_dirty)
        {
            crate::perf::inc_sync_app_redraw_all();
            self.redraw_all(sh);
            return;
        }

        // Atualiza janelas Ring 3 que desenharam novos frames (respeitando Z-order e janelas sobrepostas!)
        for slot in 0..MAX_APP_WINDOWS {
            if !dirty_slots[slot] {
                continue;
            }
            let wid = WindowId::App(slot);
            let r = self.rects[wid.index()];
            let bx = r.x + 8;
            let by = r.y + 30;
            let bw = r.w.saturating_sub(16);
            let bh = r.h.saturating_sub(38);

            // Verifica se alguma janela ACIMA no Z-order (ou Menu Iniciar / Dialogo) cobre esta janela
            let pos = self.z_order.iter().position(|&w| w == wid).unwrap_or(0);
            let covered_above = self.menu_open
                || self.dialog.is_some()
                || self.z_order[pos + 1..].iter().any(|&front_id| {
                    !self.minimized[front_id.index()]
                        && self.win_workspace[front_id.index()] == self.active_workspace
                        && {
                            let fr = self.rects[front_id.index()];
                            rects_overlap(bx, by, bw, bh, fr.x.saturating_sub(10), fr.y.saturating_sub(6), fr.w + 22, fr.h + 22)
                        }
                });

            if !covered_above {
                // Fast-path: janela no topo ou descoberta -> blit direto da area cliente!
                self.draw_app_canvas_content(slot, bx, by, bw, bh);
                self.cache_window(wid,r);
                self.present_rect(bx + 1, by + 1, bw.saturating_sub(2), bh.saturating_sub(2));
            } else {
                // Janela animando em background atras de outra janela Aero Glass -> recompoe regiao com blur real!
                self.restore_wallpaper_rect(r.x, r.y, r.w, r.h);
                self.draw_desktop_icons();
                if self.sidebar_w > 0 && r.x + r.w >= self.width.saturating_sub(self.sidebar_w) {
                    self.draw_sidebar_full();
                }
                let (order, n) = self.snapshot_z_order();
                for &id in &order[..n] {
                    if !self.minimized[id.index()] && self.win_workspace[id.index()] == self.active_workspace {
                        let wr = self.rects[id.index()];
                        if id == wid || rects_overlap(r.x, r.y, r.w, r.h, wr.x.saturating_sub(12), wr.y.saturating_sub(6), wr.w + 24, wr.h + 24) {
                            self.draw_window(id, sh);
                        }
                    }
                }
                self.draw_dialog_box();
                self.present_rect(r.x, r.y, r.w, r.h);
            }
        }
    }

    pub(super) fn draw_app_canvas_content(&mut self, slot: usize, bx: usize, by: usize, bw: usize, bh: usize) {
        let dst_w = self.width;
        let dst_h = self.height;
        app_host::with_slot_mut(slot, |s| {
            if !s.active || s.pixels.is_empty() {
                return;
            }
            let cw = s.width.min(bw.saturating_sub(2));
            let ch = s.height.min(bh.saturating_sub(2));
            let src_w = s.width;
            for row in 0..ch {
                let dst_y = by + 1 + row;
                if dst_y >= dst_h {
                    break;
                }
                let src_off = row * src_w;
                let dst_off = dst_y * dst_w + bx + 1;
                let copy_n = cw.min(dst_w.saturating_sub(bx + 1));
                self.back_buf[dst_off..dst_off + copy_n]
                    .copy_from_slice(&s.pixels[src_off..src_off + copy_n]);
            }
        });
    }

    pub fn app_client_hit(&self, slot: usize, mx: usize, my: usize) -> Option<(u16, u16)> {
        let wid = WindowId::App(slot);
        if self.minimized[wid.index()] || !self.z_order.contains(&wid) {
            return None;
        }
        let r = self.rects[wid.index()];
        let cx0 = r.x + 9;
        let cy0 = r.y + 31;
        let (cw, ch) = app_host::with_slot_mut(slot, |s| (s.width, s.height))?;
        let visible_w = cw.min(r.w.saturating_sub(18));
        let visible_h = ch.min(r.h.saturating_sub(40));
        if mx >= cx0 && mx < cx0 + visible_w && my >= cy0 && my < cy0 + visible_h {
            Some(((mx - cx0) as u16, (my - cy0) as u16))
        } else {
            None
        }
    }
}
