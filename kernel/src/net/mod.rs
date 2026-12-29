//! Pilha TCP/IP Nativa do Yasmin OS v1.5:
//! Ethernet II + ARP + IPv4 + ICMP (ping) + UDP/DHCP + DNS + TCP Stream + TLS 1.3 HTTPS

pub mod ca_roots;
pub mod socket;
pub mod tls_verify;

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use embedded_io::{ErrorKind, ErrorType, Read, Write};
use spin::Mutex;
use x86_64::instructions::interrupts;

use crate::arch::idt;
use crate::drivers::{e1000, virtio_net};
use crate::serial_println;

fn nic_send_frame(frame: &[u8]) -> Result<(), &'static str> {
    if e1000::mac_address().is_some() {
        e1000::send_frame(frame)
    } else if virtio_net::is_active() {
        virtio_net::send_frame(frame)
    } else {
        Err("Nenhuma placa de rede ativa")
    }
}

fn nic_recv_frame() -> Option<Vec<u8>> {
    if e1000::mac_address().is_some() {
        e1000::recv_frame()
    } else if virtio_net::is_active() {
        virtio_net::recv_frame()
    } else {
        None
    }
}

fn nic_link_up() -> bool {
    if e1000::mac_address().is_some() {
        e1000::is_link_up()
    } else if virtio_net::is_active() {
        virtio_net::is_link_up()
    } else {
        false
    }
}

const ETH_TYPE_ARP: u16 = 0x0806;
const ETH_TYPE_IPV4: u16 = 0x0800;
const ETH_TYPE_IPV6: u16 = 0x86DD;
const IP_PROTO_ICMP: u8 = 1;
const IP_PROTO_TCP: u8 = 6;
const IP_PROTO_UDP: u8 = 17;

#[derive(Clone)]
pub struct NetStatus {
    pub link_up: bool,
    pub dhcp_ok: bool,
    pub mac: [u8; 6],
    pub ip: [u8; 4],
    pub mask: [u8; 4],
    pub gateway: [u8; 4],
    pub dns: [u8; 4],
    pub ipv6_ok: bool,
    pub ipv6: [u8; 16],
    pub ipv6_gateway: [u8; 16],
    pub ipv6_dns: [u8; 16],
    pub rx_packets: u64,
    pub tx_packets: u64,
}

struct PendingTcp {
    local_port: u16,
    peer: ([u8; 4], u16),
    syn: bool,
    frame: Vec<u8>,
}

struct NetStack {
    pending_tcp: VecDeque<PendingTcp>,
    mac: [u8; 6],
    ip: [u8; 4],
    mask: [u8; 4],
    gateway: [u8; 4],
    dns: [u8; 4],
    ipv6: [u8; 16],
    ipv6_gateway: [u8; 16],
    ipv6_dns: [u8; 16],
    ipv6_ok: bool,
    dhcp_ok: bool,
    arp_cache: Vec<([u8; 4], [u8; 6])>,
    dns_cache: Vec<(String, [u8; 4], u64)>,
    rx_packets: u64,
    tx_packets: u64,
    next_ephemeral_port: u16,
}

static NET: Mutex<Option<NetStack>> = Mutex::new(None);
static FIREWALL_BLOCK_INBOUND: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static FIREWALL_BLOCKED_COUNT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static FIREWALL_ALLOWED_COUNT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

const FW_INBOUND: u8 = 0;
const FW_OUTBOUND: u8 = 1;

#[derive(Clone)]
pub struct FirewallEvent {
    pub tick: u64,
    pub pid: u64,
    pub app: String,
    pub inbound: bool,
    pub remote: [u8; 4],
    pub port: u16,
    pub allowed: bool,
}

#[derive(Clone)]
struct FirewallRule { app: String, direction: u8, port: u16, allow: bool }

#[derive(Clone)]
pub struct TrackedConnection {
    pub pid: u64,
    pub app: String,
    pub inbound: bool,
    pub remote: [u8; 4],
    pub local_port: u16,
    pub remote_port: u16,
}

static FIREWALL_RULES: Mutex<Vec<FirewallRule>> = Mutex::new(Vec::new());
static FIREWALL_EVENTS: Mutex<VecDeque<FirewallEvent>> = Mutex::new(VecDeque::new());
static CONNECTIONS: Mutex<Vec<TrackedConnection>> = Mutex::new(Vec::new());

pub fn set_firewall_enabled(on: bool) {
    FIREWALL_BLOCK_INBOUND.store(on, core::sync::atomic::Ordering::Relaxed);
}

pub fn is_firewall_enabled() -> bool {
    FIREWALL_BLOCK_INBOUND.load(core::sync::atomic::Ordering::Relaxed)
}

pub fn firewall_blocked_count() -> u64 {
    FIREWALL_BLOCKED_COUNT.load(core::sync::atomic::Ordering::Relaxed)
}

pub fn firewall_allowed_count() -> u64 { FIREWALL_ALLOWED_COUNT.load(core::sync::atomic::Ordering::Relaxed) }

/// Serialize current firewall state and rules in a compact INI format for `C:\YASMIN\FIREWALL.INI`.
#[allow(dead_code)]
pub fn export_firewall_rules_ini() -> String {
    let mut out = String::new();
    out.push_str(if is_firewall_enabled() { "ENABLED=1\n" } else { "ENABLED=0\n" });
    for r in FIREWALL_RULES.lock().iter() {
        let dir = if r.direction == FW_INBOUND { "IN" } else { "OUT" };
        let act = if r.allow { "ALLOW" } else { "DENY" };
        out.push_str(&format!("RULE={}|{}|{}|{}\n", r.app, dir, r.port, act));
    }
    out
}

/// Restore firewall rules parsed from `C:\YASMIN\FIREWALL.INI` (malformed lines safely ignored).
#[allow(dead_code)]
pub fn import_firewall_rules_ini(raw: &str) {
    for line in raw.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("ENABLED=") {
            set_firewall_enabled(v.trim() == "1");
        } else if let Some(spec) = line.strip_prefix("RULE=") {
            let mut it = spec.split('|');
            if let (Some(app), Some(dir), Some(port_s), Some(act)) = (it.next(), it.next(), it.next(), it.next()) {
                if let Ok(port) = port_s.trim().parse::<u16>() {
                    let inbound = dir.trim().eq_ignore_ascii_case("IN");
                    let allow = act.trim().eq_ignore_ascii_case("ALLOW");
                    let _ = set_firewall_rule(app.trim(), inbound, port, allow);
                }
            }
        }
    }
}

pub fn firewall_events() -> Vec<FirewallEvent> { FIREWALL_EVENTS.lock().iter().cloned().collect() }

pub fn tracked_connections() -> Vec<TrackedConnection> { CONNECTIONS.lock().clone() }

/// Rule is app-specific (or "*"); port 0 matches every port for that direction.
pub fn set_firewall_rule(app: &str, inbound: bool, port: u16, allow: bool) -> Result<(), &'static str> {
    let app = app.trim();
    if app.is_empty() || app.len() > 64 || app.contains('|') || app.contains('\r') || app.contains('\n') { return Err("REGRA_FIREWALL_INVALIDA"); }
    let direction = if inbound { FW_INBOUND } else { FW_OUTBOUND };
    let mut rules = FIREWALL_RULES.lock();
    if let Some(rule) = rules.iter_mut().find(|r| r.app.eq_ignore_ascii_case(app) && r.direction == direction && r.port == port) {
        rule.allow = allow;
        return Ok(());
    }
    if rules.len() >= 128 { return Err("LIMITE_REGRAS_FIREWALL"); }
    rules.push(FirewallRule { app: String::from(app), direction, port, allow });
    Ok(())
}

static FW_AUDIT_WINDOW_TICK: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static FW_AUDIT_WINDOW_COUNT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

fn firewall_check(inbound: bool, remote: [u8; 4], port: u16, pid: u64, app: &str) -> bool {
    let direction = if inbound { FW_INBOUND } else { FW_OUTBOUND };
    let enabled = is_firewall_enabled();
    let rule = if enabled {
        FIREWALL_RULES.lock().iter().rev()
            .find(|r| r.direction == direction && (r.app == "*" || r.app.eq_ignore_ascii_case(app)) && (r.port == 0 || r.port == port))
            .map(|r| r.allow)
    } else { None };
    let allowed = rule.unwrap_or(!enabled || !inbound);
    let now = idt::ticks();
    if allowed {
        FIREWALL_ALLOWED_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    } else {
        FIREWALL_BLOCKED_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        // Rate-limit blocked firewall audit entries to 10/second to prevent flood DoS.
        let win = FW_AUDIT_WINDOW_TICK.load(core::sync::atomic::Ordering::Relaxed);
        let cnt = if now.saturating_sub(win) >= 100 {
            FW_AUDIT_WINDOW_TICK.store(now, core::sync::atomic::Ordering::Relaxed);
            FW_AUDIT_WINDOW_COUNT.store(1, core::sync::atomic::Ordering::Relaxed);
            1
        } else {
            FW_AUDIT_WINDOW_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed) + 1
        };
        if cnt <= 10 {
            let dir_s = if inbound { "IN" } else { "OUT" };
            let detail = format!("{} BLOQ {}:{} ({})", dir_s, format_ip(remote), port, app);
            crate::subsystems::audit::record("FIREWALL", pid, &detail);
        }
    }
    let mut events = FIREWALL_EVENTS.lock();
    if events.len() >= 64 { events.pop_front(); }
    events.push_back(FirewallEvent { tick: now, pid, app: String::from(app), inbound, remote, port, allowed });
    allowed
}

fn track_connection(connection: TrackedConnection) {
    let mut list = CONNECTIONS.lock();
    if list.len() >= 128 { list.remove(0); }
    list.push(connection);
}

fn untrack_connection(pid: u64, local_port: u16, remote: [u8; 4], remote_port: u16) {
    CONNECTIONS.lock().retain(|c| !(c.pid == pid && c.local_port == local_port && c.remote == remote && c.remote_port == remote_port));
}

fn be16(b: &[u8], off: usize) -> u16 {
    u16::from_be_bytes([b[off], b[off + 1]])
}

fn be32(b: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        sum += u16::from_be_bytes([data[i], data[i + 1]]) as u32;
        i += 2;
    }
    if i < data.len() {
        sum += (data[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn transport_checksum(src_ip: [u8; 4], dst_ip: [u8; 4], proto: u8, payload: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for chunk in [src_ip, dst_ip] {
        sum += u16::from_be_bytes([chunk[0], chunk[1]]) as u32;
        sum += u16::from_be_bytes([chunk[2], chunk[3]]) as u32;
    }
    sum += proto as u32;
    sum += payload.len() as u32;

    let mut i = 0;
    while i + 1 < payload.len() {
        sum += u16::from_be_bytes([payload[i], payload[i + 1]]) as u32;
        i += 2;
    }
    if i < payload.len() {
        sum += (payload[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

pub fn format_ip(ip: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
}

pub fn format_ipv6(ip: [u8; 16]) -> String {
    format!("{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}:{:x}",
        be16(&ip, 0), be16(&ip, 2), be16(&ip, 4), be16(&ip, 6),
        be16(&ip, 8), be16(&ip, 10), be16(&ip, 12), be16(&ip, 14))
}

fn ipv6_link_local(mac: [u8; 6]) -> [u8; 16] {
    let mut ip = [0u8; 16];
    ip[0] = 0xFE; ip[1] = 0x80;
    ip[8] = mac[0] ^ 0x02; ip[9] = mac[1]; ip[10] = mac[2];
    ip[11] = 0xFF; ip[12] = 0xFE; ip[13] = mac[3]; ip[14] = mac[4]; ip[15] = mac[5];
    ip
}

fn ipv6_checksum(src: [u8; 16], dst: [u8; 16], payload: &[u8]) -> u16 {
    let mut pseudo = Vec::with_capacity(40 + payload.len());
    pseudo.extend_from_slice(&src);
    pseudo.extend_from_slice(&dst);
    pseudo.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    pseudo.extend_from_slice(&[0, 0, 0, 58]);
    pseudo.extend_from_slice(payload);
    checksum(&pseudo)
}

pub fn parse_ip(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut idx = 0usize;
    for part in s.trim().split('.') {
        if idx >= 4 {
            return None;
        }
        out[idx] = part.parse::<u8>().ok()?;
        idx += 1;
    }
    if idx == 4 { Some(out) } else { None }
}

fn wait_ticks(ticks_to_wait: u64) {
    let target = idt::ticks() + ticks_to_wait;
    let was_en = interrupts::are_enabled();
    interrupts::enable();
    while idt::ticks() < target {
        x86_64::instructions::hlt();
    }
    if !was_en {
        interrupts::disable();
    }
}

impl NetStack {
    fn send_eth(&mut self, dst_mac: [u8; 6], eth_type: u16, payload: &[u8]) -> Result<(), &'static str> {
        let mut frame = Vec::with_capacity((14 + payload.len()).max(60));
        frame.extend_from_slice(&dst_mac);
        frame.extend_from_slice(&self.mac);
        frame.extend_from_slice(&eth_type.to_be_bytes());
        frame.extend_from_slice(payload);
        while frame.len() < 60 {
            frame.push(0);
        }
        nic_send_frame(&frame)?;
        self.tx_packets += 1;
        Ok(())
    }

    fn send_arp_request(&mut self, target_ip: [u8; 4]) -> Result<(), &'static str> {
        let mut pkt = [0u8; 28];
        pkt[0..2].copy_from_slice(&1u16.to_be_bytes()); // HTYPE Ethernet
        pkt[2..4].copy_from_slice(&ETH_TYPE_IPV4.to_be_bytes());
        pkt[4] = 6;
        pkt[5] = 4;
        pkt[6..8].copy_from_slice(&1u16.to_be_bytes()); // Opcode Request
        pkt[8..14].copy_from_slice(&self.mac);
        pkt[14..18].copy_from_slice(&self.ip);
        pkt[18..24].copy_from_slice(&[0; 6]);
        pkt[24..28].copy_from_slice(&target_ip);
        self.send_eth([0xFF; 6], ETH_TYPE_ARP, &pkt)
    }

    fn send_arp_reply(&mut self, dst_mac: [u8; 6], dst_ip: [u8; 4]) -> Result<(), &'static str> {
        let mut pkt = [0u8; 28];
        pkt[0..2].copy_from_slice(&1u16.to_be_bytes());
        pkt[2..4].copy_from_slice(&ETH_TYPE_IPV4.to_be_bytes());
        pkt[4] = 6;
        pkt[5] = 4;
        pkt[6..8].copy_from_slice(&2u16.to_be_bytes()); // Opcode Reply
        pkt[8..14].copy_from_slice(&self.mac);
        pkt[14..18].copy_from_slice(&self.ip);
        pkt[18..24].copy_from_slice(&dst_mac);
        pkt[24..28].copy_from_slice(&dst_ip);
        self.send_eth(dst_mac, ETH_TYPE_ARP, &pkt)
    }

    fn update_arp(&mut self, ip: [u8; 4], mac: [u8; 6]) {
        if ip == [0; 4] {
            return;
        }
        if let Some(entry) = self.arp_cache.iter_mut().find(|(eip, _)| *eip == ip) {
            entry.1 = mac;
        } else {
            if self.arp_cache.len() >= 32 {
                self.arp_cache.remove(0);
            }
            self.arp_cache.push((ip, mac));
        }
    }

    fn next_hop_ip(&self, dst_ip: [u8; 4]) -> [u8; 4] {
        let same_subnet = (0..4).all(|i| (dst_ip[i] & self.mask[i]) == (self.ip[i] & self.mask[i]));
        if same_subnet || self.gateway == [0; 4] {
            dst_ip
        } else {
            self.gateway
        }
    }

    fn handle_arp(&mut self, pkt: &[u8]) {
        if pkt.len() < 28 {
            return;
        }
        let op = be16(pkt, 6);
        let mut src_mac = [0u8; 6];
        let mut src_ip = [0u8; 4];
        let mut dst_ip = [0u8; 4];
        src_mac.copy_from_slice(&pkt[8..14]);
        src_ip.copy_from_slice(&pkt[14..18]);
        dst_ip.copy_from_slice(&pkt[24..28]);
        self.update_arp(src_ip, src_mac);
        if op == 1 && self.ip != [0; 4] && dst_ip == self.ip {
            let _ = self.send_arp_reply(src_mac, src_ip);
        }
    }

    fn build_ipv4(&mut self, dst_mac: [u8; 6], dst_ip: [u8; 4], proto: u8, payload: &[u8]) -> Result<(), &'static str> {
        let total_len = (20 + payload.len()) as u16;
        let mut pkt = Vec::with_capacity(total_len as usize);
        pkt.push(0x45); // Version 4, IHL 5
        pkt.push(0x00);
        pkt.extend_from_slice(&total_len.to_be_bytes());
        pkt.extend_from_slice(&0x1234u16.to_be_bytes());
        pkt.extend_from_slice(&0x4000u16.to_be_bytes()); // Don't Fragment
        pkt.push(64); // TTL
        pkt.push(proto);
        pkt.extend_from_slice(&[0, 0]); // Checksum placeholder
        pkt.extend_from_slice(&self.ip);
        pkt.extend_from_slice(&dst_ip);
        let csum = checksum(&pkt[0..20]);
        pkt[10..12].copy_from_slice(&csum.to_be_bytes());
        pkt.extend_from_slice(payload);
        self.send_eth(dst_mac, ETH_TYPE_IPV4, &pkt)
    }

    fn build_udp(
        &mut self,
        dst_mac: [u8; 6],
        dst_ip: [u8; 4],
        src_port: u16,
        dst_port: u16,
        data: &[u8],
    ) -> Result<(), &'static str> {
        let udp_len = (8 + data.len()) as u16;
        let mut udp = Vec::with_capacity(udp_len as usize);
        udp.extend_from_slice(&src_port.to_be_bytes());
        udp.extend_from_slice(&dst_port.to_be_bytes());
        udp.extend_from_slice(&udp_len.to_be_bytes());
        udp.extend_from_slice(&[0, 0]);
        udp.extend_from_slice(data);
        let csum = transport_checksum(self.ip, dst_ip, IP_PROTO_UDP, &udp);
        let final_csum = if csum == 0 { 0xFFFF } else { csum };
        udp[6..8].copy_from_slice(&final_csum.to_be_bytes());
        self.build_ipv4(dst_mac, dst_ip, IP_PROTO_UDP, &udp)
    }

    fn resolve_mac(&mut self, target_ip: [u8; 4]) -> Option<[u8; 6]> {
        if let Some((_, mac)) = self.arp_cache.iter().find(|(ip, _)| *ip == target_ip) {
            return Some(*mac);
        }
        for _ in 0..3 {
            let _ = self.send_arp_request(target_ip);
            let deadline = idt::ticks() + 30;
            while idt::ticks() < deadline {
                self.drain_rx();
                if let Some((_, mac)) = self.arp_cache.iter().find(|(ip, _)| *ip == target_ip) {
                    return Some(*mac);
                }
                wait_ticks(1);
            }
        }
        None
    }

    /// Drena frames recebidos e responde ARP / ICMP Echo Request automaticamente
    fn poll_rx_once(&mut self) -> Option<Vec<u8>> {
        for _ in 0..64 {
            let frame = nic_recv_frame()?;
            if let Some(other) = self.route_frame(frame) { return Some(other); }
        }
        None
    }

    fn drain_rx(&mut self) {
        for _ in 0..64 {
            let Some(frame) = nic_recv_frame() else { break; };
            self.route_frame(frame);
        }
    }

    fn poll_tcp(&mut self, port: u16, peer: Option<([u8; 4], u16)>) -> Option<Vec<u8>> {
        let matches = |packet: &PendingTcp| {
            packet.local_port == port && peer.map_or(packet.syn, |addr| addr == packet.peer)
        };
        let index = self.pending_tcp.iter().position(matches).or_else(|| {
            self.drain_rx();
            self.pending_tcp.iter().position(matches)
        })?;
        self.pending_tcp.remove(index).map(|packet| packet.frame)
    }

    fn route_frame(&mut self, frame: Vec<u8>) -> Option<Vec<u8>> {
        self.rx_packets += 1;
        if frame.len() < 14 {
            return None;
        }
        let etype = be16(&frame, 12);
        if etype == ETH_TYPE_ARP {
            self.handle_arp(&frame[14..]);
            return None;
        }
        if etype == ETH_TYPE_IPV6 {
            self.handle_ipv6(&frame);
            return None;
        }
        if etype == ETH_TYPE_IPV4 && frame.len() >= 34 {
            let ip = &frame[14..];
            let ihl = ((ip[0] & 0x0F) as usize) * 4;
            // DNS, ARP and the desktop share the NIC with all browser sockets.
            if ip[9] == IP_PROTO_TCP {
                let total = be16(ip, 2) as usize;
                if ihl < 20 || total < ihl + 20 || total > ip.len() || ip[16..20] != self.ip {
                    return None;
                }
                let tcp = &ip[ihl..total];
                let header = (tcp[12] >> 4) as usize * 4;
                if header < 20 || header > tcp.len() { return None; }
                if self.pending_tcp.len() >= 512 { self.pending_tcp.pop_front(); }
                self.pending_tcp.push_back(PendingTcp {
                    local_port: be16(tcp, 2),
                    peer: ([ip[12], ip[13], ip[14], ip[15]], be16(tcp, 0)),
                    syn: tcp[13] & 0x12 == 0x02,
                    frame,
                });
                return None;
            }
            if ip.len() >= ihl && ip[9] == IP_PROTO_ICMP {
                let icmp = &ip[ihl..];
                if icmp.len() >= 8 && icmp[0] == 8 && self.ip != [0; 4] && ip[16..20] == self.ip {
                    // Responde a ping recebido de fora!
                    let mut src_mac = [0u8; 6];
                    src_mac.copy_from_slice(&frame[6..12]);
                    let mut src_ip = [0u8; 4];
                    src_ip.copy_from_slice(&ip[12..16]);
                    let mut reply = icmp.to_vec();
                    reply[0] = 0; // Echo Reply
                    reply[2] = 0;
                    reply[3] = 0;
                    let c = checksum(&reply);
                    reply[2..4].copy_from_slice(&c.to_be_bytes());
                    let _ = self.build_ipv4(src_mac, src_ip, IP_PROTO_ICMP, &reply);
                }
            }
        }
        Some(frame)
    }

    fn alloc_port(&mut self) -> u16 {
        let p = self.next_ephemeral_port;
        self.next_ephemeral_port = if p >= 60000 { 49152 } else { p + 1 };
        p
    }

    fn send_router_solicitation(&mut self) {
        let src = self.ipv6;
        let mut dst = [0u8; 16]; dst[0] = 0xFF; dst[1] = 0x02; dst[15] = 0x02;
        let mut icmp = vec![133, 0, 0, 0, 0, 0, 0, 0, 1, 1];
        icmp.extend_from_slice(&self.mac);
        let csum = ipv6_checksum(src, dst, &icmp);
        icmp[2..4].copy_from_slice(&csum.to_be_bytes());
        let mut packet = vec![0u8; 40];
        packet[0] = 0x60;
        packet[4..6].copy_from_slice(&(icmp.len() as u16).to_be_bytes());
        packet[6] = 58; packet[7] = 255;
        packet[8..24].copy_from_slice(&src); packet[24..40].copy_from_slice(&dst);
        packet.extend_from_slice(&icmp);
        let _ = self.send_eth([0x33, 0x33, 0, 0, 0, 2], ETH_TYPE_IPV6, &packet);
    }

    fn handle_ipv6(&mut self, frame: &[u8]) {
        if frame.len() < 14 + 40 { return; }
        let ip = &frame[14..];
        if ip[0] >> 4 != 6 || ip[6] != 58 || ip[7] != 255 { return; }
        let payload_len = be16(ip, 4) as usize;
        if payload_len < 16 || payload_len > ip.len().saturating_sub(40) { return; }
        let mut src = [0u8; 16]; src.copy_from_slice(&ip[8..24]);
        let mut dst = [0u8; 16]; dst.copy_from_slice(&ip[24..40]);
        if src[0] != 0xFE || src[1] & 0xC0 != 0x80 { return; }
        let icmp = &ip[40..40 + payload_len];
        if icmp[0] != 134 || icmp[1] != 0 || ipv6_checksum(src, dst, icmp) != 0 { return; }
        self.ipv6_gateway = if be16(icmp, 6) != 0 { src } else { [0; 16] };
        let mut off = 16;
        while off + 2 <= icmp.len() {
            let len = (icmp[off + 1] as usize) * 8;
            if len == 0 || off + len > icmp.len() { break; }
            match icmp[off] {
                3 if len >= 32 && icmp[off + 2] == 64 && icmp[off + 3] & 0x40 != 0 && be32(icmp, off + 4) != 0 => {
                    let mut addr = [0u8; 16];
                    addr[..8].copy_from_slice(&icmp[off + 16..off + 24]);
                    let iid = ipv6_link_local(self.mac);
                    addr[8..].copy_from_slice(&iid[8..]);
                    self.ipv6 = addr;
                    self.ipv6_ok = true;
                }
                25 if len >= 24 && be32(icmp, off + 4) != 0 => {
                    self.ipv6_dns.copy_from_slice(&icmp[off + 8..off + 24]);
                }
                _ => {}
            }
            off += len;
        }
    }
}

pub fn init() {
    let mac = if e1000::init() {
        let Some(m) = e1000::mac_address() else { return; };
        m
    } else if virtio_net::init() {
        let Some(m) = virtio_net::mac_address() else { return; };
        m
    } else {
        return;
    };
    *NET.lock() = Some(NetStack {
        mac,
        ip: [0; 4],
        mask: [255, 255, 255, 0],
        gateway: [0; 4],
        dns: [8, 8, 8, 8],
        ipv6: ipv6_link_local(mac),
        ipv6_gateway: [0; 16],
        ipv6_dns: [0; 16],
        ipv6_ok: false,
        dhcp_ok: false,
        pending_tcp: VecDeque::new(),
        arp_cache: Vec::new(),
        dns_cache: Vec::new(),
        rx_packets: 0,
        tx_packets: 0,
        next_ephemeral_port: 49152,
    });
    // Tenta obter IP automaticamente via DHCP na inicializacao (rapido: <= 1.2s)
    match dhcp_discover() {
        Ok(st) => {
            serial_println!(
                "[DHCP] IP={} | Mask={} | GW={} | DNS={}",
                format_ip(st.ip), format_ip(st.mask), format_ip(st.gateway), format_ip(st.dns)
            );
        }
        Err(e) => {
            serial_println!("[DHCP] Sem resposta automatica ({}); use 'dhcp' no Prompt.", e);
        }
    }
    for attempt in 0..3 {
        if let Some(net) = NET.lock().as_mut() { net.send_router_solicitation(); }
        for _ in 0..10 {
            wait_ticks(1);
            poll_background();
            if NET.lock().as_ref().is_some_and(|n| n.ipv6_ok) { break; }
        }
        if NET.lock().as_ref().is_some_and(|n| n.ipv6_ok) { break; }
        if attempt == 2 { serial_println!("[IPv6] Sem Router Advertisement; SLAAC indisponível"); }
    }
}

#[allow(dead_code)]
pub fn is_available() -> bool {
    NET.lock().is_some()
}

pub fn status() -> Option<NetStatus> {
    let g = NET.lock();
    let s = g.as_ref()?;
    Some(NetStatus {
        link_up: nic_link_up(),
        dhcp_ok: s.dhcp_ok,
        mac: s.mac,
        ip: s.ip,
        mask: s.mask,
        gateway: s.gateway,
        dns: s.dns,
        ipv6_ok: s.ipv6_ok,
        ipv6: s.ipv6,
        ipv6_gateway: s.ipv6_gateway,
        ipv6_dns: s.ipv6_dns,
        rx_packets: s.rx_packets,
        tx_packets: s.tx_packets,
    })
}

pub fn poll_background() {
    if let Some(mut g) = NET.try_lock() {
        if let Some(ref mut net) = *g {
            net.drain_rx();
        }
    }
}

fn build_dhcp_packet(mac: [u8; 6], xid: u32, msg_type: u8, offered_ip: Option<[u8; 4]>, server_ip: Option<[u8; 4]>) -> Vec<u8> {
    let mut p = vec![0u8; 240];
    p[0] = 1; // BOOTREQUEST
    p[1] = 1; // Ethernet
    p[2] = 6;
    p[4..8].copy_from_slice(&xid.to_be_bytes());
    p[10..12].copy_from_slice(&0x8000u16.to_be_bytes()); // Broadcast flag
    p[28..34].copy_from_slice(&mac);
    p[236..240].copy_from_slice(&[99, 130, 83, 99]); // Magic cookie

    // Option 53: DHCP Message Type
    p.extend_from_slice(&[53, 1, msg_type]);
    if let Some(req_ip) = offered_ip {
        p.extend_from_slice(&[50, 4]);
        p.extend_from_slice(&req_ip);
    }
    if let Some(srv) = server_ip {
        p.extend_from_slice(&[54, 4]);
        p.extend_from_slice(&srv);
    }
    // Option 55: Parameter Request List (Subnet, Router, DNS)
    p.extend_from_slice(&[55, 3, 1, 3, 6]);
    p.push(255); // End
    p
}

fn parse_dhcp_options(opts: &[u8]) -> (u8, [u8; 4], [u8; 4], [u8; 4], [u8; 4]) {
    let mut msg_type = 0u8;
    let mut mask = [255, 255, 255, 0];
    let mut gw = [0u8; 4];
    let mut dns = [8, 8, 8, 8];
    let mut server_id = [0u8; 4];
    let mut i = 0;
    while i < opts.len() {
        let code = opts[i];
        if code == 255 { break; }
        if code == 0 { i += 1; continue; }
        if i + 1 >= opts.len() { break; }
        let len = opts[i + 1] as usize;
        if i + 2 + len > opts.len() { break; }
        let val = &opts[i + 2..i + 2 + len];
        match code {
            53 if len >= 1 => msg_type = val[0],
            1 if len >= 4 => mask.copy_from_slice(&val[0..4]),
            3 if len >= 4 => gw.copy_from_slice(&val[0..4]),
            6 if len >= 4 => dns.copy_from_slice(&val[0..4]),
            54 if len >= 4 => server_id.copy_from_slice(&val[0..4]),
            _ => {}
        }
        i += 2 + len;
    }
    (msg_type, mask, gw, dns, server_id)
}

pub fn dhcp_discover() -> Result<NetStatus, &'static str> {
    let mut guard = NET.lock();
    let net = guard.as_mut().ok_or("PLACA DE REDE NAO INICIALIZADA")?;
    let xid = 0x5941_534Du32 ^ (idt::ticks() as u32);
    net.ip = [0; 4];

    // 1. Envia DHCP DISCOVER
    let discover = build_dhcp_packet(net.mac, xid, 1, None, None);
    net.build_udp([0xFF; 6], [255, 255, 255, 255], 68, 67, &discover)?;

    let mut offered_ip = None;
    let mut srv_ip = None;

    let deadline = idt::ticks() + 120; // 1.2s
    while idt::ticks() < deadline {
        while let Some(frame) = net.poll_rx_once() {
            if frame.len() < 14 + 20 + 8 + 240 || be16(&frame, 12) != ETH_TYPE_IPV4 {
                continue;
            }
            let ip = &frame[14..];
            let ihl = ((ip[0] & 0x0F) as usize) * 4;
            if ip.len() < ihl + 8 + 240 || ip[9] != IP_PROTO_UDP {
                continue;
            }
            let udp = &ip[ihl..];
            if be16(udp, 0) != 67 || be16(udp, 2) != 68 {
                continue;
            }
            let bootp = &udp[8..];
            if bootp[0] != 2 || be32(bootp, 4) != xid || bootp[236..240] != [99, 130, 83, 99] {
                continue;
            }
            let yiaddr = [bootp[16], bootp[17], bootp[18], bootp[19]];
            let (mtype, _m, _g, _d, sid) = parse_dhcp_options(&bootp[240..]);
            if mtype == 2 {
                // DHCPOFFER
                offered_ip = Some(yiaddr);
                srv_ip = Some(if sid == [0; 4] { [ip[12], ip[13], ip[14], ip[15]] } else { sid });
                break;
            }
        }
        if offered_ip.is_some() { break; }
        wait_ticks(1);
    }

    let yiaddr = offered_ip.ok_or("TIMEOUT NO DHCP OFFER")?;
    let sid = srv_ip.unwrap_or([0; 4]);

    // 2. Envia DHCP REQUEST
    let req = build_dhcp_packet(net.mac, xid, 3, Some(yiaddr), Some(sid));
    net.build_udp([0xFF; 6], [255, 255, 255, 255], 68, 67, &req)?;

    let deadline2 = idt::ticks() + 120;
    while idt::ticks() < deadline2 {
        while let Some(frame) = net.poll_rx_once() {
            if frame.len() < 14 + 20 + 8 + 240 || be16(&frame, 12) != ETH_TYPE_IPV4 {
                continue;
            }
            let ip = &frame[14..];
            let ihl = ((ip[0] & 0x0F) as usize) * 4;
            if ip.len() < ihl + 8 + 240 || ip[9] != IP_PROTO_UDP {
                continue;
            }
            let udp = &ip[ihl..];
            if be16(udp, 0) != 67 || be16(udp, 2) != 68 {
                continue;
            }
            let bootp = &udp[8..];
            if bootp[0] != 2 || be32(bootp, 4) != xid {
                continue;
            }
            let (mtype, mask, gw, dns, _) = parse_dhcp_options(&bootp[240..]);
            if mtype == 5 {
                // DHCPACK
                net.ip = [bootp[16], bootp[17], bootp[18], bootp[19]];
                net.mask = mask;
                net.gateway = gw;
                net.dns = dns;
                net.dhcp_ok = true;
                let mut src_mac = [0u8; 6];
                src_mac.copy_from_slice(&frame[6..12]);
                if gw != [0; 4] {
                    net.update_arp(gw, src_mac);
                }
                return Ok(NetStatus {
                    link_up: nic_link_up(),
                    dhcp_ok: true,
                    mac: net.mac,
                    ip: net.ip,
                    mask: net.mask,
                    gateway: net.gateway,
                    dns: net.dns,
                    ipv6_ok: net.ipv6_ok,
                    ipv6: net.ipv6,
                    ipv6_gateway: net.ipv6_gateway,
                    ipv6_dns: net.ipv6_dns,
                    rx_packets: net.rx_packets,
                    tx_packets: net.tx_packets,
                });
            }
        }
        wait_ticks(1);
    }
    Err("TIMEOUT NO DHCP ACK")
}

pub fn resolve_dns(host: &str) -> Result<[u8; 4], &'static str> {
    if let Some(ip) = parse_ip(host) {
        return Ok(ip);
    }
    let key = host.trim().to_ascii_lowercase();
    let now = idt::ticks();
    let mut guard = NET.lock();
    let net = guard.as_mut().ok_or("REDE INDISPONIVEL")?;
    net.dns_cache.retain(|(_, _, exp)| *exp > now);
    if let Some((_, ip, _)) = net.dns_cache.iter().find(|(h, _, _)| *h == key) {
        return Ok(*ip);
    }
    let dns_ip = if net.dns == [0; 4] { [10, 0, 2, 3] } else { net.dns };
    let hop = net.next_hop_ip(dns_ip);
    let dst_mac = net.resolve_mac(hop).ok_or("FALHA ARP PARA DNS")?;
    let src_port = net.alloc_port();
    let txid = 0x5953u16;

    let mut q = Vec::with_capacity(64);
    q.extend_from_slice(&txid.to_be_bytes());
    q.extend_from_slice(&0x0100u16.to_be_bytes()); // RD=1
    q.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
    q.extend_from_slice(&[0; 6]);
    for label in host.trim().split('.') {
        if label.is_empty() { continue; }
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.push(0);
    q.extend_from_slice(&1u16.to_be_bytes()); // QTYPE=A
    q.extend_from_slice(&1u16.to_be_bytes()); // QCLASS=IN

    net.build_udp(dst_mac, dns_ip, src_port, 53, &q)?;

    let deadline = idt::ticks() + 200;
    while idt::ticks() < deadline {
        while let Some(frame) = net.poll_rx_once() {
            if frame.len() < 14 + 20 + 8 + 12 || be16(&frame, 12) != ETH_TYPE_IPV4 { continue; }
            let ip = &frame[14..];
            let ihl = ((ip[0] & 0x0F) as usize) * 4;
            if ip.len() < ihl + 8 + 12 || ip[9] != IP_PROTO_UDP { continue; }
            let udp = &ip[ihl..];
            if be16(udp, 0) != 53 || be16(udp, 2) != src_port { continue; }
            let dns = &udp[8..];
            if dns.len() < 12 || be16(dns, 0) != txid { continue; }
            let ancount = be16(dns, 6);
            if ancount == 0 { return Err("DOMINIO NAO ENCONTRADO (DNS)"); }
            // Pula secao de perguntas
            let mut off = 12usize;
            while off < dns.len() && dns[off] != 0 {
                if (dns[off] & 0xC0) == 0xC0 { off += 2; break; }
                off += 1 + dns[off] as usize;
            }
            if off < dns.len() && dns[off] == 0 { off += 1; }
            off += 4; // QTYPE + QCLASS
            for _ in 0..ancount {
                if off + 12 > dns.len() { break; }
                if (dns[off] & 0xC0) == 0xC0 {
                    off += 2;
                } else {
                    while off < dns.len() && dns[off] != 0 { off += 1 + dns[off] as usize; }
                    off += 1;
                }
                if off + 10 > dns.len() { break; }
                let rtype = be16(dns, off);
                let rdlen = be16(dns, off + 8) as usize;
                off += 10;
                if rtype == 1 && rdlen == 4 && off + 4 <= dns.len() {
                    let resolved = [dns[off], dns[off + 1], dns[off + 2], dns[off + 3]];
                    if net.dns_cache.len() >= 32 {
                        net.dns_cache.remove(0);
                    }
                    net.dns_cache.push((key, resolved, idt::ticks() + 6000));
                    return Ok(resolved);
                }
                off += rdlen;
            }
        }
        wait_ticks(1);
    }
    Err("TIMEOUT DNS")
}

/// Envia `count` pacotes ICMP Echo Request e retorna `(target_ip, respostas, rtts_ms)`.
pub fn ping(host_or_ip: &str, count: usize) -> Result<([u8; 4], Vec<Option<u64>>), &'static str> {
    let dst_ip = resolve_dns(host_or_ip)?;
    let mut guard = NET.lock();
    let net = guard.as_mut().ok_or("REDE INDISPONIVEL")?;
    if net.ip == [0; 4] {
        return Err("SEM IP CONFIGURADO (RODE 'dhcp' ANTES)");
    }
    let hop = net.next_hop_ip(dst_ip);
    let dst_mac = net.resolve_mac(hop).ok_or("FALHA ARP PARA DESTINO/GATEWAY")?;

    let mut rtts = Vec::with_capacity(count);
    for seq in 1..=count {
        let mut icmp = [0u8; 32];
        icmp[0] = 8; // Echo Request
        icmp[4..6].copy_from_slice(&0x594Fu16.to_be_bytes());
        icmp[6..8].copy_from_slice(&(seq as u16).to_be_bytes());
        for i in 8..32 {
            icmp[i] = b'Y';
        }
        let csum = checksum(&icmp);
        icmp[2..4].copy_from_slice(&csum.to_be_bytes());

        let t0 = idt::ticks();
        net.build_ipv4(dst_mac, dst_ip, IP_PROTO_ICMP, &icmp)?;

        let mut got_ms = None;
        let deadline = t0 + 100; // 1s por ping
        while idt::ticks() < deadline {
            while let Some(frame) = net.poll_rx_once() {
                if frame.len() < 14 + 20 + 8 || be16(&frame, 12) != ETH_TYPE_IPV4 { continue; }
                let ip = &frame[14..];
                let ihl = ((ip[0] & 0x0F) as usize) * 4;
                if ip.len() < ihl + 8 || ip[9] != IP_PROTO_ICMP { continue; }
                if ip[12..16] != dst_ip { continue; }
                let r = &ip[ihl..];
                if r[0] == 0 && be16(r, 4) == 0x594F && be16(r, 6) == seq as u16 {
                    let ms = (idt::ticks().saturating_sub(t0)) * 10;
                    got_ms = Some(ms.max(1));
                    break;
                }
            }
            if got_ms.is_some() { break; }
            wait_ticks(1);
        }
        rtts.push(got_ms);
    }
    Ok((dst_ip, rtts))
}

fn build_tcp_segment(
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    payload: &[u8],
) -> Vec<u8> {
    let mut seg = Vec::with_capacity(20 + payload.len());
    seg.extend_from_slice(&src_port.to_be_bytes());
    seg.extend_from_slice(&dst_port.to_be_bytes());
    seg.extend_from_slice(&seq.to_be_bytes());
    seg.extend_from_slice(&ack.to_be_bytes());
    seg.push(0x50); // Data offset = 5 (20 bytes)
    seg.push(flags);
    seg.extend_from_slice(&8192u16.to_be_bytes()); // Window
    seg.extend_from_slice(&[0, 0]); // Checksum
    seg.extend_from_slice(&[0, 0]); // Urgent
    seg.extend_from_slice(payload);
    let csum = transport_checksum(src_ip, dst_ip, IP_PROTO_TCP, &seg);
    seg[16..18].copy_from_slice(&csum.to_be_bytes());
    seg
}

/// Realiza uma requisicao TCP HTTP/1.0 GET real e retorna a resposta textual!
pub fn http_get(host_or_ip: &str, port: u16, path: &str) -> Result<String, &'static str> {
    let dst_ip = resolve_dns(host_or_ip)?;
    let mut guard = NET.lock();
    let net = guard.as_mut().ok_or("REDE INDISPONIVEL")?;
    if net.ip == [0; 4] {
        return Err("SEM IP CONFIGURADO (RODE 'dhcp' ANTES)");
    }
    let hop = net.next_hop_ip(dst_ip);
    let dst_mac = net.resolve_mac(hop).ok_or("FALHA ARP PARA SERVIDOR/GATEWAY")?;
    let src_port = net.alloc_port();
    let mut my_seq = 0x1020_3000u32 ^ (idt::ticks() as u32);

    // 1. TCP SYN
    let syn = build_tcp_segment(net.ip, dst_ip, src_port, port, my_seq, 0, 0x02, &[]);
    net.build_ipv4(dst_mac, dst_ip, IP_PROTO_TCP, &syn)?;
    my_seq = my_seq.wrapping_add(1);

    let mut srv_ack = None;
    let deadline_syn = idt::ticks() + 200;
    while idt::ticks() < deadline_syn {
        while let Some(frame) = net.poll_tcp(src_port, Some((dst_ip, port))) {
            if frame.len() < 14 + 20 + 20 || be16(&frame, 12) != ETH_TYPE_IPV4 { continue; }
            let ip = &frame[14..];
            let ihl = ((ip[0] & 0x0F) as usize) * 4;
            if ip.len() < ihl + 20 || ip[9] != IP_PROTO_TCP || ip[12..16] != dst_ip { continue; }
            let tcp = &ip[ihl..];
            if be16(tcp, 0) != port || be16(tcp, 2) != src_port { continue; }
            let flags = tcp[13];
            if (flags & 0x12) == 0x12 {
                // SYN-ACK
                srv_ack = Some(be32(tcp, 4).wrapping_add(1));
                break;
            }
            if (flags & 0x04) != 0 {
                return Err("CONEXAO RECUSADA (TCP RST)");
            }
        }
        if srv_ack.is_some() { break; }
        wait_ticks(1);
    }

    let mut peer_seq = srv_ack.ok_or("TIMEOUT NO TCP SYN-ACK")?;

    // 2. TCP ACK + HTTP/1.0 GET
    let clean_path = if path.starts_with('/') { path.to_string() } else { format!("/{}", path) };
    let req_str = format!(
        "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: YasminOS/{}\r\nConnection: close\r\n\r\n",
        clean_path, host_or_ip, crate::OS_VERSION
    );
    let req_bytes = req_str.as_bytes();
    let get_seg = build_tcp_segment(net.ip, dst_ip, src_port, port, my_seq, peer_seq, 0x18, req_bytes);
    net.build_ipv4(dst_mac, dst_ip, IP_PROTO_TCP, &get_seg)?;
    my_seq = my_seq.wrapping_add(req_bytes.len() as u32);

    // 3. Recebe resposta HTTP ate FIN/RST ou timeout
    let mut body = Vec::new();
    let deadline_data = idt::ticks() + 250;
    while idt::ticks() < deadline_data {
        let mut got_fin = false;
        while let Some(frame) = net.poll_tcp(src_port, Some((dst_ip, port))) {
            if frame.len() < 14 + 20 + 20 || be16(&frame, 12) != ETH_TYPE_IPV4 { continue; }
            let ip = &frame[14..];
            let ihl = ((ip[0] & 0x0F) as usize) * 4;
            let total_ip = be16(ip, 2) as usize;
            if ip.len() < total_ip || total_ip < ihl + 20 || ip[9] != IP_PROTO_TCP || ip[12..16] != dst_ip {
                continue;
            }
            let tcp = &ip[ihl..total_ip];
            if be16(tcp, 0) != port || be16(tcp, 2) != src_port { continue; }
            let doff = ((tcp[12] >> 4) as usize) * 4;
            if tcp.len() < doff { continue; }
            let seg_seq = be32(tcp, 4);
            let flags = tcp[13];
            let payload = &tcp[doff..];
            if !payload.is_empty() && seg_seq == peer_seq {
                if body.len() < 16384 {
                    let take = payload.len().min(16384 - body.len());
                    body.extend_from_slice(&payload[..take]);
                }
                peer_seq = peer_seq.wrapping_add(payload.len() as u32);
                let ack_seg = build_tcp_segment(net.ip, dst_ip, src_port, port, my_seq, peer_seq, 0x10, &[]);
                let _ = net.build_ipv4(dst_mac, dst_ip, IP_PROTO_TCP, &ack_seg);
            }
            if (flags & 0x01) != 0 {
                // FIN
                peer_seq = peer_seq.wrapping_add(1);
                let fin_ack = build_tcp_segment(net.ip, dst_ip, src_port, port, my_seq, peer_seq, 0x11, &[]);
                let _ = net.build_ipv4(dst_mac, dst_ip, IP_PROTO_TCP, &fin_ack);
                got_fin = true;
                break;
            }
            if (flags & 0x04) != 0 {
                got_fin = true;
                break;
            }
        }
        if got_fin { break; }
        wait_ticks(1);
    }

    if body.is_empty() {
        Err("SERVIDOR NAO ENVIOU DADOS HTTP")
    } else {
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

#[derive(Debug)]
pub struct NetIoErr;

impl core::fmt::Display for NetIoErr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("NetIoErr")
    }
}

impl core::error::Error for NetIoErr {}

impl embedded_io::Error for NetIoErr {
    fn kind(&self) -> ErrorKind {
        ErrorKind::Other
    }
}

/// Fluxo TCP persistente compatível com `embedded_io::{Read, Write}` (usado por `embedded-tls` e Sockets Ring 3!)
pub struct TcpStream {
    dst_ip: [u8; 4],
    dst_mac: [u8; 6],
    src_port: u16,
    dst_port: u16,
    my_seq: u32,
    peer_seq: u32,
    rx_buf: VecDeque<u8>,
    closed: bool,
    owner_pid: u64,
    tracked: bool,
}

impl ErrorType for TcpStream {
    type Error = NetIoErr;
}

impl TcpStream {
    /// Escuta uma porta TCP local ate receber um SYN (servidor HTTP/FTP Ring 3!)
    pub fn accept(local_port: u16, timeout_ticks: u64) -> Result<Self, &'static str> {
        let owner_pid = crate::sched::current_pid();
        let owner_app = crate::sched::current_name();
        let mut guard = NET.lock();
        let net = guard.as_mut().ok_or("REDE INDISPONIVEL")?;
        if net.ip == [0; 4] {
            return Err("SEM IP CONFIGURADO");
        }
        let deadline = idt::ticks() + timeout_ticks.max(1);
        while idt::ticks() < deadline {
            while let Some(frame) = net.poll_tcp(local_port, None) {
                if frame.len() < 14 + 20 + 20 || be16(&frame, 12) != ETH_TYPE_IPV4 { continue; }
                let ip = &frame[14..];
                let ihl = ((ip[0] & 0x0F) as usize) * 4;
                if ip.len() < ihl + 20 || ip[9] != IP_PROTO_TCP { continue; }
                let tcp = &ip[ihl..];
                if be16(tcp, 2) != local_port { continue; }
                let flags = tcp[13];
                if (flags & 0x02) != 0 && (flags & 0x10) == 0 {
                    // SYN recebido!
                    let mut peer_mac = [0u8; 6];
                    peer_mac.copy_from_slice(&frame[6..12]);
                    let mut peer_ip = [0u8; 4];
                    peer_ip.copy_from_slice(&ip[12..16]);
                    let peer_port = be16(tcp, 0);
                    if !firewall_check(true, peer_ip, local_port, owner_pid, &owner_app) { continue; }
                    let peer_seq = be32(tcp, 4).wrapping_add(1);
                    let mut my_seq = 0x5152_0000u32 ^ (idt::ticks() as u32);
                    let syn_ack = build_tcp_segment(net.ip, peer_ip, local_port, peer_port, my_seq, peer_seq, 0x12, &[]);
                    net.build_ipv4(peer_mac, peer_ip, IP_PROTO_TCP, &syn_ack)?;
                    my_seq = my_seq.wrapping_add(1);
                    track_connection(TrackedConnection { pid: owner_pid, app: owner_app.clone(), inbound: true, remote: peer_ip, local_port, remote_port: peer_port });
                    return Ok(Self {
                        dst_ip: peer_ip,
                        dst_mac: peer_mac,
                        src_port: local_port,
                        dst_port: peer_port,
                        my_seq,
                        peer_seq,
                        rx_buf: VecDeque::new(),
                        closed: false,
                        owner_pid, tracked: true,
                    });
                }
            }
            wait_ticks(1);
        }
        Err("TIMEOUT ACCEPT")
    }

    pub fn connect(dst_ip: [u8; 4], dst_port: u16) -> Result<Self, &'static str> {
        let owner_pid = crate::sched::current_pid();
        let owner_app = crate::sched::current_name();
        if !firewall_check(false, dst_ip, dst_port, owner_pid, &owner_app) { return Err("BLOQUEADO PELO YASMIN FIREWALL"); }
        let mut guard = NET.lock();
        let net = guard.as_mut().ok_or("REDE INDISPONIVEL")?;
        if net.ip == [0; 4] {
            return Err("SEM IP CONFIGURADO");
        }
        let hop = net.next_hop_ip(dst_ip);
        let dst_mac = net.resolve_mac(hop).ok_or("FALHA ARP PARA DESTINO")?;
        let src_port = net.alloc_port();
        let mut my_seq = 0x2040_6000u32 ^ (idt::ticks() as u32);

        let syn = build_tcp_segment(net.ip, dst_ip, src_port, dst_port, my_seq, 0, 0x02, &[]);
        net.build_ipv4(dst_mac, dst_ip, IP_PROTO_TCP, &syn)?;
        my_seq = my_seq.wrapping_add(1);

        let mut srv_ack = None;
        let deadline = idt::ticks() + 200;
        while idt::ticks() < deadline {
            while let Some(frame) = net.poll_tcp(src_port, Some((dst_ip, dst_port))) {
                if frame.len() < 14 + 20 + 20 || be16(&frame, 12) != ETH_TYPE_IPV4 { continue; }
                let ip = &frame[14..];
                let ihl = ((ip[0] & 0x0F) as usize) * 4;
                if ip.len() < ihl + 20 || ip[9] != IP_PROTO_TCP || ip[12..16] != dst_ip { continue; }
                let tcp = &ip[ihl..];
                if be16(tcp, 0) != dst_port || be16(tcp, 2) != src_port { continue; }
                let flags = tcp[13];
                if (flags & 0x12) == 0x12 {
                    srv_ack = Some(be32(tcp, 4).wrapping_add(1));
                    break;
                }
                if (flags & 0x04) != 0 {
                    return Err("CONEXAO RECUSADA (TCP RST)");
                }
            }
            if srv_ack.is_some() { break; }
            wait_ticks(1);
        }

        let peer_seq = srv_ack.ok_or("TIMEOUT NO HANDSHAKE TCP")?;
        let ack_seg = build_tcp_segment(net.ip, dst_ip, src_port, dst_port, my_seq, peer_seq, 0x10, &[]);
        net.build_ipv4(dst_mac, dst_ip, IP_PROTO_TCP, &ack_seg)?;
        track_connection(TrackedConnection { pid: owner_pid, app: owner_app.clone(), inbound: false, remote: dst_ip, local_port: src_port, remote_port: dst_port });

        Ok(Self {
            dst_ip,
            dst_mac,
            src_port,
            dst_port,
            my_seq,
            peer_seq,
            rx_buf: VecDeque::with_capacity(4096),
            closed: false,
            owner_pid, tracked: true,
        })
    }

    fn pump_rx(&mut self, wait_limit_ticks: u64) {
        let mut guard = NET.lock();
        let Some(net) = guard.as_mut() else { return; };
        let deadline = idt::ticks() + wait_limit_ticks;
        loop {
            while let Some(frame) = net.poll_tcp(self.src_port, Some((self.dst_ip, self.dst_port))) {
                if frame.len() < 14 + 20 + 20 || be16(&frame, 12) != ETH_TYPE_IPV4 { continue; }
                let ip = &frame[14..];
                let ihl = ((ip[0] & 0x0F) as usize) * 4;
                let total_ip = be16(ip, 2) as usize;
                if ihl < 20 || ip.len() < total_ip || total_ip < ihl + 20 || ip[9] != IP_PROTO_TCP || ip[12..16] != self.dst_ip {
                    continue;
                }
                let tcp = &ip[ihl..total_ip];
                if be16(tcp, 0) != self.dst_port || be16(tcp, 2) != self.src_port { continue; }
                let doff = ((tcp[12] >> 4) as usize) * 4;
                if tcp.len() < doff { continue; }
                let seg_seq = be32(tcp, 4);
                let flags = tcp[13];
                let payload = &tcp[doff..];
                if flags & 0x04 != 0 {
                    self.closed = true;
                    break;
                }
                if payload.is_empty() && flags & 0x01 == 0 { continue; }

                // Only deliver contiguous bytes. Repeat the cumulative ACK on
                // gaps and retransmissions so the sender can recover a loss.
                let skip = self.peer_seq.wrapping_sub(seg_seq) as usize;
                if skip <= payload.len() {
                    let fresh = &payload[skip..];
                    self.rx_buf.extend(fresh.iter().copied());
                    self.peer_seq = self.peer_seq.wrapping_add(fresh.len() as u32);
                    if flags & 0x01 != 0 {
                        self.peer_seq = self.peer_seq.wrapping_add(1);
                        self.closed = true;
                    }
                }
                let ack = build_tcp_segment(net.ip, self.dst_ip, self.src_port,
                    self.dst_port, self.my_seq, self.peer_seq, 0x10, &[]);
                let _ = net.build_ipv4(self.dst_mac, self.dst_ip, IP_PROTO_TCP, &ack);
                if self.closed { break; }
            }
            if !self.rx_buf.is_empty() || self.closed || idt::ticks() >= deadline {
                break;
            }
            wait_ticks(1);
        }
    }

    pub fn close(&mut self) {
        if self.tracked {
            untrack_connection(self.owner_pid, self.src_port, self.dst_ip, self.dst_port);
            self.tracked = false;
        }
        if self.closed {
            return;
        }
        self.closed = true;
        if let Some(net) = NET.lock().as_mut() {
            let fin = build_tcp_segment(net.ip, self.dst_ip, self.src_port, self.dst_port, self.my_seq, self.peer_seq, 0x11, &[]);
            let _ = net.build_ipv4(self.dst_mac, self.dst_ip, IP_PROTO_TCP, &fin);
        }
    }
}

impl TcpStream {
    pub fn poll_readable(&mut self) -> bool {
        if self.rx_buf.is_empty() && !self.closed {
            self.pump_rx(0);
        }
        !self.rx_buf.is_empty() || self.closed
    }

    pub fn read_nonblock(&mut self, buf: &mut [u8]) -> Option<usize> {
        if buf.is_empty() {
            return Some(0);
        }
        if self.rx_buf.is_empty() && !self.closed {
            self.pump_rx(0);
        }
        if self.rx_buf.is_empty() {
            return if self.closed { Some(0) } else { None };
        }
        let n = self.rx_buf.len().min(buf.len());
        for slot in &mut buf[..n] {
            *slot = self.rx_buf.pop_front().unwrap_or(0);
        }
        Some(n)
    }
}

impl Drop for TcpStream {
    fn drop(&mut self) {
        self.close();
    }
}

impl Read for TcpStream {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.rx_buf.is_empty() && !self.closed {
            self.pump_rx(200);
        }
        if self.rx_buf.is_empty() && !self.closed {
            return Err(NetIoErr);
        }
        let n = self.rx_buf.len().min(buf.len());
        for slot in &mut buf[..n] {
            *slot = self.rx_buf.pop_front().unwrap_or(0);
        }
        Ok(n)
    }
}

impl Write for TcpStream {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        if self.closed {
            return Err(NetIoErr);
        }
        let mut guard = NET.lock();
        let net = guard.as_mut().ok_or(NetIoErr)?;
        let mut sent = 0usize;
        while sent < buf.len() {
            let chunk = (buf.len() - sent).min(1400);
            let seg = build_tcp_segment(
                net.ip,
                self.dst_ip,
                self.src_port,
                self.dst_port,
                self.my_seq,
                self.peer_seq,
                0x18,
                &buf[sent..sent + chunk],
            );
            net.build_ipv4(self.dst_mac, self.dst_ip, IP_PROTO_TCP, &seg).map_err(|_| NetIoErr)?;
            self.my_seq = self.my_seq.wrapping_add(chunk as u32);
            sent += chunk;
        }
        Ok(sent)
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Returns true when the stack has a configured global/RA IPv6 address.
#[allow(dead_code)]
pub fn ipv6_ready() -> bool {
    status().is_some_and(|s| s.ipv6_ok)
}

/// TTL-aware DNS cache entry (IPv4 `A` records).
struct DnsCacheEntry {
    host: String,
    ip: [u8; 4],
    expires_tick: u64,
}

static DNS_CACHE: Mutex<Vec<DnsCacheEntry>> = Mutex::new(Vec::new());
static DNS_CACHE_HITS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static DNS_CACHE_MISSES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

#[allow(dead_code)]
pub fn dns_cache_get(host: &str) -> Option<[u8; 4]> {
    let now = idt::ticks();
    let mut cache = DNS_CACHE.lock();
    cache.retain(|e| e.expires_tick > now);
    if let Some(e) = cache.iter().find(|e| e.host.eq_ignore_ascii_case(host)) {
        DNS_CACHE_HITS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        return Some(e.ip);
    }
    DNS_CACHE_MISSES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    None
}

#[allow(dead_code)]
pub fn dns_cache_put(host: &str, ip: [u8; 4], ttl_secs: u32) {
    let ttl_ticks = (ttl_secs.clamp(5, 3600) as u64) * 100;
    let expires_tick = idt::ticks().saturating_add(ttl_ticks);
    let mut cache = DNS_CACHE.lock();
    if let Some(e) = cache.iter_mut().find(|e| e.host.eq_ignore_ascii_case(host)) {
        e.ip = ip;
        e.expires_tick = expires_tick;
        return;
    }
    if cache.len() >= 64 {
        cache.remove(0);
    }
    cache.push(DnsCacheEntry { host: String::from(host), ip, expires_tick });
}

/// Firewall security profile (`Home`, `Public`, `Strict`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
#[allow(dead_code)]
pub enum FirewallProfile {
    Home = 0,
    Public = 1,
    Strict = 2,
}

static FIREWALL_PROFILE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[allow(dead_code)]
pub fn set_firewall_profile(profile: FirewallProfile) {
    FIREWALL_PROFILE.store(profile as u8, core::sync::atomic::Ordering::Release);
    match profile {
        FirewallProfile::Home => set_firewall_enabled(false),
        FirewallProfile::Public => {
            set_firewall_enabled(true);
            let _ = set_firewall_rule("*", true, 23, false); // block Telnet
            let _ = set_firewall_rule("*", true, 21, false); // block FTP
        }
        FirewallProfile::Strict => {
            set_firewall_enabled(true);
            let _ = set_firewall_rule("*", true, 0, false); // block all inbound
        }
    }
}

#[allow(dead_code)]
pub fn firewall_profile() -> FirewallProfile {
    match FIREWALL_PROFILE.load(core::sync::atomic::Ordering::Acquire) {
        1 => FirewallProfile::Public,
        2 => FirewallProfile::Strict,
        _ => FirewallProfile::Home,
    }
}

/// Persists current firewall state/rules to `C:\YASMIN\FIREWALL.INI`.
#[allow(dead_code)]
pub fn save_firewall_rules_to_disk() -> Result<(), &'static str> {
    let dir = crate::fs::fat32::directory("C:/YASMIN")?;
    let ini = export_firewall_rules_ini();
    crate::fs::fat32::save_file_exact(dir, "FIREWALL.INI", ini.as_bytes()).map(|_| ())
}

/// Loads saved firewall state/rules from `C:\YASMIN\FIREWALL.INI` if present.
#[allow(dead_code)]
pub fn load_firewall_rules_from_disk() {
    if let Ok(dir) = crate::fs::fat32::directory("C:/YASMIN") {
        if let Some(ent) = crate::fs::fat32::find_entry(dir, "FIREWALL.INI") {
            if let Ok(bytes) = crate::fs::fat32::read_complete(&ent, 32 * 1024) {
                if let Ok(text) = core::str::from_utf8(&bytes) {
                    import_firewall_rules_ini(text);
                }
            }
        }
    }
}

/// Local anti-tracking DNS blocklist loaded from `C:\YASMIN\HOSTS.BLOCK`.
static DNS_BLOCKLIST: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn load_dns_blocklist(raw: &str) {
    let mut list = DNS_BLOCKLIST.lock();
    list.clear();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let host = t.split_whitespace().last().unwrap_or(t);
        if !host.is_empty() && list.len() < 256 {
            list.push(host.to_ascii_lowercase());
        }
    }
}

#[allow(dead_code)]
pub fn is_dns_blocked(hostname: &str) -> bool {
    let lower = hostname.trim().to_ascii_lowercase();
    DNS_BLOCKLIST
        .lock()
        .iter()
        .any(|b| lower == *b || lower.ends_with(&format!(".{}", b)))
}

#[allow(dead_code)]
pub fn dns_cache_stats() -> (usize, u64, u64) {
    (
        DNS_CACHE.lock().len(),
        DNS_CACHE_HITS.load(core::sync::atomic::Ordering::Relaxed),
        DNS_CACHE_MISSES.load(core::sync::atomic::Ordering::Relaxed),
    )
}

/// RFC 6298 adaptive TCP RTT/RTO estimator (in 10 ms scheduler ticks).
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct TcpRttEstimator {
    pub srtt: u32,
    pub rttvar: u32,
    pub rto: u32,
    seeded: bool,
}

#[allow(dead_code)]
impl TcpRttEstimator {
    pub const fn new() -> Self {
        Self { srtt: 0, rttvar: 0, rto: 100, seeded: false } // initial 1s RTO
    }

    pub fn sample(&mut self, rtt_ticks: u32) {
        let r = rtt_ticks.max(1);
        if !self.seeded {
            self.srtt = r;
            self.rttvar = (r / 2).max(1);
            self.seeded = true;
        } else {
            let diff = self.srtt.abs_diff(r);
            self.rttvar = (3 * self.rttvar + diff) / 4;
            self.srtt = (7 * self.srtt + r) / 8;
        }
        self.rto = (self.srtt + 4 * self.rttvar).clamp(20, 600);
    }

    pub fn backoff(&mut self) {
        self.rto = self.rto.saturating_mul(2).min(600);
    }
}

/// Decodes an HTTP/1.1 `Transfer-Encoding: chunked` body into contiguous bytes.
#[allow(dead_code)]
pub fn decode_http_chunked(body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    loop {
        let line_end = body[pos..].windows(2).position(|w| w == b"\r\n")?;
        let size_line = core::str::from_utf8(&body[pos..pos + line_end]).ok()?;
        let hex = size_line.split(';').next()?.trim();
        let chunk_len = usize::from_str_radix(hex, 16).ok()?;
        pos = pos.checked_add(line_end + 2)?;
        if chunk_len == 0 {
            return Some(out);
        }
        let end = pos.checked_add(chunk_len)?;
        if end + 2 > body.len() {
            return None;
        }
        out.extend_from_slice(&body[pos..end]);
        pos = end + 2;
    }
}

/// DHCP lease state tracking for non-blocking background renewal checks.
static DHCP_LEASE_START_TICK: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static DHCP_LEASE_SECS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(3600);

#[allow(dead_code)]
pub fn dhcp_record_lease(lease_secs: u64) {
    DHCP_LEASE_START_TICK.store(idt::ticks(), core::sync::atomic::Ordering::Release);
    DHCP_LEASE_SECS.store(lease_secs.max(60), core::sync::atomic::Ordering::Release);
}

#[allow(dead_code)]
pub fn dhcp_needs_renew() -> bool {
    let start = DHCP_LEASE_START_TICK.load(core::sync::atomic::Ordering::Acquire);
    if start == 0 {
        return false;
    }
    let lease_ticks = DHCP_LEASE_SECS.load(core::sync::atomic::Ordering::Acquire).saturating_mul(100);
    // RFC 2131 T1 renewal threshold at 50% of lease duration.
    idt::ticks().saturating_sub(start) >= lease_ticks / 2
}

/// Fast zero-copy loopback queue (`127.0.0.1`) bypassing Ethernet/ARP/NIC serialization.
static LOOPBACK_QUEUE: Mutex<VecDeque<(u16, Vec<u8>)>> = Mutex::new(VecDeque::new());

#[allow(dead_code)]
pub fn loopback_send(dst_port: u16, payload: Vec<u8>) -> Result<(), &'static str> {
    let mut q = LOOPBACK_QUEUE.lock();
    if q.len() >= 128 {
        return Err("LOOPBACK_CHEIO");
    }
    q.push_back((dst_port, payload));
    Ok(())
}

#[allow(dead_code)]
pub fn loopback_recv(dst_port: u16) -> Option<Vec<u8>> {
    let mut q = LOOPBACK_QUEUE.lock();
    let pos = q.iter().position(|(p, _)| *p == dst_port)?;
    q.remove(pos).map(|(_, data)| data)
}

#[allow(dead_code)]
pub fn loopback_pending() -> usize {
    LOOPBACK_QUEUE.lock().len()
}

/// Builds a 48-byte RFC 5905 SNTP/NTP client request packet (UDP port 123).
#[allow(dead_code)]
pub fn build_ntp_request() -> [u8; 48] {
    let mut pkt = [0u8; 48];
    pkt[0] = 0x23; // LI=0, VN=4, Mode=3 (client)
    pkt
}

/// Extracts Unix epoch seconds from a 48-byte SNTP/NTP server response.
#[allow(dead_code)]
pub fn parse_ntp_response_unix_secs(pkt: &[u8]) -> Option<u64> {
    if pkt.len() < 48 {
        return None;
    }
    let ntp_secs = be32(pkt, 40) as u64;
    const NTP_TO_UNIX_DELTA: u64 = 2_208_988_800;
    ntp_secs.checked_sub(NTP_TO_UNIX_DELTA)
}

/// SSH-2.0 server banner and public-key format validation helpers.
#[allow(dead_code)]
pub fn ssh_server_banner() -> &'static str {
    "SSH-2.0-YasminOS_1.0"
}

#[allow(dead_code)]
pub fn is_valid_ssh_authorized_key(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("ssh-ed25519 ") || t.starts_with("ssh-rsa ") || t.starts_with("ecdsa-sha2-")
}

/// Generates a compact `netstat` report of active tracked connections and firewall counters.
#[allow(dead_code)]
pub fn format_netstat_report() -> String {
    let conns = tracked_connections();
    let mut out = format!(
        "=== NETSTAT (Yasmin OS) ===\nAtivas: {} | Permitidas: {} | Bloqueadas: {} | Loopback: {}\n",
        conns.len(),
        firewall_allowed_count(),
        firewall_blocked_count(),
        loopback_pending()
    );
    for c in conns {
        let dir = if c.inbound { "IN " } else { "OUT" };
        out.push_str(&format!(
            "{} PID={} {} {}:{} <-> :{}\n",
            dir, c.pid, c.app, format_ip(c.remote), c.remote_port, c.local_port
        ));
    }
    out
}

/// Background download registry supporting HTTP `Range: bytes=<offset>-` resume.
#[derive(Clone)]
#[allow(dead_code)]
pub struct DownloadEntry {
    pub id: u64,
    pub url: String,
    pub received: u64,
    pub total: Option<u64>,
    pub completed: bool,
}

static NEXT_DOWNLOAD_ID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
static DOWNLOADS: Mutex<Vec<DownloadEntry>> = Mutex::new(Vec::new());

#[allow(dead_code)]
pub fn download_start(url: &str, total: Option<u64>) -> u64 {
    let id = NEXT_DOWNLOAD_ID.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let mut list = DOWNLOADS.lock();
    if list.len() >= 32 {
        list.remove(0);
    }
    list.push(DownloadEntry { id, url: String::from(url), received: 0, total, completed: false });
    id
}

#[allow(dead_code)]
pub fn download_progress(id: u64, received: u64, completed: bool) {
    if let Some(d) = DOWNLOADS.lock().iter_mut().find(|d| d.id == id) {
        d.received = received;
        d.completed = completed;
    }
}

#[allow(dead_code)]
pub fn download_resume_header(received_bytes: u64) -> String {
    format!("Range: bytes={}-\r\n", received_bytes)
}

#[allow(dead_code)]
pub fn active_downloads() -> Vec<DownloadEntry> {
    DOWNLOADS.lock().clone()
}
