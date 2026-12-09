//! Настоящие пробы для текущей ОС.

use std::net::Ipv4Addr;
use std::time::Duration;

use scanner_core::{HttpInfo, Mac, NetworkInfo, PingReply, Probes};

use crate::{arp, banner, listen, names, netbios, onvif, ping, ports, snmp};

pub struct SystemProbes {
    pinger: ping::Pinger,
    /// DNS-серверы внутри локальной сети — только их спрашиваем об именах.
    dns: Vec<Ipv4Addr>,
    /// Свои адреса: их имя берём из системы.
    own: Vec<Ipv4Addr>,
}

impl SystemProbes {
    /// Создавать внутри рантайма tokio: ICMP-сокет на Linux регистрируется в нём.
    pub fn new(nets: &[NetworkInfo]) -> Self {
        let mut dns: Vec<Ipv4Addr> = Vec::new();
        for ip in nets
            .iter()
            .flat_map(|n| n.dns.iter().copied().chain(n.gateway))
        {
            if names::is_local_dns(ip) && !dns.contains(&ip) {
                dns.push(ip);
            }
        }
        Self {
            pinger: ping::Pinger::new(),
            dns,
            own: nets
                .iter()
                .filter(|n| !n.is_routed())
                .map(|n| n.addr)
                .collect(),
        }
    }
}

impl Probes for SystemProbes {
    async fn neighbors(&self) -> Vec<scanner_core::Neighbor> {
        arp::neighbors().await
    }

    async fn ping(&self, ip: Ipv4Addr) -> Option<PingReply> {
        self.pinger.ping(ip).await
    }

    async fn resolve_mac(&self, ip: Ipv4Addr, net: &NetworkInfo) -> Option<Mac> {
        if net.is_routed() || !net.contains(ip) {
            return None;
        }
        arp::resolve(ip, net.if_index).await
    }

    async fn reverse_dns(&self, ip: Ipv4Addr) -> Option<String> {
        if let Some(name) = names::reverse_dns(ip, &self.dns).await {
            return Some(name);
        }
        if let Some(name) = names::mdns_name(ip).await {
            return Some(name);
        }
        if self.own.contains(&ip) {
            return names::local_hostname();
        }
        None
    }

    async fn dns_name(&self, ip: Ipv4Addr) -> Option<String> {
        if let Some(name) = names::reverse_dns(ip, &self.dns).await {
            return Some(name);
        }
        if self.own.contains(&ip) {
            return names::local_hostname();
        }
        None
    }

    async fn netbios_name(&self, ip: Ipv4Addr) -> Option<String> {
        netbios::name(ip).await
    }

    async fn open_ports(&self, ip: Ipv4Addr, list: &[u16], gap: Duration) -> Vec<u16> {
        ports::open_ports(ip, list, gap).await
    }

    async fn http_info(&self, ip: Ipv4Addr, port: u16) -> Option<HttpInfo> {
        banner::http_info(ip, port).await
    }

    async fn ssh_banner(&self, ip: Ipv4Addr) -> Option<String> {
        banner::ssh_banner(ip).await
    }

    async fn onvif_discover(&self) -> Vec<(Ipv4Addr, String)> {
        onvif::discover(&self.own).await
    }

    async fn listen(&self) -> Vec<(Ipv4Addr, scanner_core::listen::Packet)> {
        use scanner_core::listen::{AFTER_ASK, QUIET};
        listen::listen(&self.own, QUIET, AFTER_ASK, true).await
    }

    async fn rtsp_options(&self, ip: Ipv4Addr) -> Option<String> {
        onvif::rtsp_options(ip).await
    }

    async fn snmp_walk(
        &self,
        ip: Ipv4Addr,
        community: &str,
        root: &[u32],
    ) -> Option<Vec<(Vec<u32>, scanner_core::snmp::SnmpValue)>> {
        snmp::walk(ip, community, root).await
    }
}
