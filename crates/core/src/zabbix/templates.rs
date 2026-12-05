//! Шаблоны из стандартной поставки Zabbix (6.0 и новее называют их одинаково)
//! и иконки карты.

use crate::model::{DeviceKind, Host};

/// Шаблон и макросы, которые ему нужны.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateUse {
    pub name: &'static str,
    pub macros: &'static [&'static str],
    /// Без заполненных макросов шаблон данных не соберёт (пароль, токен).
    pub needs_secret: bool,
}

pub const ICMP: TemplateUse = TemplateUse {
    name: "ICMP Ping",
    macros: &[],
    needs_secret: false,
};
pub(super) const SNMP_MACROS: &[&str] = &["{$SNMP_COMMUNITY}"];

/// Шаблоны по тому, что известно об устройстве.
pub fn templates(h: &Host) -> Vec<TemplateUse> {
    let mut out = vec![ICMP];
    let vendor = h.vendor.as_deref().unwrap_or("").to_lowercase();
    // SNMP-шаблон — только тем, кто ответил по SNMP при скане: иначе в Zabbix
    // красная метка SNMP и шаблон без данных.
    if h.snmp {
        out.push(TemplateUse {
            name: if vendor.starts_with("cisco") {
                "Cisco IOS by SNMP"
            } else {
                "Network Generic Device by SNMP"
            },
            macros: SNMP_MACROS,
            needs_secret: false,
        });
    }
    // SNMP-шаблоны поставки уже содержат icmpping, icmppingloss, icmppingsec:
    // вместе с «ICMP Ping» импорт падает («Cannot inherit items with key "icmpping"»).
    if out.iter().any(|t| t.macros == SNMP_MACROS) {
        out.retain(|t| *t != ICMP);
    }
    if h.has_port(10050) {
        let windows = h.has_port(3389) || h.has_port(135) || h.netbios.is_some();
        out.push(TemplateUse {
            name: if windows {
                "Windows by Zabbix agent"
            } else {
                "Linux by Zabbix agent"
            },
            macros: &[],
            needs_secret: false,
        });
    }
    // Proxmox — только если найден сам (веб-интерфейс на 8006).
    if h.has_port(8006) {
        out.push(TemplateUse {
            name: "Proxmox VE by HTTP",
            macros: &["{$PVE.TOKEN.ID}", "{$PVE.TOKEN.SECRET}"],
            needs_secret: true,
        });
    }
    if h.kind == DeviceKind::Camera && vendor.contains("hikvision") {
        out.push(TemplateUse {
            name: "Hikvision camera by HTTP",
            macros: &["{$USER}", "{$PASSWORD}"],
            needs_secret: true,
        });
    }
    out
}

/// Иконка карты из стандартного набора изображений Zabbix (таблица images
/// поставки, одинакова в 6.0–8.0). Камеры там нет — камера идёт как
/// сетевое устройство; свою картинку можно загрузить в Zabbix и поменять на карте.
pub(super) fn icon(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Router => "Router_(64)",
        DeviceKind::Switch => "Switch_(64)",
        DeviceKind::Hypervisor | DeviceKind::Server => "Server_(64)",
        DeviceKind::Nas => "Disk_array_2D_(64)",
        DeviceKind::Pc | DeviceKind::ThisPc => "Workstation_(64)",
        DeviceKind::Printer => "Printer_(64)",
        DeviceKind::Phone => "Phone_(64)",
        _ => "Network_(64)",
    }
}

/// Все имена, которые может выдать [`icon`] — для проверки по списку поставки.
#[cfg(test)]
pub(super) const ICONS: &[&str] = &[
    "Router_(64)",
    "Switch_(64)",
    "Server_(64)",
    "Disk_array_2D_(64)",
    "Workstation_(64)",
    "Printer_(64)",
    "Phone_(64)",
    "Network_(64)",
    "Cloud_(64)",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn proxmox_only_on_8006() {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, 9), "eth0");
        h.kind = DeviceKind::Hypervisor;
        h.ports = vec![22, 8006, 10050];
        let t: Vec<_> = templates(&h).iter().map(|t| t.name).collect();
        assert_eq!(
            t,
            vec!["ICMP Ping", "Linux by Zabbix agent", "Proxmox VE by HTTP"]
        );
        h.ports = vec![22];
        assert_eq!(templates(&h), vec![ICMP]);
    }
}
