//! Кадр с камеры: родной путь марки (Hikvision ISAPI, Dahua snapshot.cgi…),
//! затем ONVIF GetSnapshotUri. Пароль — только в памяти у вызывающего.

use std::net::Ipv4Addr;
use std::time::{SystemTime, UNIX_EPOCH};

use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use ring::rand::{SecureRandom, SystemRandom};
use scanner_core::camera::CamInfo;
use scanner_core::camera::media::{self, Token, base64};

use crate::http_auth::{Body, Login, Resp, request, wants_basic};

#[derive(Clone, Default)]
pub struct Creds {
    pub user: String,
    pub pass: String,
    /// Можно ли отправить пароль по Basic через обычный HTTP (открытым текстом):
    /// камере, найденной по ONVIF или RTSP, или по согласию человека.
    pub basic: bool,
}

impl Creds {
    pub(crate) fn login(&self) -> Option<Login<'_>> {
        (!self.user.is_empty()).then_some(Login {
            user: &self.user,
            pass: &self.pass,
            basic: self.basic,
        })
    }

    /// Отказ на 401/403: камера просит Basic, а слать его нельзя, — или пароль не подошёл.
    pub(crate) fn refusal(&self, r: &Resp) -> SnapError {
        if !self.user.is_empty() && !self.basic && wants_basic(r) {
            SnapError::Plain
        } else {
            SnapError::Auth
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnapError {
    /// Камера просит пароль, а его нет или он не подошёл.
    Auth,
    /// Камера просит пароль открытым текстом (Basic по HTTP), а согласия нет.
    Plain,
    /// Ни один способ не дал кадра.
    NoSnapshot,
}

/// Где кадр нашёлся в прошлый раз: туда и идём первым.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Where {
    pub port: u16,
    pub path: String,
}

/// Кадр JPEG и где он взят. С паролем — первый отказ останавливает перебор:
/// неверный пароль даёт одну неудачную попытку входа, а не по одной на путь.
pub async fn snapshot(
    ip: Ipv4Addr,
    info: &CamInfo,
    creds: &Creds,
    known: Option<&Where>,
) -> Result<(Vec<u8>, Where), SnapError> {
    let mut auth = false;
    let mut tried = Vec::new();
    let with_pass = creds.login().is_some();
    if let Some(w) = known {
        match fetch(ip, w.port, &w.path, creds).await {
            Ok(jpeg) => return Ok((jpeg, w.clone())),
            Err(e @ (SnapError::Auth | SnapError::Plain)) => return Err(e),
            Err(_) => tried.push(w.clone()),
        }
    }
    for path in media::snapshot_paths(info.brand.as_deref()) {
        let w = Where {
            port: 80,
            path: path.to_string(),
        };
        if tried.contains(&w) {
            continue;
        }
        match fetch(ip, 80, path, creds).await {
            Ok(jpeg) => return Ok((jpeg, w)),
            Err(e @ (SnapError::Auth | SnapError::Plain)) if with_pass => return Err(e),
            Err(SnapError::Auth) => auth = true,
            Err(_) => {}
        }
    }
    if let Some(xaddr) = &info.onvif {
        match onvif_uri(ip, xaddr, creds, false, None).await {
            Ok(url) => {
                if let Some((port, path)) = media::own_url(&url, ip, "http") {
                    match fetch(ip, port, &path, creds).await {
                        Ok(jpeg) => return Ok((jpeg, Where { port, path })),
                        Err(SnapError::Auth) => auth = true,
                        Err(_) => {}
                    }
                }
            }
            Err(SnapError::Auth) => auth = true,
            Err(_) => {}
        }
    }
    Err(if auth {
        SnapError::Auth
    } else {
        SnapError::NoSnapshot
    })
}

/// Поток для VLC: ONVIF GetStreamUri, без него — путь марки. Пароля в ссылке нет.
pub async fn stream(ip: Ipv4Addr, info: &CamInfo, creds: &Creds) -> String {
    if let Some(xaddr) = &info.onvif
        && let Ok(url) = onvif_uri(ip, xaddr, creds, true, None).await
        && let Some(url) = bare_stream(url, ip, creds)
    {
        return url;
    }
    media::stream_url(info, ip, &creds.user)
}

/// Ссылка RTSP от камеры — только на неё саму, пароль из ссылки убран.
pub(crate) fn bare_stream(url: String, ip: Ipv4Addr, creds: &Creds) -> Option<String> {
    media::own_url(&url, ip, "rtsp")?;
    let bare = match url.split_once("://").and_then(|(_, r)| r.rsplit_once('@')) {
        Some((_, r)) => format!("rtsp://{r}"),
        None => url,
    };
    Some(media::with_user(&bare, &creds.user))
}

pub(crate) async fn fetch(
    ip: Ipv4Addr,
    port: u16,
    path: &str,
    creds: &Creds,
) -> Result<Vec<u8>, SnapError> {
    let r = request(ip, port, "GET", path, creds.login(), None)
        .await
        .ok_or(SnapError::NoSnapshot)?;
    match r.status {
        200 if r.body.starts_with(&[0xff, 0xd8]) => Ok(r.body),
        401 | 403 => Err(creds.refusal(&r)),
        _ => Err(SnapError::NoSnapshot),
    }
}

/// Адрес снимка или потока по ONVIF: GetProfiles → GetSnapshotUri/GetStreamUri.
/// Профиль известен (канал регистратора) — GetProfiles не нужен.
pub(crate) async fn onvif_uri(
    ip: Ipv4Addr,
    xaddr: &str,
    creds: &Creds,
    stream: bool,
    profile: Option<&str>,
) -> Result<String, SnapError> {
    let (port, path) = media::own_url(xaddr, ip, "http").ok_or(SnapError::NoSnapshot)?;
    let profile = match profile {
        Some(p) => p.to_string(),
        None => {
            let profiles = soap(ip, port, &path, creds, media::get_profiles).await?;
            media::parse_profile(&profiles).ok_or(SnapError::NoSnapshot)?
        }
    };
    let reply = soap(ip, port, &path, creds, |t| {
        if stream {
            media::get_stream_uri(t, &profile)
        } else {
            media::get_snapshot_uri(t, &profile)
        }
    })
    .await?;
    media::parse_uri(&reply).ok_or(SnapError::NoSnapshot)
}

pub(crate) async fn soap(
    ip: Ipv4Addr,
    port: u16,
    path: &str,
    creds: &Creds,
    build: impl Fn(Option<&Token>) -> String,
) -> Result<String, SnapError> {
    let signed = ws_token(creds);
    let token = signed.as_ref().map(|(d, n, c)| Token {
        user: &creds.user,
        digest: d,
        nonce: n,
        created: c,
    });
    let body = build(token.as_ref());
    let body = Body {
        content_type: "application/soap+xml; charset=utf-8",
        data: body.as_bytes(),
    };
    let r = request(ip, port, "POST", path, creds.login(), Some(&body))
        .await
        .ok_or(SnapError::NoSnapshot)?;
    let text = String::from_utf8_lossy(&r.body).into_owned();
    if r.status == 401 || media::soap_denied(&text) {
        return Err(creds.refusal(&r));
    }
    if r.status != 200 {
        return Err(SnapError::NoSnapshot);
    }
    Ok(text)
}

/// Подпись UsernameToken: (digest, nonce, created).
fn ws_token(creds: &Creds) -> Option<(String, String, String)> {
    if !media::valid_user(&creds.user) {
        return None;
    }
    let mut nonce = [0u8; 16];
    SystemRandom::new().fill(&mut nonce).ok()?;
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let created = media::utc_stamp(secs);
    let mut data = nonce.to_vec();
    data.extend_from_slice(created.as_bytes());
    data.extend_from_slice(creds.pass.as_bytes());
    let d = digest(&SHA1_FOR_LEGACY_USE_ONLY, &data);
    Some((base64(d.as_ref()), base64(&nonce), created))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn token_only_for_valid_user() {
        let ok = Creds {
            user: "admin".into(),
            pass: "x".into(),
            basic: false,
        };
        let (d, n, c) = ws_token(&ok).unwrap();
        assert_eq!((d.len(), n.len()), (28, 24));
        assert!(c.ends_with('Z'));
        let bad = Creds {
            user: "a\"b".into(),
            pass: "x".into(),
            basic: false,
        };
        assert!(ws_token(&bad).is_none());
    }

    /// Камера на 127.0.0.1: ISAPI отвечает 404, ONVIF даёт адрес снимка.
    #[tokio::test]
    async fn falls_back_to_onvif_snapshot() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut c, _) = l.accept().await.unwrap();
                let mut b = vec![0u8; 8192];
                let n = c.read(&mut b).await.unwrap();
                let req = String::from_utf8_lossy(&b[..n]).to_string();
                let reply = if req.contains("GetProfiles") {
                    r#"HTTP/1.0 200 OK

<trt:Profiles token="P1"/>"#
                        .replace('\n', "\r\n")
                } else if req.contains("GetSnapshotUri") {
                    format!(
                        "HTTP/1.0 200 OK\r\n\r\n<tt:Uri>http://127.0.0.1:{port}/onvif/snap.jpg</tt:Uri>"
                    )
                } else if req.starts_with("GET /onvif/snap.jpg") {
                    "HTTP/1.0 200 OK\r\n\r\n\u{0}".into()
                } else {
                    "HTTP/1.0 404 Not Found\r\n\r\n".into()
                };
                let mut bytes = reply.into_bytes();
                if req.starts_with("GET /onvif/snap.jpg") {
                    bytes.pop();
                    bytes.extend_from_slice(&[0xff, 0xd8, 0xff, 0xd9]);
                }
                let _ = c.write_all(&bytes).await;
            }
        });
        let info = CamInfo {
            onvif: Some(format!("http://127.0.0.1:{port}/onvif/device_service")),
            brand: Some("Tapo".into()),
            ..CamInfo::default()
        };
        let creds = Creds {
            user: "admin".into(),
            pass: "x".into(),
            basic: false,
        };
        let (jpeg, at) = snapshot(Ipv4Addr::LOCALHOST, &info, &creds, None)
            .await
            .unwrap();
        assert_eq!(jpeg, [0xff, 0xd8, 0xff, 0xd9]);
        assert_eq!(at.path, "/onvif/snap.jpg");
    }

    /// Камера просит Basic по обычному HTTP, согласия нет: пароль не уходит.
    #[tokio::test]
    async fn no_basic_without_consent() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                let (mut c, _) = l.accept().await.unwrap();
                let mut b = vec![0u8; 4096];
                let n = c.read(&mut b).await.unwrap();
                let _ = tx.send(String::from_utf8_lossy(&b[..n]).contains("Authorization:"));
                let _ = c
                    .write_all(b"HTTP/1.0 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"cam\"\r\n\r\n")
                    .await;
            }
        });
        let mut creds = Creds {
            user: "admin".into(),
            pass: "x".into(),
            basic: false,
        };
        let got = fetch(Ipv4Addr::LOCALHOST, port, "/snap.jpg", &creds).await;
        assert_eq!(got, Err(SnapError::Plain));
        assert_eq!(rx.recv().await, Some(false));
        assert!(rx.try_recv().is_err());
        // С согласием — одна попытка с паролем.
        creds.basic = true;
        let got = fetch(Ipv4Addr::LOCALHOST, port, "/snap.jpg", &creds).await;
        assert_eq!(got, Err(SnapError::Auth));
        assert_eq!(rx.recv().await, Some(false));
        assert_eq!(rx.recv().await, Some(true));
    }
}
