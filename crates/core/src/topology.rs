//! Дерево сети для карты: интернет → шлюз → подсеть → оборудование → устройства.
//!
//! Скан видит сеть по IP, поэтому знает только «устройство в этой подсети».
//! Глубже дерево строится так:
//! - сетевое оборудование (коммутаторы, точки, второй роутер) — отдельные ветки;
//! - ВМ и контейнеры (MAC из блока гипервизора) встают под гипервизор, если он
//!   в подсети один;
//! - остальное пользователь расставляет сам: [`Wiring`] — кто к чему подключён
//!   и коммутаторы без IP, добавленные вручную.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::model::{DeviceKind, Host, NetworkInfo};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Internet,
    Gateway,
    Network,
    /// Сетевое оборудование: найденное сканом или добавленное вручную.
    Infra,
    Device,
}

/// Как узел связан с родителем — от этого зависит вид линии.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Так видно из скана.
    Auto,
    /// Пользователь указал сам.
    Manual,
    /// ВМ или контейнер.
    Virtual,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TopoNode {
    pub id: String,
    pub parent: Option<String>,
    pub role: Role,
    pub kind: DeviceKind,
    /// IP для устройств и шлюзов; по нему интерфейс открывает карточку.
    pub ip: Option<String>,
    pub link: Link,
    /// Платформа виртуализации (Proxmox, VMware…), если это ВМ.
    pub virt: Option<&'static str>,
    /// Имя узла, добавленного вручную.
    pub name: Option<String>,
    /// Другие адреса с тем же MAC: плавающий адрес (VIP), второй IP на интерфейсе.
    pub extra_ips: Vec<String>,
    /// Вторая строка подписи у узлов без своего устройства: подсеть Docker, образ.
    pub sub: Option<String>,
}

/// Коммутатор или точка без IP, которую скан не видит: её добавляют руками.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ManualNode {
    /// `manual:N`.
    pub id: String,
    /// [`NetworkInfo::wiring_key`] сети, где узел стоит.
    pub network: String,
    pub kind: DeviceKind,
    pub name: String,
}

/// Ручная разводка. Ключи — [`host_key`] устройства или id ручного узла.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Wiring {
    /// Кто к чему подключён: ключ устройства → ключ родителя или [`DIRECT`].
    pub parents: BTreeMap<String, String>,
    pub nodes: Vec<ManualNode>,
}

pub const INTERNET_ID: &str = "internet";
/// Родитель «прямо в подсеть»: отменяет и автоматическую привязку ВМ к гипервизору.
pub const DIRECT: &str = "direct";

pub fn host_id(ip: &str) -> String {
    format!("host:{ip}")
}

pub fn net_id(id: &str) -> String {
    format!("net:{id}")
}

/// Ключ устройства для разводки: MAC переживает смену адреса по DHCP, IP — запасной.
pub fn host_key(h: &Host) -> String {
    h.key()
}

impl Wiring {
    /// Добавляет коммутатор или точку без IP; возвращает её id.
    pub fn add_node(&mut self, network: &str, kind: DeviceKind) -> String {
        let word = match kind {
            DeviceKind::AccessPoint => "Точка доступа",
            _ => "Коммутатор",
        };
        self.add_named_node(network, kind, word)
    }

    /// То же с подписью на языке окна: «Switch 1».
    pub fn add_named_node(&mut self, network: &str, kind: DeviceKind, word: &str) -> String {
        let free = (1..)
            .map(|i| format!("manual:{i}"))
            .find(|id| !self.nodes.iter().any(|x| &x.id == id))
            .unwrap_or_default();
        let same = self.nodes.iter().filter(|x| x.kind == kind).count() + 1;
        self.nodes.push(ManualNode {
            id: free.clone(),
            network: network.to_string(),
            kind,
            name: format!("{word} {same}"),
        });
        free
    }

    /// Удаляет ручной узел; подключённое к нему возвращается в подсеть.
    pub fn remove_node(&mut self, id: &str) {
        self.nodes.retain(|n| n.id != id);
        self.parents.retain(|k, v| k != id && v != id);
    }
}

pub fn build(nets: &[NetworkInfo], hosts: &[Host], wiring: &Wiring) -> Vec<TopoNode> {
    let mut out = Vec::new();
    let gateways: HashSet<String> = nets
        .iter()
        .filter_map(|n| n.gateway)
        .map(|g| g.to_string())
        .collect();
    if !gateways.is_empty() {
        out.push(node(
            INTERNET_ID.into(),
            Role::Internet,
            DeviceKind::Unknown,
        ));
    }

    let by_ip: HashMap<String, &Host> = hosts.iter().map(|h| (h.ip.to_string(), h)).collect();
    let merged = shared_mac(hosts);
    let mut extras: HashMap<String, Vec<String>> = HashMap::new();
    for (second, main) in &merged {
        extras
            .entry(main.to_string())
            .or_default()
            .push(second.to_string());
    }
    for v in extras.values_mut() {
        v.sort_by_key(|ip| ip.parse::<std::net::Ipv4Addr>().ok());
    }
    let mut placed_gw = HashSet::new();
    // Диапазон за роутером висит под шлюзом по умолчанию: туда идёт трафик.
    let default_gw = nets
        .iter()
        .find(|n| n.is_default)
        .or_else(|| nets.iter().find(|n| n.gateway.is_some()))
        .and_then(|n| n.gateway);
    // Ветка LTE: станции под ядром, абоненты и их диапазон под станцией.
    let on_map: Vec<&Host> = hosts
        .iter()
        .filter(|h| {
            !gateways.contains(&h.ip.to_string())
                && nets.iter().any(|n| n.id == h.network_id)
                && !merged.contains_key(&h.ip)
        })
        .collect();
    let lte = crate::lte::Branch::new(on_map.iter().copied());
    for net in nets {
        // Диапазон абонентов — под станцией или ядром, если оно не в нём самом.
        let lte_parent = lte
            .parent(DeviceKind::LteUe)
            .filter(|p| on_map.iter().any(|h| h.ip == *p && h.network_id != net.id))
            .filter(|_| lte.is_subscriber_net(net, hosts));
        if let Some(p) = lte_parent {
            let mut n = node(net_id(&net.id), Role::Network, DeviceKind::Unknown);
            n.parent = Some(host_id(&p.to_string()));
            out.push(n);
            continue;
        }
        let via = if net.is_routed() {
            default_gw
        } else {
            net.gateway
        };
        let parent = via.map(|gw| {
            let ip = gw.to_string();
            if placed_gw.insert(ip.clone()) {
                let host = by_ip.get(&ip);
                let mut n = node(
                    host_id(&ip),
                    Role::Gateway,
                    host.map_or(DeviceKind::Router, |h| h.kind),
                );
                n.parent = Some(INTERNET_ID.into());
                n.ip = Some(ip.clone());
                n.virt = host.and_then(|h| h.virtual_platform());
                n.extra_ips = extras.get(&ip).cloned().unwrap_or_default();
                out.push(n);
            }
            host_id(&ip)
        });
        let mut n = node(net_id(&net.id), Role::Network, DeviceKind::Unknown);
        n.parent = parent;
        out.push(n);
    }

    let net_ids: HashSet<&str> = nets.iter().map(|n| n.id.as_str()).collect();
    let mut devices: Vec<&Host> = hosts
        .iter()
        .filter(|h| {
            !gateways.contains(&h.ip.to_string())
                && net_ids.contains(h.network_id.as_str())
                && !merged.contains_key(&h.ip)
        })
        .collect();
    devices.sort_by_key(|h| (h.kind != DeviceKind::ThisPc, h.kind, h.ip));
    // Ручные узлы: ключ сети → id сети на этом компьютере.
    let net_by_key: HashMap<String, &str> = nets
        .iter()
        .map(|n| (n.wiring_key(), n.id.as_str()))
        .collect();
    let manual: Vec<(&ManualNode, &str)> = wiring
        .nodes
        .iter()
        .filter_map(|m| net_by_key.get(&m.network).map(|id| (m, *id)))
        .collect();

    // Ключ разводки → (id узла, подсеть).
    let mut by_key: HashMap<String, (String, &str)> = HashMap::new();
    for h in &devices {
        by_key.insert(
            host_key(h),
            (host_id(&h.ip.to_string()), h.network_id.as_str()),
        );
    }
    for (m, net) in &manual {
        by_key.insert(m.id.clone(), (m.id.clone(), *net));
    }
    // Единственный гипервизор подсети забирает её ВМ.
    let mut hypervisors: HashMap<&str, Vec<&Host>> = HashMap::new();
    for h in devices.iter().filter(|h| h.kind == DeviceKind::Hypervisor) {
        hypervisors
            .entry(h.network_id.as_str())
            .or_default()
            .push(h);
    }

    // Устройства на карте (не шлюзы): id узла → подсеть.
    let placed_ids: HashMap<String, &str> = devices
        .iter()
        .map(|h| (host_id(&h.ip.to_string()), h.network_id.as_str()))
        .collect();
    let mut placed: Vec<TopoNode> = Vec::new();
    let mut home: Vec<String> = Vec::new();
    for h in &devices {
        let ip = h.ip.to_string();
        let id = host_id(&ip);
        let virt = h.virtual_platform();
        let role = if h.kind.is_network_gear() {
            Role::Infra
        } else {
            Role::Device
        };
        let mut n = node(id.clone(), role, h.kind);
        n.extra_ips = extras.get(&ip).cloned().unwrap_or_default();
        n.ip = Some(ip);
        n.virt = virt;
        // Порядок: указано вручную → камера под регистратором → видно по SNMP → ВМ под
        // единственным гипервизором.
        let by_snmp = h.uplink.as_ref().and_then(|u| {
            let pid = host_id(&u.parent.to_string());
            let same_net = placed_ids.get(pid.as_str()) == Some(&h.network_id.as_str());
            (same_net && pid != id).then_some(pid)
        });
        // Камера, которую пишет найденный регистратор, — под ним, даже если
        // SNMP знает порт коммутатора (порт виден в таблице и карточке).
        let by_rec = (|| {
            let pid = host_id(&h.camera.as_ref()?.via?.to_string());
            let same_net = placed_ids.get(pid.as_str()) == Some(&h.network_id.as_str());
            (same_net && pid != id).then_some(pid)
        })();
        // Станция под ядром, абонент под станцией — в той же подсети. Тоже
        // важнее SNMP: абонент ходит по радио, MAC на порту — от ядра.
        let by_lte = lte.parent(h.kind).and_then(|p| {
            let pid = host_id(&p.to_string());
            let same_net = placed_ids.get(pid.as_str()) == Some(&h.network_id.as_str());
            (same_net && pid != id).then_some(pid)
        });
        let auto = by_rec.or(by_lte).or(by_snmp);
        let (parent, link) = match (wiring.parents.get(&host_key(h)), auto) {
            (Some(p), _) => manual_parent(p, &h.network_id, &id, &by_key),
            (None, Some(pid)) => (
                pid,
                if virt.is_some() {
                    Link::Virtual
                } else {
                    Link::Auto
                },
            ),
            (None, None) => match (virt, hypervisors.get(h.network_id.as_str())) {
                (Some(_), Some(hv)) if hv.len() == 1 && hv[0].ip != h.ip => {
                    (host_id(&hv[0].ip.to_string()), Link::Virtual)
                }
                (Some(_), _) => (net_id(&h.network_id), Link::Virtual),
                _ => (net_id(&h.network_id), Link::Auto),
            },
        };
        n.parent = Some(parent);
        n.link = link;
        placed.push(n);
        home.push(net_id(&h.network_id));
    }
    for (m, net) in &manual {
        let mut n = node(m.id.clone(), Role::Infra, m.kind);
        n.name = Some(m.name.clone());
        let (parent, _) = match wiring.parents.get(&m.id) {
            Some(p) => manual_parent(p, net, &m.id, &by_key),
            None => (net_id(net), Link::Auto),
        };
        n.parent = Some(parent);
        n.link = Link::Manual;
        placed.push(n);
        home.push(net_id(net));
    }
    break_cycles(&mut placed, &home);
    out.extend(placed);
    out
}

fn node(id: String, role: Role, kind: DeviceKind) -> TopoNode {
    TopoNode {
        id,
        parent: None,
        role,
        kind,
        ip: None,
        link: Link::Auto,
        virt: None,
        name: None,
        extra_ips: vec![],
        sub: None,
    }
}

/// Больше адресов на один MAC — это уже не второй IP, а прокси-ARP роутера:
/// за ним разные устройства, сливать их нельзя.
pub const MAX_SHARED: usize = 3;

/// Адреса с общим MAC в одной подсети: второстепенный адрес → главный.
/// Главный — шлюз, этот компьютер, устройство с именем, иначе меньший адрес.
pub fn shared_mac(hosts: &[Host]) -> HashMap<std::net::Ipv4Addr, std::net::Ipv4Addr> {
    let mut groups: HashMap<(&str, crate::mac::Mac), Vec<&Host>> = HashMap::new();
    for h in hosts {
        if let Some(m) = h.mac {
            groups
                .entry((h.network_id.as_str(), m))
                .or_default()
                .push(h);
        }
    }
    let mut out = HashMap::new();
    for (_, mut g) in groups {
        if g.len() < 2 || g.len() > MAX_SHARED {
            continue;
        }
        g.sort_by_key(|h| (!h.is_gateway, !h.is_self, h.display_name().is_none(), h.ip));
        for h in &g[1..] {
            out.insert(h.ip, g[0].ip);
        }
    }
    out
}

/// Родитель из разводки, если он есть на карте и в той же подсети; иначе подсеть.
fn manual_parent(
    key: &str,
    net: &str,
    own_id: &str,
    by_key: &HashMap<String, (String, &str)>,
) -> (String, Link) {
    match by_key.get(key) {
        Some((id, pnet)) if *pnet == net && id != own_id => (id.clone(), Link::Manual),
        _ if key == DIRECT => (net_id(net), Link::Manual),
        _ => (net_id(net), Link::Auto),
    }
}

/// Разводка может закольцеваться (A под B, B под A): узел, на котором кольцо
/// замкнулось, уходит в свою подсеть `home[i]`.
fn break_cycles(nodes: &mut [TopoNode], home: &[String]) {
    let index: HashMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.clone(), i))
        .collect();
    for start in 0..nodes.len() {
        let mut seen = HashSet::new();
        let mut cur = start;
        loop {
            if !seen.insert(cur) {
                nodes[cur].parent = Some(home[cur].clone());
                nodes[cur].link = Link::Auto;
                break;
            }
            match nodes[cur].parent.as_ref().and_then(|p| index.get(p)) {
                Some(next) => cur = *next,
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mac::Mac;
    use std::net::Ipv4Addr;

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

    fn vm(last: u8) -> Host {
        let mut h = host(last, DeviceKind::Server);
        h.mac = Some(Mac([0xBC, 0x24, 0x11, 0, 0, last]));
        h
    }

    fn parent_of<'a>(t: &'a [TopoNode], id: &str) -> Option<&'a str> {
        t.iter().find(|n| n.id == id)?.parent.as_deref()
    }

    #[test]
    fn gateway_sits_between_internet_and_network() {
        let hosts = vec![
            Host::new(Ipv4Addr::new(10, 0, 0, 1), "eth0"),
            Host::new(Ipv4Addr::new(10, 0, 0, 9), "eth0"),
        ];
        let t = build(&[net()], &hosts, &Wiring::default());
        let ids: Vec<_> = t
            .iter()
            .map(|n| (n.id.as_str(), n.parent.as_deref()))
            .collect();
        assert_eq!(
            ids,
            vec![
                ("internet", None),
                ("host:10.0.0.1", Some("internet")),
                ("net:eth0", Some("host:10.0.0.1")),
                ("host:10.0.0.9", Some("net:eth0")),
            ]
        );
    }

    #[test]
    fn vms_go_under_the_only_hypervisor() {
        let t = build(
            &[net()],
            &[host(2, DeviceKind::Hypervisor), vm(3)],
            &Wiring::default(),
        );
        assert_eq!(parent_of(&t, "host:10.0.0.3"), Some("host:10.0.0.2"));
        let n = t.iter().find(|n| n.id == "host:10.0.0.3").unwrap();
        assert_eq!((n.link, n.virt), (Link::Virtual, Some("Proxmox")));

        // Два гипервизора — не угадываем: ВМ в подсети, но линия всё равно «виртуальная».
        let hosts = [
            host(2, DeviceKind::Hypervisor),
            host(4, DeviceKind::Hypervisor),
            vm(3),
        ];
        let t = build(&[net()], &hosts, &Wiring::default());
        assert_eq!(parent_of(&t, "host:10.0.0.3"), Some("net:eth0"));

        // «Напрямую» отменяет автоматическую привязку.
        let mut w = Wiring::default();
        w.parents.insert(host_key(&vm(3)), DIRECT.into());
        let t = build(&[net()], &[host(2, DeviceKind::Hypervisor), vm(3)], &w);
        assert_eq!(parent_of(&t, "host:10.0.0.3"), Some("net:eth0"));
    }

    #[test]
    fn camera_goes_under_its_recorder() {
        let mut cam = host(5, DeviceKind::Camera);
        cam.camera = Some(crate::camera::CamInfo {
            via: Some(Ipv4Addr::new(10, 0, 0, 9)),
            ..Default::default()
        });
        let t = build(
            &[net()],
            &[host(9, DeviceKind::Recorder), cam.clone()],
            &Wiring::default(),
        );
        assert_eq!(parent_of(&t, "host:10.0.0.5"), Some("host:10.0.0.9"));
        // Порт коммутатора по SNMP не перебивает регистратор.
        let mut wired = cam.clone();
        wired.uplink = Some(crate::snmp::Uplink {
            parent: Ipv4Addr::new(10, 0, 0, 2),
            port: None,
            vlan: None,
            vlan_name: None,
            alias: None,
            speed_mbps: None,
            poe: None,
        });
        let hosts = [
            host(2, DeviceKind::Switch),
            host(9, DeviceKind::Recorder),
            wired,
        ];
        let t = build(&[net()], &hosts, &Wiring::default());
        assert_eq!(parent_of(&t, "host:10.0.0.5"), Some("host:10.0.0.9"));
        // Регистратор не найден — камера в подсети.
        let t = build(&[net()], &[cam], &Wiring::default());
        assert_eq!(parent_of(&t, "host:10.0.0.5"), Some("net:eth0"));
    }

    #[test]
    fn manual_wiring_and_manual_switch() {
        let ap = host(2, DeviceKind::AccessPoint);
        let pc = host(3, DeviceKind::Pc);
        let mut w = Wiring::default();
        let sw = w.add_node(&net().wiring_key(), DeviceKind::Switch);
        w.parents.insert(host_key(&pc), host_key(&ap));
        w.parents.insert(host_key(&ap), sw.clone());
        let t = build(&[net()], &[ap.clone(), pc], &w);
        assert_eq!(parent_of(&t, "host:10.0.0.3"), Some("host:10.0.0.2"));
        assert_eq!(parent_of(&t, "host:10.0.0.2"), Some(sw.as_str()));
        assert_eq!(parent_of(&t, &sw), Some("net:eth0"));
        let s = t.iter().find(|n| n.id == sw).unwrap();
        assert_eq!(
            (s.role, s.name.as_deref()),
            (Role::Infra, Some("Коммутатор 1"))
        );

        w.remove_node(&sw);
        assert!(w.parents.values().all(|v| v != &sw));
        let t = build(&[net()], &[ap], &w);
        assert_eq!(parent_of(&t, "host:10.0.0.2"), Some("net:eth0"));
    }

    #[test]
    fn shared_mac_merges_into_one_node() {
        let mut node = vm(130);
        node.hostname = Some("k3s-1".into());
        let mut vip = vm(200);
        vip.mac = node.mac;
        let t = build(&[net()], &[node, vip], &Wiring::default());
        assert!(t.iter().all(|n| n.id != "host:10.0.0.200"));
        let main = t.iter().find(|n| n.id == "host:10.0.0.130").unwrap();
        assert_eq!(main.extra_ips, vec!["10.0.0.200".to_string()]);

        // Пять адресов на один MAC — прокси-ARP, не сливаем.
        let mut many: Vec<Host> = (10..15).map(|i| host(i, DeviceKind::Pc)).collect();
        for h in &mut many {
            h.mac = Some(Mac([0, 1, 2, 3, 4, 5]));
        }
        assert!(shared_mac(&many).is_empty());
    }

    #[test]
    fn snmp_uplink_beats_guess_but_not_manual() {
        let sw = host(2, DeviceKind::Switch);
        let mut pc = host(9, DeviceKind::Pc);
        pc.uplink = Some(crate::snmp::Uplink::to(sw.ip, Some("ge3".into())));
        let t = build(&[net()], &[sw.clone(), pc.clone()], &Wiring::default());
        assert_eq!(parent_of(&t, "host:10.0.0.9"), Some("host:10.0.0.2"));
        let mut w = Wiring::default();
        w.parents.insert(host_key(&pc), DIRECT.into());
        let t = build(&[net()], &[sw, pc], &w);
        assert_eq!(parent_of(&t, "host:10.0.0.9"), Some("net:eth0"));
    }

    #[test]
    fn cycles_are_broken() {
        let a = host(2, DeviceKind::Switch);
        let b = host(3, DeviceKind::Switch);
        let mut w = Wiring::default();
        w.parents.insert(host_key(&a), host_key(&b));
        w.parents.insert(host_key(&b), host_key(&a));
        let t = build(&[net()], &[a, b], &w);
        for id in ["host:10.0.0.2", "host:10.0.0.3"] {
            let mut cur = id.to_string();
            for _ in 0..10 {
                match parent_of(&t, &cur) {
                    Some(p) if p.starts_with("host:") => cur = p.to_string(),
                    _ => break,
                }
            }
            assert_eq!(parent_of(&t, &cur), Some("net:eth0"));
        }
    }

    #[test]
    fn lte_branch_core_station_subscribers() {
        let pool = NetworkInfo {
            id: "range-10.45.0.0".into(),
            name: "10.45.0.0/24".into(),
            addr: Ipv4Addr::new(10, 45, 0, 0),
            prefix: 24,
            if_index: 0,
            gateway: None,
            is_default: false,
            ..net()
        };
        let mut ue = Host::new(Ipv4Addr::new(10, 45, 0, 2), pool.id.as_str());
        ue.kind = DeviceKind::LteUe;
        let hosts = vec![
            host(70, DeviceKind::LteCore),
            host(71, DeviceKind::Enb),
            host(72, DeviceKind::LteUe),
            ue,
        ];
        let t = build(&[net(), pool.clone()], &hosts, &Wiring::default());
        assert_eq!(parent_of(&t, "host:10.0.0.71"), Some("host:10.0.0.70"));
        assert_eq!(parent_of(&t, "host:10.0.0.72"), Some("host:10.0.0.71"));
        assert_eq!(parent_of(&t, "net:range-10.45.0.0"), Some("host:10.0.0.71"));
        assert_eq!(parent_of(&t, "host:10.45.0.2"), Some("net:range-10.45.0.0"));

        // Два ядра — чья станция, не понять: всё как обычно.
        let mut two = hosts.clone();
        two.push(host(73, DeviceKind::LteCore));
        let t = build(&[net(), pool], &two, &Wiring::default());
        assert_eq!(parent_of(&t, "host:10.0.0.71"), Some("net:eth0"));
    }
}
