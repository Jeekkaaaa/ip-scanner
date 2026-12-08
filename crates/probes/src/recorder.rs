//! Каналы регистратора: список (Hikvision ISAPI, Dahua configManager, иначе
//! ONVIF), кадр и поток канала. Пароль — только в памяти у вызывающего.

use std::net::Ipv4Addr;

use scanner_core::camera::CamInfo;
use scanner_core::camera::media::{self, get_profiles};
use scanner_core::camera::recorder::{self as rec, Channel, Family};

use crate::camsnap::{Creds, SnapError, Where, bare_stream, fetch, onvif_uri, soap};
use crate::http_auth::request;

/// Каналы регистратора. Пусто — регистратор их не назвал.
pub async fn channels(
    ip: Ipv4Addr,
    info: &CamInfo,
    creds: &Creds,
) -> Result<Vec<Channel>, SnapError> {
    channels_on(ip, 80, info, creds).await
}

async fn channels_on(
    ip: Ipv4Addr,
    http: u16,
    info: &CamInfo,
    creds: &Creds,
) -> Result<Vec<Channel>, SnapError> {
    let family = rec::family(info.brand.as_deref());
    let mut auth = false;
    let native = match family {
        Family::Hikvision => {
            let a = text(ip, http, rec::HIK_ANALOG, creds).await;
            let b = text(ip, http, rec::HIK_IP, creds).await;
            auth = matches!(a, Err(SnapError::Auth)) || matches!(b, Err(SnapError::Auth));
            rec::parse_hik(&a.unwrap_or_default(), &b.unwrap_or_default())
        }
        Family::Dahua => {
            let a = text(ip, http, rec::DAHUA_TITLES, creds).await;
            let b = text(ip, http, rec::DAHUA_REMOTE, creds).await;
            auth = matches!(a, Err(SnapError::Auth)) || matches!(b, Err(SnapError::Auth));
            rec::parse_dahua(&a.unwrap_or_default(), &b.unwrap_or_default())
        }
        Family::Onvif => Vec::new(),
    };
    if !native.is_empty() {
        return Ok(native);
    }
    if let Some(xaddr) = &info.onvif
        && let Some((port, path)) = media::own_url(xaddr, ip, "http")
    {
        match soap(ip, port, &path, creds, get_profiles).await {
            Ok(xml) => return Ok(rec::parse_onvif(&xml)),
            Err(SnapError::Auth) => auth = true,
            Err(_) => {}
        }
    }
    if auth {
        Err(SnapError::Auth)
    } else {
        Ok(Vec::new())
    }
}

/// Кадр канала: родной путь марки, иначе ONVIF GetSnapshotUri профиля канала.
pub async fn snapshot(
    ip: Ipv4Addr,
    info: &CamInfo,
    ch: &Channel,
    creds: &Creds,
    known: Option<&Where>,
) -> Result<(Vec<u8>, Where), SnapError> {
    if let Some(w) = known {
        match fetch(ip, w.port, &w.path, creds).await {
            Ok(jpeg) => return Ok((jpeg, w.clone())),
            Err(SnapError::Auth) => return Err(SnapError::Auth),
            Err(_) => {}
        }
    }
    let family = rec::family(info.brand.as_deref());
    if ch.profile.is_none()
        && let Some(path) = rec::snapshot_path(family, ch.no)
    {
        let jpeg = fetch(ip, 80, &path, creds).await?;
        return Ok((jpeg, Where { port: 80, path }));
    }
    let (Some(xaddr), Some(profile)) = (&info.onvif, &ch.profile) else {
        return Err(SnapError::NoSnapshot);
    };
    let url = onvif_uri(ip, xaddr, creds, false, Some(profile)).await?;
    let (port, path) = media::own_url(&url, ip, "http").ok_or(SnapError::NoSnapshot)?;
    let jpeg = fetch(ip, port, &path, creds).await?;
    Ok((jpeg, Where { port, path }))
}

/// Поток канала для VLC, без пароля в ссылке.
pub async fn stream(ip: Ipv4Addr, info: &CamInfo, ch: &Channel, creds: &Creds) -> Option<String> {
    if let (Some(xaddr), Some(profile)) = (&info.onvif, &ch.profile) {
        let url = onvif_uri(ip, xaddr, creds, true, Some(profile))
            .await
            .ok()?;
        return bare_stream(url, ip, creds);
    }
    let path = rec::stream_path(rec::family(info.brand.as_deref()), ch.no)?;
    Some(media::with_user(
        &format!("rtsp://{ip}:554{path}"),
        &creds.user,
    ))
}

async fn text(ip: Ipv4Addr, port: u16, path: &str, creds: &Creds) -> Result<String, SnapError> {
    let pair = (!creds.user.is_empty()).then_some((creds.user.as_str(), creds.pass.as_str()));
    let r = request(ip, port, "GET", path, pair, None)
        .await
        .ok_or(SnapError::NoSnapshot)?;
    match r.status {
        200 => Ok(String::from_utf8_lossy(&r.body).into_owned()),
        401 | 403 => Err(SnapError::Auth),
        _ => Err(SnapError::NoSnapshot),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Регистратор Dahua на 127.0.0.1: два канала, у первого адрес камеры.
    #[tokio::test]
    async fn dahua_recorder_channels() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut c, _) = l.accept().await.unwrap();
                let mut b = vec![0u8; 4096];
                let n = c.read(&mut b).await.unwrap();
                let req = String::from_utf8_lossy(&b[..n]).to_string();
                let body = if req.contains("name=ChannelTitle") {
                    "table.ChannelTitle[0].Name=Двор\r\ntable.ChannelTitle[1].Name=Касса\r\n"
                } else if req.contains("name=RemoteDevice") {
                    "table.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_0.Address=10.0.0.62\r\n"
                } else {
                    ""
                };
                let reply = format!("HTTP/1.0 200 OK\r\n\r\n{body}");
                let _ = c.write_all(reply.as_bytes()).await;
            }
        });
        let info = CamInfo {
            brand: Some("Dahua".into()),
            ..CamInfo::default()
        };
        let creds = Creds {
            user: String::new(),
            pass: String::new(),
        };
        let c = channels_on(Ipv4Addr::LOCALHOST, port, &info, &creds)
            .await
            .unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[1].name.as_deref(), Some("Касса"));
        assert_eq!(c[0].ip, Some(Ipv4Addr::new(10, 0, 0, 62)));
        let url = stream(Ipv4Addr::LOCALHOST, &info, &c[1], &creds).await;
        assert_eq!(
            url.as_deref(),
            Some("rtsp://127.0.0.1:554/cam/realmonitor?channel=2&subtype=0")
        );
    }
}
