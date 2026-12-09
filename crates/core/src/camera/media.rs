//! Кадры и видео камер: где у какой марки снимок и поток, запросы ONVIF
//! (GetProfiles, GetSnapshotUri, GetStreamUri) и разбор ответов. Сети и
//! криптографии здесь нет: подпись WS-Security считает `scanner-probes`.

use std::net::Ipv4Addr;

use super::{CamInfo, tag_text};

/// Пути снимка по HTTP для марки: сначала родные, ONVIF — отдельно.
pub fn snapshot_paths(brand: Option<&str>) -> &'static [&'static str] {
    match brand.unwrap_or("") {
        "Hikvision" | "HiWatch" | "Ezviz" => &[
            "/ISAPI/Streaming/channels/101/picture",
            "/Streaming/channels/1/picture",
        ],
        "Dahua" | "Imou" => &["/cgi-bin/snapshot.cgi?channel=1"],
        "Axis" => &["/axis-cgi/jpg/image.cgi"],
        "Uniview" => &["/images/snapshot.jpg"],
        "Milesight" => &["/snapshot.cgi"],
        // Неизвестная марка: две самые частые прошивки (их клоны — у многих).
        "" => &[
            "/ISAPI/Streaming/channels/101/picture",
            "/cgi-bin/snapshot.cgi?channel=1",
        ],
        _ => &[],
    }
}

/// Поток RTSP без пароля в ссылке: VLC спросит его сам. Имя пользователя — в
/// ссылке, если задано (проверено [`valid_user`]).
pub fn stream_url(info: &CamInfo, ip: Ipv4Addr, user: &str) -> String {
    let path = match info.brand.as_deref().unwrap_or("") {
        "Hikvision" | "HiWatch" | "Ezviz" => "/Streaming/Channels/101",
        "Dahua" | "Imou" => "/cam/realmonitor?channel=1&subtype=0",
        "Axis" => "/axis-media/media.amp",
        "Uniview" => "/media/video1",
        "Reolink" => "/h264Preview_01_main",
        "Tapo" => "/stream1",
        _ => "/",
    };
    with_user(&format!("rtsp://{ip}:554{path}"), user)
}

/// Вставить имя пользователя в `rtsp://адрес…`.
pub fn with_user(url: &str, user: &str) -> String {
    match url.strip_prefix("rtsp://") {
        Some(rest) if valid_user(user) && !rest.contains('@') => format!("rtsp://{user}@{rest}"),
        _ => url.to_string(),
    }
}

/// Имя пользователя камеры, которое можно подставить в ссылку и XML.
pub fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && user.len() <= 64
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Ссылка, которую вернула камера, — только на неё саму и по нужной схеме.
/// Иначе камера могла бы отправить программу (и пароль) на чужой адрес.
pub fn own_url(url: &str, ip: Ipv4Addr, scheme: &str) -> Option<(u16, String)> {
    let rest = url.strip_prefix(scheme)?.strip_prefix("://")?;
    // «@» ищется только до пути: в пути он бывает (`/snap?u=a@b`) и сбивал адрес.
    let (auth, path) = rest
        .split_once('/')
        .map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    let host = auth.rsplit_once('@').map_or(auth, |(_, h)| h);
    let default = if scheme == "rtsp" { 554 } else { 80 };
    let (h, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (host, default),
    };
    (h.parse::<Ipv4Addr>().ok()? == ip).then_some((port, path))
}

const SOAP_HEAD: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8"?>"#,
    r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" "#,
    r#"xmlns:trt="http://www.onvif.org/ver10/media/wsdl" "#,
    r#"xmlns:tt="http://www.onvif.org/ver10/schema">"#
);

/// Подпись WS-Security UsernameToken: `digest` = Base64(SHA-1(nonce + created + пароль)).
pub struct Token<'a> {
    pub user: &'a str,
    pub digest: &'a str,
    pub nonce: &'a str,
    pub created: &'a str,
}

fn envelope(token: Option<&Token>, body: &str) -> String {
    let header = token.map_or(String::new(), |t| {
        format!(
            concat!(
                r#"<s:Header><Security s:mustUnderstand="1" xmlns="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-secext-1.0.xsd">"#,
                r#"<UsernameToken><Username>{}</Username>"#,
                r#"<Password Type="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-username-token-profile-1.0#PasswordDigest">{}</Password>"#,
                r#"<Nonce EncodingType="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-soap-message-security-1.0#Base64Binary">{}</Nonce>"#,
                r#"<Created xmlns="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-utility-1.0.xsd">{}</Created>"#,
                r#"</UsernameToken></Security></s:Header>"#
            ),
            xml_escape(t.user),
            t.digest,
            t.nonce,
            t.created
        )
    });
    format!("{SOAP_HEAD}{header}<s:Body>{body}</s:Body></s:Envelope>")
}

pub fn get_profiles(token: Option<&Token>) -> String {
    envelope(token, "<trt:GetProfiles/>")
}

pub fn get_snapshot_uri(token: Option<&Token>, profile: &str) -> String {
    envelope(
        token,
        &format!(
            "<trt:GetSnapshotUri><trt:ProfileToken>{}</trt:ProfileToken></trt:GetSnapshotUri>",
            xml_escape(profile)
        ),
    )
}

pub fn get_stream_uri(token: Option<&Token>, profile: &str) -> String {
    envelope(
        token,
        &format!(
            concat!(
                "<trt:GetStreamUri><trt:StreamSetup><tt:Stream>RTP-Unicast</tt:Stream>",
                "<tt:Transport><tt:Protocol>RTSP</tt:Protocol></tt:Transport></trt:StreamSetup>",
                "<trt:ProfileToken>{}</trt:ProfileToken></trt:GetStreamUri>"
            ),
            xml_escape(profile)
        ),
    )
}

/// Первый профиль из ответа GetProfiles (`<trt:Profiles token="…">`).
pub fn parse_profile(xml: &str) -> Option<String> {
    let mut rest = xml;
    while let Some(i) = rest.find("Profiles") {
        let tag_end = rest[i..].find('>')? + i;
        let tag = &rest[i..tag_end];
        if let Some(t) = tag
            .split("token=\"")
            .nth(1)
            .and_then(|t| t.split('"').next())
            && !t.is_empty()
        {
            return Some(t.to_string());
        }
        rest = &rest[tag_end..];
    }
    None
}

/// Адрес из ответа GetSnapshotUri или GetStreamUri (`<tt:Uri>`).
pub fn parse_uri(xml: &str) -> Option<String> {
    tag_text(xml, "Uri")
        .map(|u| u.replace("&amp;", "&"))
        .filter(|u| !u.is_empty())
}

/// Ответ SOAP с отказом в доступе (у разных марок по-разному).
pub fn soap_denied(xml: &str) -> bool {
    let x = xml.to_lowercase();
    x.contains("notauthorized")
        || x.contains("not authorized")
        || x.contains("sender not authorized")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Время для WS-Security: `2026-12-08T10:15:00Z` из секунд с 1970 года.
pub fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Алгоритм дней в дату (Howard Hinnant, civil_from_days).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const IP: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 64);

    #[test]
    fn paths_and_streams() {
        assert!(snapshot_paths(Some("Hikvision"))[0].starts_with("/ISAPI"));
        assert_eq!(snapshot_paths(None).len(), 2);
        assert!(snapshot_paths(Some("Reolink")).is_empty());
        let info = CamInfo {
            brand: Some("Dahua".into()),
            ..CamInfo::default()
        };
        assert_eq!(
            stream_url(&info, IP, "admin"),
            "rtsp://admin@10.0.0.64:554/cam/realmonitor?channel=1&subtype=0"
        );
        assert_eq!(
            stream_url(&CamInfo::default(), IP, "a b"),
            "rtsp://10.0.0.64:554/"
        );
    }

    #[test]
    fn camera_urls_stay_on_camera() {
        assert_eq!(
            own_url("http://10.0.0.64/onvif-http/snapshot?Profile_1", IP, "http"),
            Some((80, "/onvif-http/snapshot?Profile_1".into()))
        );
        assert_eq!(
            own_url("rtsp://10.0.0.64:8554/live", IP, "rtsp"),
            Some((8554, "/live".into()))
        );
        assert_eq!(own_url("http://evil.example/x", IP, "http"), None);
        assert_eq!(own_url("http://10.0.0.65/x", IP, "http"), None);
        assert_eq!(own_url("https://10.0.0.64/x", IP, "http"), None);
        assert_eq!(
            own_url("http://u:p@10.0.0.64/snap?mail=a@b", IP, "http"),
            Some((80, "/snap?mail=a@b".into()))
        );
        // Раньше «@» в пути делал хостом его хвост.
        assert_eq!(own_url("http://evil.example/x@10.0.0.64", IP, "http"), None);
    }

    #[test]
    fn onvif_replies() {
        let profiles = r#"<s:Body><trt:GetProfilesResponse><trt:Profiles fixed="true" token="Profile_1"><tt:Name>main</tt:Name></trt:Profiles><trt:Profiles token="Profile_2"/></trt:GetProfilesResponse></s:Body>"#;
        assert_eq!(parse_profile(profiles).as_deref(), Some("Profile_1"));
        let uri = "<trt:MediaUri><tt:Uri>http://10.0.0.64/cgi?a=1&amp;b=2</tt:Uri></trt:MediaUri>";
        assert_eq!(
            parse_uri(uri).as_deref(),
            Some("http://10.0.0.64/cgi?a=1&b=2")
        );
        assert!(soap_denied(
            "<env:Subcode><env:Value>ter:NotAuthorized</env:Value>"
        ));
        let t = Token {
            user: "a<b",
            digest: "d",
            nonce: "n",
            created: "c",
        };
        let body = get_snapshot_uri(Some(&t), "P1");
        assert!(body.contains("<Username>a&lt;b</Username>") && body.contains(">P1<"));
        assert!(!get_profiles(None).contains("Security"));
    }

    #[test]
    fn stamp_and_base64() {
        assert_eq!(utc_stamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_stamp(1_796_731_200), "2026-12-08T12:00:00Z");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"admin:12345"), "YWRtaW46MTIzNDU=");
    }
}
