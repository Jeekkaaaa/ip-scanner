//! Камеры: поиск ONVIF (WS-Discovery) и RTSP OPTIONS. Разбор ответов — в
//! `scanner_core::camera`.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use scanner_core::camera::{PROBE_KINDS, probe_message};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UdpSocket;

use crate::ports::{CONNECT_TIMEOUT, connect};

const GROUP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 3702);
/// Сколько ждать ответов: камеры отвечают с задержкой до секунды (по стандарту
/// случайная пауза, чтобы не отвечать всем разом).
const LISTEN: Duration = Duration::from_millis(2500);
const RTSP_READ: Duration = Duration::from_millis(1500);
/// Ответов на сеть не больше этого (в сети бывает много камер, но не тысячи),
/// и от одного адреса — не больше двух на запрос: шумный или злой отправитель
/// не забьёт память и не займёт весь разбор.
const MAX_REPLIES: usize = 512;
const PER_SENDER: usize = 2 * PROBE_KINDS.len();

/// Поиск во всех своих сетях: с каждого адреса по два запроса (камеры и
/// устройства ONVIF), в группу 239.255.255.250:3702, TTL 1 — за роутер не уходит.
pub async fn discover(own: &[Ipv4Addr]) -> Vec<(Ipv4Addr, String)> {
    let mut tasks = tokio::task::JoinSet::new();
    for addr in own.iter().copied() {
        tasks.spawn(async move { discover_from(addr).await.unwrap_or_default() });
    }
    let mut out = Vec::new();
    while let Some(r) = tasks.join_next().await {
        out.extend(r.unwrap_or_default());
    }
    out
}

async fn discover_from(addr: Ipv4Addr) -> std::io::Result<Vec<(Ipv4Addr, String)>> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_multicast_if_v4(&addr)?;
    s.set_multicast_ttl_v4(1)?;
    s.set_multicast_loop_v4(false)?;
    s.bind(&SocketAddr::from(SocketAddrV4::new(addr, 0)).into())?;
    s.set_nonblocking(true)?;
    let sock = UdpSocket::from_std(s.into())?;
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        ^ u128::from(u32::from(addr));
    for (i, kind) in PROBE_KINDS.iter().enumerate() {
        let id = message_id(seed.wrapping_add(i as u128));
        sock.send_to(probe_message(&id, kind).as_bytes(), GROUP)
            .await?;
    }
    let mut out: Vec<(Ipv4Addr, String)> = Vec::new();
    let mut buf = vec![0u8; 16 * 1024];
    let deadline = tokio::time::Instant::now() + LISTEN;
    while out.len() < MAX_REPLIES
        && let Ok(Ok((n, from))) = tokio::time::timeout_at(deadline, sock.recv_from(&mut buf)).await
    {
        if let SocketAddr::V4(v4) = from
            && out.iter().filter(|(ip, _)| ip == v4.ip()).count() < PER_SENDER
        {
            out.push((*v4.ip(), String::from_utf8_lossy(&buf[..n]).into_owned()));
        }
    }
    Ok(out)
}

/// UUID вида 8-4-4-4-12 из числа: уникальность нужна только в пределах поиска.
fn message_id(x: u128) -> String {
    let h = format!(
        "{:032x}",
        x.wrapping_mul(0x9e37_79b9_7f4a_7c15_f39c_c060_5ced_c835)
    );
    format!(
        "{}-{}-4{}-a{}-{}",
        &h[0..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    )
}

/// RTSP OPTIONS: один запрос без пароля, ответ — первые 2 КБ.
pub async fn rtsp_options(ip: Ipv4Addr) -> Option<String> {
    rtsp_at(ip, 554).await
}

async fn rtsp_at(ip: Ipv4Addr, port: u16) -> Option<String> {
    let mut s = connect(ip, port, CONNECT_TIMEOUT).await?;
    let req = format!(
        "OPTIONS rtsp://{ip}:{port}/ RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: ip-scanner\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.ok()?;
    let mut buf = vec![0u8; 2048];
    let n = tokio::time::timeout(RTSP_READ, s.read(&mut buf))
        .await
        .ok()?
        .ok()?;
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_look_like_uuid() {
        let a = message_id(1);
        assert_eq!(a.len(), 36);
        assert_eq!(a.matches('-').count(), 4);
        assert_ne!(a, message_id(2));
    }

    #[tokio::test]
    async fn rtsp_reply_is_read() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = l.accept().await.unwrap();
            let mut b = [0u8; 256];
            let _ = c.read(&mut b).await;
            c.write_all(b"RTSP/1.0 200 OK\r\nCSeq: 1\r\nServer: Hikvision\r\n\r\n")
                .await
                .unwrap();
        });
        let reply = rtsp_at(Ipv4Addr::LOCALHOST, port).await.unwrap();
        assert!(scanner_core::camera::parse_rtsp(&reply).unwrap().rtsp);
    }
}
