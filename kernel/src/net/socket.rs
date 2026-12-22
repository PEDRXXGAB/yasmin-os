//! Sockets TCP & TLS 1.3 (`embedded-tls`) para o Shell e Processos Ring 3 (Linux + Win32 WS2_32.DLL)

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use embedded_io::{Read, Write};
use embedded_tls::blocking::{Aes128GcmSha256, TlsClock, TlsConfig, TlsConnection, TlsContext};
use spin::Mutex;

use crate::net::tls_verify::VerifyingProvider;
use crate::net::{self, TcpStream};
use crate::rng::KernelRng;

const MAX_SOCKETS: usize = 64;
const TLS_BUF_SIZE: usize = 32768;

/// Relógio para checar validade de certificados (RTC em UTC).
/// Com RTC claramente errado (bateria CMOS morta => ano < 2024) a checagem de
/// datas é pulada, mas assinaturas, cadeia e hostname continuam obrigatórios.
struct RtcClock;

impl TlsClock for RtcClock {
    fn now() -> Option<u64> {
        const JAN_2024: u64 = 1_704_067_200;
        let now = crate::drivers::rtc::unix_seconds(crate::arch::idt::ticks());
        if now < JAN_2024 {
            crate::serial_println!("[TLS] AVISO: relogio RTC invalido; validade dos certificados nao checada");
            None
        } else {
            Some(now)
        }
    }
}

struct TlsBox {
    conn: TlsConnection<'static, TcpStream, Aes128GcmSha256>,
    _rbuf: Box<[u8]>,
    _wbuf: Box<[u8]>,
}

enum SocketSlot {
    Empty,
    Reserved,
    Tcp(TcpStream),
    Tls(Box<TlsBox>),
}

static SOCKETS: Mutex<[SocketSlot; MAX_SOCKETS]> = Mutex::new([const { SocketSlot::Empty }; MAX_SOCKETS]);

pub fn reserve_slot() -> Result<i32, &'static str> {
    let mut table = SOCKETS.lock();
    let Some(idx) = table.iter().position(|s| matches!(s, SocketSlot::Empty)) else {
        return Err("LIMITE DE SOCKETS ATINGIDO");
    };
    table[idx] = SocketSlot::Reserved;
    Ok((idx + 10) as i32)
}

pub fn connect_reserved(sock_id: i32, ip: [u8; 4], port: u16) -> Result<(), &'static str> {
    if port == 0 {
        return Err("PORTA INVALIDA");
    }
    if sock_id < 10 || (sock_id - 10) as usize >= MAX_SOCKETS {
        return Err("SOCKET INVALIDO");
    }
    let idx = (sock_id - 10) as usize;
    let tcp = TcpStream::connect(ip, port)?;
    SOCKETS.lock()[idx] = SocketSlot::Tcp(tcp);
    Ok(())
}

pub fn accept(local_port: u16, timeout_ms: u64) -> Result<i32, &'static str> {
    if local_port == 0 {
        return Err("PORTA INVALIDA");
    }
    let ticks = (timeout_ms / 10).max(1);
    let tcp = match TcpStream::accept(local_port, ticks) {
        Ok(t) => t,
        Err(e) => {
            if e.contains("FIREWALL") {
                crate::serial_println!("[FIREWALL] Conexao de entrada bloqueada na porta {}", local_port);
            }
            return Err(e);
        }
    };
    let mut table = SOCKETS.lock();
    let Some(idx) = table.iter().position(|s| matches!(s, SocketSlot::Empty)) else {
        return Err("LIMITE DE SOCKETS ATINGIDO");
    };
    table[idx] = SocketSlot::Tcp(tcp);
    Ok((idx + 10) as i32)
}

pub fn connect(ip: [u8; 4], port: u16, use_tls: bool, server_name: Option<&str>) -> Result<i32, &'static str> {
    if port == 0 {
        return Err("PORTA INVALIDA");
    }
    let tcp = TcpStream::connect(ip, port)?;

    let entry = if use_tls {
        let mut rbuf = vec![0u8; TLS_BUF_SIZE].into_boxed_slice();
        let mut wbuf = vec![0u8; TLS_BUF_SIZE].into_boxed_slice();
        // Estende o lifetime dos slices alojados no heap dentro do mesmo TlsBox (eles nao se movem!)
        let rslice: &'static mut [u8] = unsafe { core::slice::from_raw_parts_mut(rbuf.as_mut_ptr(), rbuf.len()) };
        let wslice: &'static mut [u8] = unsafe { core::slice::from_raw_parts_mut(wbuf.as_mut_ptr(), wbuf.len()) };

        let mut conn = TlsConnection::new(tcp, rslice, wslice);
        let mut cfg = TlsConfig::new();
        if let Some(sni) = server_name {
            if !sni.is_empty() {
                cfg = cfg.with_server_name(sni);
            }
        }
        let sni = match server_name {
            Some(s) if !s.is_empty() => s,
            // Sem nome não há como verificar a identidade do servidor.
            _ => return Err("TLS EXIGE NOME DO SERVIDOR (SNI)"),
        };
        let _ = sni;
        let mut provider: Box<VerifyingProvider<Aes128GcmSha256, RtcClock, KernelRng>> =
            Box::new(VerifyingProvider::new(KernelRng, crate::net::ca_roots::ROOTS));
        let ctx = TlsContext::new(&cfg, &mut *provider);
        if let Err(e) = conn.open(ctx) {
            crate::serial_println!("[TLS] Handshake/verificacao falhou: {:?}", e);
            return Err(match e {
                embedded_tls::blocking::TlsError::InvalidCertificate => "CERTIFICADO TLS INVALIDO OU NAO CONFIAVEL",
                _ => "FALHA NO HANDSHAKE TLS 1.3",
            });
        }
        SocketSlot::Tls(Box::new(TlsBox {
            conn,
            _rbuf: rbuf,
            _wbuf: wbuf,
        }))
    } else {
        SocketSlot::Tcp(tcp)
    };

    let mut table = SOCKETS.lock();
    let Some(idx) = table.iter().position(|s| matches!(s, SocketSlot::Empty)) else {
        return Err("LIMITE DE SOCKETS ATINGIDO");
    };
    table[idx] = entry;
    Ok((idx + 10) as i32)
}

pub fn send(sock_id: i32, data: &[u8]) -> Result<usize, &'static str> {
    if sock_id < 10 {
        return Err("SOCKET INVALIDO");
    }
    let idx = (sock_id - 10) as usize;
    if idx >= MAX_SOCKETS {
        return Err("SOCKET INVALIDO");
    }
    let mut table = SOCKETS.lock();
    match &mut table[idx] {
        SocketSlot::Tcp(t) => t.write(data).map_err(|_| "ERRO ENVIO TCP"),
        SocketSlot::Tls(t) => {
            let n = t.conn.write(data).map_err(|_| "ERRO ENVIO TLS")?;
            let _ = t.conn.flush();
            Ok(n)
        }
        SocketSlot::Empty | SocketSlot::Reserved => Err("SOCKET FECHADO"),
    }
}

pub fn recv(sock_id: i32, out: &mut [u8]) -> Result<usize, &'static str> {
    if sock_id < 10 {
        return Err("SOCKET INVALIDO");
    }
    let idx = (sock_id - 10) as usize;
    if idx >= MAX_SOCKETS {
        return Err("SOCKET INVALIDO");
    }
    let mut table = SOCKETS.lock();
    match &mut table[idx] {
        SocketSlot::Tcp(t) => t.read(out).map_err(|_| "ERRO LEITURA TCP"),
        SocketSlot::Tls(t) => t.conn.read(out).map_err(|_| "ERRO LEITURA TLS"),
        SocketSlot::Empty | SocketSlot::Reserved => Err("SOCKET FECHADO"),
    }
}

pub fn recv_nonblock(sock_id: i32, out: &mut [u8]) -> Result<Option<usize>, &'static str> {
    if sock_id < 10 {
        return Err("SOCKET INVALIDO");
    }
    let idx = (sock_id - 10) as usize;
    if idx >= MAX_SOCKETS {
        return Err("SOCKET INVALIDO");
    }
    let mut table = SOCKETS.lock();
    match &mut table[idx] {
        SocketSlot::Tcp(t) => Ok(t.read_nonblock(out)),
        SocketSlot::Tls(t) => t.conn.read(out).map(Some).map_err(|_| "ERRO LEITURA TLS"),
        SocketSlot::Empty | SocketSlot::Reserved => Err("SOCKET FECHADO"),
    }
}

pub fn poll_readable(sock_id: i32) -> bool {
    if sock_id < 10 {
        return false;
    }
    let idx = (sock_id - 10) as usize;
    if idx >= MAX_SOCKETS {
        return false;
    }
    let mut table = SOCKETS.lock();
    match &mut table[idx] {
        SocketSlot::Tcp(t) => t.poll_readable(),
        SocketSlot::Tls(_) => true,
        SocketSlot::Empty | SocketSlot::Reserved => false,
    }
}

pub fn close(sock_id: i32) {
    if sock_id < 10 {
        return;
    }
    let idx = (sock_id - 10) as usize;
    if idx >= MAX_SOCKETS {
        return;
    }
    let old = core::mem::replace(&mut SOCKETS.lock()[idx], SocketSlot::Empty);
    match old {
        SocketSlot::Tcp(mut t) => t.close(),
        SocketSlot::Tls(t) => {
            let _ = t.conn.close();
        }
        SocketSlot::Empty | SocketSlot::Reserved => {}
    }
}

/// Faz uma requisicao HTTPS (TLS 1.3) GET completa e retorna a resposta textual!
pub fn https_get(host: &str, port: u16, path: &str) -> Result<String, &'static str> {
    let ip = net::resolve_dns(host)?;
    let sid = connect(ip, port, true, Some(host))?;
    let clean_path = if path.starts_with('/') { path.to_string() } else { format!("/{}", path) };
    let req = format!(
        "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: YasminOS/{}\r\nConnection: close\r\n\r\n",
        clean_path, host, crate::OS_VERSION
    );
    if let Err(e) = send(sid, req.as_bytes()) {
        close(sid);
        return Err(e);
    }

    let mut resp = Vec::new();
    let mut buf = [0u8; 1024];
    for _ in 0..32 {
        match recv(sid, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if resp.len() + n <= 16384 {
                    resp.extend_from_slice(&buf[..n]);
                } else {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    close(sid);
    if resp.is_empty() {
        Err("SERVIDOR HTTPS NAO ENVIOU DADOS")
    } else {
        Ok(String::from_utf8_lossy(&resp).into_owned())
    }
}
