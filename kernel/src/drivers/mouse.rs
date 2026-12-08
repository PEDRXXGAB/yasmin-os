use spin::Mutex;
use x86_64::instructions::interrupts;

#[derive(Clone, Copy)]
pub struct MouseSnapshot {
    pub x: usize,
    pub y: usize,
    pub left_down: bool,
    pub left_pressed: bool,
    pub left_released: bool,
    pub moved: bool,
}

struct MouseState {
    cycle: u8,
    packet: [u8; 3],
    x: usize,
    y: usize,
    max_w: usize,
    max_h: usize,
    left_down: bool,
    left_pressed: bool,
    left_released: bool,
    moved: bool,
}

impl MouseState {
    const fn new() -> Self {
        Self {
            cycle: 0,
            packet: [0; 3],
            x: 320,
            y: 240,
            max_w: 1024,
            max_h: 768,
            left_down: false,
            left_pressed: false,
            left_released: false,
            moved: false,
        }
    }
}

static MOUSE: Mutex<MouseState> = Mutex::new(MouseState::new());

pub fn set_bounds(width: usize, height: usize) {
    interrupts::without_interrupts(|| {
        let mut m = MOUSE.lock();
        m.max_w = width.max(1);
        m.max_h = height.max(1);
        m.x = width / 2;
        m.y = height / 2;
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
            m.cycle = 0;

            let b0 = m.packet[0];
            if (b0 & 0xC0) != 0 {
                return; // Ignora overflow
            }

            let dx: i32 = if (b0 & 0x10) != 0 {
                (m.packet[1] as i32) - 256
            } else {
                m.packet[1] as i32
            };
            let dy: i32 = if (b0 & 0x20) != 0 {
                (m.packet[2] as i32) - 256
            } else {
                m.packet[2] as i32
            };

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
        }
        _ => m.cycle = 0,
    }
}

pub fn has_event() -> bool {
    interrupts::without_interrupts(|| {
        let m = MOUSE.lock();
        m.moved || m.left_pressed || m.left_released
    })
}

pub fn poll_snapshot() -> Option<MouseSnapshot> {
    interrupts::without_interrupts(|| {
        let mut m = MOUSE.lock();
        if !m.moved && !m.left_pressed && !m.left_released {
            return None;
        }
        let snap = MouseSnapshot {
            x: m.x,
            y: m.y,
            left_down: m.left_down,
            left_pressed: m.left_pressed,
            left_released: m.left_released,
            moved: m.moved,
        };
        m.moved = false;
        m.left_pressed = false;
        m.left_released = false;
        Some(snap)
    })
}
