//! Боковая колонка: дерево сетей и группы «Найдено» плоским списком строк с глубиной.
//!
//! Сети: сеть компьютера → VLAN (по таблицам MAC коммутаторов) → шлюз → диапазоны за
//! ним; Docker из Portainer — отдельной веткой. Группы: категории устройств и срезы
//! по истории, каждая раскрывается списком устройств.

use std::collections::{BTreeMap, HashSet};
use std::net::Ipv4Addr;

use scanner_core::docker::Env;
use scanner_core::groups;
use scanner_core::{Host, NetworkInfo};

use crate::SideRow;
use crate::state::State;

/// Раскрыта ли ветка. По умолчанию раскрыты только сети компьютера;
/// `flipped` — ветки, которые человек переключил.
pub struct Open<'a> {
    pub flipped: &'a HashSet<String>,
}

impl Open<'_> {
    pub fn is_open(&self, id: &str) -> bool {
        id.starts_with("net:") != self.flipped.contains(id)
    }
}

fn row(id: String, kind: &str, depth: i32) -> SideRow {
    SideRow {
        id: id.into(),
        kind: kind.into(),
        count: -1,
        depth,
        net_index: -1,
        ..Default::default()
    }
}

/// Дерево сетей.
pub fn networks(st: &State, open: &Open) -> Vec<SideRow> {
    let mut out = Vec::new();
    // Диапазоны за роутером висят под шлюзом первой сети, у которой он есть.
    let home = st
        .nets
        .iter()
        .find(|n| !n.is_routed() && n.gateway.is_some())
        .map(|n| n.id.clone());
    let ranges: Vec<(usize, &NetworkInfo)> = st
        .nets
        .iter()
        .enumerate()
        .filter(|(_, n)| n.is_routed())
        .collect();

    // Подсети, которые знают роутеры, а программа нет: под сетью своего роутера.
    // Ядро LTE подсказывает пул абонентов так же.
    let found = scanner_core::lte::with_pools(&st.subnets, st.hosts.values());
    let suggested = scanner_core::snmp::routes::unknown(&found, &st.nets);
    let mut placed = vec![false; suggested.len()];
    for (i, n) in st.nets.iter().enumerate().filter(|(_, n)| !n.is_routed()) {
        let id = format!("net:{}", n.id);
        let mine: Vec<usize> = (0..suggested.len())
            .filter(|&k| !placed[k] && n.contains(suggested[k].router))
            .collect();
        for &k in &mine {
            placed[k] = true;
        }
        let vlans = vlans_in(st, &n.id);
        let my_ranges: &[(usize, &NetworkInfo)] = if home.as_deref() == Some(n.id.as_str()) {
            &ranges
        } else {
            &[]
        };
        let mut r = net_row(st, i, n, 0);
        r.id = id.clone().into();
        r.expandable = !vlans.is_empty() || n.gateway.is_some() || !mine.is_empty();
        r.open = r.expandable && open.is_open(&id);
        let is_open = r.open;
        out.push(r);
        if !is_open {
            continue;
        }
        if !vlans.is_empty() {
            let vid = format!("vlans:{}", n.id);
            let mut v = row(vid.clone(), "vlans", 1);
            v.count = vlans.len() as i32;
            v.expandable = true;
            v.open = open.is_open(&vid);
            out.push(v);
            if open.is_open(&vid) {
                for (title, count) in &vlans {
                    let mut x = row(format!("vlan:{}:{title}", n.id), "vlan", 2);
                    x.title = title.into();
                    x.count = *count as i32;
                    out.push(x);
                }
            }
        }
        if let Some(gw) = n.gateway {
            let mut g = row(format!("gw:{}", n.id), "gateway", 1);
            g.title = name_or_ip(st.hosts.get(&gw), gw).into();
            g.a = gw.to_string().into();
            g.flag = !my_ranges.is_empty() || !mine.is_empty();
            g.tint = "router".into();
            out.push(g);
            for (j, r) in my_ranges {
                out.push(net_row(st, *j, r, 2));
            }
        }
        let depth = if n.gateway.is_some() { 2 } else { 1 };
        for &k in &mine {
            out.push(suggest_row(st, &suggested[k], depth));
        }
    }
    for (k, s) in suggested.iter().enumerate() {
        if !placed[k] {
            out.push(suggest_row(st, s, 0));
        }
    }
    // Шлюза нет ни у одной сети — диапазоны отдельно, верхним уровнем.
    if home.is_none() {
        for (j, r) in &ranges {
            out.push(net_row(st, *j, r, 0));
        }
    }
    docker(&st.docker, open, &mut out);
    out
}

/// Подсеть у роутера: серая, с причиной и кнопкой «Сканировать».
fn suggest_row(st: &State, s: &scanner_core::snmp::routes::RouterNet, depth: i32) -> SideRow {
    use scanner_core::snmp::routes::Source;
    let mut r = row(format!("suggest:{}", s.cidr()), "suggest", depth);
    r.title = s.cidr().into();
    r.a = match s.source {
        Source::Iface => "iface",
        Source::Route => "route",
        Source::Pool => "pool",
        Source::PoolDefault => "pool-default",
    }
    .into();
    r.b = name_or_ip(st.hosts.get(&s.router), s.router).into();
    r.count = s.arp as i32;
    r
}

fn net_row(st: &State, i: usize, n: &NetworkInfo, depth: i32) -> SideRow {
    let mut r = row(
        format!("net:{}", n.id),
        if n.is_routed() { "range" } else { "net" },
        depth,
    );
    r.title = if n.is_routed() {
        n.cidr()
    } else {
        n.name.clone()
    }
    .into();
    r.a = n.cidr().into();
    r.b = n.addr.to_string().into();
    r.count = st.found_in(&n.id) as i32;
    r.net_index = i as i32;
    r.checked = !st.disabled.contains(&n.id);
    r.removable = n.is_routed();
    r.flag = !n.is_routed() && n.is_truncated();
    r
}

/// VLAN устройств сети по данным коммутаторов: «20 · Бухгалтерия» → сколько.
fn vlans_in(st: &State, net_id: &str) -> Vec<(String, usize)> {
    let mut m: BTreeMap<u16, (String, usize)> = BTreeMap::new();
    for h in st.hosts.values().filter(|h| h.network_id == net_id) {
        if let Some(u) = &h.uplink
            && let (Some(v), Some(text)) = (u.vlan, u.vlan_text())
        {
            m.entry(v).or_insert((text, 0)).1 += 1;
        }
    }
    m.into_values().collect()
}

fn docker(envs: &[Env], open: &Open, out: &mut Vec<SideRow>) {
    if envs.is_empty() {
        return;
    }
    let mut d = row("docker".into(), "docker", 0);
    d.a = envs.len().to_string().into();
    d.count = envs.iter().map(|e| e.networks.len()).sum::<usize>() as i32;
    d.expandable = true;
    d.open = open.is_open("docker");
    d.tint = "docker".into();
    out.push(d);
    if !open.is_open("docker") {
        return;
    }
    for e in envs {
        let mut r = row(format!("dk:{}", e.id), "docker-env", 1);
        r.title = e.name.clone().into();
        r.a = e.host.map(|h| h.to_string()).unwrap_or_default().into();
        out.push(r);
        for n in &e.networks {
            let mut x = row(format!("dk:{}:{}", e.id, n.name), "docker-net", 2);
            x.title = n.name.clone().into();
            x.a = n.subnet.clone().unwrap_or_default().into();
            x.flag = n.internal;
            x.tint = "container".into();
            x.count = e
                .containers
                .iter()
                .filter(|c| c.nets.iter().any(|(name, ..)| *name == n.name))
                .count() as i32;
            out.push(x);
        }
    }
}

/// Группы «Найдено»; раскрытая группа — со списком устройств.
pub fn found(st: &State, open: &Open) -> Vec<SideRow> {
    let mut out = Vec::new();
    for (g, ips) in groups::collect(&st.hosts) {
        let id = format!("grp:{}", g.key());
        let mut r = row(id.clone(), "group", 0);
        r.title = g.key().into();
        r.tint = g.key().into();
        r.count = ips.len() as i32;
        r.expandable = true;
        r.open = open.is_open(&id);
        r.checked = st.group == Some(g);
        let is_open = r.open;
        out.push(r);
        if !is_open {
            continue;
        }
        for ip in ips {
            let h = &st.hosts[&ip];
            let mut d = row(ip.to_string(), "device", 1);
            d.title = ip.to_string().into();
            d.a = h.display_name().unwrap_or_default().into();
            d.tint = h.kind.key().into();
            out.push(d);
        }
    }
    out
}

fn name_or_ip(h: Option<&Host>, ip: Ipv4Addr) -> String {
    h.and_then(|h| h.display_name().map(str::to_owned))
        .unwrap_or_else(|| ip.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Changes;
    use scanner_core::DeviceKind;

    fn state() -> State {
        let mut eth = NetworkInfo::range("10.0.0.0/24").unwrap();
        eth.if_index = 3;
        eth.id = "eth0".into();
        eth.name = "Ethernet".into();
        eth.gateway = Some(Ipv4Addr::new(10, 0, 0, 1));
        let range = NetworkInfo::range("10.20.0.0/24").unwrap();
        let mut st = State::new(vec![eth, range], HashSet::new());
        let mut c = Changes::default();
        let mut gw = Host::new(Ipv4Addr::new(10, 0, 0, 1), "eth0");
        gw.kind = DeviceKind::Router;
        gw.hostname = Some("gw-office".into());
        st.upsert(gw, &mut c);
        let mut pr = Host::new(Ipv4Addr::new(10, 0, 0, 9), "eth0");
        pr.kind = DeviceKind::Printer;
        st.upsert(pr, &mut c);
        st
    }

    #[test]
    fn range_hangs_under_gateway() {
        let st = state();
        let none = HashSet::new();
        let rows = networks(&st, &Open { flipped: &none });
        let kinds: Vec<(&str, i32)> = rows.iter().map(|r| (r.kind.as_str(), r.depth)).collect();
        assert_eq!(kinds, vec![("net", 0), ("gateway", 1), ("range", 2)]);
        assert_eq!(rows[0].count, 2);
        assert_eq!(rows[1].title, "gw-office");
        assert!(rows[1].flag);
        assert!(rows[2].removable);
        assert_eq!(rows[2].net_index, 1);
    }

    #[test]
    fn router_subnets_under_gateway() {
        use scanner_core::snmp::routes::{RouterNet, Source};
        let mut st = state();
        let gw = st.nets[0].gateway.unwrap();
        st.subnets = vec![
            RouterNet {
                net: Ipv4Addr::new(10, 50, 0, 0),
                prefix: 24,
                router: gw,
                source: Source::Route,
                arp: 3,
            },
            // Уже добавлена диапазоном — не предлагаем.
            RouterNet {
                net: Ipv4Addr::new(10, 20, 0, 0),
                prefix: 24,
                router: gw,
                source: Source::Route,
                arp: 0,
            },
        ];
        let none = HashSet::new();
        let rows = networks(&st, &Open { flipped: &none });
        let s: Vec<(&str, &str, i32)> = rows
            .iter()
            .filter(|r| r.kind == "suggest")
            .map(|r| (r.title.as_str(), r.a.as_str(), r.depth))
            .collect();
        assert_eq!(s, vec![("10.50.0.0/24", "route", 2)]);
    }

    #[test]
    fn closed_net_hides_children() {
        let st = state();
        let flipped: HashSet<String> = ["net:eth0".to_string()].into();
        let rows = networks(&st, &Open { flipped: &flipped });
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].open);
    }

    #[test]
    fn groups_open_with_devices_and_mark_selected() {
        let mut st = state();
        st.group = scanner_core::groups::Group::parse("printers");
        let flipped: HashSet<String> = ["grp:printers".to_string()].into();
        let rows = found(&st, &Open { flipped: &flipped });
        let got: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| (r.kind.as_str(), r.title.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("group", "routers"),
                ("group", "printers"),
                ("device", "10.0.0.9")
            ]
        );
        assert!(rows[1].checked && !rows[0].checked);
    }
}
