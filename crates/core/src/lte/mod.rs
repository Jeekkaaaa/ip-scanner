//! Частная сеть LTE: ядро (EPC), базовые станции (eNodeB) и абоненты.
//! Тип по производителю, заголовку веб-страницы и имени; пул абонентов ядра —
//! подсказкой в боковой колонке, как подсети роутеров.

use std::net::Ipv4Addr;

pub mod info;
pub mod mbn;
pub mod modem;
pub mod snmp;
pub mod web;

pub use info::{Info, Origin};

use crate::model::{DeviceKind, Host};
use crate::snmp::routes::{RouterNet, Source};

/// Слова ядра в заголовке веб-страницы: Open5GS WebUI, Magma NMS, Attocore,
/// Baicells OMC (CloudCore).
const CORE_WEB: &[&str] = &[
    "open5gs",
    "nextepc",
    "magma nms",
    "magma orc8r",
    "attocore",
    "baicells omc",
    "cloudcore",
    "lte core",
    "evolved packet core",
];
/// Имена ядра целиком (без цифр в конце): «epc-01», «mme1», «agw».
const CORE_NAMES: &[&str] = &["epc", "mme", "open5gs", "magma", "agw", "hss"];

/// Базовые станции делают в основном они.
const ENB_VENDORS: &[&str] = &["baicells", "airspan"];
/// Nokia, Huawei, Ericsson, ZTE делают и станции, и всё остальное: станция
/// у них только по словам.
const ENB_WEB: &[&str] = &[
    "enodeb",
    "e-nodeb",
    "small cell",
    "smallcell",
    "femto",
    "flexi zone",
    "airscale",
    "baseband",
    "base station",
    "базовая станция",
];
const ENB_NAMES: &[&str] = &["enb", "enodeb", "bts", "cell"];

/// Модемы и LTE-роутеры: не шлюз от них — абонент.
const UE_VENDORS: &[&str] = &[
    "teltonika",
    "sierra wireless",
    "quectel",
    "simcom",
    "fibocom",
    "telit",
];
const UE_WEB: &[&str] = &[
    "teltonika",
    "rutx",
    "rut2",
    "rut9",
    "lte cpe",
    "4g cpe",
    "lte router",
    "4g router",
    "hilink",
    "mobile wifi",
    "mobile broadband",
    "zte mf",
];
const UE_NAMES: &[&str] = &["lte", "rut", "modem"];

/// Подсеть абонентов Open5GS из коробки (ogstun 10.45.0.1/16): первые адреса
/// раздаются с начала, поэтому подсказываем /24.
pub const OPEN5GS_POOL: (Ipv4Addr, u8) = (Ipv4Addr::new(10, 45, 0, 0), 24);

fn has_any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| text.contains(n))
}

/// Слово имени целиком: «epc-01» → «epc», «enb2» → «enb».
fn has_name(names: &str, words: &[&str]) -> bool {
    names
        .split(|c: char| !c.is_alphanumeric())
        .map(|t| t.trim_end_matches(|c: char| c.is_ascii_digit()))
        .any(|t| words.contains(&t))
}

/// Тип LTE, если признаки есть. `web` и `names` — в нижнем регистре.
pub fn kind(h: &Host, vendor: &str, web: &str, names: &str) -> Option<DeviceKind> {
    if has_any(web, CORE_WEB) || has_name(names, CORE_NAMES) {
        return Some(DeviceKind::LteCore);
    }
    let enb_words = has_any(web, ENB_WEB) || has_name(names, ENB_NAMES);
    if enb_words && !h.is_gateway {
        return Some(DeviceKind::Enb);
    }
    let ue = has_any(vendor, UE_VENDORS) || has_any(web, UE_WEB) || has_name(names, UE_NAMES);
    if has_any(vendor, ENB_VENDORS) && !ue && !h.is_gateway {
        return Some(DeviceKind::Enb);
    }
    if ue && !h.is_gateway {
        return Some(DeviceKind::LteUe);
    }
    None
}

/// Ядро Open5GS: у него известный пул по умолчанию.
fn is_open5gs(h: &Host) -> bool {
    h.http.iter().any(|i| {
        [i.title.as_deref(), i.server.as_deref()]
            .into_iter()
            .flatten()
            .any(|t| t.to_lowercase().contains("open5gs"))
    })
}

/// Подсети роутеров с пулами абонентов: подсеть у ядра LTE — пул, а у ядра
/// Open5GS без SNMP — его пул по умолчанию.
pub fn with_pools<'a>(
    found: &[RouterNet],
    hosts: impl IntoIterator<Item = &'a Host>,
) -> Vec<RouterNet> {
    let cores: Vec<&Host> = hosts
        .into_iter()
        .filter(|h| h.kind == DeviceKind::LteCore && !h.offline)
        .collect();
    let mut out: Vec<RouterNet> = found
        .iter()
        .cloned()
        .map(|mut f| {
            if cores.iter().any(|c| c.ip == f.router) {
                f.source = Source::Pool;
            }
            f
        })
        .collect();
    for c in cores.iter().filter(|c| is_open5gs(c)) {
        if !out.iter().any(|f| f.router == c.ip) {
            out.push(RouterNet {
                net: OPEN5GS_POOL.0,
                prefix: OPEN5GS_POOL.1,
                router: c.ip,
                source: Source::PoolDefault,
                arp: 0,
            });
        }
    }
    out
}

/// Ветка LTE на карте: ядро → станции → абоненты. Только когда ядро (или
/// станция) одно: из нескольких по адресу не понять, чьи абоненты.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Branch {
    core: Option<Ipv4Addr>,
    enb: Option<Ipv4Addr>,
}

impl Branch {
    pub fn new<'a>(hosts: impl IntoIterator<Item = &'a Host>) -> Self {
        let (mut cores, mut enbs) = (Vec::new(), Vec::new());
        for h in hosts.into_iter().filter(|h| !h.offline) {
            match h.kind {
                DeviceKind::LteCore => cores.push(h.ip),
                DeviceKind::Enb => enbs.push(h.ip),
                _ => {}
            }
        }
        Self {
            core: (cores.len() == 1).then(|| cores[0]),
            enb: (enbs.len() == 1).then(|| enbs[0]),
        }
    }

    /// Родитель на карте для устройства этого типа.
    pub fn parent(&self, kind: DeviceKind) -> Option<Ipv4Addr> {
        match kind {
            DeviceKind::Enb => self.core,
            DeviceKind::LteUe => self.enb.or(self.core),
            _ => None,
        }
    }

    /// Диапазон абонентов: в нём есть LTE-абонент или он внутри пула
    /// Open5GS по умолчанию (10.45.0.0/16), а ядро найдено.
    pub fn is_subscriber_net(&self, net: &crate::model::NetworkInfo, hosts: &[Host]) -> bool {
        if !net.is_routed() || self.parent(DeviceKind::LteUe).is_none() {
            return false;
        }
        let ue = hosts
            .iter()
            .any(|h| h.network_id == net.id && h.kind == DeviceKind::LteUe);
        let o = net.addr.octets();
        ue || (self.core.is_some() && o[0] == 10 && o[1] == 45 && net.prefix >= 16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::classify;
    use crate::model::HttpInfo;

    fn host(last: u8) -> Host {
        let mut h = Host::new(Ipv4Addr::new(192, 168, 10, last), "eth0");
        h.complete = true;
        h
    }

    fn titled(last: u8, port: u16, title: &str) -> Host {
        let mut h = host(last);
        h.ports = vec![22, port];
        h.http = vec![HttpInfo {
            port,
            title: Some(title.into()),
            server: None,
        }];
        h
    }

    #[test]
    fn core_by_web_title_and_name() {
        assert_eq!(
            classify(&titled(70, 3000, "Open5GS WebUI")),
            DeviceKind::LteCore
        );
        let mut h = host(71);
        h.ports = vec![22];
        h.hostname = Some("epc-01.lan".into());
        assert_eq!(classify(&h), DeviceKind::LteCore);
        // Слово внутри другого не считается: «epcot» — не ядро.
        h.hostname = Some("epcot".into());
        assert_eq!(classify(&h), DeviceKind::Server);
    }

    #[test]
    fn stations_by_vendor_and_words() {
        let mut h = host(72);
        h.vendor = Some("Baicells Technologies".into());
        h.ports = vec![22, 80, 443];
        assert_eq!(classify(&h), DeviceKind::Enb);
        // Nokia сама по себе — не станция, со словом «AirScale» — станция.
        let mut n = titled(73, 443, "Nokia WebEM");
        n.vendor = Some("Nokia".into());
        assert_ne!(classify(&n), DeviceKind::Enb);
        n.http[0].title = Some("Nokia AirScale BTS".into());
        assert_eq!(classify(&n), DeviceKind::Enb);
    }

    #[test]
    fn subscribers_but_not_the_gateway() {
        let mut h = host(74);
        h.vendor = Some("Teltonika".into());
        h.ports = vec![22, 80, 443];
        assert_eq!(classify(&h), DeviceKind::LteUe);
        // Teltonika шлюзом офиса — это роутер.
        h.is_gateway = true;
        assert_eq!(classify(&h), DeviceKind::Router);
        let cpe = titled(75, 80, "HUAWEI LTE CPE B315");
        assert_eq!(classify(&cpe), DeviceKind::LteUe);
    }

    fn core(title: &str) -> Host {
        let mut h = titled(70, 3000, title);
        h.kind = DeviceKind::LteCore;
        h
    }

    #[test]
    fn open5gs_suggests_default_pool() {
        let c = core("Open5GS WebUI");
        let s = with_pools(&[], [&c]);
        assert_eq!(s.len(), 1);
        assert_eq!(
            (s[0].cidr(), s[0].source, s[0].router),
            ("10.45.0.0/24".to_string(), Source::PoolDefault, c.ip)
        );
        // Другое ядро без SNMP — гадать не о чем.
        assert!(with_pools(&[], [&core("Magma NMS")]).is_empty());
    }

    #[test]
    fn core_subnets_become_pools() {
        let c = core("Open5GS WebUI");
        let other = Ipv4Addr::new(192, 168, 10, 1);
        let found = [
            RouterNet {
                net: Ipv4Addr::new(10, 46, 0, 0),
                prefix: 16,
                router: c.ip,
                source: Source::Iface,
                arp: 3,
            },
            RouterNet {
                net: Ipv4Addr::new(10, 20, 0, 0),
                prefix: 24,
                router: other,
                source: Source::Route,
                arp: 0,
            },
        ];
        let s = with_pools(&found, [&c]);
        // Пул из SNMP есть — пул по умолчанию не нужен.
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].source, Source::Pool);
        assert_eq!(s[1].source, Source::Route);
    }
}
