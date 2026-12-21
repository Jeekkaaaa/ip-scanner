//! Угадываем тип устройства по признакам: роль в сети, производитель, порты,
//! заголовок веб-страницы, баннер SSH, TTL. Правила идут от самых надёжных.

use crate::model::{DeviceKind, Host};

const ROUTER_VENDORS: &[&str] = &[
    "mikrotik",
    "routerboard",
    "tp-link",
    "netgear",
    "zyxel",
    "keenetic",
    "d-link",
    "asustek",
    "huawei",
    "tenda",
    "mercusys",
    "openwrt",
    "fortinet",
];
/// Делают в основном точки доступа: не шлюз от них — почти всегда точка.
const AP_VENDORS: &[&str] = &["ubiquiti", "aruba", "ruckus", "cambium"];
/// Делают в основном коммутаторы.
const SWITCH_VENDORS: &[&str] = &[
    "cisco",
    "juniper",
    "eltex",
    "extreme networks",
    "allied telesis",
];
/// Слова в имени и заголовке веб-страницы.
const AP_WORDS: &[&str] = &[
    "access point",
    "accesspoint",
    "точка доступа",
    "uap-",
    "u6-",
    "u7-",
    "omada eap",
    "eap2",
    "eap6",
    "eap7",
    "cap ac",
    "wap ac",
    "aruba instant",
    "unleashed",
];
const SWITCH_WORDS: &[&str] = &[
    "switch",
    "коммутатор",
    "usw-",
    "crs1",
    "crs3",
    "css3",
    "css6",
    "jetstream",
    "tl-sg",
    "prosafe",
    "catalyst",
    "procurve",
    "jetnet",
    "korenix",
];
/// Блок OUI Korenix (коммутаторы JetNet). В базе OUI он записан на Beijer Electronics,
/// купившую Korenix, но у Beijer есть и другой блок (00:50:6C, панели HMI), поэтому
/// сверяем префикс MAC, а не строку производителя.
const KORENIX_OUI: [u8; 3] = [0x00, 0x12, 0x77];
const NAS_VENDORS: &[&str] = &[
    "synology",
    "qnap",
    "western digital",
    "buffalo",
    "asustor",
    "terramaster",
];
const PRINTER_VENDORS: &[&str] = &[
    "hewlett packard",
    "hp inc",
    "canon",
    "epson",
    "seiko epson",
    "brother",
    "kyocera",
    "xerox",
    "ricoh",
    "lexmark",
    "pantum",
];
const CAMERA_VENDORS: &[&str] = &[
    "hikvision",
    "dahua",
    "axis comm",
    "uniview",
    "reolink",
    "hanwha",
    "vivotek",
    "milesight",
    "ezviz",
    "tvt digital",
];
const PHONE_VENDORS: &[&str] = &[
    "apple",
    "samsung",
    "xiaomi",
    "oneplus",
    "oppo",
    "vivo mobile",
    "realme",
    "honor",
    "google",
];
const MEDIA_VENDORS: &[&str] = &[
    "sonos",
    "roku",
    "lg electronics",
    "sony",
    "philips",
    "hisense",
    "tcl",
    "amazon",
];
const IOT_VENDORS: &[&str] = &[
    "espressif",
    "tuya",
    "shelly",
    "sonoff",
    "itead",
    "raspberry",
    "silicon labs",
    "nordic",
];
const PC_VENDORS: &[&str] = &[
    "intel",
    "dell",
    "lenovo",
    "micro-star",
    "gigabyte",
    "asrock",
    "realtek",
    "liteon",
];
const HYPERVISOR_MAC_VENDORS: &[&str] = &["proxmox", "vmware", "qemu", "xensource", "microsoft"];

fn has_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| text.contains(n))
}

pub fn classify(h: &Host) -> DeviceKind {
    if h.is_self {
        return DeviceKind::ThisPc;
    }
    // Ответила на поиск ONVIF или RTSP — камера или регистратор, не гадаем.
    if let Some(c) = &h.camera {
        return if c.recorder {
            DeviceKind::Recorder
        } else {
            DeviceKind::Camera
        };
    }

    let vendor = h.vendor.as_deref().unwrap_or("").to_lowercase();
    let web: String = h
        .http
        .iter()
        .flat_map(|i| [i.title.as_deref(), i.server.as_deref()])
        .chain([h.upnp.as_deref()])
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let ssh = h.ssh_banner.as_deref().unwrap_or("").to_lowercase();
    let names = format!(
        "{web} {} {}",
        h.hostname.as_deref().unwrap_or(""),
        h.netbios.as_deref().unwrap_or("")
    )
    .to_lowercase();
    let p = |port| h.has_port(port);

    // Сигнатуры, которые почти не врут.
    if p(8006) || web.contains("proxmox") {
        return DeviceKind::Hypervisor;
    }
    if web.contains("esxi") || web.contains("vmware") {
        return DeviceKind::Hypervisor;
    }
    // До роутеров: Teltonika отвечает страницей OpenWrt (LuCI).
    if let Some(k) = crate::lte::kind(h, &vendor, &web, &names) {
        return k;
    }
    if !h.is_gateway && has_any(&names, AP_WORDS) {
        return DeviceKind::AccessPoint;
    }
    if !h.is_gateway && has_any(&names, SWITCH_WORDS) {
        return DeviceKind::Switch;
    }
    if p(8291)
        || web.contains("routeros")
        || web.contains("mikrotik")
        || web.contains("openwrt")
        || web.contains("luci")
    {
        return DeviceKind::Router;
    }
    if has_any(
        &web,
        &[
            "synology",
            "diskstation",
            "qnap",
            "truenas",
            "openmediavault",
            "unraid",
        ],
    ) {
        return DeviceKind::Nas;
    }
    if p(9100) || p(515) || (p(631) && !p(22)) || has_any(&vendor, PRINTER_VENDORS) {
        return DeviceKind::Printer;
    }
    if p(554)
        || has_any(&vendor, CAMERA_VENDORS)
        || has_any(&web, &["hikvision", "dvr", "nvr", "ipcam", "webcam"])
    {
        if has_any(&web, &["nvr", "dvr", "xvr"]) {
            return DeviceKind::Recorder;
        }
        return DeviceKind::Camera;
    }
    if h.is_gateway || (has_any(&vendor, ROUTER_VENDORS) && (p(80) || p(443) || p(53))) {
        return DeviceKind::Router;
    }
    let managed = p(80) || p(443) || p(22) || p(23);
    if has_any(&vendor, AP_VENDORS) && managed {
        return DeviceKind::AccessPoint;
    }
    let korenix = h.mac.is_some_and(|m| m.0[..3] == KORENIX_OUI);
    if (has_any(&vendor, SWITCH_VENDORS) || korenix) && managed {
        return DeviceKind::Switch;
    }
    if has_any(&vendor, NAS_VENDORS) {
        return DeviceKind::Nas;
    }
    if p(62078) {
        return DeviceKind::Phone;
    }
    if p(3389) || (p(135) && p(445)) {
        return DeviceKind::Pc;
    }
    if has_any(&vendor, IOT_VENDORS) || p(1883) {
        return DeviceKind::Iot;
    }
    if has_any(&vendor, MEDIA_VENDORS) && h.ports.iter().all(|p| *p != 22) {
        return DeviceKind::Media;
    }
    if p(22) || has_any(&ssh, &["openssh", "dropbear"]) {
        // Виртуальная сетевая карта — это чаще всего контейнер или ВМ, то есть сервер.
        return DeviceKind::Server;
    }
    if has_any(&vendor, HYPERVISOR_MAC_VENDORS) {
        return DeviceKind::Server;
    }
    if has_any(&vendor, PHONE_VENDORS) || (h.private_mac() && h.ports.is_empty()) {
        return DeviceKind::Phone;
    }
    if has_any(&vendor, PC_VENDORS) || p(445) || p(139) {
        return DeviceKind::Pc;
    }
    DeviceKind::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HttpInfo;
    use std::net::Ipv4Addr;

    fn host() -> Host {
        Host::new(Ipv4Addr::new(10, 0, 0, 2), "n")
    }

    #[test]
    fn proxmox_by_port() {
        let mut h = host();
        h.ports = vec![22, 8006];
        assert_eq!(classify(&h), DeviceKind::Hypervisor);
    }

    #[test]
    fn gateway_is_router() {
        let mut h = host();
        h.is_gateway = true;
        assert_eq!(classify(&h), DeviceKind::Router);
    }

    #[test]
    fn printer_by_jetdirect() {
        let mut h = host();
        h.ports = vec![80, 9100];
        assert_eq!(classify(&h), DeviceKind::Printer);
    }

    #[test]
    fn nas_by_title() {
        let mut h = host();
        h.ports = vec![5000];
        h.http = vec![HttpInfo {
            port: 5000,
            title: Some("Synology DiskStation".into()),
            server: None,
        }];
        assert_eq!(classify(&h), DeviceKind::Nas);
    }

    #[test]
    fn random_mac_without_ports_is_phone() {
        let mut h = host();
        h.mac = Some(crate::mac::Mac([0xDA, 1, 2, 3, 4, 5]));
        assert_eq!(classify(&h), DeviceKind::Phone);
    }

    #[test]
    fn network_gear_by_name_and_vendor() {
        let mut h = host();
        h.ports = vec![80];
        h.hostname = Some("usw-lite-8.lan".into());
        assert_eq!(classify(&h), DeviceKind::Switch);

        let mut h = host();
        h.ports = vec![443];
        h.vendor = Some("Ubiquiti Inc".into());
        assert_eq!(classify(&h), DeviceKind::AccessPoint);

        // Шлюз остаётся маршрутизатором, даже если в имени есть «switch».
        let mut h = host();
        h.is_gateway = true;
        h.hostname = Some("switch-core".into());
        assert_eq!(classify(&h), DeviceKind::Router);
    }

    #[test]
    fn korenix_is_switch_despite_ssh() {
        // По MAC из блока Korenix: SSH открыт, но это коммутатор.
        let mut h = Host::new(Ipv4Addr::new(192, 0, 2, 10), "n");
        h.ports = vec![22, 23, 80];
        h.mac = Some(crate::mac::Mac([0x00, 0x12, 0x77, 0x01, 0x02, 0x03]));
        h.vendor = Some("Beijer Electronics".into());
        assert_eq!(classify(&h), DeviceKind::Switch);

        // По имени модели в заголовке веб-страницы.
        let mut h = Host::new(Ipv4Addr::new(192, 0, 2, 11), "n");
        h.ports = vec![22];
        h.http = vec![HttpInfo {
            port: 80,
            title: Some("JetNet5210GP-2C".into()),
            server: None,
        }];
        assert_eq!(classify(&h), DeviceKind::Switch);

        // Другой блок Beijer (панели HMI) коммутатором не считается.
        let mut h = Host::new(Ipv4Addr::new(192, 0, 2, 12), "n");
        h.ports = vec![22];
        h.mac = Some(crate::mac::Mac([0x00, 0x50, 0x6C, 0x01, 0x02, 0x03]));
        h.vendor = Some("Beijer Electronics Products".into());
        assert_eq!(classify(&h), DeviceKind::Server);
    }

    #[test]
    fn linux_box_is_server() {
        let mut h = host();
        h.ports = vec![22];
        assert_eq!(classify(&h), DeviceKind::Server);
    }
}
