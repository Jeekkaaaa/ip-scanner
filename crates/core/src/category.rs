//! Категории устройств для людей: «Коммутаторы», «Камеры», «Wi-Fi устройства».
//! По ним группируется найденное в боковой колонке и заводятся группы в Zabbix.

use crate::model::{DeviceKind, Host};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Routers,
    Switches,
    AccessPoints,
    Wifi,
    Cameras,
    /// Частная сеть LTE: ядро, станции, абоненты.
    Lte,
    Servers,
    Computers,
    Printers,
    Home,
    Unknown,
}

pub const ALL: [Category; 11] = [
    Category::Routers,
    Category::Switches,
    Category::AccessPoints,
    Category::Wifi,
    Category::Cameras,
    Category::Lte,
    Category::Servers,
    Category::Computers,
    Category::Printers,
    Category::Home,
    Category::Unknown,
];

impl Category {
    pub fn key(self) -> &'static str {
        match self {
            Self::Routers => "routers",
            Self::Switches => "switches",
            Self::AccessPoints => "access-points",
            Self::Wifi => "wifi",
            Self::Cameras => "cameras",
            Self::Lte => "lte",
            Self::Servers => "servers",
            Self::Computers => "computers",
            Self::Printers => "printers",
            Self::Home => "home",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        ALL.into_iter().find(|c| c.key() == s)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Routers => "Маршрутизаторы",
            Self::Switches => "Коммутаторы",
            Self::AccessPoints => "Точки доступа",
            Self::Wifi => "Wi-Fi устройства",
            Self::Cameras => "Камеры",
            Self::Lte => "LTE",
            Self::Servers => "Серверы и ВМ",
            Self::Computers => "Компьютеры",
            Self::Printers => "Принтеры",
            Self::Home => "Умный дом и ТВ",
            Self::Unknown => "Неизвестные",
        }
    }

    /// Что по умолчанию заводить в мониторинг: телефоны, Wi-Fi-клиенты и
    /// умный дом приходят и уходят — их нет.
    pub fn monitored_by_default(self) -> bool {
        !matches!(self, Self::Wifi | Self::Home | Self::Unknown)
    }
}

/// Категория устройства. `behind_ap` — устройство висит на точке доступа
/// (по SNMP: привязка без порта к точке).
pub fn of(h: &Host, behind_ap: bool) -> Category {
    match h.kind {
        DeviceKind::Router => Category::Routers,
        DeviceKind::Switch => Category::Switches,
        DeviceKind::AccessPoint => Category::AccessPoints,
        DeviceKind::Camera | DeviceKind::Recorder => Category::Cameras,
        DeviceKind::LteCore | DeviceKind::Enb | DeviceKind::LteUe => Category::Lte,
        DeviceKind::Hypervisor | DeviceKind::Server | DeviceKind::Nas => Category::Servers,
        DeviceKind::Pc | DeviceKind::ThisPc => Category::Computers,
        DeviceKind::Printer => Category::Printers,
        DeviceKind::Phone => Category::Wifi,
        _ if behind_ap || h.private_mac() => Category::Wifi,
        DeviceKind::Iot | DeviceKind::Media => Category::Home,
        DeviceKind::Unknown => Category::Unknown,
    }
}

/// Устройство висит на точке доступа: привязка по SNMP без порта к точке.
pub fn behind_ap<'a>(h: &Host, get: impl Fn(std::net::Ipv4Addr) -> Option<&'a Host>) -> bool {
    h.uplink.as_ref().is_some_and(|u| {
        u.port.is_none() && get(u.parent).is_some_and(|p| p.kind == DeviceKind::AccessPoint)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn categories() {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, 2), "eth0");
        h.kind = DeviceKind::Switch;
        assert_eq!(of(&h, false), Category::Switches);
        h.kind = DeviceKind::Iot;
        assert_eq!(of(&h, false), Category::Home);
        assert_eq!(of(&h, true), Category::Wifi);
        assert!(!Category::Wifi.monitored_by_default());
        assert_eq!(Category::parse("cameras"), Some(Category::Cameras));
    }
}
