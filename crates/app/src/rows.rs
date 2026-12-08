//! Перевод модели ядра в структуры интерфейса. Подписи на русском живут в
//! .slint (через @tr), отсюда уходят только данные и ключи.

use scanner_core::{DeviceKind, Host, NetworkInfo, ports};
use slint::{ModelRc, SharedString, VecModel};

use crate::{HostDetail, HostRow, InfoLine, NetRow, PanelPort, PortChip};

pub fn rtt_text(rtt: Option<f32>) -> SharedString {
    match rtt {
        None => "".into(),
        Some(r) if r < 1.0 => "<1".into(),
        Some(r) => format!("{}", r.round() as u32).into(),
    }
}

pub fn host_row(h: &Host) -> HostRow {
    HostRow {
        ip: h.ip.to_string().into(),
        name: h.display_name().unwrap_or("").into(),
        vendor: h.vendor.as_deref().unwrap_or("").into(),
        mac: h.mac.map(|m| m.to_string()).unwrap_or_default().into(),
        kind: h.kind.key().into(),
        ports: h
            .ports
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(" ")
            .into(),
        rtt: rtt_text(h.rtt_ms),
        is_self: h.is_self,
        is_gateway: h.is_gateway,
        private_mac: h.private_mac(),
        complete: h.complete,
        offline: h.offline,
        stale: false,
        is_new: h.is_new,
        port: h
            .uplink
            .as_ref()
            .and_then(|u| u.port.clone())
            .unwrap_or_default()
            .into(),
        vlan: h
            .uplink
            .as_ref()
            .and_then(|u| u.vlan)
            .map(|v| v.to_string())
            .unwrap_or_default()
            .into(),
        vlan_id: h.uplink.as_ref().and_then(|u| u.vlan).map_or(0, i32::from),
    }
}

pub fn net_row(n: &NetworkInfo, enabled: bool, found: usize) -> NetRow {
    NetRow {
        id: n.id.clone().into(),
        name: n.name.clone().into(),
        cidr: n.cidr().into(),
        address: n.addr.to_string().into(),
        gateway: n.gateway.map(|g| g.to_string()).unwrap_or_default().into(),
        enabled,
        truncated: n.is_truncated(),
        found: found as i32,
        routed: n.is_routed(),
    }
}

fn line(label: &str, value: impl Into<SharedString>) -> InfoLine {
    InfoLine {
        label: label.into(),
        value: value.into(),
        level: 0,
    }
}

/// Типы для выбора вручную, в порядке списка «Тип» в карточке (после «как угадано»).
pub const KIND_CHOICES: [DeviceKind; 17] = [
    DeviceKind::Router,
    DeviceKind::Switch,
    DeviceKind::AccessPoint,
    DeviceKind::Hypervisor,
    DeviceKind::Server,
    DeviceKind::Nas,
    DeviceKind::Pc,
    DeviceKind::Phone,
    DeviceKind::Printer,
    DeviceKind::Camera,
    DeviceKind::Recorder,
    DeviceKind::LteCore,
    DeviceKind::Enb,
    DeviceKind::LteUe,
    DeviceKind::Media,
    DeviceKind::Iot,
    DeviceKind::Unknown,
];

/// Панель портов коммутатора: по 12 пар в ряд, нечётные сверху, как на корпусе.
pub fn panel(
    h: &Host,
    name_of: impl Fn(std::net::Ipv4Addr) -> String,
    en: bool,
) -> (Vec<PanelPort>, String) {
    let mut out = Vec::new();
    for (i, p) in h.panel.iter().enumerate() {
        let devices: Vec<String> = p.devices.iter().map(|ip| name_of(*ip)).collect();
        let mut info = vec![p.name.clone()];
        info.extend(p.alias.clone());
        if p.uplink {
            info.push(if en { "uplink" } else { "к шлюзу" }.into());
        } else if p.trunk {
            info.push(if en { "trunk" } else { "транк" }.into());
        }
        if let Some(v) = p.pvid {
            info.push(match &p.vlan_name {
                Some(n) => format!("VLAN {v} {n}"),
                None => format!("VLAN {v}"),
            });
        }
        info.extend(p.speed_mbps.map(|s| scanner_core::snmp::speed_text(s, en)));
        if p.poe == Some(true) {
            info.push("PoE".into());
        }
        match (p.up, devices.is_empty()) {
            (Some(false), _) => info.push(if en { "free" } else { "свободен" }.into()),
            (_, false) => info.push(devices.join(", ")),
            _ if p.macs > 0 => info.push(format!("MAC: {}", p.macs)),
            _ => {}
        }
        let pair = i / 2;
        out.push(PanelPort {
            num: p.num as i32,
            name: p.name.clone().into(),
            col: (pair % 12) as i32,
            row: ((pair / 12) * 2 + i % 2) as i32,
            state: match p.up {
                Some(false) => 0,
                Some(true) => 1,
                None => 2,
            },
            vlan_id: p.pvid.map_or(0, i32::from),
            vlan: p.pvid.map(|v| v.to_string()).unwrap_or_default().into(),
            trunk: p.trunk,
            poe: p.poe == Some(true),
            uplink: p.uplink,
            crowded: !p.uplink && !p.trunk && p.macs > 2,
            info: info.join(" · ").into(),
            first_ip: p
                .devices
                .first()
                .map(|ip| ip.to_string())
                .unwrap_or_default()
                .into(),
        });
    }
    let up = h.panel.iter().filter(|p| p.up == Some(true)).count();
    let free = h.panel.iter().filter(|p| p.up == Some(false)).count();
    let poe = h.panel.iter().filter(|p| p.poe == Some(true)).count();
    let summary = if h.panel.is_empty() {
        String::new()
    } else if en {
        format!(
            "{} ports · {up} up · {free} free · PoE {poe}",
            h.panel.len()
        )
    } else {
        format!(
            "{} портов · включено {up} · свободно {free} · PoE {poe}",
            h.panel.len()
        )
    };
    (out, summary)
}

/// LTE в карточке: сигнал полосками, сеть, сота, SIM; у ядра — кто на связи.
fn lte_facts(l: &scanner_core::lte::Info, facts: &mut Vec<InfoLine>) {
    use scanner_core::lte::info::{mask_imsi, rsrp_bars, sinr_bars};
    if let Some(r) = l.rsrp {
        let mut f = line("lte-rsrp", format!("{r} dBm"));
        f.level = i32::from(rsrp_bars(r));
        facts.push(f);
    }
    if let Some(s) = l.sinr {
        let mut f = line("lte-sinr", format!("{s:.0} dB"));
        f.level = i32::from(sinr_bars(s));
        facts.push(f);
    }
    if let Some(q) = l.rsrq {
        facts.push(line("lte-rsrq", format!("{q:.0} dB")));
    }
    if let Some(a) = &l.apn {
        facts.push(line("lte-apn", a.as_str()));
    }
    if let Some(n) = l.network_text() {
        facts.push(line("lte-net", n));
    }
    match (&l.cell, l.pci) {
        (Some(c), Some(p)) => facts.push(line("lte-cell", format!("{c} · PCI {p}"))),
        (Some(c), None) => facts.push(line("lte-cell", c.as_str())),
        (None, Some(p)) => facts.push(line("lte-cell", format!("PCI {p}"))),
        (None, None) => {}
    }
    if let Some(i) = &l.imsi {
        facts.push(line("lte-imsi", mask_imsi(i)));
    }
    if let Some(n) = l.ues {
        facts.push(line("lte-ues", n.to_string()));
    }
    if let Some(n) = l.enbs {
        facts.push(line("lte-enbs", n.to_string()));
    }
}

pub fn detail(h: &Host, nets: &[NetworkInfo], same_mac: &[std::net::Ipv4Addr]) -> HostDetail {
    let mut facts = Vec::new();
    if let Some(n) = &h.hostname {
        facts.push(line("dns", n.as_str()));
    }
    if let Some(n) = &h.netbios {
        facts.push(line("netbios", n.as_str()));
    }
    for i in &h.http {
        if let Some(t) = &i.title {
            facts.push(line("http", format!("{} · {}", i.port, t)));
        }
        if let Some(s) = &i.server {
            facts.push(line("server", s.as_str()));
        }
    }
    if let Some(b) = &h.ssh_banner {
        facts.push(line("ssh", b.as_str()));
    }
    if let Some(u) = &h.upnp {
        facts.push(line("upnp", u.as_str()));
    }
    if let Some(c) = &h.camera {
        if let Some(t) = c.title().or_else(|| c.brand.clone()) {
            facts.push(line("cam", t));
        }
        if let Some(u) = &c.onvif {
            facts.push(line("onvif", u.as_str()));
        }
        if c.rtsp {
            let s = c.rtsp_server.as_deref().map(|s| format!(" · {s}"));
            facts.push(line("rtsp", format!("554{}", s.unwrap_or_default())));
        }
    }
    if let Some(l) = &h.lte {
        lte_facts(l, &mut facts);
    }
    if !same_mac.is_empty() {
        let list: Vec<String> = same_mac.iter().map(|ip| ip.to_string()).collect();
        facts.push(line("same-mac", list.join(", ")));
    }
    if let Some(p) = &h.pve {
        let what = match p.kind {
            scanner_core::pve::Kind::Lxc => format!("LXC CT {}", p.vmid),
            scanner_core::pve::Kind::Qemu => format!("VM {}", p.vmid),
            scanner_core::pve::Kind::Node => "node".to_string(),
        };
        let state = if p.running { "" } else { " · stopped" };
        facts.push(line("pve", format!("{what} · {}{state}", p.node)));
    } else if let Some(v) = h.virtual_platform() {
        facts.push(line("virt", v));
    }

    let network = nets
        .iter()
        .find(|n| n.id == h.network_id)
        .map(|n| format!("{} · {}", n.name, n.cidr()))
        .unwrap_or_default();

    let port_chips: Vec<PortChip> = h
        .ports
        .iter()
        .map(|p| PortChip {
            port: i32::from(*p),
            name: ports::name(*p).unwrap_or("").into(),
        })
        .collect();

    HostDetail {
        ip: h.ip.to_string().into(),
        title: h
            .display_name()
            .map(str::to_owned)
            .unwrap_or_else(|| h.ip.to_string())
            .into(),
        kind: h.kind.key().into(),
        mac: h.mac.map(|m| m.to_string()).unwrap_or_default().into(),
        vendor: h.vendor.as_deref().unwrap_or("").into(),
        private_mac: h.private_mac(),
        network: network.into(),
        rtt: if h.is_self {
            "".into()
        } else {
            rtt_text(h.rtt_ms)
        },
        ttl: h.ttl.map(|t| t.to_string()).unwrap_or_default().into(),
        is_self: h.is_self,
        is_gateway: h.is_gateway,
        is_dns: h.is_dns,
        complete: h.complete,
        ports: ModelRc::new(VecModel::from(port_chips)),
        facts: ModelRc::new(VecModel::from(facts)),
        has_ssh: h.has_port(22),
        ssh_port: 22,
        web_url: h.web_url().unwrap_or_default().into(),
        has_rdp: h.has_port(3389),
        has_smb: h.has_port(445),
        can_wol: h.mac.is_some() && !h.is_self,
        alias: h.alias.clone().unwrap_or_default().into(),
        offline: h.offline,
        is_new: h.is_new,
        panel: ModelRc::default(),
        panel_summary: SharedString::new(),
        kind_index: if h.kind_set {
            KIND_CHOICES
                .iter()
                .position(|k| *k == h.kind)
                .map_or(0, |i| i as i32 + 1)
        } else {
            0
        },
    }
}
