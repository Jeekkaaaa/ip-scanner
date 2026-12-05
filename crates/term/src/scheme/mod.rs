//! Схема сети рамками и линиями псевдографикой, как на бумаге: вкладка «3 схема»
//! и `ipscan --scheme`.
//! Сверху вниз: интернет → шлюз → подсеть → рамки групп. Группа — гипервизор
//! или оборудование со всем, что на нём, либо устройства одного типа.
//! Холст из символов собирается здесь, без терминала: так его можно проверить тестом.

mod canvas;

use canvas::Canvas;

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

use ratatui::text::Line;
use scanner_core::topology::{self, Role, TopoNode};
use scanner_core::{DeviceKind, Host, NetworkInfo};

use crate::labels::{self, INK, INK_2, INK_3, PRIMARY, Rgb};

/// Рамка-группа: заголовок и строки устройств.
struct Block {
    title: String,
    color: Rgb,
    items: Vec<(String, String)>,
}

const ITEM_W: usize = 22;
const GAP: usize = 3;
const LEFT: usize = 3;

impl Block {
    fn cols(&self) -> usize {
        self.items.len().div_ceil(6).clamp(1, 4)
    }

    fn width(&self) -> usize {
        let inner = (self.cols() * ITEM_W).max(display_len(&self.title) + 2);
        inner + 4
    }

    fn height(&self) -> usize {
        self.items.len().div_ceil(self.cols()) + 2
    }
}

fn display_len(s: &str) -> usize {
    s.chars().count()
}

fn short_ip(ip: Ipv4Addr, net: Option<&NetworkInfo>) -> String {
    match net {
        Some(n) if n.prefix >= 24 => format!(".{}", ip.octets()[3]),
        _ => ip.to_string(),
    }
}

/// Холст шириной `width` (не уже 40). `visible` — устройства, прошедшие поиск.
pub fn build(
    nets: &[NetworkInfo],
    hosts: &HashMap<Ipv4Addr, Host>,
    visible: &HashSet<Ipv4Addr>,
    width: usize,
) -> Vec<Line<'static>> {
    let width = width.max(40);
    let list: Vec<Host> = hosts.values().cloned().collect();
    let topo = topology::build(nets, &list, &topology::Wiring::default());
    let mut kids: HashMap<&str, Vec<&TopoNode>> = HashMap::new();
    for n in &topo {
        if let Some(p) = n.parent.as_deref() {
            kids.entry(p).or_default().push(n);
        }
    }
    let host = |n: &TopoNode| {
        n.ip.as_deref()
            .and_then(|s| s.parse::<Ipv4Addr>().ok())
            .and_then(|ip| hosts.get(&ip))
    };
    let label = |h: &Host| labels::clean(h.display_name().unwrap_or("—"));

    let mut c = Canvas::new(width);
    let mut y = 0;
    let center = |w: usize| (width.saturating_sub(w)) / 2;

    // Интернет и шлюзы — цепочкой по центру.
    let mut chain: Vec<(String, Rgb)> = Vec::new();
    if topo.iter().any(|n| n.role == Role::Internet) {
        chain.push(("Интернет".into(), INK));
    }
    for g in topo.iter().filter(|n| n.role == Role::Gateway) {
        let h = host(g);
        let mut t = format!("шлюз {}", g.ip.as_deref().unwrap_or(""));
        if let Some(name) = h.and_then(|h| h.display_name()) {
            t.push_str(&format!(" · {}", labels::clean(name)));
        }
        if g.virt.is_some() {
            t.push_str(" · ВМ");
        }
        chain.push((t, labels::color(DeviceKind::Router)));
    }
    for (title, color) in &chain {
        let w = display_len(title) + 4;
        let x = center(w);
        if y > 0 {
            c.vline(width / 2, y - 1, y, INK_3);
        }
        c.frame(x, y, w, 3, *color);
        c.text(x + 2, y + 1, title, *color, true);
        if y > 0 {
            c.line_char(width / 2, y, 1, INK_3);
        }
        c.line_char(width / 2, y + 2, 2, INK_3);
        y += 4;
    }

    // Первая подсеть висит прямо под цепочкой; следующие идут ниже рамок
    // предыдущей, линию к ним через рамки не тянем — у них в заголовке шлюз.
    let mut under_chain = !chain.is_empty();
    for net in topo.iter().filter(|n| n.role == Role::Network) {
        let info = nets.iter().find(|x| topology::net_id(&x.id) == net.id);
        let count = hosts
            .values()
            .filter(|h| info.is_some_and(|i| i.id == h.network_id))
            .count();
        let via = net
            .parent
            .as_deref()
            .and_then(|p| p.strip_prefix("host:"))
            .map(|gw| format!(" · через {gw}"))
            .unwrap_or_default();
        let title = match info {
            Some(i) if i.is_routed() => {
                format!("{} · за роутером{via} · {count} устройств", i.cidr())
            }
            Some(i) if under_chain => format!("{} · {} · {count} устройств", i.cidr(), i.name),
            Some(i) => format!("{} · {}{via} · {count} устройств", i.cidr(), i.name),
            None => net.id.clone(),
        };
        let w = display_len(&title) + 4;
        let x = center(w);
        if under_chain {
            c.vline(width / 2, y - 1, y, INK_3);
        }
        c.frame(x, y, w, 3, PRIMARY);
        c.text(x + 2, y + 1, &title, PRIMARY, true);
        if under_chain {
            c.line_char(width / 2, y, 1, INK_3);
        }
        under_chain = false;
        let net_bottom = y + 2;
        y += 4;

        // Группы под подсетью.
        let children = kids.get(net.id.as_str()).cloned().unwrap_or_default();
        let mut blocks: Vec<Block> = Vec::new();
        let mut groups: Vec<(DeviceKind, Vec<&TopoNode>)> = Vec::new();
        for ch in children {
            if kids.contains_key(ch.id.as_str()) {
                let mut items = Vec::new();
                collect(ch, &kids, 0, &mut |n, depth| {
                    if let Some(h) = host(n).filter(|h| visible.contains(&h.ip)) {
                        let pad = "  ".repeat(depth);
                        items.push((format!("{pad}{}", short_ip(h.ip, info)), label(h)));
                    }
                });
                let h = host(ch);
                if items.is_empty() && !h.is_some_and(|h| visible.contains(&h.ip)) {
                    continue;
                }
                let name = h.and_then(|h| h.display_name()).map(labels::clean);
                let ip = h.map(|h| short_ip(h.ip, info)).unwrap_or_default();
                blocks.push(Block {
                    title: match name {
                        Some(n) => format!("{} {ip} {n} · {}", labels::label(ch.kind), items.len()),
                        None => format!("{} {ip} · {}", labels::label(ch.kind), items.len()),
                    },
                    color: labels::color(ch.kind),
                    items,
                });
            } else if host(ch).is_some_and(|h| visible.contains(&h.ip)) {
                match groups.iter_mut().find(|(k, _)| *k == ch.kind) {
                    Some((_, v)) => v.push(ch),
                    None => groups.push((ch.kind, vec![ch])),
                }
            }
        }
        for (kind, members) in groups {
            let items: Vec<(String, String)> = members
                .iter()
                .filter_map(|m| host(m))
                .map(|h| (short_ip(h.ip, info), label(h)))
                .collect();
            blocks.push(Block {
                title: format!("{} · {}", labels::group(kind), items.len()),
                color: labels::color(kind),
                items,
            });
        }
        if blocks.is_empty() {
            continue;
        }

        // Раскладка рядов: рамки слева направо, перенос по ширине.
        let mut rows: Vec<Vec<(usize, usize)>> = vec![]; // (номер рамки, x)
        let mut x = LEFT;
        for (i, b) in blocks.iter().enumerate() {
            let bw = b.width().min(width - LEFT);
            if x + bw > width && rows.last().is_some_and(|r| !r.is_empty()) {
                x = LEFT;
                rows.push(vec![]);
            }
            if rows.is_empty() {
                rows.push(vec![]);
            }
            rows.last_mut().unwrap().push((i, x));
            x += bw + GAP;
        }

        // Шина над каждым рядом; при нескольких рядах их связывает ствол слева.
        let trunk = 1;
        let several = rows.len() > 1;
        c.line_char(width / 2, net_bottom, 2, INK_3);
        let first_bus = y;
        c.vline(width / 2, net_bottom, first_bus, INK_3);
        let mut last_bus = first_bus;
        for row in &rows {
            let bus = y;
            // Линия входит в рамку у левого угла, чтобы не резать заголовок.
            let drops: Vec<usize> = row.iter().map(|(_, x)| x + 1).collect();
            let mut left = drops.iter().copied().min().unwrap_or(LEFT);
            let mut right = drops.iter().copied().max().unwrap_or(LEFT);
            if bus == first_bus {
                left = left.min(width / 2);
                right = right.max(width / 2);
            }
            if several {
                left = trunk;
            }
            c.hline(left, right, bus, INK_3);
            let mut row_h = 0;
            for (i, x) in row {
                let b = &blocks[*i];
                let bw = b.width().min(width - LEFT);
                let top = bus + 1;
                c.frame(*x, top, bw, b.height(), b.color);
                let title = fit_chars(&b.title, bw.saturating_sub(5));
                c.text(x + 2, top, &format!(" {title} "), b.color, true);
                let cols = b.cols();
                let col_w = (bw - 4) / cols;
                for (k, (ip, name)) in b.items.iter().enumerate() {
                    let (r, col) = (k / cols, k % cols);
                    let ix = x + 2 + col * col_w;
                    let iy = top + 1 + r;
                    let ipw = display_len(ip).max(5);
                    c.text(ix, iy, ip, INK_2, false);
                    let room = col_w.saturating_sub(ipw + 2);
                    c.text(ix + ipw + 1, iy, &fit_chars(name, room), INK, false);
                }
                c.line_char(x + 1, bus, 2, INK_3);
                c.line_char(x + 1, top, 1, INK_3);
                row_h = row_h.max(b.height());
            }
            last_bus = bus;
            y = bus + 1 + row_h + 1;
        }
        if several {
            c.vline(trunk, first_bus, last_bus, INK_3);
        }
        y += 1;
    }
    c.lines()
}

fn collect<'a>(
    n: &'a TopoNode,
    kids: &HashMap<&str, Vec<&'a TopoNode>>,
    depth: usize,
    f: &mut impl FnMut(&'a TopoNode, usize),
) {
    for k in kids.get(n.id.as_str()).into_iter().flatten() {
        f(k, depth);
        collect(k, kids, depth + 1, f);
    }
}

fn fit_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else if max == 0 {
        String::new()
    } else {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('…');
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scanner_core::Mac;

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

    #[test]
    fn boxes_and_lines() {
        let mut hosts = HashMap::new();
        let mut add = |last: u8, kind: DeviceKind, vm: bool, name: Option<&str>| {
            let mut h = Host::new(Ipv4Addr::new(10, 0, 0, last), "eth0");
            h.kind = kind;
            h.hostname = name.map(str::to_owned);
            if vm {
                h.mac = Some(Mac([0xBC, 0x24, 0x11, 0, 0, last]));
            }
            hosts.insert(h.ip, h);
        };
        add(1, DeviceKind::Router, false, None);
        add(2, DeviceKind::Hypervisor, false, Some("pve"));
        add(3, DeviceKind::Server, true, Some("k3s-1"));
        add(4, DeviceKind::Server, true, None);
        add(9, DeviceKind::Phone, false, None);
        let all: HashSet<_> = hosts.keys().copied().collect();
        let lines = build(&[net()], &hosts, &all, 100);
        let text: Vec<String> = lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        let joined = text.join("\n");
        assert!(joined.contains("Интернет"), "{joined}");
        assert!(joined.contains("шлюз 10.0.0.1"), "{joined}");
        assert!(joined.contains("гипервизор .2 pve · 2"), "{joined}");
        assert!(joined.contains(".3    k3s-1"), "{joined}");
        assert!(joined.contains("телефоны · 1"), "{joined}");
        assert!(joined.contains('╭') && joined.contains('┬'), "{joined}");
        // Ничего не вылезло за ширину.
        assert!(text.iter().all(|l| l.chars().count() <= 100));
    }
}
