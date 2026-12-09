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
    // С паролем первый отказ — конец: неверный пароль не повторяем на других путях.
    let with_pass = creds.login().is_some();
    let mut auth = false;
    let mut get = async |path: &str| match text(ip, http, path, creds).await {
        Err(e @ (SnapError::Auth | SnapError::Plain)) if with_pass => Err(e),
        Err(SnapError::Auth) => {
            auth = true;
            Ok(String::new())
        }
        r => Ok(r.unwrap_or_default()),
    };
    let native = match family {
        Family::Hikvision => {
            let a = get(rec::HIK_ANALOG).await?;
            let b = get(rec::HIK_IP).await?;
            rec::parse_hik(&a, &b)
        }
        Family::Dahua => {
            let a = get(rec::DAHUA_TITLES).await?;
            let b = get(rec::DAHUA_REMOTE).await?;
            rec::parse_dahua(&a, &b)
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
            Err(e @ SnapError::Plain) => return Err(e),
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
    let r = request(ip, port, "GET", path, creds.login(), None)
        .await
        .ok_or(SnapError::NoSnapshot)?;
    match r.status {
        200 => Ok(String::from_utf8_lossy(&r.body).into_owned()),
        401 | 403 => Err(creds.refusal(&r)),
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
        let creds = Creds::default();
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

    /// Регистратор с Digest на 127.0.0.1 и неверный пароль: ровно одна попытка входа,
    /// а не по одной на каждый путь Hikvision и ONVIF.
    #[tokio::test]
    async fn wrong_password_is_one_login() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let logins = Arc::new(AtomicUsize::new(0));
        let seen = logins.clone();
        tokio::spawn(async move {
            loop {
                let (mut c, _) = l.accept().await.unwrap();
                let mut b = vec![0u8; 8192];
                let n = c.read(&mut b).await.unwrap();
                if String::from_utf8_lossy(&b[..n]).contains("Authorization:") {
                    seen.fetch_add(1, Ordering::SeqCst);
                }
                let _ = c
                    .write_all(b"HTTP/1.0 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"r\", nonce=\"n\", qop=\"auth\"\r\n\r\n")
                    .await;
            }
        });
        let info = CamInfo {
            brand: Some("Hikvision".into()),
            onvif: Some(format!("http://127.0.0.1:{port}/onvif/device_service")),
            ..CamInfo::default()
        };
        let creds = Creds {
            user: "admin".into(),
            pass: "wrong".into(),
            basic: true,
        };
        let got = channels_on(Ipv4Addr::LOCALHOST, port, &info, &creds).await;
        assert_eq!(got, Err(SnapError::Auth));
        assert_eq!(logins.load(Ordering::SeqCst), 1);
    }
}
