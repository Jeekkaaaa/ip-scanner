//! Группы «Найдено» в боковой колонке: категории устройств и два среза по истории
//! («Новые», «Не в сети»). Группа есть, только когда в ней кто-то есть.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use crate::category::{self, Category};
use crate::model::Host;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Cat(Category),
    New,
    Gone,
}

impl Group {
    pub fn key(self) -> &'static str {
        match self {
            Self::Cat(c) => c.key(),
            Self::New => "new",
            Self::Gone => "gone",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "new" => Some(Self::New),
            "gone" => Some(Self::Gone),
            _ => Category::parse(s).map(Self::Cat),
        }
    }

    /// Устройство в группе. Срезы по истории пересекаются с категориями:
    /// новый коммутатор есть и в «Коммутаторах», и в «Новых».
    pub fn contains(self, h: &Host, hosts: &HashMap<Ipv4Addr, Host>) -> bool {
        match self {
            Self::Cat(c) => category::of(h, category::behind_ap(h, |ip| hosts.get(&ip))) == c,
            Self::New => h.is_new,
            Self::Gone => h.offline,
        }
    }
}

/// Порядок в колонке: сначала сетевое железо, срезы по истории — в конце.
pub fn all() -> impl Iterator<Item = Group> {
    category::ALL
        .into_iter()
        .map(Group::Cat)
        .chain([Group::New, Group::Gone])
}

/// Непустые группы с адресами по возрастанию.
pub fn collect(hosts: &HashMap<Ipv4Addr, Host>) -> Vec<(Group, Vec<Ipv4Addr>)> {
    all()
        .filter_map(|g| {
            let mut ips: Vec<Ipv4Addr> = hosts
                .values()
                .filter(|h| g.contains(h, hosts))
                .map(|h| h.ip)
                .collect();
            if ips.is_empty() {
                return None;
            }
            ips.sort();
            Some((g, ips))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DeviceKind;
    use crate::snmp::Uplink;

    fn host(last: u8, kind: DeviceKind) -> Host {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, last), "eth0");
        h.kind = kind;
        h
    }

    fn map(list: Vec<Host>) -> HashMap<Ipv4Addr, Host> {
        list.into_iter().map(|h| (h.ip, h)).collect()
    }

    #[test]
    fn only_non_empty_groups_in_order() {
        let mut new_sw = host(3, DeviceKind::Switch);
        new_sw.is_new = true;
        let hosts = map(vec![
            host(9, DeviceKind::Printer),
            new_sw,
            host(2, DeviceKind::Switch),
        ]);
        let got: Vec<(&str, usize)> = collect(&hosts)
            .iter()
            .map(|(g, ips)| (g.key(), ips.len()))
            .collect();
        assert_eq!(got, vec![("switches", 2), ("printers", 1), ("new", 1)]);
        assert_eq!(collect(&hosts)[0].1[0], Ipv4Addr::new(10, 0, 0, 2));
    }

    #[test]
    fn device_on_access_point_is_wifi() {
        let ap = host(2, DeviceKind::AccessPoint);
        let mut tv = host(5, DeviceKind::Media);
        tv.uplink = Some(Uplink {
            parent: ap.ip,
            port: None,
            vlan: None,
            vlan_name: None,
            alias: None,
            speed_mbps: None,
            poe: None,
        });
        let hosts = map(vec![ap, tv]);
        let tv = &hosts[&Ipv4Addr::new(10, 0, 0, 5)];
        assert!(Group::Cat(Category::Wifi).contains(tv, &hosts));
        assert!(!Group::Cat(Category::Home).contains(tv, &hosts));
    }

    #[test]
    fn keys_round_trip() {
        for g in all() {
            assert_eq!(Group::parse(g.key()), Some(g));
        }
        assert_eq!(Group::parse("nope"), None);
    }
}
