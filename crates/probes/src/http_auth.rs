//! Обычный HTTP к камерам с паролем: Digest (MD5, qop=auth) или Basic — как
//! ответит камера. Только адрес самой камеры, ответ ограничен по размеру и времени.

use std::net::Ipv4Addr;
use std::time::Duration;

use md5::{Digest, Md5};
use scanner_core::camera::media::base64;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::ports::{CONNECT_TIMEOUT, connect};

/// Кадр 4K в JPEG — около 1–2 МБ; больше 3 МБ не читаем.
pub const LIMIT: usize = 3 * 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(4);

pub struct Resp {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then_some(v.trim())
        })
    }
}

/// Пароль для запроса. `basic: false` — на вызов Basic пароль не отправляем:
/// по обычному HTTP он уходит открытым текстом.
#[derive(Clone, Copy)]
pub struct Login<'a> {
    pub user: &'a str,
    pub pass: &'a str,
    pub basic: bool,
}

/// Устройство просит пароль по Basic (401 с `WWW-Authenticate: Basic`).
pub fn wants_basic(r: &Resp) -> bool {
    r.status == 401
        && r.header("www-authenticate").is_some_and(|c| {
            c.trim_start()
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("basic"))
        })
}

pub struct Body<'a> {
    pub content_type: &'a str,
    pub data: &'a [u8],
}

/// Запрос; на 401 — одна попытка с паролем, если он есть (Basic — только с `basic`).
pub async fn request(
    ip: Ipv4Addr,
    port: u16,
    method: &str,
    path: &str,
    creds: Option<Login<'_>>,
    body: Option<&Body<'_>>,
) -> Option<Resp> {
    let first = send(ip, port, method, path, None, "", body).await?;
    let Some(login) = creds else {
        return Some(first);
    };
    if first.status != 401 || (wants_basic(&first) && !login.basic) {
        return Some(first);
    }
    let challenge = first.header("www-authenticate")?;
    let auth = authorization(challenge, method, path, login.user, login.pass)?;
    send(ip, port, method, path, Some(&auth), "", body).await
}

/// GET без пароля со своими заголовками (`Referer`, `Cookie`…): строки
/// «Имя: значение\r\n».
pub async fn get_with(ip: Ipv4Addr, port: u16, path: &str, headers: &str) -> Option<Resp> {
    send(ip, port, "GET", path, None, headers, None).await
}

/// Заголовок `Authorization` по вызову `WWW-Authenticate`.
pub fn authorization(
    challenge: &str,
    method: &str,
    uri: &str,
    user: &str,
    pass: &str,
) -> Option<String> {
    let (scheme, params) = challenge.trim().split_once(' ').unwrap_or((challenge, ""));
    if scheme.eq_ignore_ascii_case("basic") {
        return Some(format!(
            "Basic {}",
            base64(format!("{user}:{pass}").as_bytes())
        ));
    }
    if !scheme.eq_ignore_ascii_case("digest") {
        return None;
    }
    let get = |k: &str| param(params, k);
    let realm = get("realm")?;
    let nonce = get("nonce")?;
    let ha1 = md5_hex(&format!("{user}:{realm}:{pass}"));
    let ha2 = md5_hex(&format!("{method}:{uri}"));
    let qop_auth = get("qop").is_some_and(|q| q.split(',').any(|x| x.trim() == "auth"));
    let mut out =
        format!(r#"Digest username="{user}", realm="{realm}", nonce="{nonce}", uri="{uri}""#);
    if qop_auth {
        let cnonce = cnonce();
        let resp = md5_hex(&format!("{ha1}:{nonce}:00000001:{cnonce}:auth:{ha2}"));
        out += &format!(r#", qop=auth, nc=00000001, cnonce="{cnonce}", response="{resp}""#);
    } else {
        out += &format!(
            r#", response="{}""#,
            md5_hex(&format!("{ha1}:{nonce}:{ha2}"))
        );
    }
    if let Some(o) = get("opaque") {
        out += &format!(r#", opaque="{o}""#);
    }
    out += ", algorithm=MD5";
    Some(out)
}

/// Значение параметра из `realm="x", nonce="y", qop="auth"`.
fn param(params: &str, key: &str) -> Option<String> {
    let mut rest = params;
    loop {
        rest = rest.trim_start_matches([' ', ',']);
        let (k, after) = rest.split_once('=')?;
        let (v, next) = if let Some(q) = after.strip_prefix('"') {
            let end = q.find('"')?;
            (&q[..end], &q[end + 1..])
        } else {
            let end = after.find(',').unwrap_or(after.len());
            (&after[..end], &after[end..])
        };
        if k.trim().eq_ignore_ascii_case(key) {
            return Some(v.to_string());
        }
        rest = next;
    }
}

/// Случайный cnonce: 8 байт в hex.
fn cnonce() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut b = [0u8; 8];
    // Без системного генератора — время в наносекундах: хуже, но не повторяется.
    if SystemRandom::new().fill(&mut b).is_err() {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        b = t.to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn md5_hex(s: &str) -> String {
    Md5::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn send(
    ip: Ipv4Addr,
    port: u16,
    method: &str,
    path: &str,
    auth: Option<&str>,
    headers: &str,
    body: Option<&Body<'_>>,
) -> Option<Resp> {
    let mut s = connect(ip, port, CONNECT_TIMEOUT).await?;
    let mut req = format!(
        "{method} {path} HTTP/1.0\r\nHost: {ip}\r\nUser-Agent: ip-scanner\r\nConnection: close\r\n"
    );
    if let Some(a) = auth {
        req += &format!("Authorization: {a}\r\n");
    }
    req += headers;
    if let Some(b) = body {
        req += &format!(
            "Content-Type: {}\r\nContent-Length: {}\r\n",
            b.content_type,
            b.data.len()
        );
    }
    req += "\r\n";
    let mut out = req.into_bytes();
    if let Some(b) = body {
        out.extend_from_slice(b.data);
    }
    s.write_all(&out).await.ok()?;
    let mut buf = Vec::new();
    let read = async {
        let mut chunk = [0u8; 16 * 1024];
        while buf.len() < LIMIT {
            match s.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
    };
    let _ = tokio::time::timeout(READ_TIMEOUT, read).await;
    parse(buf)
}

fn parse(buf: Vec<u8>) -> Option<Resp> {
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&buf[..split]).into_owned();
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    Some(Resp {
        status,
        head,
        body: buf[split + 4..].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_matches_rfc_2617_example() {
        // Пример из RFC 2617, раздел 3.5 (cnonce у нас свой — проверяем без qop).
        let ch = r#"Digest realm="testrealm@host.com", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="5ccc069c403ebaf9f0171e9517f40e41""#;
        let a = authorization(ch, "GET", "/dir/index.html", "Mufasa", "Circle Of Life").unwrap();
        assert!(
            a.contains(r#"response="670fd8c2df070c60b045671b8b24ff02""#),
            "{a}"
        );
        assert!(a.contains(r#"opaque="5ccc069c403ebaf9f0171e9517f40e41""#));
        let with_qop = ch.replace("realm=", r#"qop="auth,auth-int", realm="#);
        let a = authorization(&with_qop, "GET", "/", "u", "p").unwrap();
        assert!(a.contains("qop=auth, nc=00000001"));
    }

    #[test]
    fn cnonce_is_random() {
        assert_ne!(cnonce(), cnonce());
        assert_eq!(cnonce().len(), 16);
    }

    #[test]
    fn basic_and_unknown() {
        assert_eq!(
            authorization(r#"Basic realm="cam""#, "GET", "/", "admin", "12345").as_deref(),
            Some("Basic YWRtaW46MTIzNDU=")
        );
        assert!(authorization("Bearer x", "GET", "/", "a", "b").is_none());
    }

    #[tokio::test]
    async fn retries_with_password_after_401() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            for _ in 0..2 {
                let (mut c, _) = l.accept().await.unwrap();
                let mut b = vec![0u8; 2048];
                let n = c.read(&mut b).await.unwrap();
                let req = String::from_utf8_lossy(&b[..n]).to_string();
                let reply: &[u8] = if req.contains("Authorization: Basic") {
                    b"HTTP/1.0 200 OK\r\nContent-Type: image/jpeg\r\n\r\n\xff\xd8\xff"
                } else {
                    b"HTTP/1.0 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\n\r\n"
                };
                c.write_all(reply).await.unwrap();
            }
        });
        let r = request(
            Ipv4Addr::LOCALHOST,
            port,
            "GET",
            "/snap",
            Some(Login {
                user: "a",
                pass: "b",
                basic: true,
            }),
            None,
        )
        .await
        .unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.body, b"\xff\xd8\xff");
        assert_eq!(r.header("content-type"), Some("image/jpeg"));
    }
}
