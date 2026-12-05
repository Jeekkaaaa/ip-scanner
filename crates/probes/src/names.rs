//! Обратный DNS (PTR) — только у DNS-серверов внутри локальной сети, и тот же
//! вопрос самому устройству по mDNS (порт 5353): так отвечают Linux с avahi,
//! принтеры, техника Apple, у которых нет записи в DNS роутера.
//!
//! Системный резолвер не используем: если в системе указан публичный DNS
//! (8.8.8.8, 1.1.1.1), запросы «чьё имя у 192.168.0.x» ушли бы наружу вместе
//! со списком внутренних адресов. Здесь запрос собираем сами и шлём только
//! на частные адреса.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use tokio::net::UdpSocket;

const TIMEOUT: Duration = Duration::from_millis(1200);
const MDNS_TIMEOUT: Duration = Duration::from_millis(700);
const TYPE_PTR: u16 = 12;

/// Адрес внутри локальной сети: RFC 1918, CGNAT/Tailscale (100.64/10), link-local.
/// Петля (127.0.0.53 у systemd-resolved) не годится: она сама ходит наружу.
pub fn is_local_dns(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private() || ip.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]))
}

fn query(id: u16, ip: Ipv4Addr) -> Vec<u8> {
    let mut p = Vec::with_capacity(48);
    p.extend_from_slice(&id.to_be_bytes());
    // RD (рекурсия) для DNS-сервера; mDNS-ответчики этот бит игнорируют.
    p.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    let o = ip.octets();
    let octets = [o[3], o[2], o[1], o[0]].map(|b| b.to_string());
    for label in octets.iter().map(String::as_str).chain(["in-addr", "arpa"]) {
        p.push(label.len() as u8);
        p.extend_from_slice(label.as_bytes());
    }
    p.push(0);
    p.extend_from_slice(&TYPE_PTR.to_be_bytes());
    p.extend_from_slice(&1u16.to_be_bytes());
    p
}

/// Имя по смещению с учётом сжатия; возвращает имя и позицию сразу после него.
fn read_name(msg: &[u8], mut pos: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut end = None;
    for _ in 0..64 {
        let len = *msg.get(pos)? as usize;
        if len == 0 {
            let after = *end.get_or_insert(pos + 1);
            return Some((labels.join("."), after));
        }
        if len & 0xC0 == 0xC0 {
            let ptr = ((len & 0x3F) << 8) | *msg.get(pos + 1)? as usize;
            end.get_or_insert(pos + 2);
            pos = ptr;
            continue;
        }
        let label = msg.get(pos + 1..pos + 1 + len)?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        pos += 1 + len;
    }
    None
}

fn parse(msg: &[u8], id: u16) -> Option<String> {
    if msg.len() < 12 || u16::from_be_bytes([msg[0], msg[1]]) != id || msg[3] & 0x0F != 0 {
        return None;
    }
    let qd = u16::from_be_bytes([msg[4], msg[5]]);
    let an = u16::from_be_bytes([msg[6], msg[7]]);
    let mut pos = 12;
    for _ in 0..qd {
        pos = read_name(msg, pos)?.1 + 4;
    }
    for _ in 0..an {
        let (_, after) = read_name(msg, pos)?;
        let rtype = u16::from_be_bytes([*msg.get(after)?, *msg.get(after + 1)?]);
        let rdlen = u16::from_be_bytes([*msg.get(after + 8)?, *msg.get(after + 9)?]) as usize;
        let rdata = after + 10;
        if rtype == TYPE_PTR {
            let (name, _) = read_name(msg, rdata)?;
            return (!name.is_empty()).then_some(name);
        }
        pos = rdata + rdlen;
    }
    None
}

async fn ask(server: SocketAddrV4, ip: Ipv4Addr, timeout: Duration) -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let id = (u32::from(ip) as u16) ^ 0x5a5a;
    sock.send_to(&query(id, ip), server).await.ok()?;
    let mut buf = [0u8; 1500];
    let (n, from) = tokio::time::timeout(timeout, sock.recv_from(&mut buf))
        .await
        .ok()?
        .ok()?;
    // Ответ должен прийти от того, кого спрашивали.
    if from.ip() != std::net::IpAddr::V4(*server.ip()) {
        return None;
    }
    parse(&buf[..n], id)
}

/// Имя устройства по mDNS: обычный DNS-вопрос с непривилегированного порта
/// прямо на 5353 устройства («legacy unicast»), ответ приходит ему же.
/// Хвост `.local` отрезаем: это всегда он.
pub async fn mdns_name(ip: Ipv4Addr) -> Option<String> {
    mdns_at(SocketAddrV4::new(ip, 5353), ip).await
}

async fn mdns_at(addr: SocketAddrV4, ip: Ipv4Addr) -> Option<String> {
    let name = ask(addr, ip, MDNS_TIMEOUT).await?;
    let name = name.trim_end_matches('.');
    let short = name.strip_suffix(".local").unwrap_or(name);
    (!short.is_empty()).then(|| short.to_string())
}

/// Имя этого компьютера из системы, без запросов в сеть.
pub fn local_hostname() -> Option<String> {
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        std::fs::read_to_string("/etc/hostname")
            .ok()
            .or_else(|| std::env::var("HOSTNAME").ok())
    };
    name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

pub async fn reverse_dns(ip: Ipv4Addr, servers: &[Ipv4Addr]) -> Option<String> {
    for server in servers.iter().filter(|s| is_local_dns(**s)) {
        if let Some(name) = ask(SocketAddrV4::new(*server, 53), ip, TIMEOUT).await {
            return Some(name.trim_end_matches('.').to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_servers() {
        assert!(is_local_dns(Ipv4Addr::new(192, 168, 0, 1)));
        assert!(is_local_dns(Ipv4Addr::new(100, 100, 100, 100)));
        assert!(!is_local_dns(Ipv4Addr::new(8, 8, 8, 8)));
        assert!(!is_local_dns(Ipv4Addr::new(1, 1, 1, 1)));
        assert!(!is_local_dns(Ipv4Addr::new(127, 0, 0, 53)));
    }

    #[tokio::test]
    async fn mdns_answer_drops_local_suffix() {
        let responder = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = match responder.local_addr().unwrap() {
            std::net::SocketAddr::V4(a) => a,
            _ => unreachable!(),
        };
        let ip = Ipv4Addr::new(192, 168, 0, 130);
        tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let (n, from) = responder.recv_from(&mut buf).await.unwrap();
            let mut r = buf[..n].to_vec();
            r[2] = 0x84;
            r[3] = 0x00;
            r[7] = 1;
            r.extend_from_slice(&[0xC0, 12, 0, 12, 0, 1, 0, 0, 0, 10]);
            let rdata = b"\x05k3s-1\x05local\x00";
            r.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
            r.extend_from_slice(rdata);
            responder.send_to(&r, from).await.unwrap();
        });
        assert_eq!(mdns_at(addr, ip).await.as_deref(), Some("k3s-1"));
    }

    #[test]
    fn query_and_compressed_answer() {
        let q = query(7, Ipv4Addr::new(192, 168, 0, 134));
        // Ответ: тот же вопрос и запись PTR с указателем на имя вопроса.
        let mut r = q.clone();
        r[2] = 0x81;
        r[3] = 0x80;
        r[7] = 1;
        r.extend_from_slice(&[0xC0, 12, 0, 12, 0, 1, 0, 0, 0, 60]);
        let rdata = b"\x04node\x03lan\x00";
        r.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        r.extend_from_slice(rdata);
        assert_eq!(parse(&r, 7).as_deref(), Some("node.lan"));
        assert_eq!(parse(&r, 8), None);
    }
}
