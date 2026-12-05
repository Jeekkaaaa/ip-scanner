//! ICMP-сокет через surge-ping. Без root на Linux нужен
//! net.ipv4.ping_group_range; если сокет не открылся, ping просто молчит,
//! а живые адреса найдёт ARP.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicU16, Ordering};

use scanner_core::PingReply;
use surge_ping::{Client, Config, IcmpPacket, PingIdentifier, PingSequence};

use super::TIMEOUT;

pub struct Pinger {
    client: Option<Client>,
    ident: AtomicU16,
}

impl Default for Pinger {
    fn default() -> Self {
        Self::new()
    }
}

impl Pinger {
    pub fn new() -> Self {
        Self {
            client: Client::new(&Config::default()).ok(),
            ident: AtomicU16::new(std::process::id() as u16),
        }
    }

    pub async fn ping(&self, ip: Ipv4Addr) -> Option<PingReply> {
        let client = self.client.as_ref()?;
        let ident = PingIdentifier(self.ident.fetch_add(1, Ordering::Relaxed));
        let mut pinger = client.pinger(IpAddr::V4(ip), ident).await;
        pinger.timeout(TIMEOUT);
        let (packet, rtt) = pinger
            .ping(PingSequence(0), b"ip-scanner-ping!")
            .await
            .ok()?;
        let ttl = match packet {
            IcmpPacket::V4(p) => p.get_ttl(),
            IcmpPacket::V6(_) => None,
        };
        Some(PingReply {
            rtt_ms: rtt.as_secs_f32() * 1000.0,
            ttl,
        })
    }
}
