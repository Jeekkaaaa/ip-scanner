//! Каналы регистратора: какие камеры он пишет, их имена и адреса. Разбор
//! ответов Hikvision ISAPI, Dahua configManager и ONVIF GetProfiles; запросы
//! с паролем делает `scanner-probes`.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use super::tag_text;

/// Канал регистратора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    /// Номер канала с 1, как в интерфейсе регистратора.
    pub no: u16,
    pub name: Option<String>,
    /// Адрес IP-камеры, которую пишет канал (если регистратор его называет).
    pub ip: Option<Ipv4Addr>,
    /// Профиль ONVIF канала, если список взят по ONVIF.
    pub profile: Option<String>,
}

/// Больше каналов не бывает даже у крупных регистраторов; защита от мусора.
pub const MAX: usize = 128;

pub const HIK_ANALOG: &str = "/ISAPI/System/Video/inputs/channels";
pub const HIK_IP: &str = "/ISAPI/ContentMgmt/InputProxy/channels";
pub const DAHUA_TITLES: &str = "/cgi-bin/configManager.cgi?action=getConfig&name=ChannelTitle";
pub const DAHUA_REMOTE: &str = "/cgi-bin/configManager.cgi?action=getConfig&name=RemoteDevice";

/// Как спрашивать каналы у марки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Hikvision,
    Dahua,
    Onvif,
}

pub fn family(brand: Option<&str>) -> Family {
    match brand.unwrap_or("") {
        "Hikvision" | "HiWatch" | "Ezviz" => Family::Hikvision,
        "Dahua" | "Imou" => Family::Dahua,
        _ => Family::Onvif,
    }
}

/// Снимок канала по родному пути марки.
pub fn snapshot_path(f: Family, no: u16) -> Option<String> {
    match f {
        Family::Hikvision => Some(format!("/ISAPI/Streaming/channels/{no}01/picture")),
        Family::Dahua => Some(format!("/cgi-bin/snapshot.cgi?channel={no}")),
        Family::Onvif => None,
    }
}

/// Поток канала по родному пути марки, порт 554.
pub fn stream_path(f: Family, no: u16) -> Option<String> {
    match f {
        Family::Hikvision => Some(format!("/Streaming/Channels/{no}01")),
        Family::Dahua => Some(format!("/cam/realmonitor?channel={no}&subtype=0")),
        Family::Onvif => None,
    }
}

/// Hikvision: аналоговые входы (`VideoInputChannel`) и IP-каналы
/// (`InputProxyChannel` с `ipAddress`). Номер — `id`.
pub fn parse_hik(analog: &str, ip: &str) -> Vec<Channel> {
    let mut out: BTreeMap<u16, Channel> = BTreeMap::new();
    for (xml, tag) in [(analog, "VideoInputChannel"), (ip, "InputProxyChannel")] {
        for part in blocks(xml, tag) {
            let Some(no) = tag_text(part, "id").and_then(|s| s.parse::<u16>().ok()) else {
                continue;
            };
            if no == 0 {
                continue;
            }
            let addr = tag_text(part, "ipAddress").and_then(|s| s.parse().ok());
            let name = tag_text(part, "name").and_then(clean);
            let c = slot(&mut out, no);
            c.name = c.name.take().or(name);
            c.ip = c.ip.or(addr);
        }
    }
    out.into_values().take(MAX).collect()
}

/// Части XML от `<tag…>` до `</tag>` (с пространством имён или без).
fn blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = xml;
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        // `<InputProxyChannelList>` — не то же, что `<InputProxyChannel>`.
        if !after.starts_with(['>', ' ', '/']) {
            rest = after;
            continue;
        }
        let end = after.find(&close).unwrap_or(after.len());
        out.push(&after[..end]);
        rest = &after[end..];
    }
    out
}

/// Dahua: `table.ChannelTitle[0].Name=…` и
/// `table.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_0.Address=…` —
/// хвост `_N` — номер канала с нуля.
pub fn parse_dahua(titles: &str, remote: &str) -> Vec<Channel> {
    let mut out: BTreeMap<u16, Channel> = BTreeMap::new();
    for line in titles.lines() {
        let Some((key, val)) = line.trim().split_once('=') else {
            continue;
        };
        if let Some(idx) = key
            .strip_prefix("table.ChannelTitle[")
            .and_then(|k| k.strip_suffix("].Name"))
            .and_then(|k| k.parse::<u16>().ok())
            && usize::from(idx) < MAX
        {
            slot(&mut out, idx + 1).name = clean(val);
        }
    }
    let mut enabled: BTreeMap<u16, bool> = BTreeMap::new();
    let mut addrs: BTreeMap<u16, Ipv4Addr> = BTreeMap::new();
    for line in remote.lines() {
        let Some((key, val)) = line.trim().split_once('=') else {
            continue;
        };
        let Some(dev) = key.strip_prefix("table.RemoteDevice.") else {
            continue;
        };
        let Some((id, field)) = dev.rsplit_once('.') else {
            continue;
        };
        let Some(idx) = id
            .rsplit_once('_')
            .and_then(|(_, n)| n.parse::<u16>().ok())
            .filter(|&n| usize::from(n) < MAX)
        else {
            continue;
        };
        match field {
            "Address" => {
                if let Ok(ip) = val.trim().parse() {
                    addrs.insert(idx, ip);
                }
            }
            "Enable" => {
                enabled.insert(idx, val.trim() == "true");
            }
            _ => {}
        }
    }
    for (idx, ip) in addrs {
        if enabled.get(&idx) != Some(&false) && !ip.is_unspecified() {
            slot(&mut out, idx + 1).ip = Some(ip);
        }
    }
    out.into_values().collect()
}

fn slot(map: &mut BTreeMap<u16, Channel>, no: u16) -> &mut Channel {
    map.entry(no).or_insert(Channel {
        no,
        name: None,
        ip: None,
        profile: None,
    })
}

/// ONVIF: по профилю на каждый источник видео (первый у источника — основной
/// поток). Один источник — это камера, а не регистратор: пусто.
pub fn parse_onvif(xml: &str) -> Vec<Channel> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for part in blocks_ns(xml, "Profiles") {
        let Some(token) = attr(part.0, "token") else {
            continue;
        };
        let Some(source) = tag_text(part.1, "SourceToken").filter(|s| !s.is_empty()) else {
            continue;
        };
        if seen.iter().any(|s| s == source) || out.len() >= MAX {
            continue;
        }
        seen.push(source.to_string());
        out.push(Channel {
            no: out.len() as u16 + 1,
            name: None,
            ip: None,
            profile: Some(token.to_string()),
        });
    }
    if out.len() < 2 { Vec::new() } else { out }
}

/// Блоки `<ns:tag атрибуты>тело</ns:tag>`: (атрибуты, тело).
fn blocks_ns<'a>(xml: &'a str, local: &str) -> Vec<(&'a str, &'a str)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        let name = tag.split_whitespace().next().unwrap_or("");
        let bare = name.rsplit(':').next().unwrap_or(name);
        if name.starts_with('/') || bare != local {
            rest = &rest[end + 1..];
            continue;
        }
        let body = &rest[end + 1..];
        let close = format!("</{name}>");
        let stop = body.find(&close).unwrap_or(body.len());
        out.push((tag, &body[..stop]));
        rest = &body[stop..];
    }
    out
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let start = tag.find(&key)? + key.len();
    let v = &tag[start..];
    v.split('"').next().filter(|s| !s.is_empty())
}

/// Имя канала без пустых и служебных значений, не длиннее 64 знаков.
fn clean(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.chars().filter(|c| !c.is_control()).take(64).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hikvision_channels() {
        let analog = r#"<VideoInputChannelList><VideoInputChannel version="2.0">
<id>1</id><inputPort>1</inputPort><name>Вход</name></VideoInputChannel></VideoInputChannelList>"#;
        let ip = r#"<?xml version="1.0"?><InputProxyChannelList version="2.0">
<InputProxyChannel><id>2</id><name>Склад</name><sourceInputPortDescriptor>
<proxyProtocol>HIKVISION</proxyProtocol><ipAddress>10.0.0.61</ipAddress></sourceInputPortDescriptor>
</InputProxyChannel><InputProxyChannel><id>3</id><name> </name><sourceInputPortDescriptor>
<ipAddress>192.168.254.3</ipAddress></sourceInputPortDescriptor></InputProxyChannel></InputProxyChannelList>"#;
        let c = parse_hik(analog, ip);
        assert_eq!(c.len(), 3);
        assert_eq!(
            (c[0].no, c[0].name.as_deref(), c[0].ip),
            (1, Some("Вход"), None)
        );
        assert_eq!(c[1].ip, Some(Ipv4Addr::new(10, 0, 0, 61)));
        assert_eq!(c[2].name, None);
        assert_eq!(
            snapshot_path(family(Some("HiWatch")), 3).unwrap(),
            "/ISAPI/Streaming/channels/301/picture"
        );
        assert!(parse_hik("", "<html>404</html>").is_empty());
    }

    #[test]
    fn dahua_channels() {
        let titles = "table.ChannelTitle[0].Name=Двор\r\ntable.ChannelTitle[1].Name=Касса\r\n";
        let remote = "table.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_0.Address=10.0.0.62\n\
            table.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_0.Enable=true\n\
            table.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_1.Address=10.0.0.63\n\
            table.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_1.Enable=false\n\
            table.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_2.Address=10.0.0.64\n";
        let c = parse_dahua(titles, remote);
        assert_eq!(c.len(), 3);
        assert_eq!(c[0].name.as_deref(), Some("Двор"));
        assert_eq!(c[0].ip, Some(Ipv4Addr::new(10, 0, 0, 62)));
        assert_eq!(c[1].ip, None, "выключенный канал не сопоставляем");
        assert_eq!((c[2].no, c[2].ip), (3, Some(Ipv4Addr::new(10, 0, 0, 64))));
        assert_eq!(
            stream_path(Family::Dahua, 2).unwrap(),
            "/cam/realmonitor?channel=2&subtype=0"
        );
    }

    #[test]
    fn onvif_profile_per_source() {
        let xml = r#"<trt:GetProfilesResponse>
<trt:Profiles token="P1" fixed="true"><tt:Name>main</tt:Name>
<tt:VideoSourceConfiguration token="V1"><tt:SourceToken>Src1</tt:SourceToken></tt:VideoSourceConfiguration></trt:Profiles>
<trt:Profiles token="P1s"><tt:VideoSourceConfiguration token="V1"><tt:SourceToken>Src1</tt:SourceToken></tt:VideoSourceConfiguration></trt:Profiles>
<trt:Profiles token="P2"><tt:VideoSourceConfiguration token="V2"><tt:SourceToken>Src2</tt:SourceToken></tt:VideoSourceConfiguration></trt:Profiles>
</trt:GetProfilesResponse>"#;
        let c = parse_onvif(xml);
        let p: Vec<_> = c.iter().map(|c| (c.no, c.profile.as_deref())).collect();
        assert_eq!(p, [(1, Some("P1")), (2, Some("P2"))]);
        let one = xml.replace("Src2", "Src1");
        assert!(parse_onvif(&one).is_empty(), "камера с одним источником");
    }
}
