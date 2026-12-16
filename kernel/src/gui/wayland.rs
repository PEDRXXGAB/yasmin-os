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
    DataSource {
        mime: String,
    },
    Pointer,
    Keyboard,
}

struct WlClient {
    id: usize,
    pid: u64,
    next_serial: u32,
    objects: Vec<(u32, WlObj)>,
    rx_buf: Vec<u8>,
    tx_events: VecDeque<u8>,
    callbacks: Vec<(u32,u32)>,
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
        }
    }

    fn set_obj(&mut self, oid: u32, obj: WlObj) {
        if let Some(e) = self.objects.iter_mut().find(|(id, _)| *id == oid) {
            e.1 = obj;
        } else if self.objects.len() < 128 {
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
        let globals: [(u32, &str, u32); 7] = [
            (1, "wl_compositor", 4),
            (2, "wl_shm", 1),
            (3, "xdg_wm_base", 3),
            (4, "wl_seat", 5),
            (5, "wl_output", 2),
            (6, "wl_data_device_manager", 3),
            (7, "wl_subcompositor", 1),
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

struct WaylandCompositor {
    next_id: usize,
    clients: Vec<WlClient>,
}

static WAYLAND: Mutex<WaylandCompositor> = Mutex::new(WaylandCompositor {
    next_id: 1,
    clients: Vec::new(),
});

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
                        (3, _) | (_, "xdg_wm_base") => cli.set_obj(new_id, WlObj::XdgWmBase),
                        (4, _) | (_, "wl_seat") => {
                            cli.set_obj(new_id, WlObj::Seat);
                            let mut p = Vec::new();
                            WlClient::push_u32(&mut p, 3); // pointer | keyboard
                            cli.push_event(new_id, 0, &p);
                        }
                        (5, _) | (_, "wl_output") => {
                            cli.set_obj(new_id, WlObj::Output);
                            // wl_output::mode (opcode 1): flags=3 (current|preferred), 1280x800 @ 60000mHz
                            let mut pm = Vec::new();
                            WlClient::push_u32(&mut pm, 3);
                            WlClient::push_u32(&mut pm, 1280);
                            WlClient::push_u32(&mut pm, 800);
                            WlClient::push_u32(&mut pm, 60000);
                            cli.push_event(new_id, 1, &pm);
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
                (WlObj::Subsurface{..}|WlObj::Subcompositor|WlObj::Surface{..},0)=>{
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
                    // Envia xdg_surface::configure(serial)
                    let serial = cli.next_serial;
                    cli.next_serial += 1;
                    let mut p = Vec::new();
                    WlClient::push_u32(&mut p, serial);
                    cli.push_event(new_id, 0, &p);
                }
                // xdg_surface::get_toplevel(new_id)
                (WlObj::XdgSurface { surface_id }, 1) => {
                    let new_id = rd_u32(&payload, 0);
                    cli.set_obj(new_id, WlObj::XdgToplevel { surface_id });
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
                }
                (WlObj::DataSource { .. }, 0) => {
                    let (mime, _) = rd_str(&payload, 0);
                    cli.set_obj(obj_id, WlObj::DataSource { mime });
                }
                // wl_pointer::set_cursor(serial, surface, hot_x, hot_y)
                (WlObj::Pointer, 0) => {}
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
                // wl_surface::attach(buffer_id, x, y)
                (WlObj::Surface { win_slot, title, .. }, 1) => {
                    let buf_id = rd_u32(&payload, 0);
                    cli.set_obj(obj_id, WlObj::Surface {
                        win_slot,
                        attached_buf: if buf_id != 0 { Some(buf_id) } else { None },
                        title,
                    });
                }
                (WlObj::Surface{..},3)=>cli.callbacks.push((obj_id,rd_u32(&payload,0))),
                (WlObj::Surface {win_slot,attached_buf,title},6)=>{
                    let child=cli.objects.iter().find_map(|(_,obj)|match obj{
                        WlObj::Subsurface{child,parent,x,y} if *child==obj_id=>Some((*parent,*x,*y)),
                        _=>None,
                    });
                    if let Some(buf_id)=attached_buf {
                        if let Some(WlObj::Buffer{pool_id,offset,width,height,stride})=cli.get_obj(buf_id){
                            let slot=if let Some((parent,_,_))=child{
                                match cli.get_obj(parent){Some(WlObj::Surface{win_slot,..})=>win_slot,_=>None}
                            }else if win_slot.is_some(){win_slot}else{
                                let slot=app_host::create_window_for_pid(cli.pid,false,&title,width,height);
                                if let Some(ws)=slot{sched::with_current_mut(|p|p.win_slot=Some(ws));}
                                slot
                            };
                            cli.set_obj(obj_id,WlObj::Surface{win_slot:slot,attached_buf:None,title});
                            if let (Some(ws),Some(WlObj::ShmPool{memfd:Some(handle),..}))=(slot,cli.get_obj(pool_id)){
                                commits.push((ws,offset,width,height,stride,handle,child));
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
    for (ws, offset, width, height, stride, handle,child) in commits {
        let total = offset.saturating_add(stride.saturating_mul(height));
        let mapped_info = {
            let g = handle.lock();
            if let OpenFileKind::MemFd { ref data, mapped_vaddr, size, .. } = g.kind {
                if mapped_vaddr != 0 && total <= size {
                    (Some(mapped_vaddr), None)
                } else if total <= data.len() {
                    (None, Some(data[offset..total].to_vec()))
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            }
        };

        if let (Some(vaddr), _) = mapped_info {
            let need = stride.saturating_mul(height).min(4 * 1264 * 740);
            if let Some(bytes) = uaccess::read_bytes(vaddr + offset as u64, need) {
                if let Some((_,x,y))=child{app_host::blit_child(ws,x,y,width,height,stride,&bytes);}else{app_host::blit_xrgb(ws,width,height,stride,&bytes);}
            }
        } else if let (_, Some(bytes)) = mapped_info {
            if let Some((_,x,y))=child{app_host::blit_child(ws,x,y,width,height,stride,&bytes);}else{app_host::blit_xrgb(ws,width,height,stride,&bytes);}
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
    let surf_slot = cli.objects.iter().find_map(|(_, o)| match o {
        WlObj::Surface { win_slot: Some(ws), .. } => Some(*ws),
        _ => None,
    });
    if let Some(ws) = surf_slot {
        while let Some(ev) = app_host::pop_event(ws) {
            let now_ms = (crate::arch::idt::ticks() * 10) as u32;
            match ev {
                app_host::AppEvent::MouseMove { x, y, .. } => {
                    if let Some(pid_obj) = ptr_id {
                        let mut p = Vec::new();
                        WlClient::push_u32(&mut p, now_ms);
                        WlClient::push_u32(&mut p, (x as u32) << 8); // wl_fixed_t (24.8)
                        WlClient::push_u32(&mut p, (y as u32) << 8);
                        cli.push_event(pid_obj, 2, &p); // wl_pointer::motion
                    }
                }
                app_host::AppEvent::MouseDown { x, y } => {
                    if let Some(pid_obj) = ptr_id {
                        let mut pm = Vec::new();
                        WlClient::push_u32(&mut pm, now_ms);
                        WlClient::push_u32(&mut pm, (x as u32) << 8);
                        WlClient::push_u32(&mut pm, (y as u32) << 8);
                        cli.push_event(pid_obj, 2, &pm);
                        let serial = cli.next_serial;
                        cli.next_serial += 1;
                        let mut pb = Vec::new();
                        WlClient::push_u32(&mut pb, serial);
                        WlClient::push_u32(&mut pb, now_ms);
                        WlClient::push_u32(&mut pb, 0x110); // BTN_LEFT
                        WlClient::push_u32(&mut pb, 1);     // WL_POINTER_BUTTON_STATE_PRESSED
                        cli.push_event(pid_obj, 3, &pb);    // wl_pointer::button
                    }
                }
                app_host::AppEvent::KeyChar(ch) => {
                    if let Some(kid_obj) = kbd_id {
                        let serial = cli.next_serial;
                        cli.next_serial += 1;
                        let mut pk = Vec::new();
                        WlClient::push_u32(&mut pk, serial);
                        WlClient::push_u32(&mut pk, now_ms);
                        WlClient::push_u32(&mut pk, ch as u32);
                        WlClient::push_u32(&mut pk, 1); // WL_KEYBOARD_KEY_STATE_PRESSED
                        cli.push_event(kid_obj, 3, &pk); // wl_keyboard::key
                    }
                }
                app_host::AppEvent::Quit => {}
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

pub fn client_has_events(client_id: usize) -> bool {
    let wl = WAYLAND.lock();
    wl.clients.iter().find(|c| c.id == client_id).map_or(false, |c| !c.tx_events.is_empty())
}
