//! Linux: сырой ARP требует root, поэтому просим ядро само спросить MAC —
//! шлём пустую UDP-датаграмму на порт 9 (discard) — и смотрим таблицу соседей.
//!
//! Таблица читается не чаще раза в такт (150 мс) на всех и вне рабочих
//! потоков: при скане /24 сотни адресов ждут её одновременно. Состояние записи
//! (REACHABLE, STALE…) даёт `ip -j neigh`; без него — `/proc/net/arp`, где
//! состояния нет и любая полная запись считается свежей, как раньше.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use std::time::{Duration, Instant};

use scanner_core::{Mac, Neighbor};
use tokio::sync::Mutex;

const WAIT: Duration = Duration::from_millis(1200);
const STEP: Duration = Duration::from_millis(150);
/// ATF_COM: запись завершена, MAC известен.
const ATF_COM: u32 = 0x2;

/// Строка таблицы: MAC может ещё не быть (INCOMPLETE, FAILED).
#[derive(Clone, Debug, PartialEq)]
struct Row {
    ip: Ipv4Addr,
    mac: Option<Mac>,
    fresh: bool,
}

static TABLE: Mutex<Option<(Instant, Arc<Vec<Row>>)>> = Mutex::const_new(None);

/// Таблица не старше такта: первый за такт читает, остальные берут его снимок.
async fn table() -> Arc<Vec<Row>> {
    let mut slot = TABLE.lock().await;
    if let Some((at, rows)) = slot.as_ref()
        && at.elapsed() < STEP
    {
        return rows.clone();
    }
    let rows = Arc::new(
        tokio::task::spawn_blocking(read_rows)
            .await
            .unwrap_or_default(),
    );
    *slot = Some((Instant::now(), rows.clone()));
    rows
}

fn read_rows() -> Vec<Row> {
    let ip = std::process::Command::new("ip")
        .args(["-4", "-j", "neigh", "show"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_ip_json(&o.stdout));
    ip.unwrap_or_else(|| {
        std::fs::read_to_string("/proc/net/arp")
            .map(|t| parse_proc(&t))
            .unwrap_or_default()
    })
}

/// `ip -4 -j neigh show`: `[{"dst":"…","lladdr":"…","state":["REACHABLE"]}, …]`.
fn parse_ip_json(json: &[u8]) -> Option<Vec<Row>> {
    let list: Vec<serde_json::Value> = serde_json::from_slice(json).ok()?;
    Some(
        list.iter()
            .filter_map(|e| {
                let ip = e["dst"].as_str()?.parse().ok()?;
                let mac = e["lladdr"]
                    .as_str()
                    .and_then(|m| m.parse::<Mac>().ok())
                    .filter(|m| !m.is_zero());
                let fresh = e["state"].as_array().is_some_and(|states| {
                    states
                        .iter()
                        .any(|s| matches!(s.as_str(), Some("REACHABLE" | "PERMANENT" | "NOARP")))
                });
                Some(Row { ip, mac, fresh })
            })
            .collect(),
    )
}

fn parse_proc(text: &str) -> Vec<Row> {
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
            (!mac.is_zero()).then_some(Row {
                ip,
                mac: Some(mac),
                fresh: true,
            })
        })
        .collect()
}

pub async fn neighbors() -> Vec<Neighbor> {
    table()
        .await
        .iter()
        .filter_map(|r| {
            Some(Neighbor {
                ip: r.ip,
                mac: r.mac?,
                fresh: r.fresh,
            })
        })
        .collect()
}

/// MAC, только если устройство ответило: запись свежая, или MAC появился
/// после нашего запроса. Устаревшая запись, которая была и до запроса, —
/// не ответ: ядро держит её и после ухода устройства.
pub async fn resolve(ip: Ipv4Addr, _if_index: u32) -> Option<Mac> {
    let before = table().await.iter().find(|r| r.ip == ip).cloned();
    if let Some(Row {
        mac: Some(mac),
        fresh: true,
        ..
    }) = before
    {
        return Some(mac);
    }
    let had_mac = before.is_some_and(|r| r.mac.is_some());
    if let Ok(sock) = tokio::net::UdpSocket::bind("0.0.0.0:0").await {
        let _ = sock.send_to(&[], SocketAddrV4::new(ip, 9)).await;
    }
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        tokio::time::sleep(STEP).await;
        let rows = table().await;
        if let Some(r) = rows.iter().find(|r| r.ip == ip)
            && let Some(mac) = r.mac
            && (r.fresh || !had_mac)
        {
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
        let t = parse_proc(text);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].ip, Ipv4Addr::new(192, 168, 0, 1));
        assert!(t[0].fresh);
    }

    #[test]
    fn stale_is_not_fresh() {
        let json = br#"[{"dst":"192.168.0.250","dev":"eth0","lladdr":"bc:24:11:3d:74:db","state":["REACHABLE"]},
            {"dst":"192.168.0.222","dev":"eth0","lladdr":"e0:4f:43:ca:7b:89","state":["STALE"]},
            {"dst":"192.168.0.7","dev":"eth0","state":["FAILED"]}]"#;
        let t = parse_ip_json(json).unwrap();
        assert_eq!(t.len(), 3);
        assert!(t[0].fresh && t[0].mac.is_some());
        assert!(!t[1].fresh && t[1].mac.is_some());
        assert!(!t[2].fresh && t[2].mac.is_none());
    }
}
