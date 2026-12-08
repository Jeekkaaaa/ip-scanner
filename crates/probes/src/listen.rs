//! «Без следов»: слушать mDNS (224.0.0.251:5353) и SSDP (239.255.255.250:1900)
//! без прав администратора, затем один запрос в каждую группу из каждой своей
//! сети. Порты общие с системными службами (avahi, «Обнаружение SSDP»
//! Windows): SO_REUSEADDR, на Unix ещё SO_REUSEPORT. Не вышло занять порт —
//! этот источник просто пропускаем. Разбор — `scanner_core::listen`.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use scanner_core::listen::{Packet, SSDP_SEARCH, mdns_query};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::time::Instant;

const MDNS: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353);
const SSDP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);

#[derive(Clone, Copy)]
enum Kind {
    Mdns,
    Ssdp,
    /// Свой сокет для запросов: ответы приходят сюда, разбираем по виду.
    Ask,
}

/// Слушать `quiet`, затем (если `ask`) по одному запросу mDNS и SSDP из каждой
/// своей сети и слушать ещё `after`.
pub async fn listen(
    own: &[Ipv4Addr],
    quiet: Duration,
    after: Duration,
    ask: bool,
) -> Vec<(Ipv4Addr, Packet)> {
    let start = Instant::now();
    let asked_at = start + quiet;
    let end = asked_at + if ask { after } else { Duration::ZERO };
    let mut tasks = tokio::task::JoinSet::new();
    for (group, kind) in [(MDNS, Kind::Mdns), (SSDP, Kind::Ssdp)] {
        if let Ok(sock) = group_socket(group, own) {
            tasks.spawn(receive(sock, kind, end));
        }
    }
    if ask {
        for addr in own.iter().copied() {
            let Ok(sock) = ask_socket(addr) else { continue };
            tasks.spawn(async move {
                tokio::time::sleep_until(asked_at).await;
                let _ = sock.send_to(&mdns_query(), MDNS).await;
                let _ = sock.send_to(SSDP_SEARCH.as_bytes(), SSDP).await;
                receive(sock, Kind::Ask, end).await
            });
        }
    }
    let mut out = Vec::new();
    while let Some(r) = tasks.join_next().await {
        out.extend(r.unwrap_or_default());
    }
    out.retain(|(ip, _)| !own.contains(ip));
    out
}

async fn receive(sock: UdpSocket, kind: Kind, end: Instant) -> Vec<(Ipv4Addr, Packet)> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; 9000];
    while let Ok(Ok((n, from))) = tokio::time::timeout_at(end, sock.recv_from(&mut buf)).await {
        let SocketAddr::V4(from) = from else { continue };
        let data = &buf[..n];
        let ssdp = match kind {
            Kind::Mdns => false,
            Kind::Ssdp => true,
            Kind::Ask => data.starts_with(b"HTTP/") || data.starts_with(b"NOTIFY"),
        };
        let p = if ssdp {
            Packet::Ssdp(String::from_utf8_lossy(data).into_owned())
        } else {
            Packet::Mdns(data.to_vec())
        };
        out.push((*from.ip(), p));
        // Шумная сеть: не копить без конца.
        if out.len() >= 4096 {
            break;
        }
    }
    out
}

/// Сокет на порту группы, вступивший в неё на каждом своём интерфейсе.
fn group_socket(group: SocketAddrV4, own: &[Ipv4Addr]) -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    #[cfg(all(unix, not(target_os = "solaris")))]
    s.set_reuse_port(true)?;
    s.bind(&SocketAddr::from(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, group.port())).into())?;
    let mut joined = false;
    for addr in own {
        joined |= s.join_multicast_v4(group.ip(), addr).is_ok();
    }
    if !joined {
        return Err(std::io::Error::other("не вступили в группу"));
    }
    s.set_nonblocking(true)?;
    UdpSocket::from_std(s.into())
}

/// Сокет для запросов из одной сети: TTL 1, за роутер не уходит.
fn ask_socket(addr: Ipv4Addr) -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_multicast_if_v4(&addr)?;
    s.set_multicast_ttl_v4(1)?;
    s.set_multicast_loop_v4(false)?;
    s.bind(&SocketAddr::from(SocketAddrV4::new(addr, 0)).into())?;
    s.set_nonblocking(true)?;
    UdpSocket::from_std(s.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Без сетей — без сокетов и без ожидания сверх заданного.
    #[tokio::test]
    async fn no_networks_no_packets() {
        let t = std::time::Instant::now();
        let got = listen(
            &[],
            Duration::from_millis(50),
            Duration::from_millis(50),
            true,
        )
        .await;
        assert!(got.is_empty());
        assert!(t.elapsed() < Duration::from_secs(2));
    }
}
