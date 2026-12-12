use spin::Mutex;
use x86_64::instructions::interrupts;

#[derive(Clone, Copy)]
pub struct MouseSnapshot {
    pub x: usize,
    pub y: usize,
    pub left_down: bool,
    pub left_pressed: bool,
    pub left_released: bool,
    pub right_pressed: bool,
    pub moved: bool,
    pub scroll: i8,
}

struct MouseState {
    cycle: u8,
    has_wheel: bool,
    packet: [u8; 4],
    x: usize,
    y: usize,
    max_w: usize,
    max_h: usize,
    left_down: bool,
    right_down: bool,
    left_pressed: bool,
    left_released: bool,
    right_pressed: bool,
    moved: bool,
    scroll: i8,
}

impl MouseState {
    const fn new() -> Self {
        Self {
            cycle: 0,
            has_wheel: false,
            packet: [0; 4],
            x: 320,
            y: 240,
            max_w: 1024,
            max_h: 768,
            left_down: false,
            right_down: false,
            left_pressed: false,
            left_released: false,
            right_pressed: false,
            moved: false,
            scroll: 0,
        }
    }

    fn has_pending(&self) -> bool {
        self.moved || self.left_pressed || self.left_released || self.right_pressed || self.scroll != 0
    }
}

static MOUSE: Mutex<MouseState> = Mutex::new(MouseState::new());

pub fn set_wheel_enabled(enabled: bool) {
    interrupts::without_interrupts(|| {
        let mut m = MOUSE.lock();
        m.has_wheel = enabled;
        m.cycle = 0;
    });
}

pub fn set_bounds(width: usize, height: usize) {
    interrupts::without_interrupts(|| {
        let mut m = MOUSE.lock();
        m.max_w = width.max(1);
        m.max_h = height.max(1);
        m.x = width / 2;
        m.y = height / 2;
    });
}

/// Injeta coordenadas absolutas de USB-Tablet (0..32767) sem captura de mouse!
pub fn inject_usb_tablet(buttons: u8, abs_x: u16, abs_y: u16, wheel: i8) {
    interrupts::without_interrupts(|| {
        let mut m = MOUSE.lock();
        let nx = ((abs_x as usize) * m.max_w) / 32768;
        let ny = ((abs_y as usize) * m.max_h) / 32768;
        if nx != m.x || ny != m.y {
            m.x = nx.min(m.max_w.saturating_sub(1));
            m.y = ny.min(m.max_h.saturating_sub(1));
            m.moved = true;
        }
        let left = (buttons & 1) != 0;
        let right = (buttons & 2) != 0;
        if left && !m.left_down { m.left_pressed = true; }
        if !left && m.left_down { m.left_released = true; }
        if right && !m.right_down { m.right_pressed = true; }
        m.left_down = left;
        m.right_down = right;
        if wheel != 0 {
            m.scroll = m.scroll.saturating_add(wheel);
        }
    });
}

#[allow(dead_code)]
pub fn position() -> (usize, usize) {
    interrupts::without_interrupts(|| {
        let m = MOUSE.lock();
        (m.x, m.y)
    })
}

/// Chamado pela interrupcao IRQ12 (I/O APIC GSI 12 -> Vetor 44)
pub fn handle_byte(byte: u8) {
    let mut m = MOUSE.lock();
    match m.cycle {
        0 => {
            // Bit 3 sempre e 1 no primeiro byte do pacote PS/2 padrao
            if (byte & 0x08) != 0 {
                m.packet[0] = byte;
                m.cycle = 1;
            }
        }
        1 => {
            m.packet[1] = byte;
            m.cycle = 2;
        }
        2 => {
            m.packet[2] = byte;
            if m.has_wheel {
                m.cycle = 3;
                return;
            }
            m.cycle = 0;
            apply_ps2_packet(&mut m, 0);
        }
        3 => {
            m.packet[3] = byte;
            m.cycle = 0;
            let z = (byte & 0x0F) as i8;
            let wheel = if z > 7 { z - 16 } else { z };
            apply_ps2_packet(&mut m, wheel);
        }
        _ => m.cycle = 0,
    }
}

fn apply_ps2_packet(m: &mut MouseState, wheel: i8) {
    let b0 = m.packet[0];
    if (b0 & 0xC0) != 0 {
        return;
    }
    let dx: i32 = if (b0 & 0x10) != 0 { (m.packet[1] as i32) - 256 } else { m.packet[1] as i32 };
    let dy: i32 = if (b0 & 0x20) != 0 { (m.packet[2] as i32) - 256 } else { m.packet[2] as i32 };

    let new_x = (m.x as i32 + dx).clamp(0, (m.max_w as i32) - 1) as usize;
    let new_y = (m.y as i32 - dy).clamp(0, (m.max_h as i32) - 1) as usize;

    if new_x != m.x || new_y != m.y {
        m.x = new_x;
        m.y = new_y;
        m.moved = true;
    }

    let new_left = (b0 & 0x01) != 0;
    if new_left && !m.left_down {
        m.left_pressed = true;
    } else if !new_left && m.left_down {
        m.left_released = true;
    }
    m.left_down = new_left;

    let new_right = (b0 & 0x02) != 0;
    if new_right && !m.right_down {
        m.right_pressed = true;
    }
    m.right_down = new_right;
    if wheel != 0 {
        m.scroll = m.scroll.saturating_add(wheel);
    }
}

pub fn has_event() -> bool {
    interrupts::without_interrupts(|| MOUSE.lock().has_pending())
}

/// Injeta movimento, botoes e scroll vindos de mouse USB HID (xHCI)
pub fn push_usb_delta(buttons: u8, dx: i8, dy: i8, wheel: i8) {
    interrupts::without_interrupts(|| {
        let mut m = MOUSE.lock();
        let new_x = (m.x as i32 + dx as i32).clamp(0, (m.max_w as i32) - 1) as usize;
        let new_y = (m.y as i32 + dy as i32).clamp(0, (m.max_h as i32) - 1) as usize;
        if new_x != m.x || new_y != m.y {
            m.x = new_x;
            m.y = new_y;
            m.moved = true;
        }
        let new_left = (buttons & 0x01) != 0;
        if new_left && !m.left_down {
            m.left_pressed = true;
        } else if !new_left && m.left_down {
            m.left_released = true;
        }
        m.left_down = new_left;

        let new_right = (buttons & 0x02) != 0;
        if new_right && !m.right_down {
            m.right_pressed = true;
        }
        m.right_down = new_right;
        if wheel != 0 {
            m.scroll = m.scroll.saturating_add(wheel);
        }
    });
}

pub fn poll_snapshot() -> Option<MouseSnapshot> {
    interrupts::without_interrupts(|| {
        let mut m = MOUSE.lock();
        if !m.has_pending() {
            return None;
        }
        let snap = MouseSnapshot {
            x: m.x,
            y: m.y,
            left_down: m.left_down,
            left_pressed: m.left_pressed,
            left_released: m.left_released,
            right_pressed: m.right_pressed,
            moved: m.moved,
            scroll: m.scroll,
        };
        m.moved = false;
        m.left_pressed = false;
        m.left_released = false;
        m.right_pressed = false;
        m.scroll = 0;
        Some(snap)
    })
}
