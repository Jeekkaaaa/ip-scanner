//! Раскладка дерева сети в координаты: её рисует окно и выгружает Zabbix.
//! Раскладка карты по уровням: интернет → шлюзы → подсети → сетка устройств.
//! Связи — ортогональные отрезки, как в оргсхеме: так дерево читается сразу.

use std::collections::HashMap;

use crate::topology::{Link, Role, TopoNode};

pub const W: f32 = 196.0;
pub const H: f32 = 52.0;
pub(crate) const GX: f32 = 14.0;
pub(crate) const GY: f32 = 22.0;
pub(crate) const LEVEL: f32 = 56.0;
const TRUNK: f32 = 28.0;
pub(crate) const BLOCK_GAP: f32 = 56.0;
pub(crate) const PAD: f32 = 32.0;
const LINE: f32 = 2.0;
pub const COLS: usize = 5;
/// Больше устройств на одну подсеть не рисуем: остаток — одной плашкой «ещё N».
pub const MAX_PER_NET: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub role: &'static str,
    pub x: f32,
    pub y: f32,
    /// Для плашки «ещё N» — сколько скрыто.
    pub more: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub link: Link,
}

impl Seg {
    pub(crate) fn styled(mut self, link: Link) -> Self {
        self.link = link;
        self
    }

    /// Ручная связь — штрихи, виртуальная — точки, обычная — сплошная.
    /// Интерфейс рисует прямоугольники, поэтому пунктир режем здесь.
    pub fn pieces(&self) -> Vec<Seg> {
        let (dash, gap) = match self.link {
            Link::Auto => return vec![*self],
            Link::Manual => (6.0, 4.0),
            Link::Virtual => (LINE, 4.0),
        };
        let horizontal = self.w >= self.h;
        let len = if horizontal { self.w } else { self.h };
        let mut out = Vec::new();
        let mut at = 0.0;
        while at < len {
            let piece = dash.min(len - at);
            out.push(if horizontal {
                Seg {
                    x: self.x + at,
                    w: piece,
                    ..*self
                }
            } else {
                Seg {
                    y: self.y + at,
                    h: piece,
                    ..*self
                }
            });
            at += dash + gap;
        }
        out
    }
}

/// Рамка вокруг группы (вид «Группами»): коммутатор и его устройства.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Подпись под рамкой сверху: «на sw-core Gi0/24»; пусто — без подписи.
    pub label: String,
}

/// Прямая линия под любым углом (вид «Солнце»). `trunk` — связь между
/// коммутаторами, её рисуем толще.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub link: Link,
    pub trunk: bool,
}

#[derive(Default, Debug)]
pub struct Layout {
    pub frames: Vec<Frame>,
    pub lines: Vec<Line>,
    pub nodes: Vec<Node>,
    pub segs: Vec<Seg>,
    pub width: f32,
    pub height: f32,
}

pub(crate) fn hline(x1: f32, x2: f32, y: f32) -> Seg {
    let (a, b) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
    Seg {
        x: a - LINE / 2.0,
        y: y - LINE / 2.0,
        w: b - a + LINE,
        h: LINE,
        link: Link::Auto,
    }
}

pub(crate) fn vline(x: f32, y1: f32, y2: f32) -> Seg {
    let (a, b) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
    Seg {
        x: x - LINE / 2.0,
        y: a - LINE / 2.0,
        w: LINE,
        h: b - a + LINE,
        link: Link::Auto,
    }
}

/// Общая линия (ствол, шина) — того же вида, что связи детей, если он у всех один.
fn common(links: impl IntoIterator<Item = Link>) -> Link {
    let mut it = links.into_iter();
    let first = it.next().unwrap_or(Link::Auto);
    if it.all(|l| l == first) {
        first
    } else {
        Link::Auto
    }
}

struct Tree<'a, 'b> {
    kids: &'a HashMap<&'a str, Vec<&'a TopoNode>>,
    out: &'b mut Layout,
}

impl Tree<'_, '_> {
    fn has_kids(&self, id: &str) -> bool {
        self.kids.get(id).is_some_and(|k| !k.is_empty())
    }

    /// Дети узла, чья карточка стоит в (`x`, низ `top`): слева ствол, листья
    /// сеткой, ниже — ветки со своими детьми. Возвращает ширину блока и его низ.
    fn below(&mut self, id: &str, x: f32, top: f32) -> (f32, f32) {
        let kids: Vec<&TopoNode> = self.kids.get(id).cloned().unwrap_or_default();
        if kids.is_empty() {
            return (W, top);
        }
        let (branches, leaves): (Vec<&TopoNode>, Vec<&TopoNode>) =
            kids.iter().partition(|k| self.has_kids(&k.id));
        let trunk = common(kids.iter().map(|k| k.link));
        let trunk_x = x + TRUNK / 2.0;
        let x0 = x + TRUNK;
        self.out
            .segs
            .push(vline(x + W / 2.0, top, top + 8.0).styled(trunk));
        self.out
            .segs
            .push(hline(trunk_x, x + W / 2.0, top + 8.0).styled(trunk));

        let shown = if leaves.len() > MAX_PER_NET {
            MAX_PER_NET - 1
        } else {
            leaves.len()
        };
        let cells = shown + usize::from(leaves.len() > shown);
        let cols = cells.clamp(1, COLS);
        let mut width = W.max(TRUNK + cols as f32 * W + (cols as f32 - 1.0) * GX);
        let mut row_top = top + LEVEL * 0.75;
        let mut last_bus = top + 8.0;
        let mut bottom = top;

        for r in 0..cells.div_ceil(cols) {
            let bus_y = row_top - GY / 2.0;
            let in_row = (cells - r * cols).min(cols);
            let row: Vec<&TopoNode> = (0..in_row)
                .filter_map(|c| leaves.get(r * cols + c).copied())
                .collect();
            let last_cx = x0 + (in_row as f32 - 1.0) * (W + GX) + W / 2.0;
            let bus = common(row.iter().map(|k| k.link));
            self.out
                .segs
                .push(hline(trunk_x, last_cx, bus_y).styled(bus));
            for c in 0..in_row {
                let i = r * cols + c;
                let nx = x0 + c as f32 * (W + GX);
                if i < shown {
                    let k = leaves[i];
                    self.out
                        .segs
                        .push(vline(nx + W / 2.0, bus_y, row_top).styled(k.link));
                    self.out.nodes.push(Node {
                        id: k.id.clone(),
                        role: role(k),
                        x: nx,
                        y: row_top,
                        more: 0,
                    });
                } else {
                    self.out.segs.push(vline(nx + W / 2.0, bus_y, row_top));
                    self.out.nodes.push(Node {
                        id: format!("{id}:more"),
                        role: "more",
                        x: nx,
                        y: row_top,
                        more: leaves.len() - shown,
                    });
                }
            }
            last_bus = bus_y;
            bottom = row_top + H;
            row_top += H + GY;
        }

        for b in branches {
            let bus_y = row_top - GY / 2.0;
            let cx = x0 + W / 2.0;
            self.out.segs.push(hline(trunk_x, cx, bus_y).styled(b.link));
            self.out.segs.push(vline(cx, bus_y, row_top).styled(b.link));
            self.out.nodes.push(Node {
                id: b.id.clone(),
                role: role(b),
                x: x0,
                y: row_top,
                more: 0,
            });
            let (w, sub_bottom) = self.below(&b.id, x0, row_top + H);
            width = width.max(TRUNK + w);
            last_bus = bus_y;
            bottom = sub_bottom.max(row_top + H);
            row_top = bottom + GY + GY / 2.0;
        }

        self.out
            .segs
            .push(vline(trunk_x, top + 8.0, last_bus).styled(trunk));
        (width, bottom)
    }
}

fn role(n: &TopoNode) -> &'static str {
    if n.id.starts_with("manual:") {
        "manual"
    } else if n.id.starts_with("vlan:") {
        "vlan"
    } else if n.role == Role::Infra {
        "infra"
    } else {
        "device"
    }
}

/// Родитель сверху, дети ниже: вниз до середины, общая шина, вниз к каждому.
fn fan(
    out: &mut Vec<Seg>,
    parent_cx: f32,
    parent_bottom: f32,
    children_cx: &[f32],
    children_top: f32,
) {
    if children_cx.is_empty() {
        return;
    }
    let mid = (parent_bottom + children_top) / 2.0;
    out.push(vline(parent_cx, parent_bottom, mid));
    let min = children_cx.iter().copied().fold(parent_cx, f32::min);
    let max = children_cx.iter().copied().fold(parent_cx, f32::max);
    if max > min {
        out.push(hline(min, max, mid));
    }
    for cx in children_cx {
        out.push(vline(*cx, mid, children_top));
    }
}

pub fn layout(topo: &[TopoNode]) -> Layout {
    let mut out = Layout::default();
    if topo.is_empty() {
        return out;
    }

    let has_internet = topo.iter().any(|n| n.role == Role::Internet);
    let gateways: Vec<&TopoNode> = topo.iter().filter(|n| n.role == Role::Gateway).collect();
    let networks: Vec<&TopoNode> = topo.iter().filter(|n| n.role == Role::Network).collect();
    let mut kids: HashMap<&str, Vec<&TopoNode>> = HashMap::new();
    for d in topo
        .iter()
        .filter(|n| matches!(n.role, Role::Device | Role::Infra))
    {
        kids.entry(d.parent.as_deref().unwrap_or(""))
            .or_default()
            .push(d);
    }

    let y_internet = PAD;
    let y_gw = if has_internet {
        y_internet + H + LEVEL
    } else {
        PAD
    };
    let y_net = if gateways.is_empty() {
        PAD
    } else {
        y_gw + H + LEVEL
    };

    // Порядок подсетей: по шлюзам, затем без шлюза.
    let mut ordered: Vec<&TopoNode> = Vec::new();
    for gw in &gateways {
        ordered.extend(
            networks
                .iter()
                .filter(|n| n.parent.as_deref() == Some(gw.id.as_str())),
        );
    }
    ordered.extend(networks.iter().filter(|n| {
        !gateways
            .iter()
            .any(|g| n.parent.as_deref() == Some(g.id.as_str()))
    }));

    let mut x = PAD;
    let mut net_cx: HashMap<&str, f32> = HashMap::new();
    let mut bottom: f32 = y_net + H;
    let mut tree = Tree {
        kids: &kids,
        out: &mut out,
    };
    for net in ordered {
        tree.out.nodes.push(Node {
            id: net.id.clone(),
            role: "network",
            x,
            y: y_net,
            more: 0,
        });
        net_cx.insert(net.id.as_str(), x + W / 2.0);
        let (w, b) = tree.below(&net.id, x, y_net + H);
        bottom = bottom.max(b);
        x += w + BLOCK_GAP;
    }

    // Шлюзы — над своими подсетями.
    let mut gw_cx = Vec::new();
    for (i, gw) in gateways.iter().enumerate() {
        let kids: Vec<f32> = networks
            .iter()
            .filter(|n| n.parent.as_deref() == Some(gw.id.as_str()))
            .filter_map(|n| net_cx.get(n.id.as_str()).copied())
            .collect();
        let cx = if kids.is_empty() {
            PAD + W / 2.0 + i as f32 * (W + BLOCK_GAP)
        } else {
            (kids.iter().copied().fold(f32::MAX, f32::min)
                + kids.iter().copied().fold(f32::MIN, f32::max))
                / 2.0
        };
        out.nodes.push(Node {
            id: gw.id.clone(),
            role: "gateway",
            x: cx - W / 2.0,
            y: y_gw,
            more: 0,
        });
        fan(&mut out.segs, cx, y_gw + H, &kids, y_net);
        gw_cx.push(cx);
    }

    if has_internet {
        let cx = if gw_cx.is_empty() {
            PAD + W / 2.0
        } else {
            (gw_cx.iter().copied().fold(f32::MAX, f32::min)
                + gw_cx.iter().copied().fold(f32::MIN, f32::max))
                / 2.0
        };
        out.nodes.push(Node {
            id: crate::topology::INTERNET_ID.into(),
            role: "internet",
            x: cx - W / 2.0,
            y: y_internet,
            more: 0,
        });
        fan(&mut out.segs, cx, y_internet + H, &gw_cx, y_gw);
    }

    out.width = out.nodes.iter().map(|n| n.x + W).fold(0.0, f32::max) + PAD;
    out.height = bottom.max(out.nodes.iter().map(|n| n.y + H).fold(0.0, f32::max)) + PAD;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DeviceKind, Host, NetworkInfo, topology};
    use std::net::Ipv4Addr;

    fn net() -> NetworkInfo {
        NetworkInfo {
            id: "eth0".into(),
            name: "eth0".into(),
            addr: Ipv4Addr::new(10, 0, 0, 5),
            prefix: 22,
            mac: None,
            gateway: Some(Ipv4Addr::new(10, 0, 0, 1)),
            gateway_mac: None,
            dns: vec![],
            is_default: true,
            if_index: 1,
        }
    }

    fn overlaps(a: &Node, b: &Node) -> bool {
        a.x < b.x + W && b.x < a.x + W && a.y < b.y + H && b.y < a.y + H
    }

    #[test]
    fn nodes_do_not_overlap() {
        let mut hosts: Vec<Host> = (1..=40)
            .map(|i| Host::new(Ipv4Addr::new(10, 0, 0, i), "eth0"))
            .collect();
        hosts[3].kind = DeviceKind::Printer;
        let l = layout(&topology::build(&[net()], &hosts, &Default::default()));
        assert_eq!(l.nodes.len(), 1 + 1 + 1 + 39);
        for (i, a) in l.nodes.iter().enumerate() {
            for b in &l.nodes[i + 1..] {
                assert!(!overlaps(a, b), "{} и {} наложились", a.id, b.id);
            }
        }
        assert!(l.width > 0.0 && l.height > 0.0);
    }

    #[test]
    fn branches_nest_without_overlap() {
        use crate::topology::{Wiring, host_key};
        let mut hosts: Vec<Host> = (2..=30)
            .map(|i| Host::new(Ipv4Addr::new(10, 0, 0, i), "eth0"))
            .collect();
        hosts[0].kind = DeviceKind::Switch;
        hosts[1].kind = DeviceKind::AccessPoint;
        let mut w = Wiring::default();
        let sw = w.add_node(&net().wiring_key(), DeviceKind::Switch);
        for h in &hosts[2..8] {
            w.parents.insert(host_key(h), host_key(&hosts[0]));
        }
        for h in &hosts[8..12] {
            w.parents.insert(host_key(h), host_key(&hosts[1]));
        }
        w.parents.insert(host_key(&hosts[1]), sw.clone());
        let t = topology::build(&[net()], &hosts, &w);
        let l = layout(&t);
        assert_eq!(l.nodes.len(), 1 + 1 + 1 + 29 + 1);
        for (i, a) in l.nodes.iter().enumerate() {
            for b in &l.nodes[i + 1..] {
                assert!(!overlaps(a, b), "{} и {} наложились", a.id, b.id);
            }
        }
        assert!(l.nodes.iter().any(|n| n.role == "manual"));
        assert!(l.segs.iter().any(|s| s.link == Link::Manual));
        let dashed = l
            .segs
            .iter()
            .find(|s| s.link == Link::Manual && s.w.max(s.h) > 20.0)
            .unwrap();
        assert!(dashed.pieces().len() > 1);
    }

    #[test]
    fn caps_devices_per_network() {
        let hosts: Vec<Host> = (0..1000u32)
            .map(|i| {
                Host::new(
                    Ipv4Addr::from(u32::from(Ipv4Addr::new(10, 0, 0, 2)) + i),
                    "eth0",
                )
            })
            .collect();
        let l = layout(&topology::build(&[net()], &hosts, &Default::default()));
        let more = l.nodes.iter().find(|n| n.role == "more").unwrap();
        assert_eq!(more.more, 1000 - (MAX_PER_NET - 1));
    }
}
