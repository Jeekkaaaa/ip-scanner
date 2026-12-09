//! Карта для окна: дерево из ядра → раскладка → модели Slint. И выбор
//! «Подключён к» в карточке устройства: что предложить и как записать в разводку.

mod choices;
pub use choices::*;

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

use scanner_core::topology::{self, DIRECT, Link, Role, TopoNode, Wiring, host_key};
use scanner_core::{DeviceKind, Host, NetworkInfo};

use crate::i18n::t;
use crate::{MapEdge, MapFrame, MapNode, map_layout};

pub struct Rendered {
    pub nodes: Vec<MapNode>,
    pub edges: Vec<MapEdge>,
    pub frames: Vec<MapFrame>,
    /// Наклонные линии вида «Солнце» контурами SVG: обычные, вручную, ВМ, магистрали.
    pub lines: [String; 4],
    pub width: f32,
    pub height: f32,
}

/// Что показать поверх дерева: свёрнутые ветки и найденное поиском.
pub struct View<'a> {
    pub wiring: &'a Wiring,
    pub collapsed: &'a HashSet<String>,
    /// `Some` — поиск или группа: на карте только они и цепочка до них.
    pub found: Option<&'a HashSet<Ipv4Addr>>,
    /// Вид «по VLAN»: устройства сгруппированы по VLAN, а не по портам.
    pub by_vlan: bool,
    pub style: scanner_core::layouts::Style,
    /// Окружения Portainer: сети Docker и контейнеры под своим хостом.
    pub docker: &'a [scanner_core::docker::Env],
}

/// Перестраивает дерево по VLAN: под подсетью — узел на каждый VLAN, под ним
/// все устройства, у которых коммутатор видит этот VLAN. Без VLAN — как были.
fn regroup_by_vlan(topo: Vec<TopoNode>, hosts: &HashMap<Ipv4Addr, Host>) -> Vec<TopoNode> {
    let vlan_of = |n: &TopoNode| {
        let ip: Ipv4Addr = n.ip.as_deref()?.parse().ok()?;
        let u = hosts.get(&ip)?.uplink.as_ref()?;
        Some((
            u.vlan?,
            u.vlan_name.clone(),
            hosts.get(&ip)?.network_id.clone(),
        ))
    };
    let mut groups: Vec<TopoNode> = Vec::new();
    let mut out: Vec<TopoNode> = Vec::new();
    for mut n in topo {
        if matches!(n.role, Role::Device | Role::Infra)
            && let Some((v, name, net)) = vlan_of(&n)
        {
            let id = format!("vlan:{net}:{v}");
            if !groups.iter().any(|g| g.id == id) {
                groups.push(TopoNode {
                    id: id.clone(),
                    parent: Some(topology::net_id(&net)),
                    role: Role::Infra,
                    kind: DeviceKind::Switch,
                    ip: None,
                    link: Link::Auto,
                    virt: None,
                    name: Some(match name {
                        Some(n) => format!("VLAN {v} · {n}"),
                        None => format!("VLAN {v}"),
                    }),
                    extra_ips: vec![],
                    sub: None,
                });
            }
            n.parent = Some(id);
            if n.link == Link::Manual {
                n.link = Link::Auto;
            }
        }
        out.push(n);
    }
    groups.sort_by_key(|g| {
        g.id.rsplit(':')
            .next()
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(0)
    });
    out.extend(groups);
    out
}

pub fn render(nets: &[NetworkInfo], hosts: &HashMap<Ipv4Addr, Host>, v: &View) -> Rendered {
    let list: Vec<Host> = hosts.values().cloned().collect();
    let mut full = topology::build(nets, &list, v.wiring);
    scanner_core::docker::extend(&mut full, v.docker, &list);
    let full = if v.by_vlan {
        regroup_by_vlan(full, hosts)
    } else {
        full
    };
    let full = match v.found {
        Some(found) => only_found(full, found),
        None => full,
    };
    let (topo, hidden) = fold(&full, v.collapsed);
    let has_kids: HashSet<&str> = full.iter().filter_map(|n| n.parent.as_deref()).collect();
    let layout = scanner_core::layouts::arrange(&topo, v.style);
    let by_id: HashMap<&str, &TopoNode> = topo.iter().map(|n| (n.id.as_str(), n)).collect();

    let nodes = layout
        .nodes
        .iter()
        .map(|n| {
            let t = by_id.get(n.id.as_str()).copied();
            let mut m = MapNode {
                id: n.id.clone().into(),
                role: n.role.into(),
                x: n.x,
                y: n.y,
                w: map_layout::W,
                h: map_layout::H,
                ..Default::default()
            };
            let foldable = matches!(
                n.role,
                "network" | "infra" | "device" | "manual" | "vlan" | "docker"
            );
            if foldable && has_kids.contains(n.id.as_str()) {
                match hidden.get(n.id.as_str()) {
                    Some(count) => {
                        m.fold = 2;
                        m.hidden = *count as i32;
                    }
                    None => m.fold = 1,
                }
            }
            match (n.role, t) {
                ("more", _) => {
                    m.label = n.more.to_string().into();
                    m.kind = "unknown".into();
                }
                ("network", Some(t)) => {
                    let net = nets.iter().find(|x| topology::net_id(&x.id) == t.id);
                    m.label = net.map(|x| x.name.clone()).unwrap_or_default().into();
                    m.sub = net.map(|x| x.cidr()).unwrap_or_default().into();
                    m.kind = "network".into();
                }
                ("internet", _) => m.kind = "internet".into(),
                ("vlan", Some(t)) => {
                    m.label = t.name.clone().unwrap_or_default().into();
                    m.kind = "vlan".into();
                    m.vlan_id =
                        t.id.rsplit(':')
                            .next()
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                }
                ("docker", Some(t)) => {
                    m.label = t.name.clone().unwrap_or_default().into();
                    m.sub = t.sub.clone().unwrap_or_default().into();
                    m.kind = "docker".into();
                }
                ("container", Some(t)) => {
                    let sub = t.sub.clone().unwrap_or_default();
                    m.dim = sub.contains("stopped");
                    m.label = t.name.clone().unwrap_or_default().into();
                    m.sub = sub.into();
                    m.kind = "container".into();
                    m.virt = "Docker".into();
                }
                ("manual", Some(t)) => {
                    m.label = t.name.clone().unwrap_or_default().into();
                    m.sub = crate::i18n::t("добавлен вручную").into();
                    m.kind = t.kind.key().into();
                }
                (_, Some(t)) => {
                    let ip = t.ip.clone().unwrap_or_default();
                    let name = ip
                        .parse::<Ipv4Addr>()
                        .ok()
                        .and_then(|a| hosts.get(&a))
                        .and_then(|h| h.display_name())
                        .unwrap_or("");
                    m.label = name.into();
                    m.sub = ip.clone().into();
                    m.kind = t.kind.key().into();
                    // Звено цепочки, а не найденное: бледнее.
                    if let (Some(found), Ok(a)) = (v.found, ip.parse::<Ipv4Addr>()) {
                        m.dim = !found.contains(&a);
                    }
                    let host = ip.parse::<Ipv4Addr>().ok().and_then(|a| hosts.get(&a));
                    m.vlan_id = host
                        .and_then(|h| h.uplink.as_ref())
                        .and_then(|u| u.vlan)
                        .map_or(0, i32::from);
                    if host.is_some_and(|h| h.offline) {
                        m.dim = true;
                        m.sub = format!("{ip} · {}", crate::i18n::t("не в сети")).into();
                    }
                    m.ip = ip.into();
                    // Proxmox знает, контейнер это или ВМ; без него — платформа по MAC.
                    m.virt = match host.and_then(|h| h.pve.as_ref()).map(|p| p.kind) {
                        Some(scanner_core::pve::Kind::Lxc) => "LXC",
                        Some(scanner_core::pve::Kind::Qemu) => "Proxmox",
                        _ => t.virt.unwrap_or(""),
                    }
                    .into();
                    if !t.extra_ips.is_empty() {
                        m.extra = format!("+{}", t.extra_ips.len()).into();
                    }
                }
                _ => {}
            }
            m
        })
        .collect();

    let edges = layout
        .segs
        .iter()
        .flat_map(|s| s.pieces())
        .map(|s| MapEdge {
            x: s.x,
            y: s.y,
            w: s.w,
            h: s.h,
            tone: match s.link {
                Link::Auto => 0,
                Link::Manual => 1,
                Link::Virtual => 2,
            },
            dim: false,
        })
        .collect();

    let frames = layout
        .frames
        .iter()
        .map(|f| MapFrame {
            x: f.x,
            y: f.y,
            w: f.w,
            h: f.h,
            // Ядро подписывает рамку адресом («на 10.0.0.2»); здесь меняем на имя.
            label: match f.label.strip_prefix("на ") {
                Some(rest) => {
                    let name = rest
                        .parse::<Ipv4Addr>()
                        .ok()
                        .and_then(|ip| hosts.get(&ip))
                        .and_then(|h| h.display_name())
                        .unwrap_or(rest);
                    if crate::i18n::is_en() {
                        format!("on {name}")
                    } else {
                        format!("на {name}")
                    }
                }
                None => f.label.clone(),
            }
            .into(),
        })
        .collect();
    let mut lines: [String; 4] = Default::default();
    for l in &layout.lines {
        let i = if l.trunk {
            3
        } else {
            match l.link {
                Link::Auto => 0,
                Link::Manual => 1,
                Link::Virtual => 2,
            }
        };
        lines[i].push_str(&format!(
            "M {:.1} {:.1} L {:.1} {:.1} ",
            l.x1, l.y1, l.x2, l.y2
        ));
    }
    Rendered {
        nodes,
        edges,
        frames,
        lines,
        width: layout.width,
        height: layout.height,
    }
}

/// Оставляет найденные устройства и всех их предков: шлюз, подсеть, коммутаторы.
fn only_found(topo: Vec<TopoNode>, found: &HashSet<Ipv4Addr>) -> Vec<TopoNode> {
    let parent: HashMap<&str, &str> = topo
        .iter()
        .filter_map(|n| Some((n.id.as_str(), n.parent.as_deref()?)))
        .collect();
    let hit = |n: &TopoNode| {
        n.ip.iter()
            .chain(&n.extra_ips)
            .filter_map(|ip| ip.parse::<Ipv4Addr>().ok())
            .any(|ip| found.contains(&ip))
    };
    let mut keep: HashSet<String> = HashSet::new();
    for n in topo.iter().filter(|n| hit(n)) {
        let mut id = n.id.as_str();
        while keep.insert(id.to_string()) {
            match parent.get(id) {
                Some(p) => id = p,
                None => break,
            }
        }
    }
    topo.into_iter().filter(|n| keep.contains(&n.id)).collect()
}

/// Убирает из дерева потомков свёрнутых узлов; для каждого свёрнутого — сколько скрыто.
fn fold(topo: &[TopoNode], collapsed: &HashSet<String>) -> (Vec<TopoNode>, HashMap<String, usize>) {
    let mut hidden: HashMap<String, usize> = HashMap::new();
    let mut gone: HashSet<String> = HashSet::new();
    for id in collapsed {
        let below = descendants(topo, id);
        let count = below.len().saturating_sub(1);
        if count > 0 && !gone.contains(id) {
            hidden.insert(id.clone(), count);
            gone.extend(below.into_iter().filter(|x| x != id));
        }
    }
    hidden.retain(|id, _| !gone.contains(id));
    let kept = topo
        .iter()
        .filter(|n| !gone.contains(&n.id))
        .cloned()
        .collect();
    (kept, hidden)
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

    #[test]
    fn offers_gear_but_not_own_children() {
        let a = host(2, DeviceKind::Switch);
        let b = host(3, DeviceKind::Switch);
        let pc = host(9, DeviceKind::Pc);
        let hosts: HashMap<_, _> = [a.clone(), b.clone(), pc.clone()]
            .into_iter()
            .map(|h| (h.ip, h))
            .collect();
        let mut w = Wiring::default();
        apply(&[net()], &mut w, &b, &Choice::Parent(host_key(&a)));

        // Для A коммутатор B уже внизу — предлагать его нельзя.
        let c = choices(&[net()], &hosts, &w, &a);
        assert!(!c.items.contains(&Choice::Parent(host_key(&b))));
        // Для ПК есть оба, а у B выбран A.
        let c = choices(&[net()], &hosts, &w, &pc);
        assert!(c.items.contains(&Choice::Parent(host_key(&b))));
        let c = choices(&[net()], &hosts, &w, &b);
        assert_eq!(c.items[c.index], Choice::Parent(host_key(&a)));

        apply(&[net()], &mut w, &pc, &Choice::NewAccessPoint);
        let c = choices(&[net()], &hosts, &w, &pc);
        assert_eq!(c.labels[c.index], "Точка доступа 1");
    }

    #[test]
    fn filter_keeps_found_and_their_chain_only() {
        let sw = host(2, DeviceKind::Switch);
        let cam = host(7, DeviceKind::Camera);
        let pc = host(9, DeviceKind::Pc);
        let hosts: HashMap<_, _> = [sw.clone(), cam.clone(), pc.clone()]
            .into_iter()
            .map(|h| (h.ip, h))
            .collect();
        let mut w = Wiring::default();
        w.parents.insert(host_key(&cam), host_key(&sw));
        let found: HashSet<Ipv4Addr> = [cam.ip].into();
        let v = View {
            wiring: &w,
            collapsed: &HashSet::new(),
            found: Some(&found),
            by_vlan: false,
            style: Default::default(),
            docker: &[],
        };
        let r = render(&[net()], &hosts, &v);
        let ips: Vec<&str> = r
            .nodes
            .iter()
            .map(|n| n.ip.as_str())
            .filter(|s| !s.is_empty())
            .collect();
        assert!(ips.contains(&"10.0.0.7") && ips.contains(&"10.0.0.2"));
        assert!(!ips.contains(&"10.0.0.9"));
        // Коммутатор — звено цепочки, камера — найденная.
        let dim = |ip: &str| r.nodes.iter().find(|n| n.ip == ip).unwrap().dim;
        assert!(dim("10.0.0.2") && !dim("10.0.0.7"));
    }
}
