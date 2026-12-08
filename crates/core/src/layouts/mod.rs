//! Виды раскладки карты. «Дерево» — [`crate::layout::layout`], здесь ещё:
//! «Слева направо» (дерево лёжа), «Группами» (каждый коммутатор, точка,
//! гипервизор — рамкой со своими устройствами сеткой) и «Солнце»
//! (устройства лучами вокруг своего коммутатора, коммутаторы связаны магистралями).

mod groups;
mod left_right;
mod sun;

use std::collections::HashMap;

use crate::layout::{self, Frame, GX, GY, H, Layout, Line, Node, PAD, W, hline, vline};
use crate::topology::{Link, Role, TopoNode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    #[default]
    Tree,
    LeftRight,
    Groups,
    Sun,
}

impl Style {
    pub fn parse(s: &str) -> Self {
        match s {
            "left-right" => Self::LeftRight,
            "groups" => Self::Groups,
            "sun" => Self::Sun,
            _ => Self::Tree,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::LeftRight => "left-right",
            Self::Groups => "groups",
            Self::Sun => "sun",
        }
    }
}

pub fn arrange(topo: &[TopoNode], style: Style) -> Layout {
    match style {
        Style::Tree => layout::layout(topo),
        Style::LeftRight => left_right::left_right(topo),
        Style::Groups => groups::groups(topo),
        Style::Sun => sun::sun(topo),
    }
}

/// Как [`arrange`], но «Солнце» складывается под отношение ширины к высоте `wide`
/// (карта Zabbix: экран широкий, а масштаба у карты нет). Другие виды — как есть.
pub fn arrange_wide(topo: &[TopoNode], style: Style, wide: f32) -> Layout {
    match style {
        Style::Sun => sun::sun_wide(topo, wide),
        _ => arrange(topo, style),
    }
}

fn role(n: &TopoNode) -> &'static str {
    match n.role {
        Role::Internet => "internet",
        Role::Gateway => "gateway",
        Role::Network => "network",
        _ if n.id.starts_with("manual:") => "manual",
        _ if n.id.starts_with("vlan:") => "vlan",
        _ if n.id.starts_with("docker:") => "docker",
        _ if n.id.starts_with("ctr:") => "container",
        Role::Infra => "infra",
        Role::Device => "device",
    }
}

fn node(n: &TopoNode, x: f32, y: f32) -> Node {
    Node {
        id: n.id.clone(),
        role: role(n),
        x,
        y,
        more: 0,
    }
}

fn children(topo: &[TopoNode]) -> HashMap<&str, Vec<&TopoNode>> {
    let mut kids: HashMap<&str, Vec<&TopoNode>> = HashMap::new();
    for n in topo {
        if let Some(p) = n.parent.as_deref() {
            kids.entry(p).or_default().push(n);
        }
    }
    kids
}

fn finish(mut out: Layout) -> Layout {
    out.width = out
        .nodes
        .iter()
        .map(|n| n.x + W)
        .chain(out.frames.iter().map(|f| f.x + f.w))
        .fold(0.0, f32::max)
        + PAD;
    out.height = out
        .nodes
        .iter()
        .map(|n| n.y + H)
        .chain(out.frames.iter().map(|f| f.y + f.h))
        .fold(0.0, f32::max)
        + PAD;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DeviceKind, Host, NetworkInfo};
    use crate::topology::{Wiring, build, host_key};
    use std::net::Ipv4Addr;

    fn sample() -> Vec<TopoNode> {
        let net = NetworkInfo {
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
        };
        let mut hosts: Vec<Host> = (2..=20)
            .map(|i| Host::new(Ipv4Addr::new(10, 0, 0, i), "eth0"))
            .collect();
        hosts[0].kind = DeviceKind::Switch;
        hosts[1].kind = DeviceKind::Switch;
        let mut w = Wiring::default();
        for h in &hosts[2..10] {
            w.parents.insert(host_key(h), host_key(&hosts[0]));
        }
        for h in &hosts[10..14] {
            w.parents.insert(host_key(h), host_key(&hosts[1]));
        }
        w.parents.insert(host_key(&hosts[1]), host_key(&hosts[0]));
        build(&[net], &hosts, &w)
    }

    fn overlaps(a: &Node, b: &Node) -> bool {
        a.x < b.x + W && b.x < a.x + W && a.y < b.y + H && b.y < a.y + H
    }

    #[test]
    fn every_style_places_every_node_without_overlap() {
        let t = sample();
        for style in [Style::Tree, Style::LeftRight, Style::Groups, Style::Sun] {
            let l = arrange(&t, style);
            assert_eq!(l.nodes.len(), t.len(), "{style:?}");
            for (i, a) in l.nodes.iter().enumerate() {
                for b in &l.nodes[i + 1..] {
                    assert!(!overlaps(a, b), "{style:?}: {} и {}", a.id, b.id);
                }
            }
            assert!(l.width > 0.0 && l.height > 0.0);
        }
    }

    #[test]
    fn left_right_puts_long_columns_into_a_grid() {
        let net = NetworkInfo {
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
        };
        let hosts: Vec<Host> = (2..=33)
            .map(|i| Host::new(Ipv4Addr::new(10, 0, 0, i), "eth0"))
            .collect();
        let t = build(&[net], &hosts, &Wiring::default());
        let l = arrange(&t, Style::LeftRight);
        assert_eq!(l.nodes.len(), t.len());
        for (i, a) in l.nodes.iter().enumerate() {
            for b in &l.nodes[i + 1..] {
                assert!(!overlaps(a, b), "{} и {}", a.id, b.id);
            }
        }
        // 32 устройства столбиком — больше 2000 px; сеткой по 4 — восемь рядов.
        assert!(l.height < 9.0 * (H + GY), "высота {}", l.height);
    }

    #[test]
    fn groups_have_frames_and_nested_label() {
        let l = arrange(&sample(), Style::Groups);
        assert_eq!(l.frames.len(), 3, "напрямую, первый коммутатор, вложенный");
        assert!(l.frames.iter().any(|f| f.label.starts_with("на ")));
        // Каждая плитка внутри какой-нибудь рамки, кроме шапки сети.
        for n in l
            .nodes
            .iter()
            .filter(|n| matches!(n.role, "device" | "infra"))
        {
            assert!(
                l.frames.iter().any(|f| n.x >= f.x
                    && n.x + W <= f.x + f.w
                    && n.y >= f.y
                    && n.y + H <= f.y + f.h),
                "{}",
                n.id
            );
        }
    }

    #[test]
    fn sun_links_switches_with_trunks() {
        let l = arrange(&sample(), Style::Sun);
        let at = |id: &str| l.nodes.iter().find(|n| n.id == id).unwrap().clone();
        let (a, b) = (at("host:10.0.0.2"), at("host:10.0.0.3"));
        let near = |x: f32, y: f32, n: &Node| {
            (x - (n.x + W / 2.0)).abs() < 1.0 && (y - (n.y + H / 2.0)).abs() < 1.0
        };
        assert!(
            l.lines
                .iter()
                .any(|ln| ln.trunk && near(ln.x1, ln.y1, &a) && near(ln.x2, ln.y2, &b)),
            "магистраль sw → sw"
        );
        assert!(
            l.lines.iter().filter(|ln| !ln.trunk).count() >= 12,
            "лучи к устройствам"
        );
    }

    #[test]
    fn left_right_puts_parent_between_children() {
        let l = arrange(&sample(), Style::LeftRight);
        let at = |id: &str| l.nodes.iter().find(|n| n.id == id).unwrap().clone();
        let sw = at("host:10.0.0.2");
        let a = at("host:10.0.0.4");
        assert!(a.x > sw.x, "ребёнок правее родителя");
    }
}
