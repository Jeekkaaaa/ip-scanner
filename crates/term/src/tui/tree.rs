//! Карта сети деревом: интернет → шлюз → подсеть → оборудование и гипервизоры
//! со своими устройствами → группы по типу → устройства.
//! Связи берём из `scanner_core::topology` — того же дерева, что рисует окно.

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

use scanner_core::topology::{self, Role};
use scanner_core::{DeviceKind, Host, NetworkInfo};

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Internet,
    Gateway(Ipv4Addr),
    Network(String),
    Group {
        /// Подсеть или устройство, под которым группа.
        under: String,
        kind: DeviceKind,
        count: usize,
    },
    Device(Ipv4Addr),
}

impl Node {
    /// Устойчивый ключ: по нему помним свёрнутые ветки и выбранную строку.
    pub fn key(&self) -> String {
        match self {
            Node::Internet => topology::INTERNET_ID.into(),
            Node::Gateway(ip) | Node::Device(ip) => topology::host_id(&ip.to_string()),
            Node::Network(id) => topology::net_id(id),
            Node::Group { under, kind, .. } => format!("group:{under}:{}", kind.key()),
        }
    }

    pub fn ip(&self) -> Option<Ipv4Addr> {
        match self {
            Node::Gateway(ip) | Node::Device(ip) => Some(*ip),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    /// Линии дерева слева: «│  ├─ ».
    pub prefix: String,
    pub node: Node,
    /// `Some(открыта)` у веток, `None` у листьев.
    pub open: Option<bool>,
}

struct Branch {
    node: Node,
    kids: Vec<Branch>,
}

/// Строки дерева. `visible` — устройства, прошедшие поиск; группы и ветки без
/// них не показываем.
pub fn rows(
    nets: &[NetworkInfo],
    hosts: &HashMap<Ipv4Addr, Host>,
    visible: &HashSet<Ipv4Addr>,
    collapsed: &HashSet<String>,
) -> Vec<Row> {
    let list: Vec<Host> = hosts.values().cloned().collect();
    // В терминале ручной разводки нет: только то, что видно из скана.
    let topo = topology::build(nets, &list, &topology::Wiring::default());
    let mut kids: HashMap<Option<&str>, Vec<&topology::TopoNode>> = HashMap::new();
    for n in &topo {
        kids.entry(n.parent.as_deref()).or_default().push(n);
    }
    let roots = kids.get(&None).cloned().unwrap_or_default();
    let built: Vec<Branch> = roots
        .into_iter()
        .filter_map(|r| branch(r, &kids, visible))
        .collect();
    let mut out = Vec::new();
    let count = built.len();
    for (i, b) in built.iter().enumerate() {
        flatten(b, "", i + 1 == count, true, collapsed, &mut out);
    }
    out
}

type Kids<'a> = HashMap<Option<&'a str>, Vec<&'a topology::TopoNode>>;

fn branch(n: &topology::TopoNode, kids: &Kids<'_>, visible: &HashSet<Ipv4Addr>) -> Option<Branch> {
    let ip = n.ip.as_deref().and_then(|s| s.parse::<Ipv4Addr>().ok());
    let (node, under) = match (n.role, ip) {
        (Role::Internet, _) => (Node::Internet, None),
        (Role::Gateway, Some(ip)) => (Node::Gateway(ip), None),
        (Role::Network, _) => {
            let id = n.id.trim_start_matches("net:").to_string();
            (Node::Network(id.clone()), Some(id))
        }
        (Role::Device | Role::Infra, Some(ip)) => (Node::Device(ip), Some(n.id.clone())),
        _ => return None,
    };
    let children = kids.get(&Some(n.id.as_str())).cloned().unwrap_or_default();
    let kids_out = match under {
        // Под подсетью и под устройством: ветки (у кого есть свои дети) — как есть,
        // листья — группами по типу.
        Some(under) => {
            let (branches, leaves): (Vec<_>, Vec<_>) = children.into_iter().partition(|c| {
                kids.get(&Some(c.id.as_str()))
                    .is_some_and(|k| !k.is_empty())
            });
            let mut out: Vec<Branch> = branches
                .into_iter()
                .filter_map(|c| branch(c, kids, visible))
                .collect();
            out.extend(groups(&under, &leaves, visible));
            out
        }
        None => children
            .into_iter()
            .filter_map(|c| branch(c, kids, visible))
            .collect(),
    };
    if let Node::Device(ip) = node
        && kids_out.is_empty()
        && !visible.contains(&ip)
    {
        return None;
    }
    Some(Branch {
        node,
        kids: kids_out,
    })
}

/// Листья: этот компьютер — отдельно, остальные — группами по типу. Порядок
/// типов и адресов уже задан `topology::build`.
fn groups(
    under: &str,
    devices: &[&topology::TopoNode],
    visible: &HashSet<Ipv4Addr>,
) -> Vec<Branch> {
    let mut out: Vec<Branch> = Vec::new();
    for d in devices {
        let Some(ip) = d.ip.as_deref().and_then(|s| s.parse::<Ipv4Addr>().ok()) else {
            continue;
        };
        if !visible.contains(&ip) {
            continue;
        }
        let leaf = Branch {
            node: Node::Device(ip),
            kids: vec![],
        };
        if d.kind == DeviceKind::ThisPc {
            out.push(leaf);
            continue;
        }
        match out.last_mut() {
            Some(Branch {
                node: Node::Group { kind, count, .. },
                kids,
            }) if *kind == d.kind => {
                *count += 1;
                kids.push(leaf);
            }
            _ => out.push(Branch {
                node: Node::Group {
                    under: under.to_string(),
                    kind: d.kind,
                    count: 1,
                },
                kids: vec![leaf],
            }),
        }
    }
    out
}

fn flatten(
    b: &Branch,
    prefix: &str,
    last: bool,
    root: bool,
    collapsed: &HashSet<String>,
    out: &mut Vec<Row>,
) {
    let key = b.node.key();
    let open = (!b.kids.is_empty()).then(|| !collapsed.contains(&key));
    let (line, next) = if root {
        (String::new(), String::new())
    } else if last {
        (format!("{prefix}└─ "), format!("{prefix}   "))
    } else {
        (format!("{prefix}├─ "), format!("{prefix}│  "))
    };
    out.push(Row {
        prefix: line,
        node: b.node.clone(),
        open,
    });
    if open == Some(true) {
        let n = b.kids.len();
        for (i, k) in b.kids.iter().enumerate() {
            flatten(k, &next, i + 1 == n, false, collapsed, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net() -> NetworkInfo {
        NetworkInfo {
            id: "eth0".into(),
            name: "eth0".into(),
            addr: Ipv4Addr::new(10, 0, 0, 5),
            prefix: 24,
            mac: None,
            gateway: Some(Ipv4Addr::new(10, 0, 0, 1)),
            gateway_mac: None,
            dns: vec![],
            is_default: true,
            if_index: 1,
        }
    }

    fn host(last: u8, kind: DeviceKind) -> Host {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, last), "eth0");
        h.kind = kind;
        h
    }

    fn sample() -> HashMap<Ipv4Addr, Host> {
        [
            host(1, DeviceKind::Router),
            host(5, DeviceKind::ThisPc),
            host(10, DeviceKind::Server),
            host(11, DeviceKind::Server),
            host(20, DeviceKind::Phone),
        ]
        .into_iter()
        .map(|h| (h.ip, h))
        .collect()
    }

    fn text(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| {
                let label = match &r.node {
                    Node::Internet => "internet".to_string(),
                    Node::Gateway(ip) => format!("gw {ip}"),
                    Node::Network(id) => format!("net {id}"),
                    Node::Group { kind, count, .. } => format!("{} {count}", kind.key()),
                    Node::Device(ip) => ip.to_string(),
                };
                format!("{}{label}", r.prefix)
            })
            .collect()
    }

    #[test]
    fn groups_devices_by_kind_under_gateway() {
        let hosts = sample();
        let all: HashSet<_> = hosts.keys().copied().collect();
        let r = rows(&[net()], &hosts, &all, &HashSet::new());
        assert_eq!(
            text(&r),
            vec![
                "internet",
                "└─ gw 10.0.0.1",
                "   └─ net eth0",
                "      ├─ 10.0.0.5",
                "      ├─ server 2",
                "      │  ├─ 10.0.0.10",
                "      │  └─ 10.0.0.11",
                "      └─ phone 1",
                "         └─ 10.0.0.20",
            ]
        );
    }

    #[test]
    fn vms_hang_under_hypervisor() {
        let mut hosts = sample();
        let pve = host(30, DeviceKind::Hypervisor);
        let mut vm = host(31, DeviceKind::Server);
        vm.mac = Some(scanner_core::Mac([0xBC, 0x24, 0x11, 0, 0, 31]));
        for h in [pve, vm] {
            hosts.insert(h.ip, h);
        }
        let all: HashSet<_> = hosts.keys().copied().collect();
        let r = rows(&[net()], &hosts, &all, &HashSet::new());
        let t = text(&r);
        let at = t.iter().position(|l| l.ends_with("10.0.0.30")).unwrap();
        assert!(t[at + 1].ends_with("server 1"), "{t:#?}");
        assert!(t[at + 2].ends_with("10.0.0.31"), "{t:#?}");
    }

    #[test]
    fn collapsed_and_filtered() {
        let hosts = sample();
        let only_server: HashSet<_> = [Ipv4Addr::new(10, 0, 0, 10)].into();
        let collapsed: HashSet<_> = ["group:eth0:server".to_string()].into();
        let r = rows(&[net()], &hosts, &only_server, &collapsed);
        assert_eq!(r.len(), 4);
        assert_eq!(r[3].open, Some(false));
        assert!(matches!(r[3].node, Node::Group { count: 1, .. }));
    }
}
