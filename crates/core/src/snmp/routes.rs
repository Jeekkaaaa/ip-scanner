//! Подсети, которые знает роутер: адреса его интерфейсов (ipAddrTable), таблица
//! маршрутов (ipCidrRouteTable, inetCidrRouteTable, старая ipRouteTable) и ARP
//! (ipNetToMediaTable — сколько адресов живо в подсети). Незнакомые программе
//! подсети предлагаются в дереве слева: сканировать их — только по кнопке.

use std::net::Ipv4Addr;

use super::SnmpValue;
use crate::model::{Host, MIN_RANGE_PREFIX, NetworkInfo};
use crate::probe::Probes;

/// ipAdEntNetMask: индекс — адрес интерфейса, значение — маска.
const IP_AD_MASK: [u32; 10] = [1, 3, 6, 1, 2, 1, 4, 20, 1, 3];
/// ipCidrRouteType: индекс — цель(4).маска(4).tos.шлюз(4); 3 — local, 4 — remote.
const CIDR_ROUTE_TYPE: [u32; 11] = [1, 3, 6, 1, 2, 1, 4, 24, 4, 1, 6];
/// inetCidrRouteType: индекс — тип(1).длина(4).цель(4).префикс.…
const INET_ROUTE_TYPE: [u32; 11] = [1, 3, 6, 1, 2, 1, 4, 24, 7, 1, 8];
/// ipRouteMask: индекс — цель(4), значение — маска.
const IP_ROUTE_MASK: [u32; 10] = [1, 3, 6, 1, 2, 1, 4, 21, 1, 11];
/// ipNetToMediaPhysAddress: индекс — ifIndex.адрес(4).
const ARP_PHYS: [u32; 10] = [1, 3, 6, 1, 2, 1, 4, 22, 1, 2];

/// Откуда роутер знает подсеть.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Адрес на интерфейсе роутера: подсеть прямо за ним.
    Iface,
    /// Маршрут: подсеть дальше, через другой роутер или VPN.
    Route,
    /// Подсеть у ядра LTE: пул адресов абонентов.
    Pool,
    /// Ядро Open5GS не ответило по SNMP: его пул по умолчанию.
    PoolDefault,
}

impl Source {
    /// Откуда подсеть, для людей: «на интерфейсе {роутер}».
    pub fn why(self) -> &'static str {
        match self {
            Self::Iface => "на интерфейсе",
            Self::Route => "в маршрутах",
            Self::Pool => "пул абонентов ядра",
            Self::PoolDefault => "пул Open5GS по умолчанию, ядро",
        }
    }
}

/// Подсеть, найденная у роутера.
#[derive(Clone, Debug, PartialEq)]
pub struct RouterNet {
    pub net: Ipv4Addr,
    pub prefix: u8,
    pub router: Ipv4Addr,
    pub source: Source,
    /// Сколько адресов этой подсети в ARP роутера.
    pub arp: usize,
}

impl RouterNet {
    pub fn cidr(&self) -> String {
        format!("{}/{}", self.net, self.prefix)
    }
}

fn mask_len(m: Ipv4Addr) -> Option<u8> {
    let v = u32::from(m);
    let len = v.leading_ones();
    // Маска без дыр: 255.255.0.255 — не маска.
    (v.checked_shl(len).unwrap_or(0) == 0).then_some(len as u8)
}

fn ip_at(idx: &[u32], at: usize) -> Option<Ipv4Addr> {
    let b = idx.get(at..at + 4)?;
    let o: Vec<u8> = b
        .iter()
        .map(|&x| u8::try_from(x).ok())
        .collect::<Option<_>>()?;
    Some(Ipv4Addr::new(o[0], o[1], o[2], o[3]))
}

fn net_of(ip: Ipv4Addr, prefix: u8) -> Ipv4Addr {
    let m = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(prefix))
    };
    Ipv4Addr::from(u32::from(ip) & m)
}

fn suffix<'a>(oid: &'a [u32], root: &[u32]) -> &'a [u32] {
    oid.strip_prefix(root).unwrap_or(oid)
}

/// Разбор таблиц: подсети (без повторов) и адреса из ARP.
pub fn parse(
    router: Ipv4Addr,
    addrs: &[(Vec<u32>, SnmpValue)],
    cidr: &[(Vec<u32>, SnmpValue)],
    inet: &[(Vec<u32>, SnmpValue)],
    old: &[(Vec<u32>, SnmpValue)],
    arp: &[(Vec<u32>, SnmpValue)],
) -> Vec<RouterNet> {
    let mut found: Vec<(Ipv4Addr, u8, Source)> = Vec::new();
    for (o, v) in addrs {
        if let (Some(ip), SnmpValue::Ip(m)) = (ip_at(suffix(o, &IP_AD_MASK), 0), v)
            && let Some(p) = mask_len(*m)
        {
            found.push((net_of(ip, p), p, Source::Iface));
        }
    }
    for (o, v) in cidr {
        let idx = suffix(o, &CIDR_ROUTE_TYPE);
        if let (Some(dest), Some(m)) = (ip_at(idx, 0), ip_at(idx, 4))
            && let Some(p) = mask_len(m)
        {
            let src = if *v == SnmpValue::Int(3) {
                Source::Iface
            } else {
                Source::Route
            };
            found.push((net_of(dest, p), p, src));
        }
    }
    for (o, v) in inet {
        let idx = suffix(o, &INET_ROUTE_TYPE);
        // Только IPv4: тип 1, длина 4.
        if idx.first() == Some(&1)
            && idx.get(1) == Some(&4)
            && let (Some(dest), Some(&p)) = (ip_at(idx, 2), idx.get(6))
            && let Ok(p) = u8::try_from(p)
            && p <= 32
        {
            let src = if *v == SnmpValue::Int(3) {
                Source::Iface
            } else {
                Source::Route
            };
            found.push((net_of(dest, p), p, src));
        }
    }
    for (o, v) in old {
        if let (Some(dest), SnmpValue::Ip(m)) = (ip_at(suffix(o, &IP_ROUTE_MASK), 0), v)
            && let Some(p) = mask_len(*m)
        {
            found.push((net_of(dest, p), p, Source::Route));
        }
    }
    let arp_ips: Vec<Ipv4Addr> = arp
        .iter()
        .filter_map(|(o, _)| ip_at(suffix(o, &ARP_PHYS), 1))
        .collect();
    // Интерфейс важнее маршрута на ту же подсеть.
    found.sort_by_key(|&(n, p, s)| (n, p, s));
    found.dedup_by_key(|&mut (n, p, _)| (n, p));
    found
        .into_iter()
        .map(|(net, prefix, source)| RouterNet {
            net,
            prefix,
            router,
            source,
            arp: arp_ips
                .iter()
                .filter(|&&ip| net_of(ip, prefix) == net)
                .count(),
        })
        .collect()
}

/// Подсети, которых программа не знает и которые можно добавить диапазоном:
/// без маршрута по умолчанию, отдельных адресов (/31, /32), служебных адресов
/// и всего, что пересекается с уже известными сетями.
pub fn unknown(found: &[RouterNet], nets: &[NetworkInfo]) -> Vec<RouterNet> {
    let mut out: Vec<RouterNet> = Vec::new();
    for f in found {
        let o = f.net.octets();
        let service = f.net.is_loopback()
            || f.net.is_link_local()
            || f.net.is_multicast()
            || f.net.is_broadcast()
            || o[0] == 0
            || o[0] >= 224;
        if service || f.prefix < MIN_RANGE_PREFIX || f.prefix > 30 {
            continue;
        }
        let overlaps = |a: Ipv4Addr, ap: u8, b: Ipv4Addr, bp: u8| {
            let p = ap.min(bp);
            net_of(a, p) == net_of(b, p)
        };
        if nets
            .iter()
            .any(|n| overlaps(f.net, f.prefix, n.network(), n.prefix))
        {
            continue;
        }
        if out
            .iter()
            .any(|x| overlaps(f.net, f.prefix, x.net, x.prefix))
        {
            continue;
        }
        out.push(f.clone());
    }
    out
}

/// Кого спрашивать о подсетях: роутеры и шлюзы.
pub fn is_router(h: &Host) -> bool {
    use crate::model::DeviceKind;
    matches!(h.kind, DeviceKind::Router | DeviceKind::LteCore) || h.is_gateway
}

/// Таблицы одного роутера. Пусто — SNMP молчит или таблиц нет.
pub async fn read_routes<P: Probes>(p: &P, ip: Ipv4Addr, community: &str) -> Vec<RouterNet> {
    let walk = |root: &'static [u32]| p.snmp_walk(ip, community, root);
    let addrs = walk(&IP_AD_MASK).await.unwrap_or_default();
    let cidr = walk(&CIDR_ROUTE_TYPE).await.unwrap_or_default();
    // Старые таблицы — только если новой нет: у больших роутеров они длинные.
    let inet = if cidr.is_empty() {
        walk(&INET_ROUTE_TYPE).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    let old = if cidr.is_empty() && inet.is_empty() {
        walk(&IP_ROUTE_MASK).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    let arp = walk(&ARP_PHYS).await.unwrap_or_default();
    parse(ip, &addrs, &cidr, &inet, &old, &arp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oid(root: &[u32], idx: &[u32]) -> Vec<u32> {
        root.iter().chain(idx).copied().collect()
    }

    const R: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);

    #[test]
    fn tables_to_subnets() {
        let addrs = vec![
            (
                oid(&IP_AD_MASK, &[10, 0, 0, 1]),
                SnmpValue::Ip(Ipv4Addr::new(255, 255, 255, 0)),
            ),
            (
                oid(&IP_AD_MASK, &[10, 50, 0, 1]),
                SnmpValue::Ip(Ipv4Addr::new(255, 255, 255, 0)),
            ),
            (
                oid(&IP_AD_MASK, &[127, 0, 0, 1]),
                SnmpValue::Ip(Ipv4Addr::new(255, 0, 0, 0)),
            ),
        ];
        let cidr = vec![
            (
                oid(
                    &CIDR_ROUTE_TYPE,
                    &[0, 0, 0, 0, 0, 0, 0, 0, 0, 10, 0, 0, 254],
                ),
                SnmpValue::Int(4),
            ),
            (
                oid(
                    &CIDR_ROUTE_TYPE,
                    &[10, 50, 0, 0, 255, 255, 255, 0, 0, 0, 0, 0, 0],
                ),
                SnmpValue::Int(3),
            ),
            (
                oid(
                    &CIDR_ROUTE_TYPE,
                    &[172, 16, 8, 0, 255, 255, 252, 0, 0, 10, 0, 0, 2],
                ),
                SnmpValue::Int(4),
            ),
            (
                oid(
                    &CIDR_ROUTE_TYPE,
                    &[10, 0, 0, 7, 255, 255, 255, 255, 0, 10, 0, 0, 2],
                ),
                SnmpValue::Int(4),
            ),
        ];
        let arp = vec![
            (
                oid(&ARP_PHYS, &[3, 10, 50, 0, 10]),
                SnmpValue::Bytes(vec![0; 6]),
            ),
            (
                oid(&ARP_PHYS, &[3, 10, 50, 0, 11]),
                SnmpValue::Bytes(vec![0; 6]),
            ),
            (
                oid(&ARP_PHYS, &[2, 10, 0, 0, 5]),
                SnmpValue::Bytes(vec![0; 6]),
            ),
        ];
        let found = parse(R, &addrs, &cidr, &[], &[], &arp);
        let known = NetworkInfo::range("10.0.0.0/24").unwrap();
        let u = unknown(&found, &[known]);
        let got: Vec<(String, Source, usize)> =
            u.iter().map(|r| (r.cidr(), r.source, r.arp)).collect();
        assert_eq!(
            got,
            vec![
                ("10.50.0.0/24".into(), Source::Iface, 2),
                ("172.16.8.0/22".into(), Source::Route, 0),
            ]
        );
    }

    #[test]
    fn inet_and_old_tables() {
        let inet = vec![(
            oid(
                &INET_ROUTE_TYPE,
                &[1, 4, 192, 168, 77, 0, 24, 2, 0, 0, 1, 4, 10, 0, 0, 2],
            ),
            SnmpValue::Int(4),
        )];
        let old = vec![(
            oid(&IP_ROUTE_MASK, &[10, 9, 0, 0]),
            SnmpValue::Ip(Ipv4Addr::new(255, 255, 0, 0)),
        )];
        let f = parse(R, &[], &[], &inet, &old, &[]);
        let c: Vec<String> = f.iter().map(RouterNet::cidr).collect();
        assert_eq!(c, ["10.9.0.0/16", "192.168.77.0/24"]);
        assert_eq!(mask_len(Ipv4Addr::new(255, 255, 0, 255)), None);
    }

    #[test]
    fn overlaps_and_too_wide_are_skipped() {
        let r = |n: [u8; 4], p| RouterNet {
            net: Ipv4Addr::from(n),
            prefix: p,
            router: R,
            source: Source::Route,
            arp: 0,
        };
        let known = NetworkInfo::range("10.0.0.0/24").unwrap();
        let found = [
            r([10, 0, 0, 0], 16),
            r([10, 0, 0, 128], 25),
            r([10, 0, 0, 0], 8),
            r([169, 254, 0, 0], 16),
            r([192, 168, 5, 0], 24),
            r([192, 168, 5, 0], 25),
        ];
        let u = unknown(&found, &[known]);
        let c: Vec<String> = u.iter().map(RouterNet::cidr).collect();
        assert_eq!(c, ["192.168.5.0/24"]);
    }
}
