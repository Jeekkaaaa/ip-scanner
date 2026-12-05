//! Список «Подключён к» в карточке и запись выбора в разводку.

use super::*;

/// Другие адреса с тем же MAC в той же подсети (если их не больше
/// [`topology::MAX_SHARED`] — иначе это прокси-ARP, а не второй адрес).
pub fn same_mac(hosts: &HashMap<Ipv4Addr, Host>, h: &Host) -> Vec<Ipv4Addr> {
    let Some(mac) = h.mac else { return vec![] };
    let mut all: Vec<Ipv4Addr> = hosts
        .values()
        .filter(|o| o.mac == Some(mac) && o.network_id == h.network_id)
        .map(|o| o.ip)
        .collect();
    if all.len() > topology::MAX_SHARED {
        return vec![];
    }
    all.retain(|ip| *ip != h.ip);
    all.sort();
    all
}

/// Пункт списка «Подключён к».
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Auto,
    Direct,
    NewSwitch,
    NewAccessPoint,
    /// Ключ родителя в разводке.
    Parent(String),
}

pub struct Choices {
    pub labels: Vec<String>,
    pub items: Vec<Choice>,
    pub index: usize,
}

/// Куда можно подключить устройство: оборудование и гипервизоры той же подсети,
/// кроме него самого и того, что уже висит на нём (иначе кольцо).
pub fn choices(
    nets: &[NetworkInfo],
    hosts: &HashMap<Ipv4Addr, Host>,
    wiring: &Wiring,
    host: &Host,
) -> Choices {
    let mut labels = vec![
        t("Определять автоматически").to_string(),
        t("Напрямую к подсети").to_string(),
        t("Новый коммутатор").to_string(),
        t("Новая точка доступа").to_string(),
    ];
    let mut items = vec![
        Choice::Auto,
        Choice::Direct,
        Choice::NewSwitch,
        Choice::NewAccessPoint,
    ];

    let list: Vec<Host> = hosts.values().cloned().collect();
    let topo = topology::build(nets, &list, wiring);
    let own = topology::host_id(&host.ip.to_string());
    let below = descendants(&topo, &own);

    let mut gear: Vec<&Host> = hosts
        .values()
        .filter(|h| h.network_id == host.network_id && h.ip != host.ip && !h.is_gateway)
        .filter(|h| h.kind.is_network_gear() || h.kind == DeviceKind::Hypervisor)
        .filter(|h| !below.contains(&topology::host_id(&h.ip.to_string())))
        .collect();
    gear.sort_by_key(|h| h.ip);
    for g in gear {
        let name = g.display_name().unwrap_or("");
        let kind = kind_word(g.kind);
        labels.push(if name.is_empty() {
            format!("{kind} · {}", g.ip)
        } else {
            format!("{name} · {}", g.ip)
        });
        items.push(Choice::Parent(host_key(g)));
    }
    let key = net_key(nets, host);
    for m in wiring
        .nodes
        .iter()
        .filter(|m| Some(&m.network) == key.as_ref() && !below.contains(&m.id))
    {
        labels.push(m.name.clone());
        items.push(Choice::Parent(m.id.clone()));
    }

    let index = match wiring.parents.get(&host_key(host)) {
        None => 0,
        Some(p) if p == DIRECT => 1,
        Some(p) => items
            .iter()
            .position(|c| matches!(c, Choice::Parent(k) if k == p))
            .unwrap_or(0),
    };
    Choices {
        labels,
        items,
        index,
    }
}

/// Записывает выбор в разводку.
pub fn apply(nets: &[NetworkInfo], wiring: &mut Wiring, host: &Host, choice: &Choice) {
    let key = host_key(host);
    match choice {
        Choice::Auto => {
            wiring.parents.remove(&key);
        }
        Choice::Direct => {
            wiring.parents.insert(key, DIRECT.into());
        }
        Choice::NewSwitch | Choice::NewAccessPoint => {
            let kind = if *choice == Choice::NewSwitch {
                DeviceKind::Switch
            } else {
                DeviceKind::AccessPoint
            };
            let Some(net) = net_key(nets, host) else {
                return;
            };
            let id = wiring.add_named_node(&net, kind, kind_word(kind));
            wiring.parents.insert(key, id);
        }
        Choice::Parent(p) => {
            wiring.parents.insert(key, p.clone());
        }
    }
}

pub(super) fn net_key(nets: &[NetworkInfo], host: &Host) -> Option<String> {
    nets.iter()
        .find(|n| n.id == host.network_id)
        .map(NetworkInfo::wiring_key)
}

pub(super) fn descendants(topo: &[TopoNode], root: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    out.insert(root.to_string());
    loop {
        let before = out.len();
        for n in topo.iter() {
            if n.parent.as_ref().is_some_and(|p| out.contains(p)) {
                out.insert(n.id.clone());
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

pub(super) fn kind_word(k: DeviceKind) -> &'static str {
    t(match k {
        DeviceKind::Switch => "Коммутатор",
        DeviceKind::AccessPoint => "Точка доступа",
        DeviceKind::Hypervisor => "Гипервизор",
        _ => "Маршрутизатор",
    })
}
