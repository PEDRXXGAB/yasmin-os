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
    caps: bool,
    buf: [Option<KeyEvent>; 64],
    head: usize,
    tail: usize,
}

impl KeyboardState {
    const fn new() -> Self {
        Self { shift: false, caps: false, buf: [None; 64], head: 0, tail: 0 }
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

pub fn handle_scancode(sc: u8) {
    let mut kb = KEYBOARD.lock();
    match sc {
        0x2A | 0x36 => { kb.shift = true; return; }
        0xAA | 0xB6 => { kb.shift = false; return; }
        0x3A => { kb.caps = !kb.caps; return; }
        _ => {}
    }
    if (sc & 0x80) != 0 {
        return;
    }

    let upper = kb.shift ^ kb.caps;
    let event = match sc {
        0x0E => Some(KeyEvent::Backspace),
        0x1C => Some(KeyEvent::Enter),
        0x39 => Some(KeyEvent::Char(' ')),
        _ => scancode_to_char(sc, kb.shift, upper).map(KeyEvent::Char),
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

fn scancode_to_char(sc: u8, shift: bool, upper: bool) -> Option<char> {
    let letter = match sc {
        0x10 => Some('q'), 0x11 => Some('w'), 0x12 => Some('e'), 0x13 => Some('r'),
        0x14 => Some('t'), 0x15 => Some('y'), 0x16 => Some('u'), 0x17 => Some('i'),
        0x18 => Some('o'), 0x19 => Some('p'),
        0x1E => Some('a'), 0x1F => Some('s'), 0x20 => Some('d'), 0x21 => Some('f'),
        0x22 => Some('g'), 0x23 => Some('h'), 0x24 => Some('j'), 0x25 => Some('k'),
        0x26 => Some('l'),
        0x2C => Some('z'), 0x2D => Some('x'), 0x2E => Some('c'), 0x2F => Some('v'),
        0x30 => Some('b'), 0x31 => Some('n'), 0x32 => Some('m'),
        _ => None,
    };
    if let Some(ch) = letter {
        return Some(if upper { ch.to_ascii_uppercase() } else { ch });
    }

    let sym = match (sc, shift) {
        (0x02, false) => '1', (0x02, true) => '!',
        (0x03, false) => '2', (0x03, true) => '@',
        (0x04, false) => '3', (0x04, true) => '#',
        (0x05, false) => '4', (0x05, true) => '$',
        (0x06, false) => '5', (0x06, true) => '%',
        (0x07, false) => '6', (0x07, true) => '^',
        (0x08, false) => '7', (0x08, true) => '&',
        (0x09, false) => '8', (0x09, true) => '*',
        (0x0A, false) => '9', (0x0A, true) => '(',
        (0x0B, false) => '0', (0x0B, true) => ')',
        (0x0C, false) => '-', (0x0C, true) => '_',
        (0x0D, false) => '=', (0x0D, true) => '+',
        (0x1A, false) => '[', (0x1A, true) => '{',
        (0x1B, false) => ']', (0x1B, true) => '}',
        (0x27, false) => ';', (0x27, true) => ':',
        (0x28, false) => '\'', (0x28, true) => '"',
        (0x2B, false) => '\\', (0x2B, true) => '|',
        (0x33, false) => ',', (0x33, true) => '<',
        (0x34, false) => '.', (0x34, true) => '>',
        (0x35, false) => '/', (0x35, true) => '?',
        _ => return None,
    };
    Some(sym)
}
