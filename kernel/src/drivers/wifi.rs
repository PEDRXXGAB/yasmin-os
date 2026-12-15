//! Read-only Wi-Fi and battery readings supplied by scripts/wifi_bridge.py over a dedicated QEMU UART.
use alloc::{string::String, vec::Vec};
use x86_64::instructions::port::Port;

#[derive(Clone)]
pub struct Network {
    pub ssid: String,
    pub signal: u8,
    pub connected: bool,
}

#[derive(Default, PartialEq, Copy, Clone)]
pub enum State {
    #[default]
    Idle,
    Loading,
    Ready,
    Unavailable,
    Failed,
}

#[derive(Clone, Copy, Default)]
pub enum Battery {
    #[default]
    Unknown,
    Absent,
    Reading {
        percent: u8,
        source: u8,
    },
}

#[derive(Default)]
pub struct Wifi {
    pub rows: Vec<Network>,
    pub state: State,
    pub started: u64,
    pub battery: Battery,
    pub querying_power: bool,
    supported: Option<bool>,
    pending: Vec<Network>,
    line: Vec<u8>,
    header: bool,
}

const COM: u16 = 0x2f8;
fn read(port: u16) -> u8 {
    unsafe { Port::<u8>::new(port).read() }
}
fn write(port: u16, b: u8) {
    unsafe { Port::<u8>::new(port).write(b) }
}

// Check QEMU's opt-in marker before touching COM2. Ordinary hardware and
// guests booted without the bridge never send a request to a serial device.
fn available() -> bool {
    if !super::pci::devices_snapshot()
        .iter()
        .any(|p| matches!(p.vendor_id, 0x1234 | 0x1af4 | 0x1b36))
    {
        return false;
    }
    let select = |key: u16| unsafe { Port::<u16>::new(0x510).write(key) };
    let byte = || read(0x511);
    select(0);
    if !b"QEMU".iter().all(|&b| b == byte()) {
        return false;
    }
    select(0x19);
    let n = u32::from_be_bytes(core::array::from_fn(|_| byte()));
    for _ in 0..n.min(512) {
        let item: [u8; 64] = core::array::from_fn(|_| byte());
        if item[8..].starts_with(b"opt/yasmin/wifi\0") {
            select(u16::from_be_bytes([item[4], item[5]]));
            return byte() == b'1';
        }
    }
    false
}

impl Wifi {
    pub fn refresh(&mut self, tick: u64) {
        self.request(tick, false);
    }
    pub fn request(&mut self, tick: u64, power: bool) {
        if self.state == State::Loading {
            return;
        }
        self.started = tick;
        self.querying_power = power;
        if !*self.supported.get_or_insert_with(available) {
            self.state = State::Unavailable;
            return;
        }
        write(COM + 1, 0);
        write(COM + 3, 0x80);
        write(COM, 1);
        write(COM + 1, 0);
        write(COM + 3, 3);
        write(COM + 2, 7);
        write(COM + 4, 3);
        self.state = State::Loading;
        self.header = false;
        self.pending.clear();
        self.line.clear();
        for &byte in if power { b"YBP?\n" } else { b"YWN?\n" } {
            write(COM, byte);
        }
    }
    pub fn poll(&mut self, tick: u64) -> bool {
        if self.state != State::Loading {
            return false;
        }
        for _ in 0..256 {
            if read(COM + 5) & 1 == 0 {
                break;
            }
            let b = read(COM);
            if b != b'\n' {
                if self.line.len() < 112 {
                    self.line.push(b);
                }
                continue;
            }
            if self.querying_power {
                if self.line.starts_with(b"YBP") {
                    self.battery = match self.line.as_slice() {
                        b"YBP-" => Battery::Absent,
                        line => parse_battery(line).unwrap_or_default(),
                    };
                    self.state = State::Ready;
                    return true;
                }
                self.line.clear();
                continue;
            }
            match self.line.as_slice() {
                b"YWN1" => {
                    self.header = true;
                    self.pending.clear();
                }
                b"YWN1!" => {
                    self.state = State::Failed;
                    self.rows.clear();
                    return true;
                }
                b"." if self.header => {
                    core::mem::swap(&mut self.rows, &mut self.pending);
                    self.state = State::Ready;
                    return true;
                }
                line if self.header && self.pending.len() < 64 => {
                    if let Some(row) = parse(line) {
                        self.pending.push(row);
                    }
                }
                _ => {}
            }
            self.line.clear();
        }
        if tick.saturating_sub(self.started) > 1200 {
            self.state = State::Failed;
            if self.querying_power {
                self.battery = Battery::Unknown;
            } else {
                self.rows.clear();
            }
            return true;
        }
        false
    }
}
fn parse(line: &[u8]) -> Option<Network> {
    let mut fields = core::str::from_utf8(line).ok()?.splitn(3, ' ');
    let connected = match fields.next()? {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    let signal = fields.next()?.parse::<u8>().ok()?;
    let ssid = fields.next()?;
    if ssid.is_empty() || ssid.chars().any(char::is_control) || signal > 100 {
        return None;
    }
    Some(Network {
        ssid: ssid.into(),
        signal,
        connected,
    })
}

fn parse_battery(line: &[u8]) -> Option<Battery> {
    let (charge, mode) = core::str::from_utf8(line)
        .ok()?
        .strip_prefix("YBP ")?
        .split_once(' ')?;
    let percent = charge.parse::<u8>().ok()?;
    let source = mode.parse::<u8>().ok()?;
    (percent <= 100 && source <= 3).then_some(Battery::Reading { percent, source })
}
