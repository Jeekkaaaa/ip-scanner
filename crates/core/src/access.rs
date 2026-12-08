//! «Как попасть»: путь от этого компьютера до устройства, промежуточный узел и
//! готовые команды SSH, веб и RDP.
//!
//! Всё, что нашёл скан, ответило этому компьютеру, поэтому сама программа не
//! знает, когда нужен промежуточный узел (порты закрыты фаерволом, сеть видна
//! только изнутри). Узел выбирает человек; подсказываем устройства с открытым
//! SSH, первыми — у которых адреса в двух сетях.

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

use crate::model::{DeviceKind, Host, NetworkInfo};
use crate::topology::{self, Role, TopoNode, Wiring};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// Этот компьютер: адрес в той сети, через которую идём.
    Me,
    Gateway,
    Network,
    /// Коммутатор, точка доступа, гипервизор по дороге.
    Gear,
    Jump,
    Target,
}

impl StepKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Me => "me",
            Self::Gateway => "gateway",
            Self::Network => "network",
            Self::Gear => "gear",
            Self::Jump => "jump",
            Self::Target => "target",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub kind: StepKind,
    pub name: String,
    pub ip: Option<Ipv4Addr>,
    /// Порт на коммутаторе выше (по SNMP): «Gi0/24».
    pub port: Option<String>,
}

/// Путь до `target`. С `jump` — этот компьютер → узел → устройство.
pub fn path(
    nets: &[NetworkInfo],
    hosts: &HashMap<Ipv4Addr, Host>,
    wiring: &Wiring,
    target: &Host,
    jump: Option<&Host>,
) -> Vec<Step> {
    let net = nets.iter().find(|n| n.id == target.network_id);
    // Сеть за роутером: идём из сети компьютера, где есть шлюз.
    let home = match net {
        Some(n) if !n.is_routed() => Some(n),
        _ => nets.iter().find(|n| !n.is_routed() && n.gateway.is_some()),
    };
    let mut out = vec![Step {
        kind: StepKind::Me,
        name: String::new(),
        ip: home.map(|n| n.addr),
        port: None,
    }];
    if let Some(j) = jump {
        out.push(host_step(StepKind::Jump, j));
        out.push(host_step(StepKind::Target, target));
        return out;
    }
    if net.is_some_and(|n| n.is_routed())
        && let Some(gw) = home.and_then(|n| n.gateway)
    {
        out.push(match hosts.get(&gw) {
            Some(h) => host_step(StepKind::Gateway, h),
            None => Step {
                kind: StepKind::Gateway,
                name: gw.to_string(),
                ip: Some(gw),
                port: None,
            },
        });
    }
    let list: Vec<Host> = hosts.values().cloned().collect();
    let topo = topology::build(nets, &list, wiring);
    out.extend(chain(&topo, hosts, nets, target));
    out
}

/// Ветка дерева от подсети вниз до устройства.
fn chain(
    topo: &[TopoNode],
    hosts: &HashMap<Ipv4Addr, Host>,
    nets: &[NetworkInfo],
    target: &Host,
) -> Vec<Step> {
    let by_id: HashMap<&str, &TopoNode> = topo.iter().map(|n| (n.id.as_str(), n)).collect();
    let ip = target.ip.to_string();
    let Some(mut cur) = topo.iter().find(|n| n.ip.as_deref() == Some(ip.as_str())) else {
        return vec![host_step(StepKind::Target, target)];
    };
    let mut up = Vec::new();
    let mut seen = HashSet::new();
    loop {
        if !seen.insert(cur.id.as_str()) {
            break;
        }
        up.push(cur);
        if cur.role == Role::Network {
            break;
        }
        match cur.parent.as_deref().and_then(|p| by_id.get(p)) {
            Some(p) => cur = p,
            None => break,
        }
    }
    up.reverse();
    up.into_iter()
        .map(|n| {
            let host =
                n.ip.as_deref()
                    .and_then(|a| a.parse::<Ipv4Addr>().ok())
                    .and_then(|a| hosts.get(&a));
            match (n.role, host) {
                (Role::Network, _) => Step {
                    kind: StepKind::Network,
                    name: nets
                        .iter()
                        .find(|x| topology::net_id(&x.id) == n.id)
                        .map(|x| x.cidr())
                        .unwrap_or_default(),
                    ip: None,
                    port: None,
                },
                (_, Some(h)) if h.ip == target.ip => host_step(StepKind::Target, h),
                (_, Some(h)) => host_step(StepKind::Gear, h),
                // Коммутатор без IP, добавленный вручную.
                _ => Step {
                    kind: StepKind::Gear,
                    name: n.name.clone().unwrap_or_default(),
                    ip: None,
                    port: None,
                },
            }
        })
        .collect()
}

fn host_step(kind: StepKind, h: &Host) -> Step {
    Step {
        kind,
        name: h.display_name().unwrap_or_default().to_string(),
        ip: Some(h.ip),
        port: h.uplink.as_ref().and_then(|u| u.port.clone()),
    }
}

/// Кем можно пройти до `target`: открыт SSH, в сети, не он сам и не этот компьютер.
/// Первыми — с адресами в двух сетях (тот же MAC в другой сети), потом
/// гипервизоры и серверы, остальные по адресу.
pub fn candidates(hosts: &HashMap<Ipv4Addr, Host>, target: &Host) -> Vec<Ipv4Addr> {
    let mut nets_of: HashMap<crate::mac::Mac, HashSet<&str>> = HashMap::new();
    for h in hosts.values() {
        if let Some(m) = h.mac {
            nets_of.entry(m).or_default().insert(h.network_id.as_str());
        }
    }
    let mut list: Vec<&Host> = hosts
        .values()
        .filter(|h| h.ip != target.ip && !h.is_self && !h.offline && h.has_port(22))
        .collect();
    list.sort_by_key(|h| {
        let dual = h
            .mac
            .is_some_and(|m| nets_of.get(&m).is_some_and(|s| s.len() > 1));
        let server = matches!(
            h.kind,
            DeviceKind::Hypervisor | DeviceKind::Server | DeviceKind::Router
        );
        (!dual, !server, h.ip)
    });
    list.into_iter().map(|h| h.ip).take(30).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdKind {
    Ssh,
    Web,
    Rdp,
}

impl CmdKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Web => "web",
            Self::Rdp => "rdp",
        }
    }
}

/// Команда для копирования; `then` — что сделать, когда туннель поднят.
#[derive(Clone, Debug, PartialEq)]
pub struct Cmd {
    pub kind: CmdKind,
    pub text: String,
    pub then: Option<String>,
}

/// Порт на этом компьютере для туннеля к `port` устройства.
pub fn local_port(port: u16) -> u16 {
    match port {
        3389 => 13389,
        80 | 8080 => 8080,
        _ => 8443,
    }
}

/// Порт и схема веб-интерфейса: из того же порядка, что `Host::web_url`.
pub fn web_port(h: &Host) -> Option<(u16, &'static str)> {
    [
        (443, "https"),
        (8006, "https"),
        (5001, "https"),
        (8443, "https"),
        (80, "http"),
        (8080, "http"),
    ]
    .into_iter()
    .find(|(p, _)| h.has_port(*p))
}

/// Адрес веб-интерфейса через туннель на этом компьютере.
pub fn tunnel_url(h: &Host) -> Option<String> {
    let (port, scheme) = web_port(h)?;
    Some(format!("{scheme}://localhost:{}/", local_port(port)))
}

/// Команды для копирования. `user` уже проверен (`scanner_actions::valid_user`).
pub fn commands(target: &Host, user: &str, jump: Option<&Host>) -> Vec<Cmd> {
    let ip = target.ip;
    let rdp = |addr: &str| {
        if cfg!(windows) {
            format!("mstsc /v:{addr}")
        } else {
            format!("xfreerdp /v:{addr}")
        }
    };
    let mut out = Vec::new();
    if target.has_port(22) {
        out.push(Cmd {
            kind: CmdKind::Ssh,
            text: match jump {
                Some(j) => format!("ssh -J {user}@{} {user}@{ip}", j.ip),
                None => format!("ssh {user}@{ip}"),
            },
            then: None,
        });
    }
    if let Some((port, _)) = web_port(target) {
        out.push(match (jump, target.web_url()) {
            (Some(j), _) => Cmd {
                kind: CmdKind::Web,
                text: format!("ssh -N -L {}:{ip}:{port} {user}@{}", local_port(port), j.ip),
                then: tunnel_url(target),
            },
            (None, url) => Cmd {
                kind: CmdKind::Web,
                text: url.unwrap_or_default(),
                then: None,
            },
        });
    }
    if target.has_port(3389) {
        out.push(match jump {
            Some(j) => Cmd {
                kind: CmdKind::Rdp,
                text: format!("ssh -N -L 13389:{ip}:3389 {user}@{}", j.ip),
                then: Some(rdp("localhost:13389")),
            },
            None => Cmd {
                kind: CmdKind::Rdp,
                text: rdp(&ip.to_string()),
                then: None,
            },
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snmp::Uplink;
    use crate::topology::host_key;

    fn net(id: &str, cidr: &str, idx: u32) -> NetworkInfo {
        let mut n = NetworkInfo::range(cidr).unwrap();
        n.id = id.into();
        n.if_index = idx;
        if idx > 0 {
            n.addr = Ipv4Addr::from(u32::from(n.network()) + 10);
            n.gateway = Some(Ipv4Addr::from(u32::from(n.network()) + 1));
        }
        n
    }

    fn host(ip: [u8; 4], net: &str, kind: DeviceKind) -> Host {
        let mut h = Host::new(Ipv4Addr::from(ip), net);
        h.kind = kind;
        h
    }

    fn uplink(parent: Ipv4Addr, port: &str) -> Uplink {
        Uplink {
            parent,
            port: Some(port.into()),
            vlan: None,
            vlan_name: None,
            alias: None,
            speed_mbps: None,
            poe: None,
        }
    }

    fn map(list: Vec<Host>) -> HashMap<Ipv4Addr, Host> {
        list.into_iter().map(|h| (h.ip, h)).collect()
    }

    #[test]
    fn path_goes_down_through_switch() {
        let nets = [net("eth0", "10.0.0.0/24", 2)];
        let mut sw = host([10, 0, 0, 2], "eth0", DeviceKind::Switch);
        sw.hostname = Some("sw-core".into());
        let mut cam = host([10, 0, 0, 7], "eth0", DeviceKind::Camera);
        cam.uplink = Some(uplink(sw.ip, "Gi0/5"));
        let mut w = Wiring::default();
        w.parents.insert(host_key(&cam), host_key(&sw));
        let hosts = map(vec![sw, cam.clone()]);
        let p = path(&nets, &hosts, &w, &cam, None);
        let kinds: Vec<StepKind> = p.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![
                StepKind::Me,
                StepKind::Network,
                StepKind::Gear,
                StepKind::Target
            ]
        );
        assert_eq!(p[0].ip, Some(Ipv4Addr::new(10, 0, 0, 10)));
        assert_eq!(p[2].name, "sw-core");
        assert_eq!(p[3].port.as_deref(), Some("Gi0/5"));
    }

    #[test]
    fn routed_range_goes_through_gateway_and_jump_shortens_path() {
        let nets = [
            net("eth0", "10.0.0.0/24", 2),
            NetworkInfo::range("10.20.0.0/24").unwrap(),
        ];
        let db = host([10, 20, 0, 12], "range:10.20.0.0/24", DeviceKind::Server);
        let mut jump = host([10, 0, 0, 5], "eth0", DeviceKind::Server);
        jump.ports = vec![22];
        let hosts = map(vec![db.clone(), jump.clone()]);
        let p = path(&nets, &hosts, &Wiring::default(), &db, None);
        assert_eq!(p[1].kind, StepKind::Gateway);
        assert_eq!(p[1].ip, Some(Ipv4Addr::new(10, 0, 0, 1)));
        let p = path(&nets, &hosts, &Wiring::default(), &db, Some(&jump));
        let kinds: Vec<StepKind> = p.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, vec![StepKind::Me, StepKind::Jump, StepKind::Target]);
    }

    #[test]
    fn dual_homed_candidates_first() {
        let target = host([10, 20, 0, 12], "lab", DeviceKind::Server);
        let mut a = host([10, 0, 0, 3], "eth0", DeviceKind::Pc);
        a.ports = vec![22];
        let mut b = host([10, 0, 0, 9], "eth0", DeviceKind::Pc);
        b.ports = vec![22];
        let mac = crate::mac::Mac([2, 0, 0, 0, 0, 9]);
        b.mac = Some(mac);
        let mut b2 = host([10, 20, 0, 9], "lab", DeviceKind::Pc);
        b2.mac = Some(mac);
        let mut no_ssh = host([10, 0, 0, 4], "eth0", DeviceKind::Server);
        no_ssh.ports = vec![80];
        let hosts = map(vec![target.clone(), a, b, b2, no_ssh]);
        assert_eq!(
            candidates(&hosts, &target),
            vec![Ipv4Addr::new(10, 0, 0, 9), Ipv4Addr::new(10, 0, 0, 3)]
        );
    }

    #[test]
    fn commands_direct_and_through_jump() {
        let mut t = host([10, 20, 0, 12], "lab", DeviceKind::Server);
        t.ports = vec![22, 443, 3389];
        let mut j = host([10, 0, 0, 5], "eth0", DeviceKind::Server);
        j.ports = vec![22];
        let direct = commands(&t, "root", None);
        assert_eq!(direct[0].text, "ssh root@10.20.0.12");
        assert_eq!(direct[1].text, "https://10.20.0.12/");
        let via = commands(&t, "admin", Some(&j));
        assert_eq!(via[0].text, "ssh -J admin@10.0.0.5 admin@10.20.0.12");
        assert_eq!(via[1].text, "ssh -N -L 8443:10.20.0.12:443 admin@10.0.0.5");
        assert_eq!(via[1].then.as_deref(), Some("https://localhost:8443/"));
        assert_eq!(
            via[2].text,
            "ssh -N -L 13389:10.20.0.12:3389 admin@10.0.0.5"
        );
    }
}
