//! Linux: сырой ARP требует root, поэтому просим ядро само спросить MAC —
//! шлём пустую UDP-датаграмму на порт 9 (discard) — и читаем /proc/net/arp.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use scanner_core::Mac;

const WAIT: Duration = Duration::from_millis(1200);
const STEP: Duration = Duration::from_millis(150);
/// ATF_COM: запись завершена, MAC известен.
const ATF_COM: u32 = 0x2;

fn read_table() -> Vec<(Ipv4Addr, Mac)> {
    let Ok(text) = std::fs::read_to_string("/proc/net/arp") else {
        return vec![];
    };
    parse(&text)
}

fn parse(text: &str) -> Vec<(Ipv4Addr, Mac)> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            let ip = cols.first()?.parse().ok()?;
            let flags = u32::from_str_radix(cols.get(2)?.trim_start_matches("0x"), 16).ok()?;
            if flags & ATF_COM == 0 {
                return None;
            }
            let mac: Mac = cols.get(3)?.parse().ok()?;
            (!mac.is_zero()).then_some((ip, mac))
        })
        .collect()
}

pub async fn neighbors() -> Vec<(Ipv4Addr, Mac)> {
    tokio::task::spawn_blocking(read_table)
        .await
        .unwrap_or_default()
}

pub async fn resolve(ip: Ipv4Addr, _if_index: u32) -> Option<Mac> {
    if let Ok(sock) = tokio::net::UdpSocket::bind("0.0.0.0:0").await {
        let _ = sock.send_to(&[], SocketAddrV4::new(ip, 9)).await;
    }
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        tokio::time::sleep(STEP).await;
        if let Some((_, mac)) = read_table().into_iter().find(|(a, _)| *a == ip) {
            return Some(mac);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_arp() {
        let text = "IP address       HW type     Flags       HW address            Mask     Device\n\
                    192.168.0.1      0x1         0x2         bc:24:11:00:00:01     *        eth0\n\
                    192.168.0.9      0x1         0x0         00:00:00:00:00:00     *        eth0\n";
        let t = parse(text);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].0, Ipv4Addr::new(192, 168, 0, 1));
    }
}
