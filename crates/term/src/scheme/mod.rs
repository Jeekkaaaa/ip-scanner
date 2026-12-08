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
                let ctx = Ctx {
                    kids: &kids,
                    hosts,
                    visible,
                    info,
                };
                gear_blocks(ch, None, &ctx, &mut blocks);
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

struct Ctx<'a, 'b> {
    kids: &'b HashMap<&'a str, Vec<&'a TopoNode>>,
    hosts: &'b HashMap<Ipv4Addr, Host>,
    visible: &'b HashSet<Ipv4Addr>,
    info: Option<&'b NetworkInfo>,
}

impl Ctx<'_, '_> {
    fn host(&self, n: &TopoNode) -> Option<&Host> {
        n.ip.as_deref()
            .and_then(|s| s.parse::<Ipv4Addr>().ok())
            .and_then(|ip| self.hosts.get(&ip))
    }
}

/// Рамка коммутатора, точки или гипервизора: внутри только его устройства.
/// Вложенное оборудование — своими рамками следом, с пометкой «на sw-core Gi0/24».
/// Возвращает, попало ли что-нибудь на схему.
fn gear_blocks(n: &TopoNode, on: Option<String>, cx: &Ctx, out: &mut Vec<Block>) -> bool {
    let kids: Vec<&TopoNode> = cx.kids.get(n.id.as_str()).cloned().unwrap_or_default();
    let h = cx.host(n);
    let name = h.and_then(|h| h.display_name()).map(labels::clean);
    let ip = h.map(|h| short_ip(h.ip, cx.info)).unwrap_or_default();
    let items: Vec<(String, String)> = kids
        .iter()
        .filter(|k| !cx.kids.contains_key(k.id.as_str()))
        .filter_map(|k| cx.host(k))
        .filter(|k| cx.visible.contains(&k.ip))
        .map(|k| {
            (
                short_ip(k.ip, cx.info),
                labels::clean(k.display_name().unwrap_or("—")),
            )
        })
        .collect();
    let at = out.len();
    let here = name.clone().unwrap_or_else(|| ip.clone());
    let mut nested = false;
    for k in kids.iter().filter(|k| cx.kids.contains_key(k.id.as_str())) {
        let port = cx
            .host(k)
            .and_then(|x| x.uplink.as_ref())
            .and_then(|u| u.port.as_deref())
            .map(|p| format!(" {}", labels::clean(p)))
            .unwrap_or_default();
        nested |= gear_blocks(k, Some(format!("на {here}{port}")), cx, out);
    }
    let shown = h.is_some_and(|h| cx.visible.contains(&h.ip));
    if items.is_empty() && !shown && !nested {
        return false;
    }
    let mut title = match name {
        Some(nm) => format!("{} {ip} {nm} · {}", labels::label(n.kind), items.len()),
        None => format!("{} {ip} · {}", labels::label(n.kind), items.len()),
    };
    if let Some(on) = on {
        title.push_str(&format!(" · {on}"));
    }
    // Старшая рамка — перед вложенными.
    out.insert(
        at,
        Block {
            title,
            color: labels::color(n.kind),
            items,
        },
    );
    true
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

    #[test]
    fn nested_switch_gets_own_frame() {
        use scanner_core::snmp::Uplink;
        let up = |parent: u8, port: &str| Uplink {
            parent: Ipv4Addr::new(10, 0, 0, parent),
            port: Some(port.into()),
            vlan: None,
            vlan_name: None,
            alias: None,
            speed_mbps: None,
            poe: None,
        };
        let mut hosts = HashMap::new();
        let mut add = |last: u8, kind: DeviceKind, name: &str, uplink: Option<Uplink>| {
            let mut h = Host::new(Ipv4Addr::new(10, 0, 0, last), "eth0");
            h.kind = kind;
            h.hostname = Some(name.into());
            h.mac = Some(Mac([2, 0, 0, 0, 0, last]));
            h.uplink = uplink;
            hosts.insert(h.ip, h);
        };
        add(1, DeviceKind::Router, "gw", None);
        add(2, DeviceKind::Switch, "sw-core", None);
        add(3, DeviceKind::Switch, "sw-floor", Some(up(2, "Gi0/24")));
        add(10, DeviceKind::Pc, "pc-a", Some(up(2, "Gi0/1")));
        add(11, DeviceKind::Printer, "print", Some(up(3, "ge-0/0/1")));
        add(12, DeviceKind::Pc, "pc-b", Some(up(3, "ge-0/0/2")));
        let all: HashSet<_> = hosts.keys().copied().collect();
        let lines = build(&[net()], &hosts, &all, 120);
        let joined: String = lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        assert!(joined.contains("коммутатор .2 sw-core · 1"), "{joined}");
        assert!(
            joined.contains("коммутатор .3 sw-floor · 2 · на sw-core Gi0/24"),
            "{joined}"
        );
        // Устройства sw-floor — только в его рамке, не в рамке sw-core.
        let core = joined.find("sw-core · 1").unwrap();
        let floor = joined.find("sw-floor · 2").unwrap();
        assert!(core < floor, "старшая рамка раньше");
        assert_eq!(joined.matches("print").count(), 1, "{joined}");
    }
}
