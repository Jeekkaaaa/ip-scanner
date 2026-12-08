//! Демо-данные для проверки интерфейса без настоящей сети: устройства,
//! производители и порты одинаковые от запуска к запуску.

use std::net::Ipv4Addr;

use crate::mac::Mac;
use crate::model::{DeviceKind, Host, HttpInfo, NetworkInfo};
use crate::oui;

pub struct Demo {
    pub nets: Vec<NetworkInfo>,
    pub hosts: Vec<Host>,
    /// Подсети, которые «знает» роутер демо (как после опроса по SNMP).
    pub subnets: Vec<crate::snmp::routes::RouterNet>,
}

/// Простой детерминированный генератор, чтобы демо выглядело одинаково.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next() as usize) % items.len()]
    }
}

const VENDOR_MACS: &[[u8; 3]] = &[
    [0x00, 0x11, 0x32], // Synology
    [0xBC, 0x24, 0x11], // Proxmox
    [0x00, 0x0A, 0xEB], // TP-Link
    [0x48, 0x8F, 0x5A], // Routerboard
    [0x3C, 0x22, 0xFB], // Apple
    [0x24, 0x0A, 0xC4], // Espressif
    [0x00, 0x1B, 0xA9], // Brother
    [0x44, 0x19, 0xB6], // Hikvision
];

fn net(id: &str, name: &str, addr: [u8; 4], prefix: u8) -> NetworkInfo {
    let a = Ipv4Addr::from(addr);
    NetworkInfo {
        id: id.into(),
        name: name.into(),
        addr: a,
        prefix,
        mac: Some(Mac([0x02, 0, 0, 0, 0, addr[3]])),
        gateway: Some(Ipv4Addr::new(
            addr[0],
            addr[1],
            addr[2] & !((1 << (24 - prefix.min(24))) - 1),
            1,
        )),
        gateway_mac: None,
        dns: vec![],
        is_default: id == "demo-lan",
        if_index: 1,
    }
}

pub fn generate(count: usize) -> Demo {
    let nets = vec![
        net("demo-lan", "Ethernet", [10, 20, 0, 10], 20),
        net("demo-wifi", "Wi-Fi", [192, 168, 50, 23], 24),
    ];
    let mut rng = Lcg(42);
    let mut hosts = Vec::with_capacity(count);
    let kinds = [
        (DeviceKind::Server, vec![22u16, 80, 9443]),
        (DeviceKind::Pc, vec![135, 445, 3389]),
        (DeviceKind::Phone, vec![]),
        (DeviceKind::Printer, vec![80, 631, 9100]),
        (DeviceKind::Camera, vec![80, 554]),
        (DeviceKind::Nas, vec![22, 445, 5000, 5001]),
        (DeviceKind::Iot, vec![80]),
        (DeviceKind::Hypervisor, vec![22, 8006]),
    ];
    for i in 0..count {
        let (net, ip) = if i % 10 == 9 {
            (
                &nets[1],
                Ipv4Addr::new(192, 168, 50, 2 + (i / 10 % 250) as u8),
            )
        } else {
            (
                &nets[0],
                Ipv4Addr::from(u32::from(Ipv4Addr::new(10, 20, 0, 2)) + i as u32),
            )
        };
        let mut h = Host::new(ip, net.id.clone());
        let oui3 = rng.pick(VENDOR_MACS);
        let tail = rng.next().to_be_bytes();
        let mac = Mac([oui3[0], oui3[1], oui3[2], tail[5], tail[6], tail[7]]);
        h.mac = Some(mac);
        h.vendor = oui::vendor(&mac).map(str::to_owned);
        let (kind, ports) = rng.pick(&kinds);
        h.kind = *kind;
        h.ports = ports.clone();
        if h.kind == DeviceKind::Camera {
            demo_camera(&mut h, i);
        }
        if rng.next().is_multiple_of(3) {
            h.hostname = Some(format!("host-{i:04}.lan"));
        }
        if h.ports.contains(&80) && rng.next().is_multiple_of(2) {
            h.http = vec![HttpInfo {
                port: 80,
                title: Some(format!("Web panel {i}")),
                server: None,
            }];
        }
        h.rtt_ms = Some((rng.next() % 4000) as f32 / 100.0);
        h.complete = true;
        hosts.push(h);
    }
    for n in &nets {
        let mut me = Host::new(n.addr, n.id.clone());
        me.is_self = true;
        me.kind = DeviceKind::ThisPc;
        me.mac = n.mac;
        me.complete = true;
        hosts.push(me);
        if let Some(gw) = n.gateway {
            let mut g = Host::new(gw, n.id.clone());
            g.is_gateway = true;
            g.kind = DeviceKind::Router;
            g.ports = vec![53, 80, 443, 8291];
            g.hostname = Some("router.lan".into());
            g.complete = true;
            hosts.push(g);
        }
    }
    lte(&mut hosts, &nets[0]);
    hosts.sort_by_key(|h| h.ip);
    hosts.dedup_by_key(|h| h.ip);
    switches(&mut hosts);
    let subnets = demo_subnets(&nets);
    Demo {
        nets,
        hosts,
        subnets,
    }
}

/// Частная сеть LTE: ядро Open5GS (подсказывает пул), станция Baicells и абонент Teltonika.
fn lte(hosts: &mut Vec<Host>, lan: &NetworkInfo) {
    let mut core = Host::new(Ipv4Addr::new(10, 20, 15, 240), lan.id.clone());
    core.kind = DeviceKind::LteCore;
    core.hostname = Some("epc-01.lan".into());
    core.mac = Some(Mac([0x3C, 0xEC, 0xEF, 0x12, 0x90, 0x70]));
    core.vendor = Some("Super Micro Computer".into());
    core.ports = vec![22, 3000, 9090];
    core.http = vec![HttpInfo {
        port: 3000,
        title: Some("Open5GS WebUI".into()),
        server: None,
    }];
    let mut enb = Host::new(Ipv4Addr::new(10, 20, 15, 241), lan.id.clone());
    enb.kind = DeviceKind::Enb;
    enb.hostname = Some("enb-01.lan".into());
    enb.mac = Some(Mac([0x00, 0x0E, 0x8E, 0x5B, 0x21, 0x71]));
    enb.vendor = Some("Baicells".into());
    enb.ports = vec![22, 80, 443];
    let mut c = crate::lte::Info::new(crate::lte::Origin::Core);
    (c.ues, c.enbs) = (Some(3), Some(1));
    core.lte = Some(c);
    let mut ue = Host::new(Ipv4Addr::new(10, 20, 15, 242), lan.id.clone());
    ue.kind = DeviceKind::LteUe;
    ue.hostname = Some("rut955-sklad.lan".into());
    ue.mac = Some(Mac([0x00, 0x1E, 0x42, 0x2B, 0x7A, 0x02]));
    ue.vendor = Some("Teltonika".into());
    ue.ports = vec![22, 80, 443];
    let mut l = crate::lte::Info::new(crate::lte::Origin::Snmp);
    l.imsi = Some("001010000012345".into());
    l.apn = Some("private.lte".into());
    l.plmn = Some("001-01".into());
    l.operator = Some("Open5GS".into());
    l.tech = Some("LTE".into());
    (l.rsrp, l.rsrq, l.sinr) = (Some(-88), Some(-9.0), Some(17.0));
    (l.cell, l.pci) = (Some("19".into()), Some(12));
    ue.lte = Some(l);
    for mut h in [core, enb, ue] {
        h.rtt_ms = Some(1.1);
        h.complete = true;
        hosts.retain(|x| x.ip != h.ip);
        hosts.push(h);
    }
}

/// Роутер первой сети знает офис за VPN и гостевую сеть на своём интерфейсе.
fn demo_subnets(nets: &[NetworkInfo]) -> Vec<crate::snmp::routes::RouterNet> {
    use crate::snmp::routes::{RouterNet, Source};
    let Some(gw) = nets.first().and_then(|n| n.gateway) else {
        return Vec::new();
    };
    vec![
        RouterNet {
            net: Ipv4Addr::new(10, 30, 0, 0),
            prefix: 24,
            router: gw,
            source: Source::Iface,
            arp: 12,
        },
        RouterNet {
            net: Ipv4Addr::new(172, 16, 8, 0),
            prefix: 22,
            router: gw,
            source: Source::Route,
            arp: 0,
        },
    ]
}

/// Два управляемых коммутатора в проводной сети, как будто их опросили по SNMP:
/// таблицы MAC, VLAN, порты. Раскладывает их настоящий [`crate::snmp::infer`].
fn switches(hosts: &mut Vec<Host>) {
    use crate::snmp::{PortInfo, SwitchData, infer};
    use std::collections::HashMap;

    let lan: Vec<usize> = (0..hosts.len())
        .filter(|&i| hosts[i].network_id == "demo-lan" && !hosts[i].is_gateway)
        .collect();
    if lan.len() < 6 {
        return;
    }
    let gw = hosts
        .iter_mut()
        .find(|h| h.network_id == "demo-lan" && h.is_gateway);
    let gw_mac = Mac([0x48, 0x8F, 0x5A, 0, 0, 1]);
    if let Some(g) = gw {
        g.mac = Some(gw_mac);
        g.vendor = oui::vendor(&gw_mac).map(str::to_owned);
    }
    let mut add_switch = |last: u8, name: &str, mac: Mac| {
        let mut h = Host::new(Ipv4Addr::new(10, 20, 0, last), "demo-lan");
        h.kind = DeviceKind::Switch;
        h.mac = Some(mac);
        h.vendor = oui::vendor(&mac).map(str::to_owned);
        h.hostname = Some(name.into());
        h.ports = vec![22, 443];
        h.rtt_ms = Some(0.8);
        h.complete = true;
        hosts.push(h);
    };
    let core_mac = Mac([0x00, 0x1B, 0x54, 0xA2, 0x11, 0xF0]);
    let floor_mac = Mac([0xE0, 0xD9, 0xE3, 0x41, 0x7A, 0xF1]);
    add_switch(240, "sw-core", core_mac);
    add_switch(241, "sw-floor2", floor_mac);

    let vlan = |k: DeviceKind| -> u16 {
        match k {
            DeviceKind::Server | DeviceKind::Nas | DeviceKind::Hypervisor => 10,
            DeviceKind::Pc | DeviceKind::ThisPc => 20,
            DeviceKind::Phone | DeviceKind::Iot => 30,
            DeviceKind::Camera | DeviceKind::Recorder => 40,
            DeviceKind::Printer => 50,
            _ => 1,
        }
    };
    let names: HashMap<u16, String> = [
        (1, "default"),
        (10, "Серверы"),
        (20, "Офис"),
        (30, "Wi-Fi"),
        (40, "Видео"),
        (50, "Печать"),
    ]
    .into_iter()
    .map(|(v, n)| (v, n.to_string()))
    .collect();
    let make = |prefix: &str, mac: Mac, up_port: u32| SwitchData {
        ip: Ipv4Addr::UNSPECIFIED,
        mac: Some(mac),
        name: None,
        ports: (1..=24)
            .map(|p| {
                (
                    p,
                    PortInfo {
                        num: p,
                        name: format!("{prefix}{p}"),
                        up: Some(p == up_port),
                        speed_mbps: Some(if p == up_port { 10_000 } else { 1000 }),
                        pvid: Some(1),
                        trunk: p == up_port,
                        alias: (p == up_port).then(|| "аплинк".to_string()),
                        ..Default::default()
                    },
                )
            })
            .collect(),
        fdb: vec![(gw_mac, up_port)],
        vlan_of: HashMap::new(),
        vlan_names: names.clone(),
    };
    let mut core = make("Gi0/", core_mac, 24);
    core.ip = Ipv4Addr::new(10, 20, 0, 240);
    let mut floor = make("ge-0/0/", floor_mac, 24);
    floor.ip = Ipv4Addr::new(10, 20, 0, 241);
    // Второй этаж висит на первом порту ядра, транком.
    core.fdb.push((floor_mac, 1));
    floor.fdb.push((core_mac, 24));
    if let Some(p) = core.ports.get_mut(&1) {
        p.up = Some(true);
        p.trunk = true;
        p.speed_mbps = Some(10_000);
        p.alias = Some("на sw-floor2".into());
    }
    let (mut on_core, mut on_floor) = (2u32, 1u32);
    for (n, &i) in lan.iter().enumerate() {
        let (Some(mac), kind) = (hosts[i].mac, hosts[i].kind) else {
            continue;
        };
        let v = vlan(kind);
        let (sw, port) = if n % 5 < 3 && on_floor < 23 {
            on_floor += 1;
            (&mut floor, on_floor - 1)
        } else if on_core < 23 {
            on_core += 1;
            (&mut core, on_core - 1)
        } else {
            continue;
        };
        sw.fdb.push((mac, port));
        sw.vlan_of.insert(mac, v);
        if let Some(p) = sw.ports.get_mut(&port) {
            p.up = Some(true);
            p.pvid = Some(v);
            p.vlan_name = names.get(&v).cloned();
            p.poe = Some(matches!(
                kind,
                DeviceKind::Camera | DeviceKind::Phone | DeviceKind::Iot
            ));
            if port % 7 == 3 {
                p.alias = Some(format!("каб. {}", 200 + port));
            }
        }
        // Всё со второго этажа ядро видит на порту 1.
        if sw.ip == Ipv4Addr::new(10, 20, 0, 241) {
            core.fdb.push((mac, 1));
            core.vlan_of.insert(mac, v);
        }
    }
    let r = infer(&[core, floor], hosts);
    for h in hosts.iter_mut() {
        r.apply(h);
    }
}

/// Камеры демо: марка и модель как из ONVIF, каждая пятая — регистратор.
fn demo_camera(h: &mut Host, i: usize) {
    const MODELS: [(&str, &str); 5] = [
        ("Hikvision", "DS-2CD2043G2-I"),
        ("Dahua", "IPC-HFW2431S"),
        ("Hikvision", "DS-7608NI-K2"),
        ("Uniview", "IPC2124LB"),
        ("Reolink", "RLC-810A"),
    ];
    let (brand, model) = MODELS[i % MODELS.len()];
    let recorder = crate::camera::recorder_model(model);
    h.kind = if recorder {
        DeviceKind::Recorder
    } else {
        DeviceKind::Camera
    };
    h.camera = Some(crate::camera::CamInfo {
        brand: Some(brand.into()),
        model: Some(model.into()),
        recorder,
        onvif: Some(format!("http://{}/onvif/device_service", h.ip)),
        rtsp: true,
        rtsp_server: None,
        via: None,
    });
}
