//! Поиск и сортировка устройств — общие для окна и терминала.

use std::cmp::Ordering;
use std::net::Ipv4Addr;

use crate::model::{DeviceKind, Host};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Ip,
    Name,
    Vendor,
    Mac,
    Kind,
    Ports,
    Rtt,
    /// Порт коммутатора по SNMP.
    Port,
    Vlan,
}

impl SortKey {
    pub fn parse(s: &str) -> Self {
        match s {
            "name" => Self::Name,
            "vendor" => Self::Vendor,
            "mac" => Self::Mac,
            "kind" => Self::Kind,
            "ports" => Self::Ports,
            "rtt" => Self::Rtt,
            "port" => Self::Port,
            "vlan" => Self::Vlan,
            _ => Self::Ip,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Ip => "ip",
            Self::Name => "name",
            Self::Vendor => "vendor",
            Self::Mac => "mac",
            Self::Kind => "kind",
            Self::Ports => "ports",
            Self::Rtt => "rtt",
            Self::Port => "port",
            Self::Vlan => "vlan",
        }
    }
}

/// Видимые устройства: фильтр по подстроке (без учёта регистра) и сортировка;
/// при равенстве — по IP, чтобы порядок не прыгал.
pub fn view<'a>(
    hosts: impl Iterator<Item = &'a Host>,
    filter: &str,
    key: SortKey,
    asc: bool,
) -> Vec<Ipv4Addr> {
    let needle = filter.trim().to_lowercase();
    let mut v: Vec<&Host> = hosts.filter(|h| matches(h, &needle)).collect();
    v.sort_by(|a, b| compare(a, b, key, asc).then(a.ip.cmp(&b.ip)));
    v.iter().map(|h| h.ip).collect()
}

/// Слова для поиска по типу: подписи типов живут в .slint, а искать хочется по-русски.
/// Подпись типа для людей (инвентарь Zabbix, отчёты).
pub fn kind_title(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::ThisPc => "Этот компьютер",
        DeviceKind::Router => "Маршрутизатор",
        DeviceKind::Switch => "Коммутатор",
        DeviceKind::AccessPoint => "Точка доступа",
        DeviceKind::Hypervisor => "Гипервизор",
        DeviceKind::Server => "Сервер",
        DeviceKind::Nas => "Хранилище",
        DeviceKind::Pc => "Компьютер",
        DeviceKind::Phone => "Телефон",
        DeviceKind::Printer => "Принтер",
        DeviceKind::Camera => "Камера",
        DeviceKind::Recorder => "Регистратор",
        DeviceKind::LteCore => "Ядро LTE",
        DeviceKind::Enb => "Станция LTE",
        DeviceKind::LteUe => "LTE-абонент",
        DeviceKind::Media => "ТВ и медиа",
        DeviceKind::Iot => "Умный дом",
        DeviceKind::Unknown => "Неизвестно",
    }
}

fn kind_words(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::ThisPc => "этот компьютер this pc",
        DeviceKind::Router => "маршрутизатор роутер шлюз router",
        DeviceKind::Switch => "коммутатор свитч switch",
        DeviceKind::AccessPoint => "точка доступа wi-fi wifi ap access point",
        DeviceKind::Hypervisor => "гипервизор proxmox hypervisor",
        DeviceKind::Server => "сервер server",
        DeviceKind::Nas => "хранилище nas",
        DeviceKind::Pc => "компьютер pc",
        DeviceKind::Phone => "телефон phone",
        DeviceKind::Printer => "принтер printer",
        DeviceKind::Camera => "камера camera",
        DeviceKind::Recorder => "регистратор recorder nvr dvr камера camera",
        DeviceKind::LteCore => "ядро lte epc core open5gs",
        DeviceKind::Enb => "базовая станция lte enodeb enb",
        DeviceKind::LteUe => "абонент lte модем modem ue",
        DeviceKind::Media => "тв медиа media tv",
        DeviceKind::Iot => "умный дом iot",
        DeviceKind::Unknown => "неизвестно unknown",
    }
}

pub fn matches(h: &Host, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let mut hay = format!(
        "{} {} {} {} {} {} {}",
        h.ip,
        h.alias.as_deref().unwrap_or(""),
        h.hostname.as_deref().unwrap_or(""),
        h.netbios.as_deref().unwrap_or(""),
        h.vendor.as_deref().unwrap_or(""),
        h.mac.map(|m| m.to_string()).unwrap_or_default(),
        kind_words(h.kind),
    );
    for p in &h.ports {
        hay.push_str(&format!(" {p}"));
    }
    for i in &h.http {
        hay.push(' ');
        hay.push_str(i.title.as_deref().unwrap_or(""));
    }
    // Порт и VLAN по SNMP: «vlan 20», «ge-0/0/14», «каб. 214».
    if let Some(u) = &h.uplink {
        for part in [
            u.port.clone(),
            u.vlan.map(|v| format!("vlan {v} vlan{v}")),
            u.vlan_name.clone(),
            u.alias.clone(),
        ]
        .into_iter()
        .flatten()
        {
            hay.push(' ');
            hay.push_str(&part);
        }
    }
    hay.to_lowercase().contains(needle)
}

fn dir(ord: Ordering, asc: bool) -> Ordering {
    if asc { ord } else { ord.reverse() }
}

/// Пустые значения всегда в конце, в какую сторону ни сортируй.
fn opt_cmp<T: Ord>(a: Option<T>, b: Option<T>, asc: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => dir(a.cmp(&b), asc),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn port_key(h: &Host) -> Option<(std::net::Ipv4Addr, Vec<u64>, String)> {
    let u = h.uplink.as_ref()?;
    let name = u.port.clone()?;
    let nums = name
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|p| p.parse().ok())
        .collect();
    Some((u.parent, nums, name))
}

pub fn compare(a: &Host, b: &Host, key: SortKey, asc: bool) -> Ordering {
    match key {
        SortKey::Ip => dir(a.ip.cmp(&b.ip), asc),
        SortKey::Name => opt_cmp(
            a.display_name().map(str::to_lowercase),
            b.display_name().map(str::to_lowercase),
            asc,
        ),
        SortKey::Vendor => opt_cmp(a.vendor.as_deref(), b.vendor.as_deref(), asc),
        SortKey::Mac => opt_cmp(a.mac, b.mac, asc),
        SortKey::Kind => dir(a.kind.cmp(&b.kind), asc),
        // По возрастанию — сначала устройства, где открыто больше всего.
        SortKey::Ports => dir(b.ports.len().cmp(&a.ports.len()), asc),
        SortKey::Rtt => opt_cmp(
            a.rtt_ms.map(|r| (r * 100.0) as u64),
            b.rtt_ms.map(|r| (r * 100.0) as u64),
            asc,
        ),
        // Коммутатор, затем номер порта по-человечески: ge-0/0/2 раньше ge-0/0/10.
        SortKey::Port => opt_cmp(port_key(a), port_key(b), asc),
        SortKey::Vlan => opt_cmp(
            a.uplink.as_ref().and_then(|u| u.vlan),
            b.uplink.as_ref().and_then(|u| u.vlan),
            asc,
        ),
    }
}
