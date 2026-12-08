//! Что программа знает о сети и устройствах.

use std::net::Ipv4Addr;

use crate::mac::Mac;

/// Сеть, к которой подключён компьютер (один IPv4-адрес на интерфейсе).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NetworkInfo {
    /// Устойчивый ключ: имя интерфейса и адрес.
    pub id: String,
    /// Понятное имя интерфейса: «Ethernet», «Wi-Fi».
    pub name: String,
    pub addr: Ipv4Addr,
    pub prefix: u8,
    pub mac: Option<Mac>,
    pub gateway: Option<Ipv4Addr>,
    pub gateway_mac: Option<Mac>,
    pub dns: Vec<Ipv4Addr>,
    /// Через этот интерфейс идёт маршрут по умолчанию.
    pub is_default: bool,
    /// Индекс интерфейса в системе — нужен ARP-запросу Windows. Ноль — диапазон,
    /// добавленный вручную ([`NetworkInfo::range`]): он за роутером, ARP туда не ходит.
    pub if_index: u32,
}

/// Больше /20 (4094 адреса) за раз не сканируем: остальное — диапазоном вручную.
pub const MAX_PREFIX_SPAN: u8 = 20;

/// Меньше /16 диапазоном не добавляем: это уже не «сеть за VPN», а пол-интернета.
pub const MIN_RANGE_PREFIX: u8 = 16;

impl NetworkInfo {
    /// Диапазон, к которому компьютер не подключён напрямую (за роутером, VPN):
    /// `10.10.0.0/24` или один адрес `10.10.0.5`.
    pub fn range(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (ip, prefix) = match text.split_once('/') {
            Some((ip, p)) => (
                ip,
                p.parse::<u8>()
                    .map_err(|_| format!("не число после «/»: {p}"))?,
            ),
            None => (text, 32),
        };
        let ip: Ipv4Addr = ip.parse().map_err(|_| format!("не адрес: {ip}"))?;
        if prefix > 32 {
            return Err(format!("префикс больше 32: {prefix}"));
        }
        if prefix < MIN_RANGE_PREFIX {
            return Err(format!(
                "слишком большой диапазон, нужно /{MIN_RANGE_PREFIX} и меньше"
            ));
        }
        let net = Ipv4Addr::from(u32::from(ip) & mask(prefix));
        let addr = if prefix >= 31 { ip } else { net };
        let cidr = format!("{net}/{prefix}");
        Ok(Self {
            id: format!("range:{cidr}"),
            name: cidr,
            addr,
            prefix,
            mac: None,
            gateway: None,
            gateway_mac: None,
            dns: vec![],
            is_default: false,
            if_index: 0,
        })
    }

    /// Диапазон, добавленный вручную, а не сеть на интерфейсе компьютера.
    pub fn is_routed(&self) -> bool {
        self.if_index == 0
    }

    pub fn network(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(self.addr) & mask(self.prefix))
    }

    /// Ключ сети для ручной разводки: MAC шлюза, без него — подсеть. В отличие
    /// от `id` не меняется, если компьютер получил другой адрес по DHCP, и не
    /// путает две разные сети 192.168.1.0/24 в разных местах.
    pub fn wiring_key(&self) -> String {
        match self.gateway_mac {
            Some(m) => format!("gw:{m}"),
            None => format!("cidr:{}", self.cidr()),
        }
    }

    pub fn cidr(&self) -> String {
        format!("{}/{}", self.network(), self.prefix)
    }

    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        u32::from(ip) & mask(self.prefix) == u32::from(self.network())
    }

    /// Адреса для скана. Своя слишком большая сеть урезается до /20 вокруг
    /// своего адреса; диапазон, добавленный вручную (от /16), — целиком.
    pub fn scan_targets(&self) -> Vec<Ipv4Addr> {
        let prefix = if self.is_routed() {
            self.prefix
        } else {
            self.prefix.max(MAX_PREFIX_SPAN)
        };
        if prefix >= 31 {
            if !self.is_routed() {
                return vec![];
            }
            let base = u32::from(self.addr) & mask(prefix);
            return (0..(1u32 << (32 - prefix)))
                .map(|i| Ipv4Addr::from(base + i))
                .collect();
        }
        let base = u32::from(self.addr) & mask(prefix);
        let size = 1u32 << (32 - prefix);
        (1..size - 1).map(|i| Ipv4Addr::from(base + i)).collect()
    }

    pub fn is_truncated(&self) -> bool {
        !self.is_routed() && self.prefix < MAX_PREFIX_SPAN
    }
}

fn mask(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(prefix))
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum DeviceKind {
    ThisPc,
    Router,
    Switch,
    AccessPoint,
    Hypervisor,
    Server,
    Nas,
    Pc,
    Phone,
    Printer,
    Camera,
    /// Регистратор камер (NVR/DVR).
    Recorder,
    /// Ядро частной сети LTE (EPC): Open5GS, Magma, Attocore.
    LteCore,
    /// Станция LTE (eNodeB).
    Enb,
    /// Абонент LTE: роутер или модем с SIM.
    LteUe,
    Media,
    Iot,
    Unknown,
}

impl DeviceKind {
    /// Сетевое оборудование: за ним на карте могут стоять другие устройства.
    pub fn is_network_gear(self) -> bool {
        matches!(self, Self::Router | Self::Switch | Self::AccessPoint)
    }

    /// Ядро, станция или абонент частной сети LTE.
    pub fn is_lte(self) -> bool {
        matches!(self, Self::LteCore | Self::Enb | Self::LteUe)
    }

    /// Ключ для интерфейса (иконка, подпись).
    pub fn key(self) -> &'static str {
        match self {
            Self::ThisPc => "this-pc",
            Self::Router => "router",
            Self::Switch => "switch",
            Self::AccessPoint => "ap",
            Self::Hypervisor => "hypervisor",
            Self::Server => "server",
            Self::Nas => "nas",
            Self::Pc => "pc",
            Self::Phone => "phone",
            Self::Printer => "printer",
            Self::Camera => "camera",
            Self::Recorder => "recorder",
            Self::LteCore => "lte-core",
            Self::Enb => "enb",
            Self::LteUe => "lte",
            Self::Media => "media",
            Self::Iot => "iot",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HttpInfo {
    pub port: u16,
    pub title: Option<String>,
    pub server: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PingReply {
    pub rtt_ms: f32,
    pub ttl: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Host {
    pub ip: Ipv4Addr,
    pub network_id: String,
    pub mac: Option<Mac>,
    pub vendor: Option<String>,
    pub hostname: Option<String>,
    pub netbios: Option<String>,
    pub rtt_ms: Option<f32>,
    pub ttl: Option<u8>,
    pub ports: Vec<u16>,
    pub http: Vec<HttpInfo>,
    pub ssh_banner: Option<String>,
    pub kind: DeviceKind,
    pub is_self: bool,
    pub is_gateway: bool,
    pub is_dns: bool,
    /// Сбор подробностей (имя, порты) закончен.
    pub complete: bool,
    /// Своё название от пользователя ([`crate::notes::Notes`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// Тип задан пользователем, а не угадан.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kind_set: bool,
    /// Из истории: был в этой сети раньше, сейчас не ответил.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub offline: bool,
    /// Появился в этом скане впервые (по истории).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_new: bool,
    /// Коммутатор и порт, к которому подключено (по SNMP).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink: Option<crate::snmp::Uplink>,
    /// У коммутатора — его порты (по SNMP).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panel: Vec<crate::snmp::PortInfo>,
    /// Что о нём знает Proxmox (имя, номер, узел).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pve: Option<crate::pve::Info>,
    /// Ответил по SNMP при последнем опросе.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub snmp: bool,
    /// Камера или регистратор: ONVIF, RTSP, марка и модель.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<crate::camera::CamInfo>,
    /// `SERVER` из объявления SSDP (UPnP): «Linux UPnP/1.0 Sonos/80.1».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upnp: Option<String>,
    /// LTE: у абонента — сеть, сигнал, SIM; у ядра — сколько на связи.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lte: Option<crate::lte::Info>,
}

/// Заголовок страницы, который годится в имя: не заглушка загрузки и не
/// страница по умолчанию веб-сервера («Loading...», «Welcome to nginx!»).
pub fn useful_title(t: &str) -> bool {
    let t = t.trim().trim_end_matches(['.', '…', '!']).to_lowercase();
    const STUBS: [&str; 14] = [
        "loading",
        "opening",
        "please wait",
        "redirect",
        "redirecting",
        "welcome to nginx",
        "apache2 ubuntu default page: it works",
        "apache2 debian default page: it works",
        "it works",
        "index of /",
        "document",
        "untitled",
        "login",
        "404 not found",
    ];
    // «502 Bad Gateway», «403 Forbidden» — страница ошибки, а не имя.
    let http_error = t.chars().count() >= 3 && t.chars().take(3).all(|c| c.is_ascii_digit());
    t.chars().count() > 1 && !STUBS.contains(&t.as_str()) && !http_error
}

impl Host {
    pub fn new(ip: Ipv4Addr, network_id: impl Into<String>) -> Self {
        Self {
            ip,
            network_id: network_id.into(),
            mac: None,
            vendor: None,
            hostname: None,
            netbios: None,
            rtt_ms: None,
            ttl: None,
            ports: vec![],
            http: vec![],
            ssh_banner: None,
            kind: DeviceKind::Unknown,
            is_self: false,
            is_gateway: false,
            is_dns: false,
            complete: false,
            alias: None,
            kind_set: false,
            offline: false,
            is_new: false,
            uplink: None,
            panel: vec![],
            snmp: false,
            pve: None,
            camera: None,
            upnp: None,
            lte: None,
        }
    }

    /// Случайный (локальный) MAC — производителя не узнать.
    pub fn private_mac(&self) -> bool {
        self.mac.is_some_and(|m| m.is_locally_administered())
    }

    /// Ключ устройства для заметок и разводки: MAC переживает смену адреса
    /// по DHCP, IP — запасной.
    pub fn key(&self) -> String {
        match self.mac {
            Some(m) => format!("mac:{m}"),
            None => format!("ip:{}", self.ip),
        }
    }

    /// Имя для таблицы и карты: своё, DNS или mDNS, NetBIOS, заголовок веб-страницы,
    /// модель камеры из ONVIF.
    pub fn display_name(&self) -> Option<&str> {
        // Имя из Proxmox — его дал администратор, оно точнее DNS.
        self.alias
            .as_deref()
            .or(self
                .pve
                .as_ref()
                .map(|p| p.name.as_str())
                .filter(|n| !n.is_empty()))
            .or(self.hostname.as_deref())
            .or(self.netbios.as_deref())
            .or_else(|| {
                self.http
                    .iter()
                    .find_map(|h| h.title.as_deref().filter(|t| useful_title(t)))
            })
            .or_else(|| self.camera.as_ref().and_then(|c| c.model.as_deref()))
    }

    /// Платформа виртуализации, если MAC из блока гипервизора: Proxmox, VMware…
    /// У самого гипервизора мост тоже может получить такой MAC (Proxmox 8 так
    /// делает с vmbr0), поэтому гипервизор виртуальным не считаем.
    pub fn virtual_platform(&self) -> Option<&'static str> {
        if self.kind == DeviceKind::Hypervisor {
            return None;
        }
        self.mac.as_ref().and_then(crate::virt::platform)
    }

    pub fn has_port(&self, port: u16) -> bool {
        self.ports.contains(&port)
    }

    /// Адрес веб-интерфейса: https важнее http, стандартные порты важнее прочих.
    pub fn web_url(&self) -> Option<String> {
        const ORDER: [(u16, &str); 6] = [
            (443, "https"),
            (8006, "https"),
            (5001, "https"),
            (8443, "https"),
            (80, "http"),
            (8080, "http"),
        ];
        ORDER
            .iter()
            .find(|(p, _)| self.has_port(*p))
            .map(|(p, scheme)| match (*p, *scheme) {
                (443, _) | (80, _) => format!("{scheme}://{}/", self.ip),
                _ => format!("{scheme}://{}:{p}/", self.ip),
            })
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn useful_titles() {
        assert!(!useful_title("Loading..."));
        assert!(!useful_title("Opening..."));
        assert!(!useful_title("Welcome to nginx!"));
        assert!(useful_title("Synology DiskStation"));
        assert!(useful_title("pfSense - Login"));
        assert!(!useful_title("502 Bad Gateway"));
        assert!(!useful_title("403 Forbidden"));
        assert!(
            useful_title("Запись к мастеру"),
            "кириллица — не код ошибки и не паника"
        );
    }

    use super::*;

    fn net(addr: [u8; 4], prefix: u8) -> NetworkInfo {
        NetworkInfo {
            id: "eth0".into(),
            name: "eth0".into(),
            addr: Ipv4Addr::from(addr),
            prefix,
            mac: None,
            gateway: None,
            gateway_mac: None,
            dns: vec![],
            is_default: true,
            if_index: 1,
        }
    }

    #[test]
    fn targets_of_24() {
        let n = net([192, 168, 0, 136], 24);
        let t = n.scan_targets();
        assert_eq!(t.len(), 254);
        assert_eq!(t[0], Ipv4Addr::new(192, 168, 0, 1));
        assert_eq!(n.cidr(), "192.168.0.0/24");
        assert!(n.contains(Ipv4Addr::new(192, 168, 0, 9)));
        assert!(!n.contains(Ipv4Addr::new(192, 168, 1, 9)));
    }

    #[test]
    fn big_network_is_truncated() {
        let n = net([10, 1, 2, 3], 8);
        assert!(n.is_truncated());
        assert_eq!(n.scan_targets().len(), 4094);
    }

    #[test]
    fn ranges() {
        let r = NetworkInfo::range("10.10.0.77/24").unwrap();
        assert_eq!(
            (r.cidr(), r.is_routed()),
            ("10.10.0.0/24".to_string(), true)
        );
        assert_eq!(r.scan_targets().len(), 254);
        let one = NetworkInfo::range("10.10.0.5").unwrap();
        assert_eq!(one.scan_targets(), vec![Ipv4Addr::new(10, 10, 0, 5)]);
        // Диапазон /16 — целиком, а не первые 4096 адресов.
        let big = NetworkInfo::range("10.20.0.0/16").unwrap();
        assert!(!big.is_truncated());
        let t = big.scan_targets();
        assert_eq!(t.len(), 65534);
        assert_eq!(t.last(), Some(&Ipv4Addr::new(10, 20, 255, 254)));
        assert!(NetworkInfo::range("10.0.0.0/8").is_err());
        assert!(NetworkInfo::range("10.0.0/24").is_err());
    }

    #[test]
    fn web_url_prefers_https() {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, 5), "x");
        h.ports = vec![80, 8006];
        assert_eq!(h.web_url().unwrap(), "https://10.0.0.5:8006/");
        h.ports = vec![80];
        assert_eq!(h.web_url().unwrap(), "http://10.0.0.5/");
    }
}
