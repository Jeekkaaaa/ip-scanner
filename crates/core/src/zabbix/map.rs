//! Карта Zabbix: та же раскладка, что в окне, иконки по центрам плиток, связи
//! по дереву (родитель — ближайший предок, который тоже выгружается).

use std::collections::HashMap;
use std::net::Ipv4Addr;

use super::templates::icon;
use super::{HostPlan, MapElement, MapLink, MapPlan, Options};
use crate::layouts;
use crate::model::{DeviceKind, Host, NetworkInfo};
use crate::topology::{self, Role, Wiring};

/// Клетка раскладки окна (карточка 196×52 с промежутками) → клетка карты Zabbix:
/// иконка 64 и под ней три строки (имя, IP, проблемы) — около 190×165.
const SX: f32 = 190.0 / (crate::layout::W + crate::layout::GX);
const SY: f32 = 165.0 / (crate::layout::H + crate::layout::GY);
/// Поля карты: подпись крайних узлов не обрезается.
const MARGIN: f32 = 80.0;

pub(super) fn map_plan(
    nets: &[NetworkInfo],
    hosts: &[Host],
    wiring: &Wiring,
    plan: &[HostPlan],
    opts: &Options,
) -> MapPlan {
    let topo = topology::build(nets, hosts, wiring);
    // Экран 16:9, а клетка Zabbix выше клетки окна (SY > SX): в координатах
    // раскладки ширина нужна примерно в 16/9 · SY/SX раз больше высоты.
    let layout = layouts::arrange_wide(&topo, opts.style, 16.0 / 9.0 * SY / SX);
    let by_ip: HashMap<Ipv4Addr, &Host> = hosts.iter().map(|h| (h.ip, h)).collect();
    let planned: HashMap<String, &HostPlan> = plan
        .iter()
        .map(|p| (topology::host_id(&p.ip.to_string()), p))
        .collect();
    let parent_of: HashMap<&str, &str> = topo
        .iter()
        .filter_map(|n| n.parent.as_deref().map(|p| (n.id.as_str(), p)))
        .collect();
    let role_of: HashMap<&str, Role> = topo.iter().map(|n| (n.id.as_str(), n.role)).collect();
    // Подсети, в которых есть выгружаемые узлы: на карте они картинкой с подписью,
    // иначе линии от узлов подсети тянулись бы к шлюзу через всю карту.
    let mut used_nets: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for id in planned.keys() {
        let mut cur = parent_of.get(id.as_str()).copied();
        while let Some(p) = cur {
            if role_of.get(p) == Some(&Role::Network) {
                used_nets.insert(p);
                break;
            }
            cur = parent_of.get(p).copied();
        }
    }
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut elements = Vec::new();
    for n in &layout.nodes {
        if used_nets.contains(n.id.as_str()) {
            let net = nets.iter().find(|x| topology::net_id(&x.id) == n.id);
            // У диапазона имя и есть подсеть — не повторяем.
            let label = net.map_or_else(String::new, |x| {
                if x.name == x.cidr() {
                    x.cidr()
                } else {
                    format!("{}\n{}", x.name, x.cidr())
                }
            });
            index.insert(n.id.clone(), elements.len());
            elements.push(MapElement {
                host: String::new(),
                x: (MARGIN + (n.x + crate::layout::W / 2.0) * SX - 32.0) as i32,
                y: (MARGIN + (n.y + crate::layout::H / 2.0) * SY - 32.0) as i32,
                icon: "Cloud_(64)",
                named: true,
                image: Some(label),
            });
            continue;
        }
        let Some(p) = planned.get(&n.id) else {
            continue;
        };
        index.insert(n.id.clone(), elements.len());
        let kind = by_ip.get(&p.ip).map_or(DeviceKind::Unknown, |h| h.kind);
        elements.push(MapElement {
            host: p.host.clone(),
            x: (MARGIN + (n.x + crate::layout::W / 2.0) * SX - 32.0) as i32,
            y: (MARGIN + (n.y + crate::layout::H / 2.0) * SY - 32.0) as i32,
            icon: icon(kind),
            named: p.name != p.ip.to_string(),
            image: None,
        });
    }
    let mut links = Vec::new();
    for (id, &b) in &index {
        // Вверх до ближайшего выгружаемого предка, через подсеть — к шлюзу.
        let mut cur = parent_of.get(id.as_str()).copied();
        while let Some(p) = cur {
            if let Some(&a) = index.get(p) {
                let label = planned
                    .get(id.as_str())
                    .and_then(|p| p.tags.iter().find(|(k, _)| k == "port"))
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default();
                links.push(MapLink { a, b, label });
                break;
            }
            if role_of.get(p) == Some(&Role::Internet) {
                break;
            }
            cur = parent_of.get(p).copied();
        }
    }
    links.sort_by_key(|l| (l.a, l.b));
    // Интернет, шлюз без узла и подсети в Zabbix не попадают: сдвигаем карту
    // к выгруженным узлам, чтобы сверху и слева не было пустоты.
    let min_x = elements.iter().map(|e| e.x).min().unwrap_or(0);
    let min_y = elements.iter().map(|e| e.y).min().unwrap_or(0);
    let m = MARGIN as i32;
    for e in &mut elements {
        e.x += m - min_x;
        e.y += m - min_y;
    }
    let width = elements.iter().map(|e| e.x).max().unwrap_or(0) + 64 + 2 * m;
    let height = elements.iter().map(|e| e.y).max().unwrap_or(0) + 64 + 40 + 2 * m;
    MapPlan {
        name: opts.map_name.clone(),
        width,
        height,
        elements,
        links,
    }
}
