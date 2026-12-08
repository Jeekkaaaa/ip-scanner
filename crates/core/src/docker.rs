//! Docker через Portainer: сети и контейнеры внутри LXC и ВМ.
//!
//! Снаружи их не видно — Docker прячет сети bridge за NAT. Portainer знает их
//! точно: окружения (хосты с Docker), их сети и контейнеры с адресами. Здесь —
//! разбор ответов API и достройка дерева карты; запросы — в `scanner-probes`.

use std::collections::HashMap;
use std::net::Ipv4Addr;

use serde_json::Value;

use crate::mac::Mac;
use crate::model::{DeviceKind, Host};
use crate::topology::{self, Link, Role, TopoNode};

/// Окружение Portainer: один хост с Docker.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Env {
    pub id: u32,
    pub name: String,
    /// Адрес хоста: из адреса агента (`tcp://10.0.0.5:9001`), у локального
    /// окружения — адрес самого Portainer.
    pub host: Option<Ipv4Addr>,
    pub networks: Vec<Net>,
    pub containers: Vec<Container>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Net {
    pub name: String,
    pub driver: String,
    pub subnet: Option<String>,
    /// Без выхода наружу.
    pub internal: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub running: bool,
    /// Стек compose, если есть.
    pub stack: Option<String>,
    /// Сети контейнера: имя, адрес, MAC.
    pub nets: Vec<(String, Option<Ipv4Addr>, Option<Mac>)>,
    /// Опубликованные порты: «9443→9443».
    pub ports: Vec<String>,
}

/// Окружение из `GET /api/endpoints`: номер, имя, адрес Docker.
#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
    pub id: u32,
    pub name: String,
    pub url: String,
    pub up: bool,
}

pub fn parse_endpoints(v: &Value) -> Vec<Endpoint> {
    v.as_array()
        .map(|l| {
            l.iter()
                .filter_map(|e| {
                    Some(Endpoint {
                        id: e.get("Id")?.as_u64()? as u32,
                        name: e.get("Name")?.as_str()?.to_string(),
                        url: e
                            .get("URL")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        // 1 — доступно, 2 — нет.
                        up: e.get("Status").and_then(Value::as_u64) == Some(1),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Адрес хоста окружения: IP из `tcp://IP:порт`; у локального (сокет) — `portainer`.
pub fn endpoint_host(url: &str, portainer: Option<Ipv4Addr>) -> Option<Ipv4Addr> {
    if url.starts_with("unix://") || url.starts_with("npipe://") || url.is_empty() {
        return portainer;
    }
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split(':').next()?.parse().ok()
}

/// `GET /api/endpoints/{id}/docker/networks`.
pub fn parse_networks(v: &Value) -> Vec<Net> {
    v.as_array()
        .map(|l| {
            l.iter()
                .filter_map(|n| {
                    Some(Net {
                        name: n.get("Name")?.as_str()?.to_string(),
                        driver: n
                            .get("Driver")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        subnet: n
                            .pointer("/IPAM/Config/0/Subnet")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        internal: n.get("Internal").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `GET /api/endpoints/{id}/docker/containers/json?all=1`.
pub fn parse_containers(v: &Value) -> Vec<Container> {
    let Some(list) = v.as_array() else {
        return vec![];
    };
    list.iter()
        .filter_map(|c| {
            let id = c.get("Id")?.as_str()?.chars().take(12).collect();
            let name = c
                .pointer("/Names/0")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim_start_matches('/')
                .to_string();
            let mut nets: Vec<(String, Option<Ipv4Addr>, Option<Mac>)> = c
                .pointer("/NetworkSettings/Networks")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .map(|(k, n)| {
                            let ip = n
                                .get("IPAddress")
                                .and_then(Value::as_str)
                                .and_then(|s| s.parse().ok());
                            let mac = n
                                .get("MacAddress")
                                .and_then(Value::as_str)
                                .and_then(|s| s.parse().ok());
                            (k.clone(), ip, mac)
                        })
                        .collect()
                })
                .unwrap_or_default();
            nets.sort_by(|a, b| a.0.cmp(&b.0));
            let mut ports: Vec<String> = c
                .get("Ports")
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|p| {
                            let public = p.get("PublicPort")?.as_u64()?;
                            let private = p.get("PrivatePort")?.as_u64()?;
                            Some(format!("{public}→{private}"))
                        })
                        .collect()
                })
                .unwrap_or_default();
            ports.sort();
            ports.dedup();
            Some(Container {
                id,
                name,
                image: c
                    .get("Image")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                running: c.get("State").and_then(Value::as_str) == Some("running"),
                stack: c
                    .pointer("/Labels/com.docker.compose.project")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                nets,
                ports,
            })
        })
        .collect()
}

/// Сеть Docker, которую показываем: со своей подсетью и хотя бы одним контейнером.
fn shown(net: &Net, used: &HashMap<&str, usize>) -> bool {
    !matches!(net.driver.as_str(), "host" | "null")
        && used.get(net.name.as_str()).is_some_and(|n| *n > 0)
}

/// Дерево карты: под хостом окружения — его сети Docker, под сетью — контейнеры.
/// Контейнер в нескольких сетях стоит под первой по имени. Контейнер со своим
/// адресом в сети (macvlan), найденный сканом, переезжает под свою сеть Docker.
pub fn extend(topo: &mut Vec<TopoNode>, envs: &[Env], hosts: &[Host]) {
    let by_mac: HashMap<Mac, Ipv4Addr> =
        hosts.iter().filter_map(|h| Some((h.mac?, h.ip))).collect();
    for env in envs {
        let Some(host) = env.host else { continue };
        let host_id = topology::host_id(&host.to_string());
        if !topo.iter().any(|n| n.id == host_id) {
            continue;
        }
        // Первая сеть контейнера — где он стоит на карте.
        let mut used: HashMap<&str, usize> = HashMap::new();
        for c in &env.containers {
            if let Some((n, _, _)) = c.nets.first() {
                *used.entry(n.as_str()).or_default() += 1;
            }
        }
        for net in env.networks.iter().filter(|n| shown(n, &used)) {
            let net_id = format!("docker:{}:{}", env.id, net.name);
            let mut sub = net.subnet.clone().unwrap_or_else(|| net.driver.clone());
            if net.internal {
                sub.push_str(" · internal");
            }
            topo.push(TopoNode {
                id: net_id.clone(),
                parent: Some(host_id.clone()),
                role: Role::Infra,
                kind: DeviceKind::Unknown,
                ip: None,
                link: Link::Virtual,
                virt: None,
                name: Some(net.name.clone()),
                extra_ips: vec![],
                sub: Some(sub),
            });
            for c in env
                .containers
                .iter()
                .filter(|c| c.nets.first().is_some_and(|n| n.0 == net.name))
            {
                let (_, ip, mac) = &c.nets[0];
                // Найден сканом (macvlan): переносим найденный узел под сеть Docker.
                let scanned = mac
                    .and_then(|m| by_mac.get(&m))
                    .map(|ip| topology::host_id(&ip.to_string()))
                    .filter(|id| topo.iter().any(|n| &n.id == id));
                if let Some(id) = scanned {
                    if let Some(n) = topo.iter_mut().find(|n| n.id == id) {
                        n.parent = Some(net_id.clone());
                        n.link = Link::Virtual;
                    }
                    continue;
                }
                let mut sub = ip.map(|i| i.to_string()).unwrap_or_default();
                if !c.running {
                    sub.push_str(" · stopped");
                }
                topo.push(TopoNode {
                    id: format!("ctr:{}:{}", env.id, c.id),
                    parent: Some(net_id.clone()),
                    role: Role::Device,
                    kind: DeviceKind::Server,
                    ip: None,
                    link: Link::Virtual,
                    virt: Some("Docker"),
                    name: Some(c.name.clone()),
                    extra_ips: vec![],
                    sub: Some(sub),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topology::Wiring;
    use serde_json::json;

    #[test]
    fn parses_portainer_and_extends_map() {
        let eps = parse_endpoints(&json!([
            {"Id": 1, "Name": "local", "URL": "unix:///var/run/docker.sock", "Status": 1},
            {"Id": 3, "Name": "docker-01", "URL": "tcp://10.0.0.26:9001", "Status": 1}
        ]));
        assert_eq!(eps.len(), 2);
        let portainer = Some(Ipv4Addr::new(10, 0, 0, 5));
        assert_eq!(endpoint_host(&eps[0].url, portainer), portainer);
        assert_eq!(
            endpoint_host(&eps[1].url, portainer),
            Some(Ipv4Addr::new(10, 0, 0, 26))
        );

        let nets = parse_networks(&json!([
            {"Name": "bridge", "Driver": "bridge", "IPAM": {"Config": [{"Subnet": "172.17.0.0/16"}]}},
            {"Name": "host", "Driver": "host", "IPAM": {"Config": []}},
            {"Name": "app_internal", "Driver": "bridge", "Internal": true, "IPAM": {"Config": [{"Subnet": "172.19.0.0/16"}]}}
        ]));
        assert_eq!(nets.len(), 3);
        assert!(nets[2].internal);
        let ctrs = parse_containers(&json!([
            {"Id": "abcdef1234567890", "Names": ["/web"], "Image": "nginx:1.27", "State": "running",
             "Labels": {"com.docker.compose.project": "app"},
             "Ports": [{"PrivatePort": 80, "PublicPort": 8080, "Type": "tcp"}, {"PrivatePort": 80, "PublicPort": 8080, "Type": "tcp"}],
             "NetworkSettings": {"Networks": {"bridge": {"IPAddress": "172.17.0.2", "MacAddress": "02:42:ac:11:00:02"}}}},
            {"Id": "0000aaaa1111bbbb", "Names": ["/db"], "Image": "postgres:16", "State": "exited",
             "NetworkSettings": {"Networks": {"app_internal": {"IPAddress": "", "MacAddress": ""}}}}
        ]));
        assert_eq!(ctrs[0].ports, vec!["8080→80"]);
        assert_eq!(ctrs[0].stack.as_deref(), Some("app"));
        assert!(!ctrs[1].running);

        let net = crate::model::NetworkInfo {
            id: "eth0".into(),
            name: "eth0".into(),
            addr: Ipv4Addr::new(10, 0, 0, 50),
            prefix: 24,
            mac: None,
            gateway: Some(Ipv4Addr::new(10, 0, 0, 1)),
            gateway_mac: None,
            dns: vec![],
            is_default: true,
            if_index: 1,
        };
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, 26), "eth0");
        h.mac = "BC:24:11:00:00:26".parse().ok();
        let hosts = vec![h];
        let mut topo = topology::build(&[net], &hosts, &Wiring::default());
        let env = Env {
            id: 3,
            name: "docker-01".into(),
            host: Some(Ipv4Addr::new(10, 0, 0, 26)),
            networks: nets,
            containers: ctrs,
        };
        extend(&mut topo, &[env], &hosts);
        let ids: Vec<&str> = topo.iter().map(|n| n.id.as_str()).collect();
        assert!(ids.contains(&"docker:3:bridge"));
        assert!(ids.contains(&"docker:3:app_internal"));
        assert!(
            !ids.iter().any(|i| i.starts_with("docker:3:host")),
            "сеть host не показываем"
        );
        let web = topo.iter().find(|n| n.id == "ctr:3:abcdef123456").unwrap();
        assert_eq!(web.parent.as_deref(), Some("docker:3:bridge"));
        let db = topo.iter().find(|n| n.id == "ctr:3:0000aaaa1111").unwrap();
        assert!(db.sub.as_deref().unwrap().contains("stopped"));
    }
}
