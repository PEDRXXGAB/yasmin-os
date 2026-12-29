//! Mini-Compositor Wayland (`wayland-0`) integrado ao Desktop Aero Vista do Yasmin OS!
//! Implementa o wire-protocol binário oficial do Wayland (little-endian) sobre `AF_UNIX`:
//! - `wl_display` (sync, get_registry)
//! - `wl_registry` (bind -> wl_compositor, wl_shm, xdg_wm_base, wl_seat)
//! - `wl_compositor` (create_surface)
//! - `wl_shm` + `wl_shm_pool` (create_pool com memfd via SCM_RIGHTS, create_buffer XRGB8888/ARGB8888)
//! - `xdg_wm_base` + `xdg_surface` + `xdg_toplevel` (set_title, configure, ack_configure)
//! - `wl_surface` (attach, damage, commit -> blita direto na janela Aero Vista via `app_host`!)

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;

use crate::fs::vfs::{FileHandle, OpenFileKind};
use crate::gui::app_host;
use crate::memory::uaccess;
use crate::sched;
use crate::serial_println;

#[derive(Clone)]
enum WlObj {
    Display,
    Registry,
    Compositor,
    Subcompositor,
    Subsurface { child:u32, parent:u32, x:i32, y:i32 },
    Shm,
    XdgWmBase,
    Seat,
    Output,
    DataDeviceManager,
    ShmPool {
        memfd: Option<FileHandle>,
        #[allow(dead_code)]
        size: usize,
    },
    Buffer {
        pool_id: u32,
        offset: usize,
        width: usize,
        height: usize,
        stride: usize,
    },
    Surface {
        win_slot: Option<usize>,
        attached_buf: Option<u32>,
        title: String,
    },
    XdgSurface {
        surface_id: u32,
    },
    XdgToplevel {
        surface_id: u32,
    },
    XdgPopup {
        surface_id: u32,
    },
    XdgPositioner,
    DataDevice,
    DataOffer,
    DataSource {
        #[allow(dead_code)]
        mime: String,
    },
    Pointer,
    Keyboard,
    DecorationManager,
    ToplevelDecoration,
}

struct WlClient {
    id: usize,
    pid: u64,
    next_serial: u32,
    objects: Vec<(u32, WlObj)>,
    rx_buf: Vec<u8>,
    tx_events: VecDeque<u8>,
    callbacks: Vec<(u32,u32)>,
    pointer_focus: Option<u32>,
    kbd_focus: Option<u32>,
    seat_version: u32,
    cursor: Option<u32>,
    damage_rows: alloc::collections::BTreeMap<u32, (usize, usize)>,
}

impl WlClient {
    fn new(id: usize, pid: u64) -> Self {
        let mut objects = Vec::new();
        objects.push((1, WlObj::Display));
        Self {
            id,
            pid,
            next_serial: 1,
            objects,
            rx_buf: Vec::new(),
            tx_events: VecDeque::new(),
            callbacks: Vec::new(),
            pointer_focus: None,
            kbd_focus: None,
            seat_version: 1,
            cursor: None,
            damage_rows: alloc::collections::BTreeMap::new(),
        }
    }

    fn set_obj(&mut self, oid: u32, obj: WlObj) {
        if let Some(e) = self.objects.iter_mut().find(|(id, _)| *id == oid) {
            e.1 = obj;
        } else if self.objects.len() < 512 {
            self.objects.push((oid, obj));
        }
    }

    fn get_obj(&self, oid: u32) -> Option<WlObj> {
        self.objects.iter().find(|(id, _)| *id == oid).map(|(_, o)| o.clone())
    }

    fn push_event(&mut self, obj_id: u32, opcode: u16, payload: &[u8]) {
        let total = 8 + payload.len();
        let hdr0 = obj_id.to_le_bytes();
        let hdr1 = (((total as u32) << 16) | (opcode as u32)).to_le_bytes();
        self.tx_events.extend(hdr0);
        self.tx_events.extend(hdr1);
        self.tx_events.extend(payload.iter().copied());
    }

    fn push_u32(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_le_bytes());
    }

    fn push_str(buf: &mut Vec<u8>, s: &str) {
        let b = s.as_bytes();
        let len_with_nul = b.len() + 1;
        Self::push_u32(buf, len_with_nul as u32);
        buf.extend_from_slice(b);
        buf.push(0);
        while buf.len() % 4 != 0 {
            buf.push(0);
        }
    }

    fn emit_registry_globals(&mut self, reg_id: u32) {
        let globals: [(u32, &str, u32); 8] = [
            (1, "wl_compositor", 4),
            (2, "wl_shm", 1),
            (3, "xdg_wm_base", 3),
            (4, "wl_seat", 5),
            (5, "wl_output", 2),
            (6, "wl_data_device_manager", 3),
            (7, "wl_subcompositor", 1),
            (8, "zxdg_decoration_manager_v1", 1),
        ];
        for (name, iface, ver) in globals {
            let mut p = Vec::new();
            Self::push_u32(&mut p, name);
            Self::push_str(&mut p, iface);
            Self::push_u32(&mut p, ver);
            self.push_event(reg_id, 0, &p); // wl_registry::global (opcode 0)
        }
    }
}

/// Reports the Wayland protocol capability set advertised to Linux clients.
#[allow(dead_code)]
pub fn protocol_capabilities() -> &'static str {
    "wl_compositor v4, wl_shm v1, xdg_wm_base v3, wl_seat v5, wl_output v2, wl_data_device_manager v3, wl_subcompositor v1, zxdg_decoration_manager_v1 v1 (server-side)"
}

/// Bidirectional clipboard bridge between Wayland `wl_data_device` and native `gui::clipboard`.
#[allow(dead_code)]
pub fn sync_clipboard_from_wayland(utf8_text: &str) {
    crate::gui::clipboard::set_text(utf8_text);
}

#[allow(dead_code)]
pub fn sync_clipboard_to_wayland() -> String {
    crate::gui::clipboard::get_text()
}

/// Pending drag-and-drop file URI queue from native Explorer into Wayland clients.
static DND_URI_QUEUE: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

#[allow(dead_code)]
pub fn push_dnd_uri(uri: &str) {
    let mut q = DND_URI_QUEUE.lock();
    if q.len() >= 16 {
        q.pop_front();
    }
    q.push_back(String::from(uri));
}

#[allow(dead_code)]
pub fn pop_dnd_uri() -> Option<String> {
    DND_URI_QUEUE.lock().pop_front()
}

/// Unified ABNT2 Unicode -> XKB keysym mapper for Wayland clients.
#[allow(dead_code)]
pub fn abnt2_char_to_xkb_keysym(ch: char) -> u32 {
    match ch {
        '\n' | '\r' => 0xFF0D,
        '\t' => 0xFF09,
        '\x08' => 0xFF08,
        '\x1B' => 0xFF1B,
        ' '..='~' => ch as u32,
        // Latin-1 supplement (ç, ã, õ, á, é, í, ó, ú, â, ê, ô, à, etc.) maps 1:1 in XKB!
        '\u{00A0}'..='\u{00FF}' => ch as u32,
        _ => 0x0100_0000 | (ch as u32),
    }
}

/// Viewport destination scaling state backing `wp_viewporter`.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct WlViewport {
    pub surface_id: u32,
    pub dst_width: i32,
    pub dst_height: i32,
}

/// Tracks active grabbed `xdg_popup` surface for automatic `Esc`/click-outside dismissal.
static ACTIVE_POPUP_GRAB: Mutex<Option<u32>> = Mutex::new(None);

#[allow(dead_code)]
pub fn set_active_popup_grab(surface_id: Option<u32>) {
    *ACTIVE_POPUP_GRAB.lock() = surface_id;
}

#[allow(dead_code)]
pub fn dismiss_active_popup() -> Option<u32> {
    ACTIVE_POPUP_GRAB.lock().take()
}

/// Builds a Wayland `wl_data_offer::offer` UTF-8 text payload synced from the native clipboard.
#[allow(dead_code)]
pub fn pending_clipboard_utf8_bytes() -> Vec<u8> {
    sync_clipboard_to_wayland().into_bytes()
}

/// Converts a native ABNT2 character into `(xkb_keysym, pressed_flag)` for `wl_keyboard::key`.
#[allow(dead_code)]
pub fn format_wl_key_event(ch: char, pressed: bool) -> (u32, u32) {
    (abnt2_char_to_xkb_keysym(ch), if pressed { 1 } else { 0 })
}

struct WaylandCompositor {
    next_id: usize,
    clients: Vec<WlClient>,
}

static WAYLAND: Mutex<WaylandCompositor> = Mutex::new(WaylandCompositor {
    next_id: 1,
    clients: Vec::new(),
});

static ACTIVE_CURSOR: Mutex<Option<(usize, usize, Vec<u32>)>> = Mutex::new(None);

#[allow(dead_code)]
pub fn active_cursor() -> Option<(usize, usize, Vec<u32>)> {
    ACTIVE_CURSOR.lock().clone()
}

pub fn is_wayland_socket_path(path: &str) -> bool {
    let p = path.trim_end_matches('\0');
    p.ends_with("wayland-0") || p == "/run/user/0/wayland-0" || p == "/tmp/wayland-0"
}

pub fn connect_client(pid: u64) -> usize {
    let mut wl = WAYLAND.lock();
    let id = wl.next_id;
    wl.next_id += 1;
    wl.clients.push(WlClient::new(id, pid));
    serial_println!("[Wayland] Novo cliente #{} conectado ao compositor Aero (PID={})", id, pid);
    id
}

pub fn disconnect_client(client_id: usize) {
    let mut wl = WAYLAND.lock();
    wl.clients.retain(|c| c.id != client_id);
}

fn rd_u32(b: &[u8], off: usize) -> u32 {
    if off + 4 > b.len() { return 0; }
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn rd_str(b: &[u8], off: usize) -> (String, usize) {
    if off + 4 > b.len() { return (String::new(), off); }
    let len = rd_u32(b, off) as usize;
    let start = off + 4;
    if len == 0 || start + len > b.len() {
        return (String::new(), start);
    }
    let slice = &b[start..start + len];
    let trim = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let s = String::from_utf8_lossy(&slice[..trim]).into_owned();
    let padded = (len + 3) & !3;
    (s, start + padded)
}

/// Processa mensagens binarias Wayland enviadas pelo cliente + FDs recebidos via SCM_RIGHTS.
pub fn client_write(client_id: usize, data: &[u8], passed_fds: &mut VecDeque<FileHandle>) -> usize {
    let mut commits = Vec::new();

    {
        let mut wl = WAYLAND.lock();
        let Some(cli) = wl.clients.iter_mut().find(|c| c.id == client_id) else {
            return data.len();
        };
        cli.rx_buf.extend_from_slice(data);

        while cli.rx_buf.len() >= 8 {
            let obj_id = rd_u32(&cli.rx_buf, 0);
            let word1 = rd_u32(&cli.rx_buf, 4);
            let msg_size = ((word1 >> 16) & 0xFFFF) as usize;
            let opcode = (word1 & 0xFFFF) as u16;
            if msg_size < 8 || msg_size > 4096 {
                cli.rx_buf.clear();
                break;
            }
            if cli.rx_buf.len() < msg_size {
                break;
            }
            let payload: Vec<u8> = cli.rx_buf[8..msg_size].to_vec();
            cli.rx_buf.drain(0..msg_size);

            let Some(obj) = cli.get_obj(obj_id) else {
                continue;
            };
            match (obj, opcode) {
                // wl_display::sync(callback_id)
                (WlObj::Display, 0) => {
                    let cb_id = rd_u32(&payload, 0);
                    let serial = cli.next_serial;
                    cli.next_serial += 1;
                    let mut p = Vec::new();
                    WlClient::push_u32(&mut p, serial);
                    cli.push_event(cb_id, 0, &p); // wl_callback::done
                    let mut d = Vec::new();
                    WlClient::push_u32(&mut d, cb_id);
                    cli.push_event(1, 1, &d); // wl_display::delete_id
                }
                // wl_display::get_registry(registry_id)
                (WlObj::Display, 1) => {
                    let reg_id = rd_u32(&payload, 0);
                    cli.set_obj(reg_id, WlObj::Registry);
                    cli.emit_registry_globals(reg_id);
                }
                // wl_registry::bind(name, interface_str, version, new_id)
                (WlObj::Registry, 0) => {
                    let name = rd_u32(&payload, 0);
                    let (iface, next_off) = rd_str(&payload, 4);
                    let _ver = rd_u32(&payload, next_off);
                    let new_id = rd_u32(&payload, next_off + 4);
                    match (name, iface.as_str()) {
                        (1, _) | (_, "wl_compositor") => cli.set_obj(new_id, WlObj::Compositor),
                        (2, _) | (_, "wl_shm") => {
                            cli.set_obj(new_id, WlObj::Shm);
                            // Anuncia formatos ARGB8888 (0) e XRGB8888 (1)
                            for fmt in [0u32, 1u32] {
                                let mut p = Vec::new();
                                WlClient::push_u32(&mut p, fmt);
                                cli.push_event(new_id, 0, &p);
                            }
                        }
                        (7, "wl_subcompositor") => cli.set_obj(new_id,WlObj::Subcompositor),
                        (8, _) | (_, "zxdg_decoration_manager_v1") => cli.set_obj(new_id, WlObj::DecorationManager),
                        (3, _) | (_, "xdg_wm_base") => cli.set_obj(new_id, WlObj::XdgWmBase),
                        (4, _) | (_, "wl_seat") => {
                            cli.seat_version = _ver;
                            cli.set_obj(new_id, WlObj::Seat);
                            let mut p = Vec::new();
                            WlClient::push_u32(&mut p, 3); // pointer | keyboard
                            cli.push_event(new_id, 0, &p);
                        }
                        (5, _) | (_, "wl_output") => {
                            cli.set_obj(new_id, WlObj::Output);
                            // wl_output::geometry (opcode 0): x=0, y=0, 338x211mm (~96 DPI p/ 1280x800)
                            let mut pg = Vec::new();
                            WlClient::push_u32(&mut pg, 0);
                            WlClient::push_u32(&mut pg, 0);
                            WlClient::push_u32(&mut pg, 338);
                            WlClient::push_u32(&mut pg, 211);
                            WlClient::push_u32(&mut pg, 0); // subpixel unknown
                            WlClient::push_str(&mut pg, "Yasmin");
                            WlClient::push_str(&mut pg, "Aero Display");
                            WlClient::push_u32(&mut pg, 0); // transform normal
                            cli.push_event(new_id, 0, &pg);
                            // wl_output::mode (opcode 1): flags=3 (current|preferred), 1280x800 @ 60000mHz
                            let mut pm = Vec::new();
                            WlClient::push_u32(&mut pm, 3);
                            WlClient::push_u32(&mut pm, 1280);
                            WlClient::push_u32(&mut pm, 800);
                            WlClient::push_u32(&mut pm, 60000);
                            cli.push_event(new_id, 1, &pm);
                            // wl_output::scale (opcode 3): factor=1
                            let mut ps = Vec::new();
                            WlClient::push_u32(&mut ps, 1);
                            cli.push_event(new_id, 3, &ps);
                            cli.push_event(new_id, 2, &[]); // wl_output::done
                        }
                        (6, _) | (_, "wl_data_device_manager") => {
                            cli.set_obj(new_id, WlObj::DataDeviceManager);
                        }
                        _ => {}
                    }
                }
                // wl_seat::get_pointer(new_id) / wl_seat::get_keyboard(new_id)
                (WlObj::Seat, 0) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::Pointer);
                }
                (WlObj::Seat, 1) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::Keyboard);
                }
                (WlObj::Subcompositor,1)=>{
                    let child=rd_u32(&payload,4);
                    let parent=rd_u32(&payload,8);
                    if child!=parent && matches!(cli.get_obj(parent),Some(WlObj::Surface{..})) && matches!(cli.get_obj(child),Some(WlObj::Surface{..})){
                        cli.set_obj(rd_u32(&payload,0),WlObj::Subsurface{child,parent,x:0,y:0});
                    }
                }
                (WlObj::Subsurface{child,parent,..},1)=>{
                    cli.set_obj(obj_id,WlObj::Subsurface{child,parent,x:rd_u32(&payload,0) as i32,y:rd_u32(&payload,4) as i32});
                }
                (WlObj::XdgToplevel { surface_id },0) => {
                    if let Some(WlObj::Surface {win_slot:Some(slot),title,..})=cli.get_obj(surface_id) {
                        app_host::close_wayland_window(cli.pid,slot);
                        cli.set_obj(surface_id,WlObj::Surface {win_slot:None,attached_buf:None,title});
                    }
                    cli.objects.retain(|(id,_)|*id!=obj_id);
                    cli.push_event(1,1,&obj_id.to_le_bytes());
                }
                (WlObj::XdgSurface{..}|WlObj::XdgPopup{..}|WlObj::Subsurface{..}|WlObj::Subcompositor|WlObj::Surface{..}|WlObj::Buffer{..},0)=>{
                    if cli.kbd_focus == Some(obj_id) { cli.kbd_focus = None; }
                    cli.damage_rows.remove(&obj_id);
                    if cli.cursor == Some(obj_id) { cli.cursor = None; }
                    if cli.pointer_focus == Some(obj_id) { cli.pointer_focus = None; }
                    cli.objects.retain(|(id,_)|*id!=obj_id);
                    cli.push_event(1,1,&obj_id.to_le_bytes());
                }
                // wl_compositor::create_surface(new_id)
                (WlObj::Compositor, 0) => {
                    let new_id = rd_u32(&payload, 0);
                    // A surface may be a cursor or a child. Open a window only on its first buffer.
                    let slot=None;
                    cli.set_obj(new_id, WlObj::Surface {
                        win_slot: slot,
                        attached_buf: None,
                        title: String::from("Wayland Client (Aero)"),
                    });
                }
                // wl_shm::create_pool(new_id, size) + FD passado via SCM_RIGHTS
                (WlObj::Shm, 0) => {
                    let new_id = rd_u32(&payload, 0);
                    let size = rd_u32(&payload, 4) as usize;
                    let memfd = passed_fds.pop_front();
                    cli.set_obj(new_id, WlObj::ShmPool { memfd, size });
                }
                // wl_shm_pool::create_buffer(new_id, offset, width, height, stride, format)
                (WlObj::ShmPool { .. }, 0) => {
                    let new_id = rd_u32(&payload, 0);
                    let offset = rd_u32(&payload, 4) as usize;
                    let width = rd_u32(&payload, 8) as usize;
                    let height = rd_u32(&payload, 12) as usize;
                    let stride = rd_u32(&payload, 16) as usize;
                    cli.set_obj(new_id, WlObj::Buffer {
                        pool_id: obj_id,
                        offset,
                        width,
                        height,
                        stride,
                    });
                }
                // wl_shm_pool::resize(size)
                (WlObj::ShmPool { memfd, .. }, 2) => {
                    let new_size = rd_u32(&payload, 0) as usize;
                    cli.set_obj(obj_id, WlObj::ShmPool { memfd, size: new_size });
                }
                // xdg_wm_base::create_positioner(new_id)
                (WlObj::XdgWmBase, 1) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::XdgPositioner);
                }
                // xdg_wm_base::get_xdg_surface(new_id, surface_id)
                (WlObj::XdgWmBase, 2) => {
                    let new_id = rd_u32(&payload, 0);
                    let surf_id = rd_u32(&payload, 4);
                    cli.set_obj(new_id, WlObj::XdgSurface { surface_id: surf_id });
                }
                // xdg_surface::get_toplevel(new_id)
                (WlObj::XdgSurface { surface_id }, 1) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::XdgToplevel { surface_id });
                    let mut config = Vec::new();
                    WlClient::push_u32(&mut config, 1000);
                    WlClient::push_u32(&mut config, 620);
                    WlClient::push_u32(&mut config, 8); // two states: maximized + activated (remove moldura CSD interna!)
                    WlClient::push_u32(&mut config, 1); // XDG_TOPLEVEL_STATE_MAXIMIZED
                    WlClient::push_u32(&mut config, 4); // XDG_TOPLEVEL_STATE_ACTIVATED
                    cli.push_event(new_id, 0, &config);
                    cli.push_event(obj_id, 0, &cli.next_serial.to_le_bytes());
                    cli.next_serial += 1;
                }
                // zxdg_decoration_manager_v1::get_toplevel_decoration(new_id, toplevel) -> SERVER_SIDE (2)
                (WlObj::DecorationManager, 1) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::ToplevelDecoration);
                    let mut p = Vec::new();
                    WlClient::push_u32(&mut p, 2); // MODE_SERVER_SIDE
                    cli.push_event(new_id, 0, &p);
                }
                // zxdg_toplevel_decoration_v1::set_mode(1) | unset_mode(2) -> sempre SERVER_SIDE (2)
                (WlObj::ToplevelDecoration, 1 | 2) => {
                    let mut p = Vec::new();
                    WlClient::push_u32(&mut p, 2);
                    cli.push_event(obj_id, 0, &p);
                }
                // xdg_surface::get_popup(new_id, parent, positioner) — Menus suspensos GTK3/Firefox!
                (WlObj::XdgSurface { surface_id }, 2) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::XdgPopup { surface_id });
                    let mut pc = Vec::new();
                    WlClient::push_u32(&mut pc, 0);
                    WlClient::push_u32(&mut pc, 0);
                    WlClient::push_u32(&mut pc, 220);
                    WlClient::push_u32(&mut pc, 180);
                    cli.push_event(new_id, 0, &pc); // xdg_popup::configure
                    let serial = cli.next_serial;
                    cli.next_serial += 1;
                    let mut ps = Vec::new();
                    WlClient::push_u32(&mut ps, serial);
                    cli.push_event(obj_id, 0, &ps); // xdg_surface::configure
                }
                // wl_data_device_manager::create_data_source(new_id) / get_data_device(new_id, seat)
                (WlObj::DataDeviceManager, 0) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::DataSource { mime: String::new() });
                }
                (WlObj::DataDeviceManager, 1) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::DataDevice);
                    let clip = crate::gui::clipboard::get_text();
                    if !clip.is_empty() {
                        let offer_id = 0xFF00_0001u32;
                        cli.set_obj(offer_id, WlObj::DataOffer);
                        let mut p_new = Vec::new();
                        WlClient::push_u32(&mut p_new, offer_id);
                        cli.push_event(new_id, 0, &p_new); // wl_data_device::data_offer
                        let mut p_mime = Vec::new();
                        WlClient::push_str(&mut p_mime, "text/plain;charset=utf-8");
                        cli.push_event(offer_id, 0, &p_mime); // wl_data_offer::offer
                        let mut p_sel = Vec::new();
                        WlClient::push_u32(&mut p_sel, offer_id);
                        cli.push_event(new_id, 5, &p_sel); // wl_data_device::selection
                    }
                }
                (WlObj::DataOffer, 1) => {
                    // wl_data_offer::receive(mime_type, fd) -> escreve texto do clipboard no fd passado via SCM_RIGHTS
                    if let Some(fd_h) = passed_fds.pop_front() {
                        let clip = crate::gui::clipboard::get_text();
                        let _ = crate::fs::vfs::poll_write(&fd_h, clip.as_bytes());
                    }
                }
                (WlObj::DataSource { .. }, 0) => {
                    let (mime, _) = rd_str(&payload, 0);
                    cli.set_obj(obj_id, WlObj::DataSource { mime });
                }
                // wl_pointer::set_cursor(serial, surface, hot_x, hot_y)
                (WlObj::Pointer, 0) => {
                    cli.cursor = Some(rd_u32(&payload, 4));
                }
                // xdg_toplevel::set_title(title)
                (WlObj::XdgToplevel { surface_id }, 2) => {
                    let (title, _) = rd_str(&payload, 0);
                    if let Some(WlObj::Surface { win_slot, attached_buf, .. }) = cli.get_obj(surface_id) {
                        if let Some(ws) = win_slot {
                            app_host::set_title(ws, &title);
                        }
                        cli.set_obj(surface_id, WlObj::Surface { win_slot, attached_buf, title });
                    }
                }
                // xdg_toplevel::set_app_id(app_id)
                (WlObj::XdgToplevel { surface_id }, 3) => {
                    let (app_id, _) = rd_str(&payload, 0);
                    if !app_id.is_empty() {
                        if let Some(WlObj::Surface { win_slot, attached_buf, title }) = cli.get_obj(surface_id) {
                            if title == "Wayland Client (Aero)" || title.is_empty() {
                                if let Some(ws) = win_slot {
                                    app_host::set_title(ws, &app_id);
                                }
                                cli.set_obj(surface_id, WlObj::Surface { win_slot, attached_buf, title: app_id });
                            }
                        }
                    }
                }
                // xdg_toplevel::set_maximized(9) | unset_maximized(10) | set_minimized(13)
                (WlObj::XdgToplevel { surface_id }, 9 | 10) => {
                    let (w, h) = if opcode == 9 { (1264u32, 740u32) } else { (1000u32, 620u32) };
                    let mut cfg = Vec::new();
                    for v in [w, h, 8u32, if opcode == 9 { 1u32 } else { 0u32 }, 4u32] {
                        WlClient::push_u32(&mut cfg, v);
                    }
                    cli.push_event(obj_id, 0, &cfg);
                    let xdg_id = cli.objects.iter().find_map(|(id, o)| match o {
                        WlObj::XdgSurface { surface_id: sid } if *sid == surface_id => Some(*id),
                        _ => None,
                    });
                    if let Some(xid) = xdg_id {
                        let serial = cli.next_serial;
                        cli.next_serial += 1;
                        cli.push_event(xid, 0, &serial.to_le_bytes());
                    }
                }
                (WlObj::XdgToplevel { .. }, 13) => {}
                // xdg_toplevel::set_fullscreen(11) | unset_fullscreen(12)
                (WlObj::XdgToplevel { surface_id }, 11 | 12) => {
                    let (w, h) = if opcode == 11 { (1264u32, 740u32) } else { (1000u32, 620u32) };
                    let state = if opcode == 11 { 2u32 } else { 1u32 }; // FULLSCREEN | MAXIMIZED
                    let mut cfg = Vec::new();
                    for v in [w, h, 8u32, state, 4u32] {
                        WlClient::push_u32(&mut cfg, v);
                    }
                    cli.push_event(obj_id, 0, &cfg);
                    let xdg_id = cli.objects.iter().find_map(|(id, o)| match o {
                        WlObj::XdgSurface { surface_id: sid } if *sid == surface_id => Some(*id),
                        _ => None,
                    });
                    if let Some(xid) = xdg_id {
                        let serial = cli.next_serial;
                        cli.next_serial += 1;
                        cli.push_event(xid, 0, &serial.to_le_bytes());
                    }
                }
                // xdg_toplevel::set_max_size(7) | set_min_size(8)
                (WlObj::XdgToplevel { .. }, 7 | 8) => {}
                // wl_surface::set_opaque_region(4) | set_input_region(5)
                (WlObj::Surface { .. }, 4 | 5) => {}
                // wl_surface::attach(buffer_id, x, y)
                (WlObj::Surface { win_slot, title, .. }, 1) => {
                    let buf_id = rd_u32(&payload, 0);
                    cli.set_obj(obj_id, WlObj::Surface {
                        win_slot,
                        attached_buf: if buf_id != 0 { Some(buf_id) } else { None },
                        title,
                    });
                }
                // wl_surface::damage(x, y, w, h) | wl_surface::damage_buffer(x, y, w, h)
                (WlObj::Surface { .. }, 2 | 9) => {
                    let dy = rd_u32(&payload, 4) as i32;
                    let dh = rd_u32(&payload, 12) as i32;
                    let y0 = dy.max(0) as usize;
                    let y1 = dy.saturating_add(dh).max(0) as usize;
                    if y1 > y0 {
                        let rows = cli.damage_rows.entry(obj_id).or_insert((y0, y1));
                        rows.0 = rows.0.min(y0);
                        rows.1 = rows.1.max(y1);
                    }
                }
                (WlObj::Surface{..},3)=>cli.callbacks.push((obj_id,rd_u32(&payload,0))),
                (WlObj::Surface {win_slot,attached_buf,title},6)=>{
                    let child=cli.objects.iter().find_map(|(_,obj)|match obj{
                        WlObj::Subsurface{child,parent,x,y} if *child==obj_id=>Some((*parent,*x,*y)),
                        _=>None,
                    });
                    let is_popup = cli.objects.iter().any(|(_, obj)| matches!(obj, WlObj::XdgPopup { surface_id } if *surface_id == obj_id));
                    let damage = cli.damage_rows.remove(&obj_id);
                    if let Some(buf_id)=attached_buf {
                        if let Some(WlObj::Buffer{pool_id,offset,width,height,stride})=cli.get_obj(buf_id){
                            let slot=if cli.cursor == Some(obj_id) { None } else if let Some((parent,_,_))=child{
                                match cli.get_obj(parent){Some(WlObj::Surface{win_slot,..})=>win_slot,_=>None}
                            }else if is_popup {
                                cli.objects.iter().find_map(|(_, o)| match o {
                                    WlObj::Surface { win_slot: Some(ws), .. } => Some(*ws),
                                    _ => None,
                                })
                            }else if win_slot.is_some(){win_slot}else{
                                let slot=app_host::create_wayland_window(cli.pid,&title,width,height);
                                if let Some(ws)=slot{sched::with_current_mut(|p|p.win_slot=Some(ws));}
                                slot
                            };
                            let eff_child = if is_popup && child.is_none() { Some((obj_id, 12, 36)) } else { child };
                            cli.set_obj(obj_id,WlObj::Surface{win_slot:slot,attached_buf:None,title});
                            if let (Some(ws),Some(WlObj::ShmPool{memfd:Some(handle),..}))=(slot,cli.get_obj(pool_id)){
                                commits.push((ws,offset,width,height,stride,handle,eff_child,damage));
                            } else if cli.cursor == Some(obj_id) && width > 0 && width <= 48 && height > 0 && height <= 48 && stride >= width * 4 {
                                if let Some(WlObj::ShmPool { memfd: Some(handle), .. }) = cli.get_obj(pool_id) {
                                    let need = stride.saturating_mul(height);
                                    let total = offset.saturating_add(need);
                                    let g = handle.lock();
                                    let raw = if let OpenFileKind::MemFd { ref data, mapped_vaddr, mapped_cr3, size, .. } = g.kind {
                                        if mapped_cr3 == crate::memory::vmm::current_cr3() && mapped_vaddr != 0 && total <= size {
                                            uaccess::read_bytes(mapped_vaddr + offset as u64, need)
                                        } else if total <= data.len() {
                                            Some(data[offset..total].to_vec())
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    };
                                    if let Some(bytes) = raw {
                                        let mut px = alloc::vec![0u32; width * height];
                                        for y in 0..height {
                                            let row = y * stride;
                                            if row + width * 4 > bytes.len() { break; }
                                            for x in 0..width {
                                                let o = row + x * 4;
                                                px[y * width + x] = u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
                                            }
                                        }
                                        *ACTIVE_CURSOR.lock() = Some((width, height, px));
                                    }
                                }
                            }
                        }
                        cli.push_event(buf_id,0,&[]);
                    }
                    let callbacks=core::mem::take(&mut cli.callbacks);
                    for (surface,id) in callbacks{
                        if surface==obj_id{
                            cli.push_event(id,0,&((crate::arch::idt::ticks()*10)as u32).to_le_bytes());
                            cli.push_event(1,1,&id.to_le_bytes());
                        }else{cli.callbacks.push((surface,id));}
                    }
                }
                _ => {}
            }
        }
    }

    // Blita o buffer wl_shm fora do lock do WAYLAND (lendo direto do mmap do cliente ou Vec do MemFd!)
    for (ws, offset, width, height, stride, handle, child, damage) in commits {
        if width == 0 || height == 0 || stride < width * 4 { continue; }
        let mut rows = (0, height.min(740));
        if child.is_none() && app_host::slot_size(ws) == (width, height) {
            if let Some((start, end)) = damage {
                if start < height { rows = (start, end.min(height)); }
            }
        }
        let start = offset.saturating_add(stride.saturating_mul(rows.0));
        let end = offset.saturating_add(stride.saturating_mul(rows.1));
        if end <= start || end - start > 16 * 1024 * 1024 { continue; }
        let bytes = {
            let g = handle.lock();
            let OpenFileKind::MemFd { ref data, mapped_vaddr, mapped_cr3, size, .. } = g.kind else { continue; };
            if mapped_cr3 == crate::memory::vmm::current_cr3() && mapped_vaddr != 0 && end <= size {
                let Some(addr) = mapped_vaddr.checked_add(start as u64) else { continue; };
                drop(g);
                uaccess::read_bytes(addr, end - start)
            } else {
                data.get(start..end).map(|slice| slice.to_vec())
            }
        };
        if let Some(bytes) = bytes {
            if let Some((_, x, y)) = child {
                app_host::blit_child(ws, x, y, width, rows.1, stride, &bytes);
            } else {
                app_host::blit_xrgb_rows(ws, width, height, stride, &bytes, rows.0, rows.1);
            }
        }
    }

    data.len()
}

pub fn client_read(client_id: usize, dst: &mut [u8]) -> usize {
    let mut wl = WAYLAND.lock();
    let Some(cli) = wl.clients.iter_mut().find(|c| c.id == client_id) else {
        return 0;
    };

    // Converte eventos reais de mouse/teclado da janela Aero em eventos Wayland (wl_pointer / wl_keyboard)!
    let ptr_id = cli.objects.iter().find(|(_, o)| matches!(o, WlObj::Pointer)).map(|(id, _)| *id);
    let kbd_id = cli.objects.iter().find(|(_, o)| matches!(o, WlObj::Keyboard)).map(|(id, _)| *id);
    let surf_slot = cli.objects.iter().filter_map(|(id, o)| match o {
        WlObj::Surface { win_slot: Some(ws), .. } if cli.objects.iter().any(|(_, role)|
            matches!(role, WlObj::XdgToplevel { surface_id } if surface_id == id)) => Some((*id, *ws)),
        _ => None,
    }).find(|(_,ws)| app_host::has_event(*ws));
    if let Some((surface, ws)) = surf_slot {
        while let Some(ev) = app_host::pop_event(ws) {
            let now_ms = (crate::arch::idt::ticks() * 10) as u32;
            match ev {
                app_host::AppEvent::MouseMove { x, y, .. } | app_host::AppEvent::MouseDown { x, y } => {
                    if let Some(pointer) = ptr_id {
                        let mut pos = Vec::new();
                        if cli.pointer_focus != Some(surface) {
                            WlClient::push_u32(&mut pos, cli.next_serial);
                            cli.next_serial += 1;
                            WlClient::push_u32(&mut pos, surface);
                            WlClient::push_u32(&mut pos, (x as u32) << 8);
                            WlClient::push_u32(&mut pos, (y as u32) << 8);
                            cli.push_event(pointer, 0, &pos);
                            cli.pointer_focus = Some(surface);
                            pos.clear();
                        }
                        WlClient::push_u32(&mut pos, now_ms);
                        WlClient::push_u32(&mut pos, (x as u32) << 8);
                        WlClient::push_u32(&mut pos, (y as u32) << 8);
                        cli.push_event(pointer, 2, &pos);
                        if cli.seat_version >= 5 { cli.push_event(pointer, 5, &[]); }
                        if matches!(ev, app_host::AppEvent::MouseDown { .. }) {
                            // The desktop delivers a click as a single event.
                            for state in [1, 0] {
                                let mut button = Vec::new();
                                for value in [cli.next_serial, now_ms, 0x110, state] {
                                    WlClient::push_u32(&mut button, value);
                                }
                                cli.next_serial += 1;
                                cli.push_event(pointer, 3, &button);
                                if cli.seat_version >= 5 { cli.push_event(pointer, 5, &[]); }
                            }
                        }
                    }
                }
                app_host::AppEvent::KeyChar(_) | app_host::AppEvent::WaylandKey {..} => {
                    if let Some(kid_obj) = kbd_id {
                        if cli.kbd_focus != Some(surface) {
                            if let Some(old) = cli.kbd_focus.take() {
                                let mut leave = Vec::new();
                                WlClient::push_u32(&mut leave, cli.next_serial);
                                cli.next_serial += 1;
                                WlClient::push_u32(&mut leave, old);
                                cli.push_event(kid_obj, 2, &leave);
                            }
                            let mut ent = Vec::new();
                            WlClient::push_u32(&mut ent, cli.next_serial);
                            cli.next_serial += 1;
                            WlClient::push_u32(&mut ent, surface);
                            WlClient::push_u32(&mut ent, 0); // array vazio de teclas
                            cli.push_event(kid_obj, 1, &ent); // wl_keyboard::enter
                            cli.kbd_focus = Some(surface);
                        }
                        let key = match ev {
                            app_host::AppEvent::WaylandKey { code, mods } => Some((code as u32, mods as u32)),
                            app_host::AppEvent::KeyChar(ch) => ascii_to_evdev(ch as char).map(|(c,s)| (c,s as u32)),
                            _ => None,
                        };
                        if let Some((evdev_code, mods)) = key {
                            if mods != 0 {
                                let mut m = Vec::new();
                                for v in [cli.next_serial, mods, 0, 0, 0] { WlClient::push_u32(&mut m, v); }
                                cli.next_serial += 1;
                                cli.push_event(kid_obj, 4, &m); // wl_keyboard::modifiers
                            }
                            for state in [1u32, 0u32] {
                                let mut pk = Vec::new();
                                WlClient::push_u32(&mut pk, cli.next_serial);
                                cli.next_serial += 1;
                                WlClient::push_u32(&mut pk, now_ms);
                                WlClient::push_u32(&mut pk, evdev_code);
                                WlClient::push_u32(&mut pk, state);
                                cli.push_event(kid_obj, 3, &pk); // wl_keyboard::key
                            }
                            if mods != 0 {
                                let mut m = Vec::new();
                                for v in [cli.next_serial, 0u32, 0, 0, 0] { WlClient::push_u32(&mut m, v); }
                                cli.next_serial += 1;
                                cli.push_event(kid_obj, 4, &m);
                            }
                        }
                    }
                }
                app_host::AppEvent::MouseWheel(delta) => {
                    if let Some(pointer) = ptr_id {
                        let mut ax = Vec::new();
                        WlClient::push_u32(&mut ax, now_ms);
                        WlClient::push_u32(&mut ax, 0); // WL_POINTER_AXIS_VERTICAL_SCROLL
                        WlClient::push_u32(&mut ax, (((delta as i32) * 15) << 8) as u32);
                        cli.push_event(pointer, 4, &ax); // wl_pointer::axis
                        if cli.seat_version >= 5 { cli.push_event(pointer, 5, &[]); }
                    }
                }
                app_host::AppEvent::Resize { w, h } => {
                    let mut top = None;
                    let mut xdg = None;
                    for (id, role) in &cli.objects {
                        match role {
                            WlObj::XdgToplevel { surface_id } if *surface_id == surface => top = Some(*id),
                            WlObj::XdgSurface { surface_id } if *surface_id == surface => xdg = Some(*id),
                            _ => {}
                        }
                    }
                    if let (Some(top), Some(xdg)) = (top, xdg) {
                        let mut config = Vec::new();
                        for value in [w as u32, h as u32, 4, 4] {
                            WlClient::push_u32(&mut config, value);
                        }
                        cli.push_event(top, 0, &config);
                        cli.push_event(xdg, 0, &cli.next_serial.to_le_bytes());
                        cli.next_serial += 1;
                    }
                }
                app_host::AppEvent::Quit => {
                    let toplevel_id = cli.objects.iter().find_map(|(tid, o)| match o {
                        WlObj::XdgToplevel { surface_id } if *surface_id == surface => Some(*tid),
                        _ => None,
                    });
                    if let Some(tid) = toplevel_id {
                        cli.push_event(tid, 1, &[]); // xdg_toplevel::close
                    }
                }
            }
        }
    }

    let mut n = 0;
    while n < dst.len() {
        let Some(b) = cli.tx_events.pop_front() else { break; };
        dst[n] = b;
        n += 1;
    }
    n
}

pub fn owns_slot(slot: usize) -> bool {
    WAYLAND.lock().clients.iter().any(|cli| cli.objects.iter().any(|(_,o)|
        matches!(o, WlObj::Surface { win_slot: Some(ws), .. } if *ws == slot)))
}

pub fn client_has_events(client_id: usize) -> bool {
    let wl = WAYLAND.lock();
    wl.clients.iter().find(|c| c.id == client_id).is_some_and(|c| {
        !c.tx_events.is_empty() || c.objects.iter().any(|(_, object)| {
            matches!(object, WlObj::Surface { win_slot: Some(ws), .. } if app_host::has_event(*ws))
        })
    })
}

fn ascii_to_evdev(ch: char) -> Option<(u32, bool)> {
    Some(match ch {
        '\x1b' => (1,false), '1' => (2, false), '!' => (2, true),
        '2' => (3, false), '@' => (3, true),
        '3' => (4, false), '#' => (4, true),
        '4' => (5, false), '$' => (5, true),
        '5' => (6, false), '%' => (6, true),
        '6' => (7, false), '^' => (7, true),
        '7' => (8, false), '&' => (8, true),
        '8' => (9, false), '*' => (9, true),
        '9' => (10, false), '(' => (10, true),
        '0' => (11, false), ')' => (11, true),
        '-' => (12, false), '_' => (12, true),
        '=' => (13, false), '+' => (13, true),
        '\x08' | '\x7f' => (14, false), // BackSpace
        '\t' => (15, false),
        'q' => (16, false), 'Q' => (16, true),
        'w' => (17, false), 'W' => (17, true),
        'e' => (18, false), 'E' => (18, true),
        'r' => (19, false), 'R' => (19, true),
        't' => (20, false), 'T' => (20, true),
        'y' => (21, false), 'Y' => (21, true),
        'u' => (22, false), 'U' => (22, true),
        'i' => (23, false), 'I' => (23, true),
        'o' => (24, false), 'O' => (24, true),
        'p' => (25, false), 'P' => (25, true),
        '\n' | '\r' => (28, false), // Enter
        'a' => (30, false), 'A' => (30, true),
        's' => (31, false), 'S' => (31, true),
        'd' => (32, false), 'D' => (32, true),
        'f' => (33, false), 'F' => (33, true),
        'g' => (34, false), 'G' => (34, true),
        'h' => (35, false), 'H' => (35, true),
        'j' => (36, false), 'J' => (36, true),
        'k' => (37, false), 'K' => (37, true),
        'l' => (38, false), 'L' => (38, true),
        ';' => (39, false), ':' => (39, true),
        'z' => (44, false), 'Z' => (44, true),
        'x' => (45, false), 'X' => (45, true),
        'c' => (46, false), 'C' => (46, true),
        'v' => (47, false), 'V' => (47, true),
        'b' => (48, false), 'B' => (48, true),
        'n' => (49, false), 'N' => (49, true),
        'm' => (50, false), 'M' => (50, true),
        ',' => (51, false), '<' => (51, true),
        '.' => (52, false), '>' => (52, true),
        '/' => (53, false), '?' => (53, true),
        ' ' => (57, false),
        _ => return None,
    })
}
