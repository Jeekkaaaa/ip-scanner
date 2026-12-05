//! Proxmox VE: имена ВМ и контейнеров, их номера и узлы.
//!
//! Сканер видит контейнер только по IP и MAC, а в DNS роутера его имени обычно
//! нет. Proxmox знает и имя, и MAC (в конфигурации `net0`, `net1`…): по MAC и
//! сопоставляем. Здесь — только разбор ответов API; запросы — в `scanner-probes`.

use std::net::Ipv4Addr;

use serde_json::Value;

use crate::mac::Mac;
use crate::model::Host;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Контейнер LXC.
    Lxc,
    /// Виртуальная машина QEMU.
    Qemu,
    /// Сам узел Proxmox.
    Node,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Lxc => "контейнер",
            Self::Qemu => "ВМ",
            Self::Node => "узел Proxmox",
        }
    }
}

/// Что Proxmox знает об устройстве.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Info {
    pub name: String,
    pub kind: Kind,
    /// Номер ВМ или контейнера; у узла — 0.
    pub vmid: u32,
    pub node: String,
    pub running: bool,
}

/// ВМ или контейнер из `cluster/resources`, с MAC из конфигурации.
#[derive(Clone, Debug, PartialEq)]
pub struct Guest {
    pub info: Info,
    pub macs: Vec<Mac>,
}

/// Ответы API одного кластера.
#[derive(Clone, Debug, Default)]
pub struct Cluster {
    pub version: Option<String>,
    pub nodes: Vec<String>,
    pub guests: Vec<Guest>,
}

/// `GET /api2/json/cluster/resources?type=vm` → ВМ и контейнеры без MAC.
pub fn parse_resources(v: &Value) -> Vec<Guest> {
    let Some(list) = v.get("data").and_then(Value::as_array) else {
        return vec![];
    };
    list.iter()
        .filter_map(|r| {
            let kind = match r.get("type")?.as_str()? {
                "lxc" => Kind::Lxc,
                "qemu" => Kind::Qemu,
                _ => return None,
            };
            let vmid = r.get("vmid")?.as_u64()? as u32;
            Some(Guest {
                info: Info {
                    name: r
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    kind,
                    vmid,
                    node: r.get("node")?.as_str()?.to_string(),
                    running: r.get("status").and_then(Value::as_str) == Some("running"),
                },
                macs: vec![],
            })
        })
        .collect()
}

/// `GET /api2/json/nodes` → имена узлов.
pub fn parse_nodes(v: &Value) -> Vec<String> {
    v.get("data")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|n| n.get("node")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Конфигурация ВМ или контейнера → MAC всех сетевых карт.
/// LXC: `net0: name=eth0,bridge=vmbr0,hwaddr=BC:24:11:…`;
/// QEMU: `net0: virtio=BC:24:11:…,bridge=vmbr0`.
pub fn parse_macs(v: &Value) -> Vec<Mac> {
    let Some(cfg) = v.get("data").and_then(Value::as_object) else {
        return vec![];
    };
    let mut out = Vec::new();
    for (k, val) in cfg {
        let is_net = k
            .strip_prefix("net")
            .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
        let Some(s) = val.as_str().filter(|_| is_net) else {
            continue;
        };
        for part in s.split(',') {
            let Some((_, value)) = part.split_once('=') else {
                continue;
            };
            if let Ok(mac) = value.parse::<Mac>()
                && !out.contains(&mac)
            {
                out.push(mac);
            }
        }
    }
    out
}

/// Ставит устройствам имена из Proxmox: гостям — по MAC, узлу — по адресу API.
/// Возвращает, скольким устройствам нашлось имя.
pub fn apply<'a>(
    hosts: impl Iterator<Item = &'a mut Host>,
    cluster: &Cluster,
    api_ip: Option<Ipv4Addr>,
) -> usize {
    let mut n = 0;
    for h in hosts {
        let guest = h
            .mac
            .and_then(|m| cluster.guests.iter().find(|g| g.macs.contains(&m)));
        h.pve = match guest {
            Some(g) => Some(g.info.clone()),
            // Один узел — это он отвечает по адресу API.
            None if Some(h.ip) == api_ip && cluster.nodes.len() == 1 => Some(Info {
                name: cluster.nodes[0].clone(),
                kind: Kind::Node,
                vmid: 0,
                node: cluster.nodes[0].clone(),
                running: true,
            }),
            None => None,
        };
        n += usize::from(h.pve.is_some());
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resources_configs_and_apply() {
        let res = json!({"data": [
            {"type": "lxc", "vmid": 115, "name": "web", "node": "proxmox", "status": "running"},
            {"type": "qemu", "vmid": 104, "name": "pfsense", "node": "proxmox", "status": "stopped"},
            {"type": "storage", "id": "storage/proxmox/local"}
        ]});
        let mut guests = parse_resources(&res);
        assert_eq!(guests.len(), 2);
        assert_eq!(guests[0].info.kind, Kind::Lxc);
        assert!(!guests[1].info.running);

        let lxc = json!({"data": {"hostname": "web", "net0": "name=eth0,bridge=vmbr0,gw=192.168.0.1,hwaddr=BC:24:11:AA:BB:01,ip=192.168.0.60/24,type=veth"}});
        let qemu = json!({"data": {"net0": "virtio=BC:24:11:AA:BB:02,bridge=vmbr0,firewall=1", "net1": "e1000=BC:24:11:AA:BB:03,bridge=vmbr1", "netboot": "x"}});
        guests[0].macs = parse_macs(&lxc);
        guests[1].macs = parse_macs(&qemu);
        assert_eq!(guests[0].macs.len(), 1);
        assert_eq!(guests[1].macs.len(), 2);

        let cluster = Cluster {
            version: Some("9.2".into()),
            nodes: parse_nodes(&json!({"data": [{"node": "proxmox"}]})),
            guests,
        };
        let mut a = Host::new(Ipv4Addr::new(192, 168, 0, 60), "eth0");
        a.mac = "BC:24:11:AA:BB:01".parse().ok();
        a.hostname = Some("из-dns".into());
        let mut node = Host::new(Ipv4Addr::new(192, 168, 0, 20), "eth0");
        let mut other = Host::new(Ipv4Addr::new(192, 168, 0, 50), "eth0");
        let n = apply(
            [&mut a, &mut node, &mut other].into_iter(),
            &cluster,
            Some(Ipv4Addr::new(192, 168, 0, 20)),
        );
        assert_eq!(n, 2);
        assert_eq!(a.display_name(), Some("web"), "имя из Proxmox важнее DNS");
        assert_eq!(node.pve.as_ref().unwrap().kind, Kind::Node);
        assert!(other.pve.is_none());
    }
}
