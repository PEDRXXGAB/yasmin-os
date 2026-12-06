use spin::Mutex;
use x86_64::instructions::interrupts;

#[derive(Clone, Copy, Debug)]
pub enum KeyEvent {
    Char(char),
    Backspace,
    Enter,
}

struct KeyboardState {
    shift: bool,
    buf: [Option<KeyEvent>; 64],
    head: usize,
    tail: usize,
}

impl KeyboardState {
    const fn new() -> Self {
        Self {
            shift: false,
            buf: [None; 64],
            head: 0,
            tail: 0,
        }
    }

    fn push(&mut self, ev: KeyEvent) {
        let next = (self.head + 1) % self.buf.len();
        if next != self.tail {
            self.buf[self.head] = Some(ev);
            self.head = next;
        }
    }

    fn pop(&mut self) -> Option<KeyEvent> {
        if self.head == self.tail {
            None
        } else {
            let ev = self.buf[self.tail].take();
            self.tail = (self.tail + 1) % self.buf.len();
            ev
        }
    }

    fn has_pending(&self) -> bool {
        self.head != self.tail
    }
}

static KEYBOARD: Mutex<KeyboardState> = Mutex::new(KeyboardState::new());

/// Chamado pela interrupcao de hardware IRQ1 (ultrarrapido, sem alocacoes)
pub fn handle_scancode(sc: u8) {
    let mut kb = KEYBOARD.lock();

    // Shift pressionado / solto
    match sc {
        0x2A | 0x36 => { kb.shift = true; return; }
        0xAA | 0xB6 => { kb.shift = false; return; }
        _ => {}
    }

    // Ignora eventos de tecla solta (bit 7 = 1)
    if (sc & 0x80) != 0 {
        return;
    }

    let event = match sc {
        0x0E => Some(KeyEvent::Backspace),
        0x1C => Some(KeyEvent::Enter),
        0x39 => Some(KeyEvent::Char(' ')),
        _ => scancode_to_char(sc, kb.shift).map(KeyEvent::Char),
    };

    if let Some(ev) = event {
        kb.push(ev);
    }
}

pub fn pop_event() -> Option<KeyEvent> {
    interrupts::without_interrupts(|| KEYBOARD.lock().pop())
}

pub fn has_event() -> bool {
    interrupts::without_interrupts(|| KEYBOARD.lock().has_pending())
}

fn scancode_to_char(sc: u8, shift: bool) -> Option<char> {
    let c = match (sc, shift) {
        (0x02, false) => '1', (0x02, true) => '!',
        (0x03, false) => '2', (0x03, true) => '@',
        (0x04, false) => '3', (0x05, false) => '4',
        (0x06, false) => '5', (0x06, true) => '%',
        (0x07, false) => '6', (0x08, false) => '7',
        (0x09, false) => '8', (0x0A, false) => '9',
        (0x0A, true)  => '(', (0x0B, false) => '0',
        (0x0B, true)  => ')',
        (0x0C, false) => '-', (0x0C, true) => '_',
        (0x0D, false) => '=', (0x0D, true) => '+',
        (0x10, _) => 'Q', (0x11, _) => 'W', (0x12, _) => 'E', (0x13, _) => 'R',
        (0x14, _) => 'T', (0x15, _) => 'Y', (0x16, _) => 'U', (0x17, _) => 'I',
        (0x18, _) => 'O', (0x19, _) => 'P',
        (0x1A, _) => '[', (0x1B, _) => ']',
        (0x1E, _) => 'A', (0x1F, _) => 'S', (0x20, _) => 'D', (0x21, _) => 'F',
        (0x22, _) => 'G', (0x23, _) => 'H', (0x24, _) => 'J', (0x25, _) => 'K',
        (0x26, _) => 'L',
        (0x27, false) => ';', (0x27, true) => ':',
        (0x2B, false) => '\\', (0x2B, true) => '|',
        (0x2C, _) => 'Z', (0x2D, _) => 'X', (0x2E, _) => 'C', (0x2F, _) => 'V',
        (0x30, _) => 'B', (0x31, _) => 'N', (0x32, _) => 'M',
        (0x33, false) => ',', (0x33, true) => '<',
        (0x34, false) => '.', (0x34, true) => '>',
        (0x35, false) => '/', (0x35, true) => '?',
        _ => return None,
    };
    Some(c)
}
