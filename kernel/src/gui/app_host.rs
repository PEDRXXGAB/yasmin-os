use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use spin::Mutex;

use crate::gui::font::ArialFont;
use crate::gui::gfx::{blend_u32, pack_rgb24};

pub const MAX_APP_WINDOWS: usize = 6;

#[derive(Clone, Copy)]
pub enum AppEvent {
    Quit,
    MouseDown { x: u16, y: u16 },
    MouseMove { x: u16, y: u16, left_down: bool },
    KeyChar(u8),
    WaylandKey { code: u8, mods: u8 },
    MouseWheel(i8),
    Resize { w: u16, h: u16 },
}

pub struct AppWindowSlot {
    pub active: bool,
    pub pending_open: bool,
    pub pending_close: bool,
    pub dirty: bool,
    pub close_sent: bool,
    pub pid: u64,
    pub is_windows: bool,
    pub title: String,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    pub picker_request:Option<u8>,
    pub picker_result:Option<String>,
    pub events: VecDeque<AppEvent>,
}

impl AppWindowSlot {
    const fn empty() -> Self {
        Self {
            active: false,
            pending_open: false,
            pending_close: false,
            dirty: false,
            close_sent: false,
            pid: 0,
            is_windows: false,
            title: String::new(),
            width: 0,
            height: 0,
            pixels: Vec::new(),
            picker_request:None,picker_result:None,
            events: VecDeque::new(),
        }
    }
}

struct AppWindowManager {
    font: Option<ArialFont>,
    slots: [AppWindowSlot; MAX_APP_WINDOWS],
}

static SYNC_NEEDED: AtomicBool = AtomicBool::new(false);
static PICKER_PENDING: AtomicBool = AtomicBool::new(false);
static EVENT_READY_MASK: AtomicU32 = AtomicU32::new(0);

static APP_WM: Mutex<AppWindowManager> = Mutex::new(AppWindowManager {
    font: None,
    slots: [const { AppWindowSlot::empty() }; MAX_APP_WINDOWS],
});

#[inline]
pub fn needs_compositor_sync() -> bool {
    SYNC_NEEDED.load(Ordering::Acquire)
}

#[inline]
pub fn take_sync_flag() -> bool {
    SYNC_NEEDED.swap(false, Ordering::AcqRel)
}

#[inline]
pub fn has_picker_request() -> bool {
    PICKER_PENDING.load(Ordering::Acquire)
}

#[inline]
pub fn clear_picker_pending() {
    PICKER_PENDING.store(false, Ordering::Release);
}

pub fn request_picker(slot: usize, mode: u8) {
    if slot >= MAX_APP_WINDOWS {
        return;
    }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    if s.active {
        s.picker_result = None;
        s.picker_request = Some(mode);
        PICKER_PENDING.store(true, Ordering::Release);
    }
}

#[inline]
pub fn mark_sync_needed() {
    SYNC_NEEDED.store(true, Ordering::Release);
}

pub fn create_window_for_pid(pid: u64, is_windows: bool, title: &str, w: usize, h: usize) -> Option<usize> {
    allocate_window(pid,is_windows,title,w,h,true)
}

pub fn create_wayland_window(pid:u64,title:&str,w:usize,h:usize) -> Option<usize> {
    allocate_window(pid,false,title,w,h,false)
}

fn allocate_window(pid:u64,is_windows:bool,title:&str,w:usize,h:usize,reuse:bool)->Option<usize> {
    let cw = w.clamp(220, 1264);
    let ch = h.clamp(160, 740);
    let mut wm = APP_WM.lock();

    // Reaproveita slot se o mesmo PID ja possuia janela ou pega o primeiro slot livre
    let slot_idx = (0..MAX_APP_WINDOWS)
        .find(|&i| reuse && wm.slots[i].active && wm.slots[i].pid == pid)
        .or_else(|| (0..MAX_APP_WINDOWS).find(|&i| !wm.slots[i].active && !wm.slots[i].pending_close))?;

    let s = &mut wm.slots[slot_idx];
    s.active = true;
    s.pending_open = true;
    s.pending_close = false;
    s.dirty = true;
    s.close_sent = false;
    s.pid = pid;
    s.is_windows = is_windows;
    s.title = title.to_string();
    s.width = cw;
    s.height = ch;
    s.pixels = vec![pack_rgb24(240, 245, 250); cw * ch];
    s.picker_request=None;s.picker_result=None;
    s.events.clear();
    EVENT_READY_MASK.fetch_and(!(1u32 << slot_idx), Ordering::Release);

    mark_sync_needed();
    Some(slot_idx)
}

pub fn close_wayland_window(pid:u64,slot:usize) {
    close_matching(pid,Some(slot));
}

pub fn close_windows_for_pid(pid: u64) {
    close_matching(pid,None);
}

fn close_matching(pid:u64, slot:Option<usize>) {
    let mut wm = APP_WM.lock();
    for (idx, s) in wm.slots.iter_mut().enumerate() {
        if s.active && s.pid == pid && slot.is_none_or(|i| i == idx) {
            s.active = false;
            s.pending_open = false;
            s.pending_close = true;
            s.dirty = false;
            s.events.clear();
            EVENT_READY_MASK.fetch_and(!(1u32 << idx), Ordering::Release);
            mark_sync_needed();
        }
    }
}

pub fn fill_rect(slot: usize, x: i32, y: i32, rw: i32, rh: i32, rgb: u32) {
    if slot >= MAX_APP_WINDOWS || rw <= 0 || rh <= 0 {
        return;
    }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    if !s.active || s.pixels.is_empty() {
        return;
    }
    let cw = s.width as i32;
    let ch = s.height as i32;
    let x0 = x.clamp(0, cw) as usize;
    let y0 = y.clamp(0, ch) as usize;
    let x1 = (x + rw).clamp(0, cw) as usize;
    let y1 = (y + rh).clamp(0, ch) as usize;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let w = s.width;
    let col = rgb & 0x00FF_FFFF;
    for py in y0..y1 {
        let row = py * w;
        s.pixels[row + x0..row + x1].fill(col);
    }
}

pub fn put_pixel(slot: usize, x: i32, y: i32, rgb: u32) {
    if slot >= MAX_APP_WINDOWS || x < 0 || y < 0 {
        return;
    }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    let (ux, uy) = (x as usize, y as usize);
    if s.active && ux < s.width && uy < s.height && !s.pixels.is_empty() {
        s.pixels[uy * s.width + ux] = rgb & 0x00FF_FFFF;
    }
}

pub fn draw_text(slot: usize, x: i32, y: i32, text: &str, px: u16, rgb: u32) {
    if slot >= MAX_APP_WINDOWS {
        return;
    }
    let mut wm = APP_WM.lock();
    if wm.font.is_none() {
        wm.font = ArialFont::new();
    }
    let AppWindowManager { ref mut font, ref mut slots } = *wm;
    let Some(font) = font.as_mut() else { return; };
    let s = &mut slots[slot];
    if !s.active || s.pixels.is_empty() {
        return;
    }

    let cw = s.width;
    let ch = s.height;
    let r = ((rgb >> 16) & 0xFF) as u8;
    let g = ((rgb >> 8) & 0xFF) as u8;
    let b = (rgb & 0xFF) as u8;
    let mut pen_x = x;

    for ch_c in text.chars() {
        let gl = font.get_glyph(ch_c, px);
        for gy in 0..gl.height {
            let py = y + gl.min_y + gy as i32;
            if py < 0 || py >= ch as i32 {
                continue;
            }
            let row = (py as usize) * cw;
            let g_row = gy * gl.width;
            for gx in 0..gl.width {
                let a = gl.alpha[g_row + gx];
                if a == 0 {
                    continue;
                }
                let px_i = pen_x + gl.min_x + gx as i32;
                if px_i >= 0 && px_i < cw as i32 {
                    let idx = row + px_i as usize;
                    s.pixels[idx] = blend_u32(s.pixels[idx], r, g, b, a);
                }
            }
        }
        pen_x += gl.advance;
    }
}

pub fn present(slot: usize) {
    if slot >= MAX_APP_WINDOWS {
        return;
    }
    let mut wm = APP_WM.lock();
    if wm.slots[slot].active {
        wm.slots[slot].dirty = true;
        mark_sync_needed();
    }
}

/// 100% lock-free para uso seguro dentro da ISR do Local APIC Timer sem risco de deadlock!
#[inline]
pub fn has_event(slot: usize) -> bool {
    if slot >= MAX_APP_WINDOWS {
        return false;
    }
    (EVENT_READY_MASK.load(Ordering::Acquire) & (1u32 << slot)) != 0
}

pub fn pop_event(slot: usize) -> Option<AppEvent> {
    if slot >= MAX_APP_WINDOWS {
        return None;
    }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    let ev = s.events.pop_front();
    if s.events.is_empty() {
        EVENT_READY_MASK.fetch_and(!(1u32 << slot), Ordering::Release);
    }
    ev
}

pub fn push_event(slot: usize, ev: AppEvent) -> Option<u64> {
    if slot >= MAX_APP_WINDOWS {
        return None;
    }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    if !s.active {
        return None;
    }
    // Coalesce movimentos consecutivos de mouse para manter fila enxuta e responsiva
    if matches!(ev, AppEvent::MouseMove { .. }) {
        if let Some(back) = s.events.back_mut() {
            if matches!(back, AppEvent::MouseMove { .. }) {
                *back = ev;
                EVENT_READY_MASK.fetch_or(1u32 << slot, Ordering::Release);
                return Some(s.pid);
            }
        }
    }
    if s.events.len() < 64 {
        s.events.push_back(ev);
        EVENT_READY_MASK.fetch_or(1u32 << slot, Ordering::Release);
    }
    Some(s.pid)
}

/// Retorna `Ok(pid)` para acordar o processo com `Quit`, ou `Err(pid)` se ja havia enviado `Quit`
/// (segundo clique em [ X ] forca encerramento imediato de processo travado, estilo Windows Vista!).
pub fn request_close_slot(slot: usize) -> Option<Result<u64, u64>> {
    if slot >= MAX_APP_WINDOWS {
        return None;
    }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    if !s.active {
        return None;
    }
    let pid = s.pid;
    if s.close_sent {
        Some(Err(pid))
    } else {
        s.close_sent = true;
        s.events.push_front(AppEvent::Quit);
        EVENT_READY_MASK.fetch_or(1u32 << slot, Ordering::Release);
        Some(Ok(pid))
    }
}

pub fn with_slot_mut<R>(slot: usize, f: impl FnOnce(&mut AppWindowSlot) -> R) -> Option<R> {
    if slot >= MAX_APP_WINDOWS {
        return None;
    }
    let mut wm = APP_WM.lock();
    Some(f(&mut wm.slots[slot]))
}

pub fn slot_title_and_kind(slot: usize) -> (String, bool) {
    if slot >= MAX_APP_WINDOWS {
        return (String::from("App Ring 3"), false);
    }
    let wm = APP_WM.lock();
    let s = &wm.slots[slot];
    if s.title.is_empty() {
        (String::from("App Ring 3"), s.is_windows)
    } else {
        (s.title.clone(), s.is_windows)
    }
}

pub fn write_fb0_bytes(slot: usize, byte_offset: usize, data: &[u8]) {
    if slot >= MAX_APP_WINDOWS || data.is_empty() {
        return;
    }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    if !s.active || s.pixels.is_empty() {
        return;
    }
    let start_px = byte_offset / 4;
    let total_px = s.pixels.len();
    let count = (data.len() / 4).min(total_px.saturating_sub(start_px));
    for i in 0..count {
        let o = i * 4;
        s.pixels[start_px + i] = pack_rgb24(data[o + 2], data[o + 1], data[o]);
    }
    s.dirty = true;
    mark_sync_needed();
}

pub fn set_title(slot: usize, title: &str) {
    if slot >= MAX_APP_WINDOWS || title.is_empty() { return; }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    if s.active {
        s.title = title.to_string();
        s.dirty = true;
        mark_sync_needed();
    }
}

pub fn blit_xrgb(slot: usize, bw: usize, bh: usize, stride: usize, src: &[u8]) {
    blit_xrgb_rows(slot, bw, bh, stride, src, 0, bh);
}

pub fn blit_xrgb_rows(slot: usize, bw: usize, bh: usize, stride: usize, src: &[u8], y0: usize, y1: usize) {
    if slot >= MAX_APP_WINDOWS || bw == 0 || bh == 0 || stride < bw * 4 { return; }
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    if !s.active { return; }
    let cw = bw.clamp(220, 1264);
    let ch = bh.clamp(160, 740);
    if y0 != 0 && (s.width != cw || s.height != ch) { return; }
    let mut resized = false;
    if s.width != cw || s.height != ch {
        s.width = cw;
        s.height = ch;
        s.pixels = vec![pack_rgb24(240, 245, 250); cw * ch];
        resized = true;
    }
    let copy_w = bw.min(s.width);
    let copy_h = bh.min(s.height);
    let start_y = if resized { 0 } else { y0.min(copy_h) };
    let end_y = if resized { copy_h } else { y1.min(copy_h) };
    for y in start_y..end_y {
        let srow = (y - start_y) * stride;
        if srow + copy_w * 4 > src.len() { break; }
        let drow = y * s.width;
        let dst_line = &mut s.pixels[drow..drow + copy_w];
        let src_line = &src[srow..srow + copy_w * 4];
        for (dst_px, px) in dst_line.iter_mut().zip(src_line.chunks_exact(4)) {
            *dst_px = u32::from_le_bytes([px[0], px[1], px[2], 0]);
        }
    }
    s.dirty = true;
    mark_sync_needed();
}

pub fn slot_size(slot: usize) -> (usize, usize) {
    if slot >= MAX_APP_WINDOWS { return (0, 0); }
    let wm = APP_WM.lock();
    (wm.slots[slot].width, wm.slots[slot].height)
}

pub fn resize_canvas(slot: usize, new_w: usize, new_h: usize) -> Option<u64> {
    if slot >= MAX_APP_WINDOWS { return None; }
    let cw = new_w.clamp(220, 1264);
    let ch = new_h.clamp(160, 740);
    let mut wm = APP_WM.lock();
    let s = &mut wm.slots[slot];
    if !s.active || (s.width == cw && s.height == ch) { return None; }
    s.width = cw;
    s.height = ch;
    s.pixels = vec![pack_rgb24(245, 248, 252); cw * ch];
    s.dirty = true;
    if s.events.len() < 64 {
        s.events.push_back(AppEvent::Resize { w: cw as u16, h: ch as u16 });
        EVENT_READY_MASK.fetch_or(1u32 << slot, Ordering::Release);
    }
    mark_sync_needed();
    Some(s.pid)
}

pub fn blit_child(slot:usize,x:i32,y:i32,w:usize,h:usize,stride:usize,src:&[u8]){
    if stride<w.saturating_mul(4)||stride==0{return;}
    let mut wm=APP_WM.lock();
    let Some(s)=wm.slots.get_mut(slot).filter(|s|s.active) else{return;};
    for (dy,row) in src.chunks_exact(stride).take(h).enumerate(){
        let py=(y as i64+dy as i64) as usize;
        if py>=s.height{continue;}
        for (dx,pixel) in row.chunks_exact(4).take(w).enumerate(){
            let px=(x as i64+dx as i64)as usize;
            if px<s.width{s.pixels[py*s.width+px]=pack_rgb24(pixel[2],pixel[1],pixel[0]);}
        }
    }
    s.dirty=true;
    mark_sync_needed();
}
