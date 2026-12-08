//! Камеры и регистраторы: разбор ответов ONVIF (WS-Discovery) и RTSP OPTIONS,
//! марка и роль. Сети здесь нет — запросы в `scanner-probes`.

use std::collections::HashMap;
use std::net::Ipv4Addr;

pub mod media;
pub mod recorder;

/// Что известно о камере или регистраторе без пароля.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CamInfo {
    /// Марка: «Hikvision», «Dahua».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<String>,
    /// Модель из ONVIF: «DS-2CD2043G0-I».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Регистратор (NVR/DVR), а не камера.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recorder: bool,
    /// Адрес службы ONVIF, если устройство ответило на поиск.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onvif: Option<String>,
    /// Ответил на RTSP OPTIONS (порт 554).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rtsp: bool,
    /// Заголовок `Server` из ответа RTSP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtsp_server: Option<String>,
    /// Регистратор, который пишет эту камеру (по списку его каналов).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Ipv4Addr>,
}

impl CamInfo {
    /// «Hikvision DS-2CD2043G0-I» — имя для таблицы, если другого нет.
    pub fn title(&self) -> Option<String> {
        match (&self.brand, &self.model) {
            (Some(b), Some(m)) if m.to_lowercase().starts_with(&b.to_lowercase()) => {
                Some(m.clone())
            }
            (Some(b), Some(m)) => Some(format!("{b} {m}")),
            (None, Some(m)) => Some(m.clone()),
            _ => None,
        }
    }

    /// Дополнить сведениями из другого источника (ONVIF + RTSP).
    pub fn merge(&mut self, other: CamInfo) {
        self.brand = self.brand.take().or(other.brand);
        self.model = self.model.take().or(other.model);
        self.recorder |= other.recorder;
        self.onvif = self.onvif.take().or(other.onvif);
        self.rtsp |= other.rtsp;
        self.rtsp_server = self.rtsp_server.take().or(other.rtsp_server);
        self.via = self.via.or(other.via);
    }
}

/// Марки: что искать в тексте (строчными) → как писать.
const BRANDS: &[(&str, &str)] = &[
    ("hikvision", "Hikvision"),
    ("hiwatch", "HiWatch"),
    ("ezviz", "Ezviz"),
    ("dahua", "Dahua"),
    ("imou", "Imou"),
    ("uniview", "Uniview"),
    ("unv ", "Uniview"),
    ("axis", "Axis"),
    ("reolink", "Reolink"),
    ("tapo", "Tapo"),
    ("trassir", "Trassir"),
    ("beward", "Beward"),
    ("polyvision", "Polyvision"),
    ("novicam", "Novicam"),
    ("tvt", "TVT"),
    ("milesight", "Milesight"),
    ("hanwha", "Hanwha"),
    ("wisenet", "Hanwha"),
    ("vivotek", "Vivotek"),
];

/// Марка по любому тексту устройства: имени ONVIF, `Server`, производителю MAC.
pub fn brand(text: &str) -> Option<&'static str> {
    let t = format!("{} ", text.to_lowercase());
    BRANDS
        .iter()
        .find(|(needle, _)| t.contains(needle))
        .map(|(_, name)| *name)
}

/// Модель регистратора: NVR/DVR/XVR в названии, у Hikvision — серии DS-7, DS-8, DS-9.
pub fn recorder_model(model: &str) -> bool {
    let m = model.to_lowercase();
    ["nvr", "dvr", "xvr", "hvr", "recorder"]
        .iter()
        .any(|w| m.contains(w))
        || ["ds-7", "ds-8", "ds-9", "ids-7", "ids-9"]
            .iter()
            .any(|p| m.starts_with(p))
}

/// Ответ на поиск ONVIF (ProbeMatch): адрес службы, типы, области.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeMatch {
    pub xaddr: Option<String>,
    pub types: String,
    pub scopes: Vec<String>,
}

/// Разобрать ответ WS-Discovery. Пространства имён у разных марок разные
/// (`d:`, `wsdd:`, без префикса), поэтому ищем по локальному имени тега.
pub fn parse_probe_match(xml: &str) -> Option<ProbeMatch> {
    if !xml.contains("ProbeMatch") {
        return None;
    }
    let xaddr = tag_text(xml, "XAddrs").and_then(|x| {
        x.split_whitespace()
            .find(|u| u.starts_with("http"))
            .map(str::to_owned)
    });
    let types = tag_text(xml, "Types").unwrap_or_default().to_string();
    let scopes = tag_text(xml, "Scopes")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    Some(ProbeMatch {
        xaddr,
        types,
        scopes,
    })
}

impl ProbeMatch {
    /// Значение области ONVIF: `onvif://www.onvif.org/name/…`.
    fn scope(&self, key: &str) -> Option<String> {
        let prefix = format!("onvif://www.onvif.org/{key}/");
        self.scopes
            .iter()
            .find_map(|s| s.strip_prefix(&prefix))
            .map(percent_decode)
            .filter(|v| !v.is_empty())
    }

    pub fn info(&self) -> CamInfo {
        let name = self.scope("name");
        let hardware = self.scope("hardware");
        let text = format!(
            "{} {} {}",
            name.as_deref().unwrap_or(""),
            hardware.as_deref().unwrap_or(""),
            self.scopes.join(" ")
        );
        let model = hardware.clone().or(name.clone());
        let lower = format!("{} {}", self.types, self.scopes.join(" ")).to_lowercase();
        let recorder = lower.contains("recorder")
            || lower.contains("/type/nvr")
            || model.as_deref().is_some_and(recorder_model)
            || name.as_deref().is_some_and(recorder_model);
        CamInfo {
            brand: brand(&text).map(str::to_owned),
            model,
            recorder,
            onvif: self.xaddr.clone(),
            ..CamInfo::default()
        }
    }
}

/// Ответы поиска по адресу отправителя. Один адрес может ответить дважды
/// (на оба типа поиска) — сведения объединяются.
pub fn collect(replies: &[(Ipv4Addr, String)]) -> HashMap<Ipv4Addr, CamInfo> {
    let mut out: HashMap<Ipv4Addr, CamInfo> = HashMap::new();
    for (ip, xml) in replies {
        if let Some(m) = parse_probe_match(xml) {
            let info = m.info();
            match out.get_mut(ip) {
                Some(old) => old.merge(info),
                None => {
                    out.insert(*ip, info);
                }
            }
        }
    }
    out
}

/// Ответ на RTSP OPTIONS: `None`, если это не RTSP.
pub fn parse_rtsp(reply: &str) -> Option<CamInfo> {
    if !reply.starts_with("RTSP/1.") {
        return None;
    }
    let server = reply.lines().skip(1).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("server")
            .then(|| v.trim().to_string())
            .filter(|v| !v.is_empty())
    });
    let text = server.as_deref().unwrap_or("");
    Some(CamInfo {
        brand: brand(text).map(str::to_owned),
        recorder: recorder_model(text),
        rtsp: true,
        rtsp_server: server,
        ..CamInfo::default()
    })
}

/// Запрос поиска ONVIF. `kind` — тип устройства: камеры отвечают на
/// `dn:NetworkVideoTransmitter`, часть регистраторов — только на `tds:Device`.
pub fn probe_message(id: &str, kind: &str) -> String {
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<e:Envelope xmlns:e="http://www.w3.org/2003/05/soap-envelope" "#,
            r#"xmlns:w="http://schemas.xmlsoap.org/ws/2004/08/addressing" "#,
            r#"xmlns:d="http://schemas.xmlsoap.org/ws/2005/04/discovery" "#,
            r#"xmlns:dn="http://www.onvif.org/ver10/network/wsdl" "#,
            r#"xmlns:tds="http://www.onvif.org/ver10/device/wsdl">"#,
            r#"<e:Header><w:MessageID>uuid:{id}</w:MessageID>"#,
            r#"<w:To e:mustUnderstand="true">urn:schemas-xmlsoap-org:ws:2005:04:discovery</w:To>"#,
            r#"<w:Action e:mustUnderstand="true">http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe</w:Action>"#,
            r#"</e:Header><e:Body><d:Probe><d:Types>{kind}</d:Types></d:Probe></e:Body></e:Envelope>"#
        ),
        id = id,
        kind = kind
    )
}

/// Типы для двух запросов поиска.
pub const PROBE_KINDS: [&str; 2] = ["dn:NetworkVideoTransmitter", "tds:Device"];

/// Текст первого тега с таким локальным именем (`<x:Name …>текст</x:Name>`).
pub(crate) fn tag_text<'a>(xml: &'a str, local: &str) -> Option<&'a str> {
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let end = rest.find('>')?;
        let tag = &rest[..end];
        let name = tag.split_whitespace().next().unwrap_or("");
        let bare = name.rsplit(':').next().unwrap_or(name);
        if !name.starts_with('/') && bare == local && !tag.ends_with('/') {
            let body = &rest[end + 1..];
            let stop = body.find('<').unwrap_or(body.len());
            return Some(body[..stop].trim());
        }
        rest = &rest[end + 1..];
    }
    None
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIK: &str = r#"<?xml version="1.0" encoding="UTF-8"?><env:Envelope xmlns:env="http://www.w3.org/2003/05/soap-envelope" xmlns:wsdd="http://schemas.xmlsoap.org/ws/2005/04/discovery"><env:Body><wsdd:ProbeMatches><wsdd:ProbeMatch><wsadis:EndpointReference><wsadis:Address>urn:uuid:1</wsadis:Address></wsadis:EndpointReference><wsdd:Types>dn:NetworkVideoTransmitter tds:Device</wsdd:Types><wsdd:Scopes>onvif://www.onvif.org/type/video_encoder onvif://www.onvif.org/Profile/Streaming onvif://www.onvif.org/name/HIKVISION%20DS-2CD2043G0-I onvif://www.onvif.org/hardware/DS-2CD2043G0-I onvif://www.onvif.org/location/city/hangzhou</wsdd:Scopes><wsdd:XAddrs>http://10.0.0.64/onvif/device_service http://[fe80::1]/onvif/device_service</wsdd:XAddrs></wsdd:ProbeMatch></wsdd:ProbeMatches></env:Body></env:Envelope>"#;

    #[test]
    fn hikvision_camera_from_onvif() {
        let info = parse_probe_match(HIK).unwrap().info();
        assert_eq!(info.brand.as_deref(), Some("Hikvision"));
        assert_eq!(info.model.as_deref(), Some("DS-2CD2043G0-I"));
        assert!(!info.recorder);
        assert_eq!(
            info.onvif.as_deref(),
            Some("http://10.0.0.64/onvif/device_service")
        );
        assert_eq!(info.title().as_deref(), Some("Hikvision DS-2CD2043G0-I"));
    }

    #[test]
    fn recorder_by_model_or_type() {
        let xml = HIK
            .replace("DS-2CD2043G0-I", "DS-7608NI-K2")
            .replace("HIKVISION%20", "");
        assert!(parse_probe_match(&xml).unwrap().info().recorder);
        let dahua = r#"<d:ProbeMatch><d:Types>tds:Device</d:Types><d:Scopes>onvif://www.onvif.org/type/NetworkVideoRecorder onvif://www.onvif.org/name/Dahua onvif://www.onvif.org/hardware/DHI-NVR4104</d:Scopes><d:XAddrs>http://10.0.0.5/onvif/device_service</d:XAddrs></d:ProbeMatch>"#;
        let info = parse_probe_match(dahua).unwrap().info();
        assert!(info.recorder);
        assert_eq!(info.brand.as_deref(), Some("Dahua"));
        assert!(parse_probe_match("<x>hello</x>").is_none());
    }

    #[test]
    fn rtsp_server_header() {
        let r = "RTSP/1.0 200 OK\r\nCSeq: 1\r\nServer: Dahua Rtsp Server/3.0\r\nPublic: OPTIONS, DESCRIBE\r\n\r\n";
        let info = parse_rtsp(r).unwrap();
        assert!(info.rtsp);
        assert_eq!(info.brand.as_deref(), Some("Dahua"));
        assert_eq!(info.rtsp_server.as_deref(), Some("Dahua Rtsp Server/3.0"));
        assert!(parse_rtsp("HTTP/1.1 400 Bad Request\r\n\r\n").is_none());
        let bare = parse_rtsp("RTSP/1.0 401 Unauthorized\r\nCSeq: 1\r\n\r\n").unwrap();
        assert!(bare.rtsp && bare.brand.is_none());
    }

    #[test]
    fn brands_and_merge() {
        assert_eq!(brand("TP-Link Tapo C200"), Some("Tapo"));
        assert_eq!(brand("UNV IPC"), Some("Uniview"));
        assert_eq!(brand("Linux"), None);
        let replies = vec![
            (Ipv4Addr::new(10, 0, 0, 64), HIK.to_string()),
            (Ipv4Addr::new(10, 0, 0, 64), HIK.to_string()),
            (Ipv4Addr::new(10, 0, 0, 9), "мусор".to_string()),
        ];
        let map = collect(&replies);
        assert_eq!(map.len(), 1);
        let mut a = map[&Ipv4Addr::new(10, 0, 0, 64)].clone();
        a.merge(parse_rtsp("RTSP/1.0 200 OK\r\nServer: x\r\n\r\n").unwrap());
        assert!(a.rtsp && a.onvif.is_some());
        assert!(probe_message("1", PROBE_KINDS[0]).contains("NetworkVideoTransmitter"));
    }
}
