//! Read-only Wi-Fi and battery readings supplied by scripts/wifi_bridge.py over a dedicated QEMU UART.
use alloc::{string::String, vec::Vec};
use x86_64::instructions::port::Port;

/// Abstract wireless device backend separating real PCI Wi-Fi NICs from the QEMU bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum NetDevKind {
    QemuBridge,
    RealWifiPci { vendor_id: u16, device_id: u16 },
    None,
}

/// Scans PCI for real wireless network controllers (Class `0x02`, Subclass `0x80`).
#[allow(dead_code)]
pub fn detect_wifi_pci_devices() -> Vec<(u16, u16, u8, u8)> {
    super::pci::devices_snapshot()
        .into_iter()
        .filter(|d| d.class_code == 0x02 && d.subclass == 0x80)
        .map(|d| (d.vendor_id, d.device_id, d.bus, d.dev))
        .collect()
}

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

#[derive(Clone)]
pub struct BluetoothDevice {
    pub id: [u8; 12],
    pub name: String,
    pub paired: bool,
    pub connected: bool,
}

#[derive(Clone, Copy)]
pub enum BluetoothAction {
    Pair,
    Connect,
    Output,
    DefaultOutput,
}

impl BluetoothAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pair => "Pareando…  Confirme no host se solicitado.",
            Self::Connect => "Conectando dispositivo…",
            Self::Output => "Abrindo a saída de áudio…",
            Self::DefaultOutput => "Restaurando a saída padrão…",
        }
    }
    fn command(self) -> &'static [u8] {
        match self {
            Self::Pair => b"YBT pair ",
            Self::Connect => b"YBT connect ",
            Self::Output => b"YBT output ",
            Self::DefaultOutput => b"YBT default",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum BluetoothState {
    #[default]
    Idle,
    Loading,
    Linux,
    Windows,
    NoAdapter,
    PoweredOff,
    NoBridge,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Query {
    #[default]
    Wifi,
    Power,
    Bluetooth,
}

#[derive(Default)]
pub struct Wifi {
    pub rows: Vec<Network>,
    pub state: State,
    pub started: u64,
    pub battery: Battery,
    pub query: Query,
    pub bluetooth: BluetoothState,
    pub bluetooth_rows: Vec<BluetoothDevice>,
    pub bluetooth_output: Option<[u8; 12]>,
    pub bluetooth_result: &'static str,
    pub bluetooth_pending: Option<BluetoothAction>,
    pending_output: Option<[u8; 12]>,
    pending_bt: Vec<BluetoothDevice>,
    bt_source: Option<BluetoothState>,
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
        self.request(tick, Query::Wifi);
    }
    pub fn request(&mut self, tick: u64, query: Query) {
        self.begin(tick, query, None);
    }
    pub fn bluetooth_action(&mut self, tick: u64, action: BluetoothAction, id: Option<[u8; 12]>) {
        let valid = match (action, id) {
            (BluetoothAction::DefaultOutput, None) => true,
            (_, Some(id)) => self.bluetooth_rows.iter().any(|row| row.id == id),
            _ => false,
        };
        if valid {
            self.begin(tick, Query::Bluetooth, Some((action, id)));
        }
    }
    fn begin(
        &mut self,
        tick: u64,
        query: Query,
        request: Option<(BluetoothAction, Option<[u8; 12]>)>,
    ) {
        if self.state == State::Loading {
            return;
        }
        self.started = tick;
        self.query = query;
        if !*self.supported.get_or_insert_with(available) {
            self.state = State::Unavailable;
            if query == Query::Bluetooth {
                self.bluetooth = BluetoothState::NoBridge;
            }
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
        if query == Query::Bluetooth {
            self.bluetooth = BluetoothState::Loading;
            self.pending_bt.clear();
            self.bt_source = None;
            self.pending_output = None;
            self.bluetooth_result = "";
            self.bluetooth_pending = request.map(|(action, _)| action);
        }
        let token: &[u8] = match query {
            Query::Power => b"YBP?\n",
            Query::Wifi => b"YWN?\n",
            Query::Bluetooth => b"YBT2?\n",
        };
        if let Some((action, id)) = request {
            send(action.command());
            if let Some(id) = id {
                send(&id);
            }
            send(b"\n");
        } else {
            send(token);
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
            if self.query == Query::Bluetooth {
                if self.finish_bluetooth_line() {
                    return true;
                }
                self.line.clear();
                continue;
            }
            if self.query == Query::Power {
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
        let timeout = if self.bluetooth_pending.is_some() && self.query == Query::Bluetooth {
            7000
        } else if self.query == Query::Bluetooth {
            2200
        } else {
            1200
        };
        if tick.saturating_sub(self.started) > timeout {
            self.state = State::Failed;
            if self.query == Query::Bluetooth {
                self.bluetooth = BluetoothState::Failed;
                self.bluetooth_pending = None;
                self.bluetooth_result = "O adaptador demorou para responder.";
                self.bluetooth_rows.clear();
            } else if self.query == Query::Power {
                self.battery = Battery::Unknown;
            } else {
                self.rows.clear();
            }
            return true;
        }
        false
    }
    fn finish_bluetooth_line(&mut self) -> bool {
        self.bluetooth = match self.line.as_slice() {
            b"YBT W" => {
                self.bt_source = Some(BluetoothState::Windows);
                return false;
            }
            b"YBT L" => {
                self.bt_source = Some(BluetoothState::Linux);
                return false;
            }
            b"YBT!" => BluetoothState::Failed,
            b"YBT-" => BluetoothState::NoAdapter,
            b"YBT0" => BluetoothState::PoweredOff,
            b"." if self.bt_source.is_some() => {
                core::mem::swap(&mut self.bluetooth_rows, &mut self.pending_bt);
                self.state = State::Ready;
                self.bluetooth = self.bt_source.unwrap_or_default();
                self.bluetooth_output = self.pending_output;
                self.bluetooth_pending = None;
                return true;
            }
            line if self.bt_source.is_some() => {
                if let Some(result) = line.strip_prefix(b"R ") {
                    self.bluetooth_result = bluetooth_message(result);
                } else if let Some(id) = line.strip_prefix(b"A ").and_then(device_id) {
                    self.pending_output = Some(id);
                } else if let Some(row) = parse_bt(line).filter(|_| self.pending_bt.len() < 48) {
                    self.pending_bt.push(row);
                }
                return false;
            }
            _ => return false,
        };
        self.bluetooth_rows.clear();
        self.bluetooth_pending = None;
        self.state = State::Ready;
        true
    }
}
fn send(bytes: &[u8]) {
    for &byte in bytes {
        for _ in 0..4096 {
            if read(COM + 5) & 0x20 != 0 {
                write(COM, byte);
                break;
            }
            core::hint::spin_loop();
        }
    }
}

fn device_id(bytes: &[u8]) -> Option<[u8; 12]> {
    if !bytes
        .iter()
        .all(|b| b.is_ascii_digit() || matches!(b, b'A'..=b'F'))
    {
        return None;
    }
    bytes.try_into().ok()
}

fn parse_bt(line: &[u8]) -> Option<BluetoothDevice> {
    let mut fields = line.strip_prefix(b"D ")?.splitn(3, |&b| b == b' ');
    let id = device_id(fields.next()?)?;
    let [paired, connected] = fields.next()? else {
        return None;
    };
    if !matches!(paired, b'0' | b'1') || !matches!(connected, b'0' | b'1') {
        return None;
    }
    let name = core::str::from_utf8(fields.next()?).ok()?;
    if name.is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    Some(BluetoothDevice {
        id,
        name: name.into(),
        paired: *paired == b'1',
        connected: *connected == b'1',
    })
}

fn bluetooth_message(code: &[u8]) -> &'static str {
    match code {
        b"PAIRED" => "Dispositivo pareado.",
        b"CONNECTED" => "Dispositivo conectado pelo host.",
        b"OUTPUT" => "Áudio do Yasmin OS encaminhado ao dispositivo.",
        b"DEFAULT" => "Saída padrão do host restaurada.",
        b"UNPAIRED" => "Pareie o dispositivo primeiro.",
        b"NOTCONNECTED" => "Conecte o dispositivo primeiro.",
        b"NOAUDIO" => "Roteamento de áudio indisponível.",
        b"NOOUTPUT" => "O host não ofereceu uma saída de áudio para este dispositivo.",
        b"CONNECTFAILED" => "Não foi possível confirmar a conexão no host.",
        b"PAIRFAILED" => "Pareamento falhou. Ative o modo de pareamento e tente de novo.",
        b"LOST" => "Saída perdida. Reconecte o fone ou restaure a saída padrão.",
        b"TIMEOUT" => "A operação Bluetooth demorou para responder.",
        b"UNKNOWN" => "Atualize a lista e selecione um dispositivo.",
        _ => "A operação Bluetooth falhou.",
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
