use spin::Mutex;
use x86_64::instructions::interrupts;

#[derive(Clone, Copy, Debug)]
pub enum KeyEvent {
    Char(char),
    Backspace,
    Enter,
    Tab,
    ShiftTab,
    Escape,
    /// Alt+Tab pressionado (cada Tab extra com Alt segurado gera outro AltTab)
    AltTab,
    /// Alt solto (confirma a selecao do seletor Alt+Tab)
    AltReleased,
    /// Win+Tab pressionado (abre/avança o WinFlip 3D)
    WinTab,
    /// Win+L pressionado (bloqueia a sessao -> Tela de Login)
    WinL,
    /// Win+R pressionado (abre caixa Executar...)
    WinR,
    /// Win+E pressionado (abre Explorador de Arquivos)
    WinE,
    /// Win+D pressionado (mostra / restaura Area de Trabalho)
    WinD,
    WinX,
    WinZ,
    SystemMenu,
    TaskView,
    EmojiPanel,
    KeyboardLayoutMenu,
    WidgetsMenu,
    /// Tecla Win solta apos Win+Tab (confirma a janela no Flip 3D)
    WinReleased,
    /// Tecla Windows (abre/fecha o Menu Iniciar)
    WinKey,
    /// Ctrl+L (foca barra de endereco do Explorador)
    FocusAddress,
    /// Ctrl+C / Ctrl+V (Area de Transferencia Global)
    CtrlC,
    CtrlV,
    History,
    Snip,
    RunCode,
    SaveAs,
    OpenFile,
    NewTab,
    NextTab,
    CloseTab,
    NewCode,
    UndoDelete,
    /// PrintScreen (Captura de tela BMP)
    PrintScreen,
    /// Setas Cima / Baixo (historico do Terminal)
    Up,
    Down,
    /// Ctrl+Shift+Esc (Gerenciador de Tarefas Estilo Vista)
    CtrlShiftEsc,
    /// F11: snapshot agregado de telemetria de desempenho na serial
    PerfDump,
    /// Ctrl+Alt+S: Seletor Instantaneo de Interface (Aero / Aurora / Hyper / Tablet)
    ShellSwitcher,
    /// Win+G: HUD de Desempenho Flutuante (CPU, RAM, RX/TX, Slab, Tickless)
    PerfHud,
}

struct KeyboardState {
    shift: bool,
    caps: bool,
    num_lock: bool,
    scroll_lock: bool,
    alt: bool,
    ctrl: bool,
    win: bool,
    win_used: bool,
    e0: bool,
    abnt2: bool,
    dead: Option<char>,
    scan: u8,
    buf: [Option<(KeyEvent,u8,u8)>; 64],
    head: usize,
    tail: usize,
}

impl KeyboardState {
    const fn new() -> Self {
        Self {
            shift: false,
            caps: false,
            num_lock: false,
            scroll_lock: false,
            alt: false,
            ctrl: false,
            win: false,
            win_used: false,
            e0: false,
            abnt2: true,
            dead: None,
            scan: 0,
            buf: [None; 64],
            head: 0,
            tail: 0,
        }
    }

    #[inline]
    fn led_mask(&self) -> u8 {
        (self.scroll_lock as u8) | ((self.num_lock as u8) << 1) | ((self.caps as u8) << 2)
    }

    fn push(&mut self, ev: KeyEvent) {
        let next = (self.head + 1) % self.buf.len();
        if next != self.tail {
            self.buf[self.head] = Some((ev,self.scan,self.shift as u8 | ((self.ctrl as u8)<<2) | ((self.alt as u8)<<3)));
            self.head = next;
        }
    }

    fn pop(&mut self) -> Option<(KeyEvent,u8,u8)> {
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

fn sync_ps2_leds(mask: u8) {
    use x86_64::instructions::port::Port;
    unsafe {
        let mut status: Port<u8> = Port::new(0x64);
        let mut data: Port<u8> = Port::new(0x60);
        for _ in 0..10_000u32 {
            if (status.read() & 0x02) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        data.write(0xED); // Set/Reset LEDs command
        for _ in 0..10_000u32 {
            if (status.read() & 0x02) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        data.write(mask & 0x07);
    }
}

pub fn handle_scancode(sc: u8) {
    let mut kb = KEYBOARD.lock();
    if sc == 0xE0 {
        kb.e0 = true;
        return;
    }
    kb.scan = if kb.e0 { match sc {
        0x47=>102,0x48=>103,0x49=>104,0x4b=>105,0x4d=>106,0x4f=>107,0x50=>108,0x51=>109,0x52=>110,0x53=>111,_=>0
    }} else { sc };
    let extended = kb.e0;
    kb.e0 = false;

    // Teclas estendidas (prefixo 0xE0): AltGr, Windows esquerda/direita, Enter do teclado numerico
    if extended {
        match sc {
            0x38 => kb.alt = true,
            0xB8 => {
                kb.alt = false;
                kb.push(KeyEvent::AltReleased);
            }
            0x5B | 0x5C => {
                if !kb.win {
                    kb.win = true;
                    kb.win_used = false;
                }
            }
            0xDB | 0xDC => {
                kb.win = false;
                if kb.win_used {
                    kb.push(KeyEvent::WinReleased);
                } else {
                    kb.push(KeyEvent::WinKey);
                }
                kb.win_used = false;
            }
            0x1C => kb.push(KeyEvent::Enter),
            0x37 => kb.push(KeyEvent::PrintScreen),
            0x47 | 0x49 | 0x4b | 0x4d | 0x4f | 0x51..=0x53 => kb.push(KeyEvent::Char(0 as char)),
            0x48 => kb.push(KeyEvent::Up),
            0x50 => kb.push(KeyEvent::Down),
            0x1D => kb.ctrl = true,
            0x9D => kb.ctrl = false,
            _ => {}
        }
        return;
    }

    match sc {
        0x2A | 0x36 => { kb.shift = true; return; }
        0xAA | 0xB6 => { kb.shift = false; return; }
        0x1D => { kb.ctrl = true; return; }
        0x9D => { kb.ctrl = false; return; }
        0x3A => {
            kb.caps = !kb.caps;
            let mask = kb.led_mask();
            drop(kb);
            sync_ps2_leds(mask);
            return;
        }
        0x45 => {
            kb.num_lock = !kb.num_lock;
            let mask = kb.led_mask();
            drop(kb);
            sync_ps2_leds(mask);
            return;
        }
        0x46 => {
            kb.scroll_lock = !kb.scroll_lock;
            let mask = kb.led_mask();
            drop(kb);
            sync_ps2_leds(mask);
            return;
        }
        0x38 => { kb.alt = true; return; }
        0xB8 => {
            kb.alt = false;
            kb.push(KeyEvent::AltReleased);
            return;
        }
        _ => {}
    }
    if (sc & 0x80) != 0 {
        return;
    }

    let upper = kb.shift ^ kb.caps;
    let event = match sc {
        0x0E => { kb.dead = None; Some(KeyEvent::Backspace) }
        0x1C => { kb.dead = None; Some(KeyEvent::Enter) }
        0x0F if kb.win && kb.ctrl => { kb.win_used = true; Some(KeyEvent::TaskView) }
        0x0F if kb.win => { kb.win_used = true; Some(KeyEvent::WinTab) }
        0x26 if kb.win => { kb.win_used = true; Some(KeyEvent::WinL) }
        0x13 if kb.win => { kb.win_used = true; Some(KeyEvent::WinR) }
        0x12 if kb.win => { kb.win_used = true; Some(KeyEvent::WinE) }
        0x20 if kb.win => { kb.win_used = true; Some(KeyEvent::WinD) }
        0x2D if kb.win => { kb.win_used = true; Some(KeyEvent::WinX) }
        0x2C if kb.win => { kb.win_used = true; Some(KeyEvent::WinZ) }
        0x34 if kb.win => { kb.win_used = true; Some(KeyEvent::EmojiPanel) }
        0x11 if kb.win => { kb.win_used = true; Some(KeyEvent::WidgetsMenu) }
        0x39 if kb.win => { kb.win_used = true; Some(KeyEvent::KeyboardLayoutMenu) }
        0x39 if kb.alt => Some(KeyEvent::SystemMenu),
        0x2f if kb.win => { kb.win_used = true; Some(KeyEvent::History) }
        0x22 if kb.win => { kb.win_used = true; Some(KeyEvent::PerfHud) }
        0x1F if kb.ctrl && kb.alt => Some(KeyEvent::ShellSwitcher),
        0x1f if kb.win && kb.shift => { kb.win_used = true; Some(KeyEvent::Snip) }
        0x1f if kb.win => { kb.win_used = true; Some(KeyEvent::WinR) }
        0x14 if kb.ctrl => Some(KeyEvent::NewTab),
        0x0f if kb.ctrl => Some(KeyEvent::NextTab),
        0x11 if kb.ctrl => Some(KeyEvent::CloseTab),
        0x18 if kb.ctrl => Some(KeyEvent::OpenFile),
        0x3c => Some(KeyEvent::SaveAs),
        0x3f => Some(KeyEvent::RunCode),
        0x31 if kb.ctrl => Some(KeyEvent::NewCode),
        0x2c if kb.ctrl => Some(KeyEvent::UndoDelete),
        0x26 if kb.ctrl => Some(KeyEvent::FocusAddress),
        0x2E if kb.ctrl => Some(KeyEvent::CtrlC),
        0x2F if kb.ctrl => Some(KeyEvent::CtrlV),
        0x0F if kb.alt => Some(KeyEvent::AltTab),
        0x0F if kb.shift => Some(KeyEvent::ShiftTab),
        0x0F => Some(KeyEvent::Tab),
        0x01 if kb.ctrl && kb.shift => { kb.dead = None; Some(KeyEvent::CtrlShiftEsc) }
        0x57 => Some(KeyEvent::PerfDump),
        0x01 => { kb.dead = None; Some(KeyEvent::Escape) }
        0x39 => {
            if let Some(d) = kb.dead.take() {
                Some(KeyEvent::Char(d))
            } else {
                Some(KeyEvent::Char(' '))
            }
        }
        _ => {
            if kb.abnt2 {
                // Dead keys do teclado ABNT2: 0x1A ('´' / '`'), 0x28 ('~' / '^')
                if sc == 0x1A {
                    let dk = if kb.shift { '`' } else { '\'' };
                    if kb.dead == Some(dk) {
                        kb.dead = None;
                        Some(KeyEvent::Char(dk))
                    } else {
                        kb.dead = Some(dk);
                        None
                    }
                } else if sc == 0x28 {
                    let dk = if kb.shift { '^' } else { '~' };
                    if kb.dead == Some(dk) {
                        kb.dead = None;
                        Some(KeyEvent::Char(dk))
                    } else {
                        kb.dead = Some(dk);
                        None
                    }
                } else if let Some(ch) = scancode_to_char_abnt2(sc, kb.shift, upper) {
                    if let Some(dk) = kb.dead.take() {
                        if let Some(comp) = compose_dead_key(dk, ch) {
                            Some(KeyEvent::Char(comp))
                        } else {
                            kb.push(KeyEvent::Char(dk));
                            Some(KeyEvent::Char(ch))
                        }
                    } else {
                        Some(KeyEvent::Char(ch))
                    }
                } else {
                    None
                }
            } else {
                scancode_to_char(sc, kb.shift, upper).map(KeyEvent::Char)
            }
        }
    };
    if let Some(ev) = event {
        kb.push(ev);
    }
}

pub fn set_abnt2(enabled: bool) {
    interrupts::without_interrupts(|| {
        let mut kb = KEYBOARD.lock();
        kb.abnt2 = enabled;
        kb.dead = None;
    });
}

pub fn is_abnt2() -> bool {
    interrupts::without_interrupts(|| KEYBOARD.lock().abnt2)
}

fn compose_dead_key(dead: char, base: char) -> Option<char> {
    match (dead, base) {
        ('\'', 'a') => Some('á'), ('\'', 'A') => Some('Á'),
        ('\'', 'e') => Some('é'), ('\'', 'E') => Some('É'),
        ('\'', 'i') => Some('í'), ('\'', 'I') => Some('Í'),
        ('\'', 'o') => Some('ó'), ('\'', 'O') => Some('Ó'),
        ('\'', 'u') => Some('ú'), ('\'', 'U') => Some('Ú'),
        ('`', 'a') => Some('à'), ('`', 'A') => Some('À'),
        ('~', 'a') => Some('ã'), ('~', 'A') => Some('Ã'),
        ('~', 'o') => Some('õ'), ('~', 'O') => Some('Õ'),
        ('^', 'a') => Some('â'), ('^', 'A') => Some('Â'),
        ('^', 'e') => Some('ê'), ('^', 'E') => Some('Ê'),
        ('^', 'o') => Some('ô'), ('^', 'O') => Some('Ô'),
        _ => None,
    }
}

fn scancode_to_char_abnt2(sc: u8, shift: bool, upper: bool) -> Option<char> {
    match sc {
        0x27 => return Some(if upper { 'Ç' } else { 'ç' }),
        0x29 => return Some(if shift { '"' } else { '\'' }),
        0x1B => return Some(if shift { '{' } else { '[' }),
        0x2B => return Some(if shift { '}' } else { ']' }),
        0x35 => return Some(if shift { ':' } else { ';' }),
        0x56 => return Some(if shift { '|' } else { '\\' }),
        0x73 => return Some(if shift { '?' } else { '/' }),
        0x07 if shift => return Some('¨'),
        _ => {}
    }
    scancode_to_char(sc, shift, upper)
}

pub fn pop_event() -> Option<(KeyEvent,u8,u8)> {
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
