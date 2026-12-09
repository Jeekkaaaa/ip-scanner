//! Что ядро ждёт от платформы. Реализация — в crate `scanner-probes`,
//! в тестах — подставная.

use std::future::Future;
use std::net::Ipv4Addr;
use std::time::Duration;

use crate::mac::Mac;
use crate::model::{HttpInfo, NetworkInfo, PingReply};

/// Запись таблицы соседей. `fresh` — подтверждена недавно (REACHABLE,
/// PERMANENT): только такая значит, что устройство в сети. Устаревшая (STALE)
/// даёт лишь MAC тому, кто ответил иначе.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Neighbor {
    pub ip: Ipv4Addr,
    pub mac: Mac,
    pub fresh: bool,
}

pub trait Probes: Send + Sync + 'static {
    /// Таблица соседей системы (ARP-кэш): то, что компьютер уже знает без запросов.
    fn neighbors(&self) -> impl Future<Output = Vec<Neighbor>> + Send;

    fn ping(&self, ip: Ipv4Addr) -> impl Future<Output = Option<PingReply>> + Send;

    /// ARP-запрос в своём сегменте. Отвечают и те, кто не отвечает на ping.
    fn resolve_mac(
        &self,
        ip: Ipv4Addr,
        net: &NetworkInfo,
    ) -> impl Future<Output = Option<Mac>> + Send;

    /// Имя по адресу: обратный DNS у локальных серверов, затем mDNS у самого устройства.
    fn reverse_dns(&self, ip: Ipv4Addr) -> impl Future<Output = Option<String>> + Send;

    /// Имя только через DNS-серверы сети — без запросов к самому устройству
    /// (режим «Без следов»). По умолчанию — как [`Probes::reverse_dns`].
    fn dns_name(&self, ip: Ipv4Addr) -> impl Future<Output = Option<String>> + Send {
        self.reverse_dns(ip)
    }

    /// Имя компьютера по NetBIOS (UDP 137). На Windows с файрволом обычно молчит.
    fn netbios_name(&self, ip: Ipv4Addr) -> impl Future<Output = Option<String>> + Send;

    /// Открытые порты из списка. `gap` — пауза между началом подключений,
    /// ноль — все разом.
    fn open_ports(
        &self,
        ip: Ipv4Addr,
        ports: &[u16],
        gap: Duration,
    ) -> impl Future<Output = Vec<u16>> + Send;

    /// Заголовок страницы и `Server` по обычному HTTP.
    fn http_info(&self, ip: Ipv4Addr, port: u16) -> impl Future<Output = Option<HttpInfo>> + Send;

    fn ssh_banner(&self, ip: Ipv4Addr) -> impl Future<Output = Option<String>> + Send;

    /// Поиск ONVIF (WS-Discovery): по одному multicast-запросу в каждую свою
    /// сеть, ответы за пару секунд — адрес отправителя и текст ответа.
    /// По умолчанию поиска нет.
    fn onvif_discover(&self) -> impl Future<Output = Vec<(Ipv4Addr, String)>> + Send {
        async { vec![] }
    }

    /// «Без следов»: что слышно в своих сетях — mDNS и SSDP, затем по одному
    /// multicast-запросу в каждую группу. Пакеты по отправителю. По умолчанию — ничего.
    fn listen(&self) -> impl Future<Output = Vec<(Ipv4Addr, crate::listen::Packet)>> + Send {
        async { vec![] }
    }

    /// RTSP OPTIONS на порт 554: текст ответа или `None`.
    fn rtsp_options(&self, _ip: Ipv4Addr) -> impl Future<Output = Option<String>> + Send {
        async { None }
    }

    /// Обход поддерева SNMP v2c (только чтение). `None` — не ответил.
    /// По умолчанию SNMP нет: подставным пробам в тестах он не нужен.
    fn snmp_walk(
        &self,
        _ip: Ipv4Addr,
        _community: &str,
        _root: &[u32],
    ) -> impl Future<Output = Option<Vec<(Vec<u32>, crate::snmp::SnmpValue)>>> + Send {
        async { None }
    }
}
