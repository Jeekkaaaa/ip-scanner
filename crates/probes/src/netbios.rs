//! Имя компьютера по NetBIOS: запрос статуса узла (NBSTAT) на UDP 137.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use tokio::net::UdpSocket;

const TIMEOUT: Duration = Duration::from_millis(900);

/// Запрос статуса для имени «*»: заголовок, закодированное имя, тип NBSTAT, класс IN.
fn request(id: u16) -> Vec<u8> {
    let mut p = Vec::with_capacity(50);
    p.extend_from_slice(&id.to_be_bytes());
    p.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    p.push(0x20);
    let mut name = [0u8; 16];
    name[0] = b'*';
    for b in name {
        p.push(b'A' + (b >> 4));
        p.push(b'A' + (b & 0x0f));
    }
    p.push(0);
    p.extend_from_slice(&[0x00, 0x21, 0x00, 0x01]);
    p
}

/// Первое уникальное имя с суффиксом 0x00 (рабочая станция).
fn parse(resp: &[u8]) -> Option<String> {
    let mut i = 12;
    // Пропускаем имя в ответе.
    loop {
        let len = *resp.get(i)? as usize;
        if len == 0 {
            i += 1;
            break;
        }
        if len & 0xC0 == 0xC0 {
            i += 2;
            break;
        }
        i += 1 + len;
    }
    i += 2 + 2 + 4 + 2; // тип, класс, TTL, длина данных
    let count = *resp.get(i)? as usize;
    i += 1;
    for n in 0..count {
        let entry = resp.get(i + n * 18..i + n * 18 + 18)?;
        let suffix = entry[15];
        let group = entry[16] & 0x80 != 0;
        if suffix == 0x00 && !group {
            let name = String::from_utf8_lossy(&entry[..15]).trim().to_string();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

pub async fn name(ip: Ipv4Addr) -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let id = (u32::from(ip) & 0xffff) as u16;
    sock.send_to(&request(id), SocketAddrV4::new(ip, 137))
        .await
        .ok()?;
    let mut buf = [0u8; 1024];
    let (n, _) = tokio::time::timeout(TIMEOUT, sock.recv_from(&mut buf))
        .await
        .ok()?
        .ok()?;
    parse(&buf[..n])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_is_50_bytes() {
        let r = request(7);
        assert_eq!(r.len(), 50);
        assert_eq!(&r[13..15], b"CK"); // '*' = 0x2A
    }

    #[test]
    fn parses_status() {
        let mut resp = vec![0u8; 12];
        resp.push(0x20);
        resp.extend_from_slice(&[b'A'; 32]);
        resp.push(0);
        resp.extend_from_slice(&[0, 0x21, 0, 1, 0, 0, 0, 0, 0, 41]);
        resp.push(2);
        let mut group = *b"WORKGROUP      \x00\x80\x00";
        group[15] = 0;
        resp.extend_from_slice(&group);
        resp.extend_from_slice(b"DESKTOP-42     \x00\x04\x00");
        assert_eq!(parse(&resp).as_deref(), Some("DESKTOP-42"));
    }
}
