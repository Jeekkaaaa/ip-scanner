//! Сети, к которым подключён компьютер.

use std::net::IpAddr;

use scanner_core::{Mac, NetworkInfo};

/// Все включённые интерфейсы с IPv4, кроме петли. Сеть по умолчанию — первой.
pub fn list_networks() -> Vec<NetworkInfo> {
    let mut out = Vec::new();
    for iface in netdev::get_interfaces() {
        if iface.is_loopback() || !iface.is_up() {
            continue;
        }
        let gateway = iface.gateway.as_ref().and_then(|g| g.ipv4.first().copied());
        let gateway_mac = iface
            .gateway
            .as_ref()
            .and_then(|g| Mac::from_slice(&g.mac_addr.octets()));
        let dns = iface
            .dns_servers
            .iter()
            .filter_map(|ip| match ip {
                IpAddr::V4(v4) => Some(*v4),
                IpAddr::V6(_) => None,
            })
            .collect::<Vec<_>>();
        let name = iface
            .friendly_name
            .clone()
            .unwrap_or_else(|| iface.name.clone());
        let mac = iface.mac_addr.and_then(|m| Mac::from_slice(&m.octets()));
        for net in &iface.ipv4 {
            let addr = net.addr();
            if addr.is_link_local() || addr.is_loopback() {
                continue;
            }
            out.push(NetworkInfo {
                id: format!("{}|{}", iface.name, addr),
                name: name.clone(),
                addr,
                prefix: net.prefix_len(),
                mac,
                gateway: gateway.filter(|g| {
                    // Шлюз должен быть в этой же подсети, иначе это шлюз другого адреса интерфейса.
                    let probe = NetworkInfo {
                        addr,
                        prefix: net.prefix_len(),
                        ..blank()
                    };
                    probe.contains(*g)
                }),
                gateway_mac,
                dns: dns.clone(),
                is_default: iface.default,
                if_index: iface.index,
            });
        }
    }
    out.sort_by_key(|n| (!n.is_default, n.name.clone()));
    out
}

fn blank() -> NetworkInfo {
    NetworkInfo {
        id: String::new(),
        name: String::new(),
        addr: std::net::Ipv4Addr::UNSPECIFIED,
        prefix: 32,
        mac: None,
        gateway: None,
        gateway_mac: None,
        dns: vec![],
        is_default: false,
        if_index: 0,
    }
}
