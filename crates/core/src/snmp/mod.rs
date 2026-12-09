//! Управляемые коммутаторы по SNMP: кто за каким портом.
//!
//! У коммутатора есть таблица «MAC → порт» (BRIDGE-MIB / Q-BRIDGE-MIB) и соседи
//! по LLDP. Устройство видно в таблицах всех коммутаторов на пути к нему, но
//! только у ближайшего — на порту, который не ведёт к шлюзу. Его и берём.
//!
//! Сам обход таблиц (UDP 161) — в `scanner-probes`; здесь — какие таблицы читать
//! и как их понимать. Всё только на чтение.

mod infer;
mod read;
pub mod routes;
pub use infer::*;
pub use read::*;

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

use crate::mac::Mac;
use crate::model::{DeviceKind, Host};
use crate::probe::Probes;

#[derive(Clone, Debug, PartialEq)]
pub enum SnmpValue {
    Int(i64),
    Bytes(Vec<u8>),
    Oid(Vec<u32>),
    Ip(Ipv4Addr),
    /// Таблица кончилась (endOfMibView и родня).
    End,
    Other,
}

/// К какому коммутатору и порту подключено устройство (по SNMP).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Uplink {
    pub parent: Ipv4Addr,
    /// Имя порта (ifName), если известно; у ВМ и клиентов точки — нет.
    pub port: Option<String>,
    /// VLAN, в котором коммутатор видит MAC устройства.
    #[serde(default)]
    pub vlan: Option<u16>,
    #[serde(default)]
    pub vlan_name: Option<String>,
    /// Описание порта из настроек коммутатора (ifAlias): «каб. 214».
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub speed_mbps: Option<u32>,
    /// Порт отдаёт питание PoE.
    #[serde(default)]
    pub poe: Option<bool>,
}

impl Uplink {
    /// «20 · Бухгалтерия» или «20».
    pub fn vlan_text(&self) -> Option<String> {
        let v = self.vlan?;
        Some(match &self.vlan_name {
            Some(n) if n != &v.to_string() => format!("{v} · {n}"),
            _ => v.to_string(),
        })
    }

    pub fn to(parent: Ipv4Addr, port: Option<String>) -> Self {
        Self {
            parent,
            port,
            vlan: None,
            vlan_name: None,
            alias: None,
            speed_mbps: None,
            poe: None,
        }
    }
}

/// «1 Гбит/с», «100 Мбит/с»; `en` — по-английски.
pub fn speed_text(mbps: u32, en: bool) -> String {
    match (mbps >= 1000, en) {
        (true, false) => format!("{} Гбит/с", trim(mbps as f32 / 1000.0)),
        (true, true) => format!("{} Gbit/s", trim(mbps as f32 / 1000.0)),
        (false, false) => format!("{mbps} Мбит/с"),
        (false, true) => format!("{mbps} Mbit/s"),
    }
}

fn trim(x: f32) -> String {
    let s = format!("{x:.1}");
    s.strip_suffix(".0").unwrap_or(&s).replace('.', ",")
}

/// Порт коммутатора, как на передней панели.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PortInfo {
    /// Номер порта моста.
    pub num: u32,
    pub name: String,
    pub alias: Option<String>,
    /// Включён ли (ifOperStatus); `None` — коммутатор не сказал.
    pub up: Option<bool>,
    pub speed_mbps: Option<u32>,
    /// VLAN порта по умолчанию (PVID).
    pub pvid: Option<u16>,
    pub vlan_name: Option<String>,
    /// Несёт несколько VLAN с тегами.
    pub trunk: bool,
    pub poe: Option<bool>,
    /// Сколько MAC видно на порту: много на порту не к шлюзу — за ним
    /// неуправляемый коммутатор или точка.
    pub macs: usize,
    /// Найденные сканом устройства на этом порту.
    pub devices: Vec<Ipv4Addr>,
    /// Порт в сторону шлюза.
    pub uplink: bool,
}

/// Что удалось прочитать у одного коммутатора.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchData {
    pub ip: Ipv4Addr,
    pub mac: Option<Mac>,
    pub name: Option<String>,
    pub ports: HashMap<u32, PortInfo>,
    /// MAC и номер порта моста (свои записи коммутатора, порт 0, отброшены).
    pub fdb: Vec<(Mac, u32)>,
    /// VLAN, в котором виден MAC (из ключа Q-BRIDGE).
    pub vlan_of: HashMap<Mac, u16>,
    pub vlan_names: HashMap<u16, String>,
}

/// Итог опроса: сколько ответило, кто куда подключён, панели коммутаторов.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub answered: usize,
    /// Кто ответил по SNMP: им имеет смысл SNMP-шаблон в Zabbix.
    pub responders: HashSet<Ipv4Addr>,
    pub uplinks: HashMap<Ipv4Addr, Uplink>,
    pub panels: HashMap<Ipv4Addr, Vec<PortInfo>>,
    /// Подсети, которые знают ответившие роутеры (все, без отбора).
    pub subnets: Vec<routes::RouterNet>,
    /// LTE у ответивших роутеров с модемом (Teltonika, MikroTik).
    pub lte: HashMap<Ipv4Addr, crate::lte::Info>,
}

impl Report {
    /// Порт, панель и отметка «ответил по SNMP» для одного устройства.
    pub fn apply(&self, h: &mut Host) {
        h.uplink = self.uplinks.get(&h.ip).cloned();
        h.panel = self.panels.get(&h.ip).cloned().unwrap_or_default();
        h.snmp = self.responders.contains(&h.ip);
        if let Some(l) = self.lte.get(&h.ip) {
            h.lte = Some(l.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac(n: u8) -> Mac {
        Mac([0, 0x11, 0x22, 0, 0, n])
    }

    fn host(last: u8, kind: DeviceKind) -> Host {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, last), "eth0");
        h.mac = Some(mac(last));
        h.kind = kind;
        h
    }

    fn sw(last: u8, fdb: &[(u8, u32)]) -> SwitchData {
        SwitchData {
            ip: Ipv4Addr::new(10, 0, 0, last),
            mac: Some(mac(last)),
            name: None,
            ports: (1..=8)
                .map(|p| {
                    (
                        p,
                        PortInfo {
                            num: p,
                            name: format!("ge{p}"),
                            pvid: Some(1),
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            fdb: fdb.iter().map(|(m, p)| (mac(*m), *p)).collect(),
            vlan_of: HashMap::new(),
            vlan_names: HashMap::new(),
        }
    }

    #[test]
    fn chain_of_switches() {
        // Шлюз .1 — S1 (.2) — S2 (.3). ПК .10 на S1 порт 3, ПК .20 на S2 порт 5.
        let mut gw = host(1, DeviceKind::Router);
        gw.is_gateway = true;
        let hosts = vec![
            gw,
            host(2, DeviceKind::Switch),
            host(3, DeviceKind::Switch),
            host(10, DeviceKind::Pc),
            host(20, DeviceKind::Pc),
        ];
        let s1 = sw(2, &[(1, 1), (3, 2), (10, 3), (20, 2)]);
        let s2 = sw(3, &[(1, 1), (2, 1), (10, 1), (20, 5)]);
        let r = infer(&[s1, s2], &hosts).uplinks;
        let ip = |n| Ipv4Addr::new(10, 0, 0, n);
        let at = |n: u8| (r[&ip(n)].parent, r[&ip(n)].port.clone());
        assert_eq!(at(10), (ip(2), Some("ge3".into())));
        assert_eq!(at(20), (ip(3), Some("ge5".into())));
        assert_eq!(
            r[&ip(10)].vlan,
            Some(1),
            "без Q-BRIDGE — VLAN порта по умолчанию"
        );
        assert_eq!(r[&ip(3)].parent, ip(2));
        assert!(
            !r.contains_key(&ip(2)),
            "S1 висит на шлюзе, его порт к шлюзу"
        );
    }

    #[test]
    fn vms_behind_hypervisor_port() {
        let mut gw = host(1, DeviceKind::Router);
        gw.is_gateway = true;
        let mut vm = host(31, DeviceKind::Server);
        vm.mac = Some(Mac([0xBC, 0x24, 0x11, 0, 0, 31]));
        let hosts = vec![
            gw,
            host(2, DeviceKind::Switch),
            host(30, DeviceKind::Hypervisor),
            vm,
        ];
        let mut s = sw(2, &[(1, 1), (30, 4)]);
        s.fdb.push((Mac([0xBC, 0x24, 0x11, 0, 0, 31]), 4));
        let r = infer(&[s], &hosts).uplinks;
        let ip = |n| Ipv4Addr::new(10, 0, 0, n);
        assert_eq!(r[&ip(30)].port.as_deref(), Some("ge4"));
        assert_eq!((r[&ip(31)].parent, r[&ip(31)].port.clone()), (ip(30), None));
        let panel = &infer(&[sw(2, &[(1, 1), (30, 4)])], &hosts).panels[&ip(2)];
        assert_eq!(panel.len(), 8);
        assert!(panel[0].uplink, "порт 1 — к шлюзу");
        assert_eq!(panel[3].devices, vec![ip(30)]);
    }

    #[test]
    fn vlan_from_fdb_key_and_bitmap() {
        assert_eq!(ports_in(&[0x80, 0x01]), vec![1, 16]);
        let mut gw = host(1, DeviceKind::Router);
        gw.is_gateway = true;
        let hosts = vec![gw, host(2, DeviceKind::Switch), host(10, DeviceKind::Pc)];
        let mut s = sw(2, &[(1, 1), (10, 3)]);
        s.vlan_of.insert(mac(10), 20);
        s.vlan_names.insert(20, "buh".into());
        let r = infer(&[s], &hosts).uplinks;
        let u = &r[&Ipv4Addr::new(10, 0, 0, 10)];
        assert_eq!((u.vlan, u.vlan_name.as_deref()), (Some(20), Some("buh")));
    }

    struct Agent;

    impl Probes for Agent {
        async fn neighbors(&self) -> Vec<crate::probe::Neighbor> {
            vec![]
        }
        async fn ping(&self, _: Ipv4Addr) -> Option<crate::model::PingReply> {
            None
        }
        async fn resolve_mac(&self, _: Ipv4Addr, _: &crate::model::NetworkInfo) -> Option<Mac> {
            None
        }
        async fn reverse_dns(&self, _: Ipv4Addr) -> Option<String> {
            None
        }
        async fn netbios_name(&self, _: Ipv4Addr) -> Option<String> {
            None
        }
        async fn open_ports(&self, _: Ipv4Addr, _: &[u16], _: std::time::Duration) -> Vec<u16> {
            vec![]
        }
        async fn http_info(&self, _: Ipv4Addr, _: u16) -> Option<crate::model::HttpInfo> {
            None
        }
        async fn ssh_banner(&self, _: Ipv4Addr) -> Option<String> {
            None
        }
        async fn snmp_walk(
            &self,
            _: Ipv4Addr,
            community: &str,
            root: &[u32],
        ) -> Option<Vec<(Vec<u32>, SnmpValue)>> {
            if community != "secret" {
                return None;
            }
            let row = |tail: &[u32], v: SnmpValue| ([root, tail].concat(), v);
            Some(match root {
                r if r == SYS_NAME => vec![row(&[0], SnmpValue::Bytes(b"core-sw".to_vec()))],
                r if r == IF_NAME => vec![row(&[1003], SnmpValue::Bytes(b"ge-0/0/3".to_vec()))],
                r if r == BASE_PORT_IFINDEX => vec![
                    row(&[3], SnmpValue::Int(1003)),
                    row(&[7], SnmpValue::Int(1007)),
                ],
                r if r == IF_ALIAS => vec![row(
                    &[1003],
                    SnmpValue::Bytes("каб. 214".as_bytes().to_vec()),
                )],
                r if r == IF_OPER_STATUS => vec![
                    row(&[1003], SnmpValue::Int(1)),
                    row(&[1007], SnmpValue::Int(1)),
                ],
                r if r == IF_HIGH_SPEED => vec![row(&[1003], SnmpValue::Int(1000))],
                r if r == Q_PVID => {
                    vec![row(&[3], SnmpValue::Int(20)), row(&[7], SnmpValue::Int(1))]
                }
                r if r == Q_VLAN_NAME => vec![row(&[20], SnmpValue::Bytes(b"buh".to_vec()))],
                // VLAN 20: порты 3 (без тега) и 7 (с тегом). Маска: 0b0010_0010.
                r if r == Q_VLAN_EGRESS => vec![row(&[0, 20], SnmpValue::Bytes(vec![0x22]))],
                r if r == Q_VLAN_UNTAGGED => vec![row(&[0, 20], SnmpValue::Bytes(vec![0x20]))],
                r if r == POE_STATUS => vec![row(&[1, 3], SnmpValue::Int(3))],
                // Q-BRIDGE пустая — берётся старая BRIDGE-MIB.
                r if r == FDB_PORT => vec![
                    row(&[0, 0x11, 0x22, 0, 0, 10], SnmpValue::Int(3)),
                    row(&[0, 0x11, 0x22, 0, 0, 2], SnmpValue::Int(0)),
                ],
                r if r == LLDP_REM_CHASSIS => vec![row(
                    &[0, 7, 1],
                    SnmpValue::Bytes(vec![0, 0x11, 0x22, 0, 0, 3]),
                )],
                _ => vec![],
            })
        }
    }

    #[tokio::test]
    async fn reads_bridge_tables_and_lldp() {
        let s = host(2, DeviceKind::Switch);
        assert!(read_switch(&Agent, &s, "public").await.is_none());
        let d = read_switch(&Agent, &s, "secret").await.unwrap();
        assert_eq!(d.name.as_deref(), Some("core-sw"));
        assert_eq!(d.ports[&3].name, "ge-0/0/3");
        assert_eq!(d.ports[&3].alias.as_deref(), Some("каб. 214"));
        assert_eq!(d.ports[&3].up, Some(true));
        assert_eq!(d.ports[&3].speed_mbps, Some(1000));
        assert_eq!(d.ports[&3].pvid, Some(20));
        assert_eq!(d.ports[&3].vlan_name.as_deref(), Some("buh"));
        assert!(d.ports[&7].trunk && !d.ports[&3].trunk);
        assert_eq!(d.ports[&3].poe, Some(true));
        // Своя запись (порт 0) отброшена, сосед по LLDP добавлен на порт 7.
        assert_eq!(d.fdb, vec![(mac(10), 3), (mac(3), 7)]);
    }

    #[test]
    fn mac_index() {
        let o = [
            1, 3, 6, 1, 2, 1, 17, 7, 1, 2, 2, 1, 2, 10, 0, 17, 34, 0, 0, 5,
        ];
        assert_eq!(mac_from_index(&o), Some(mac(5)));
        assert_eq!(mac_from_index(&[1, 2, 300, 4, 5, 6, 7]), None);
    }
}
