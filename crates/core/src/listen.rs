//! «Без следов»: что слышно в сети без опроса адресов. Разбор mDNS (записи A
//! в ответах и объявлениях) и SSDP (NOTIFY и ответы на M-SEARCH); сокеты — в
//! `scanner-probes`.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::Duration;

/// Сколько слушать до единственного multicast-запроса и после него.
pub const QUIET: Duration = Duration::from_secs(3);
pub const AFTER_ASK: Duration = Duration::from_secs(3);

/// Что устройство сказало о себе само.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// Имя из mDNS без `.local`.
    pub name: Option<String>,
    /// `SERVER` из SSDP: «Linux/5.4 UPnP/1.0 Sonos/80.1».
    pub upnp: Option<String>,
}

impl Heard {
    fn merge(&mut self, o: Heard) {
        self.name = self.name.take().or(o.name);
        self.upnp = self.upnp.take().or(o.upnp);
    }
}

/// Пакет, услышанный на 5353 или 1900 (или ответ на свой запрос).
pub enum Packet {
    Mdns(Vec<u8>),
    Ssdp(String),
}

/// Собрать услышанное по адресам. Отправитель любого пакета жив. Запись A с
/// чужим адресом тоже принимаем (так отвечают прокси Bonjour); SSDP — только
/// об отправителе.
pub fn collect(packets: &[(Ipv4Addr, Packet)]) -> HashMap<Ipv4Addr, Heard> {
    let mut out: HashMap<Ipv4Addr, Heard> = HashMap::new();
    let mut put = |ip: Ipv4Addr, h: Heard| out.entry(ip).or_default().merge(h);
    for (from, p) in packets {
        match p {
            Packet::Mdns(buf) => {
                let records = mdns_a_records(buf);
                if records.is_empty() {
                    // Вопрос без ответа — устройство живо, имени нет.
                    put(*from, Heard::default());
                }
                for (ip, name) in records {
                    put(
                        ip,
                        Heard {
                            name: Some(name),
                            ..Heard::default()
                        },
                    );
                }
            }
            // Любой пакет SSDP — устройство живо; `SERVER` есть в объявлениях и ответах.
            Packet::Ssdp(text) => put(
                *from,
                Heard {
                    upnp: ssdp_server(text),
                    ..Heard::default()
                },
            ),
        }
    }
    out
}

/// Записи A из сообщения mDNS: адрес и короткое имя.
pub fn mdns_a_records(msg: &[u8]) -> Vec<(Ipv4Addr, String)> {
    let mut out = Vec::new();
    if msg.len() < 12 {
        return out;
    }
    let count = |i: usize| u16::from_be_bytes([msg[i], msg[i + 1]]) as usize;
    let (qd, records) = (count(4), count(6) + count(8) + count(10));
    let mut pos = 12;
    for _ in 0..qd {
        let Some((_, after)) = read_name(msg, pos) else {
            return out;
        };
        pos = after + 4;
    }
    for _ in 0..records.min(256) {
        let Some((name, after)) = read_name(msg, pos) else {
            break;
        };
        let Some(head) = msg.get(after..after + 10) else {
            break;
        };
        let rtype = u16::from_be_bytes([head[0], head[1]]);
        let rdlen = u16::from_be_bytes([head[8], head[9]]) as usize;
        let rdata = after + 10;
        if rtype == 1
            && rdlen == 4
            && let Some(a) = msg.get(rdata..rdata + 4)
        {
            let short = name.strip_suffix(".local").unwrap_or(&name).to_string();
            if !short.is_empty() && !is_uuid(&short) {
                out.push((Ipv4Addr::new(a[0], a[1], a[2], a[3]), short));
            }
        }
        pos = rdata + rdlen;
    }
    out
}

/// Случайное имя вида UUID (Android, Chromecast) — не имя для человека.
fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.chars().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Имя по смещению с учётом сжатия; имя и позиция сразу после него.
pub fn read_name(msg: &[u8], mut pos: usize) -> Option<(String, usize)> {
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

/// `SERVER` из NOTIFY или ответа на M-SEARCH.
pub fn ssdp_server(text: &str) -> Option<String> {
    if !(text.starts_with("NOTIFY") || text.starts_with("HTTP/1.1 200")) {
        return None;
    }
    text.lines().skip(1).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("server")
            .then(|| v.trim().chars().take(160).collect::<String>())
            .filter(|v| !v.is_empty())
    })
}

/// Один вопрос mDNS: «какие службы есть в сети» (DNS-SD). На него отвечают
/// все, у кого есть службы, — с записями A в дополнительной секции.
pub fn mdns_query() -> Vec<u8> {
    let mut p = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in ["_services", "_dns-sd", "_udp", "local"] {
        p.push(label.len() as u8);
        p.extend_from_slice(label.as_bytes());
    }
    p.push(0);
    p.extend_from_slice(&12u16.to_be_bytes()); // PTR
    p.extend_from_slice(&1u16.to_be_bytes()); // IN
    p
}

/// Один M-SEARCH SSDP: отвечают устройства UPnP (ТВ, колонки, роутеры, NAS).
pub const SSDP_SEARCH: &str = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: ssdp:all\r\n\r\n";

#[cfg(test)]
mod tests {
    use super::*;

    /// Ответ mDNS с записью A: «nas.local → 10.0.0.7», имя сжато указателем.
    fn answer() -> Vec<u8> {
        let mut m = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 1];
        // PTR _services… → nas.local (для разнообразия — пропускаем)
        m.extend_from_slice(&[3, b'n', b'a', b's', 5, b'l', b'o', b'c', b'a', b'l', 0]);
        m.extend_from_slice(&[0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4, 10, 0, 0, 7]);
        // Дополнительная запись: то же имя указателем на смещение 12.
        m.extend_from_slice(&[0xC0, 12, 0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4, 10, 0, 0, 8]);
        m
    }

    #[test]
    fn a_records_with_compression() {
        let r = mdns_a_records(&answer());
        assert_eq!(
            r,
            vec![
                (Ipv4Addr::new(10, 0, 0, 7), "nas".to_string()),
                (Ipv4Addr::new(10, 0, 0, 8), "nas".to_string())
            ]
        );
        assert!(mdns_a_records(&[1, 2, 3]).is_empty());
        assert!(is_uuid("783fbeff-0bae-f553-e547-08deca919c39") && !is_uuid("nas"));
        assert!(mdns_a_records(&mdns_query()).is_empty());
    }

    #[test]
    fn ssdp_and_collect() {
        let notify = "NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nSERVER: Linux UPnP/1.0 Sonos/80.1\r\nNTS: ssdp:alive\r\n\r\n";
        assert_eq!(
            ssdp_server(notify).as_deref(),
            Some("Linux UPnP/1.0 Sonos/80.1")
        );
        assert!(
            ssdp_server(SSDP_SEARCH).is_none(),
            "чужой M-SEARCH — не ответ"
        );
        let pk = vec![
            (Ipv4Addr::new(10, 0, 0, 7), Packet::Mdns(answer())),
            (Ipv4Addr::new(10, 0, 0, 9), Packet::Ssdp(notify.into())),
            (Ipv4Addr::new(10, 0, 0, 3), Packet::Mdns(mdns_query())),
            (Ipv4Addr::new(10, 0, 0, 4), Packet::Ssdp(SSDP_SEARCH.into())),
        ];
        let h = collect(&pk);
        assert_eq!(h[&Ipv4Addr::new(10, 0, 0, 7)].name.as_deref(), Some("nas"));
        assert!(h[&Ipv4Addr::new(10, 0, 0, 9)].upnp.is_some());
        assert!(
            h.contains_key(&Ipv4Addr::new(10, 0, 0, 3)),
            "спросил — значит жив"
        );
        assert!(
            h.contains_key(&Ipv4Addr::new(10, 0, 0, 4)),
            "чужой M-SEARCH — тоже живой"
        );
        assert!(h[&Ipv4Addr::new(10, 0, 0, 4)].upnp.is_none());
    }
}
