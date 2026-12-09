//! Минимальный клиент API (Proxmox, Portainer, Zabbix): TLS через rustls,
//! HTTP/1.1 с `Connection: close`, ответ целиком. Простой HTTP — только для
//! частных адресов (Zabbix в своей сети часто без HTTPS), см. [`Endpoint::parse_api`].
//!
//! Сертификат проверяется по корням (webpki-roots). Самоподписанный (как у
//! Proxmox по умолчанию) принимается только по заранее известному отпечатку
//! SHA-256 — проверку не отключаем. Если сертификат не прошёл, в ошибке есть
//! его отпечаток: человек сверяет его и задаёт явно.

use std::sync::Arc;
use std::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

const TIMEOUT: Duration = Duration::from_secs(10);
/// Больше ответа API не ждём.
const MAX_BODY: usize = 8 * 1024 * 1024;

/// Куда и как ходить.
#[derive(Clone, Debug)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    /// Отпечаток SHA-256 сертификата, которому доверяем без цепочки.
    pub pin: Option<[u8; 32]>,
    /// HTTPS; `false` — простой HTTP (только частный адрес).
    pub tls: bool,
}

impl Endpoint {
    /// `https://host[:port]` (без пути). Только HTTPS: ключи не уходят открытым текстом.
    pub fn parse(url: &str, pin: Option<[u8; 32]>) -> Result<Self, String> {
        let rest = url
            .trim()
            .trim_end_matches('/')
            .strip_prefix("https://")
            .ok_or("адрес должен начинаться с https://")?;
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) if !h.contains(']') || h.ends_with(']') => {
                (h.to_string(), p.parse().map_err(|_| format!("порт: {p}"))?)
            }
            _ => (rest.to_string(), 443),
        };
        if host.is_empty() || host.contains('/') {
            return Err(format!("адрес: {url}"));
        }
        Ok(Self {
            host,
            port,
            pin,
            tls: true,
        })
    }

    /// Как [`parse`], но `http://` тоже можно — если адрес в частной сети
    /// (10.x, 172.16–31.x, 192.168.x, имена .lan, .local, .home.arpa). Путь после
    /// адреса — в `path` ответа (`/zabbix`). Ключ по HTTP идёт открытым текстом
    /// по своей сети: интерфейс предупреждает об этом.
    pub fn parse_api(url: &str, pin: Option<[u8; 32]>) -> Result<(Self, String), String> {
        let url = url.trim().trim_end_matches('/');
        let (scheme, rest) = url
            .split_once("://")
            .ok_or("адрес вида https://узел или http://10.0.0.5")?;
        let (hostport, path) = match rest.find('/') {
            Some(i) => (&rest[..i], rest[i..].to_string()),
            None => (rest, String::new()),
        };
        match scheme {
            "https" => Ok((Self::parse(&format!("https://{hostport}"), pin)?, path)),
            "http" => {
                let (host, port) = match hostport.rsplit_once(':') {
                    Some((h, p)) => (h.to_string(), p.parse().map_err(|_| format!("порт: {p}"))?),
                    None => (hostport.to_string(), 80),
                };
                if !is_private(&host) {
                    return Err(
                        "по HTTP — только адрес в своей сети; снаружи нужен https://".into(),
                    );
                }
                Ok((
                    Self {
                        host,
                        port,
                        pin: None,
                        tls: false,
                    },
                    path,
                ))
            }
            _ => Err("адрес вида https://узел или http://10.0.0.5".into()),
        }
    }
}

/// Адрес в своей сети: частный IPv4 или локальное имя.
pub fn is_private(host: &str) -> bool {
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_private() || ip.is_loopback(),
        Err(_) => [".lan", ".local", ".home.arpa", ".internal"]
            .iter()
            .any(|s| host.ends_with(s)),
    }
}

/// `12:E3:FF:…` или `12e3ff…` → 32 байта.
pub fn parse_fingerprint(s: &str) -> Result<[u8; 32], String> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 64 {
        return Err("отпечаток SHA-256 — 64 шестнадцатеричных знака".into());
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub fn fingerprint_text(fp: &[u8]) -> String {
    fp.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn sha256(der: &[u8]) -> [u8; 32] {
    let d = ring::digest::digest(&ring::digest::SHA256, der);
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

/// Цепочка по корням, а если задан отпечаток — ровно этот сертификат.
#[derive(Debug)]
struct Verifier {
    pin: Option<[u8; 32]>,
    roots: Arc<rustls::client::WebPkiServerVerifier>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let fp = sha256(end_entity);
        if let Some(pin) = self.pin {
            return if pin == fp {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::General(format!(
                    "отпечаток сертификата сменился: сейчас {}",
                    fingerprint_text(&fp)
                )))
            };
        }
        self.roots
            .verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
            .map_err(|_| {
                rustls::Error::General(format!(
                    "сертификат не подтверждён цепочкой (самоподписанный?); его отпечаток SHA-256 {} — сверьте и задайте явно",
                    fingerprint_text(&fp)
                ))
            })
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

type Pinned = (Option<[u8; 32]>, Arc<ClientConfig>);

/// Готовая конфигурация на каждый отпечаток: корневые сертификаты не
/// собираются на каждый запрос, а повторные соединения к тому же узлу
/// возобновляют сессию TLS (кэш сессий живёт в конфигурации).
fn shared_config(pin: Option<[u8; 32]>) -> Result<Arc<ClientConfig>, String> {
    static CACHE: std::sync::Mutex<Vec<Pinned>> = std::sync::Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, c)) = cache.iter().find(|(p, _)| *p == pin) {
        return Ok(c.clone());
    }
    let c = Arc::new(config(pin)?);
    cache.push((pin, c.clone()));
    Ok(c)
}

fn config(pin: Option<[u8; 32]>) -> Result<ClientConfig, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let webpki = rustls::client::WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        provider.clone(),
    )
    .build()
    .map_err(|e| e.to_string())?;
    let verifier = Arc::new(Verifier {
        pin,
        roots: webpki,
        provider: provider.clone(),
    });
    Ok(ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth())
}

/// GET `path` с заголовками; ответ: код и тело.
pub async fn get(
    ep: &Endpoint,
    path: &str,
    headers: &[(&str, &str)],
) -> Result<(u16, Vec<u8>), String> {
    request(ep, "GET", path, headers, None, TIMEOUT).await
}

/// Запрос с телом (JSON-RPC Zabbix — POST); долгий импорт — с запасом по времени.
pub async fn request(
    ep: &Endpoint,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<(u16, Vec<u8>), String> {
    let raw = with_timeout(
        ep,
        timeout,
        inner(ep, method, path, headers, body, MAX_BODY),
    )
    .await?;
    parse_response(&raw)
}

/// Ответ целиком: код, адрес перенаправления, тело.
pub struct Response {
    pub code: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// GET большого файла (выпуск программы): ответ до `max` байт, заголовок
/// `Location` для перенаправлений — по ним ходит вызывающий.
pub async fn get_file(
    ep: &Endpoint,
    path: &str,
    headers: &[(&str, &str)],
    max: usize,
    timeout: Duration,
) -> Result<Response, String> {
    let raw = with_timeout(ep, timeout, inner(ep, "GET", path, headers, None, max)).await?;
    let (code, body) = parse_response(&raw)?;
    Ok(Response {
        code,
        location: header(&raw, "location"),
        body,
    })
}

/// Значение заголовка ответа (имя без учёта регистра).
fn header(raw: &[u8], name: &str) -> Option<String> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    String::from_utf8_lossy(&raw[..end])
        .lines()
        .skip(1)
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case(name)
                .then(|| v.trim().to_string())
        })
}

async fn with_timeout<F: std::future::Future<Output = Result<Vec<u8>, String>>>(
    ep: &Endpoint,
    timeout: Duration,
    fut: F,
) -> Result<Vec<u8>, String> {
    tokio::time::timeout(timeout, fut).await.map_err(|_| {
        format!(
            "{}:{} не ответил за {} с",
            ep.host,
            ep.port,
            timeout.as_secs()
        )
    })?
}

async fn inner(
    ep: &Endpoint,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    max: usize,
) -> Result<Vec<u8>, String> {
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nUser-Agent: ip-scanner\r\nConnection: close\r\n",
        ep.host
    )
    .into_bytes();
    for (k, v) in headers {
        req.extend_from_slice(format!("{k}: {v}\r\n").as_bytes());
    }
    if let Some(b) = body {
        req.extend_from_slice(format!("Content-Length: {}\r\n\r\n", b.len()).as_bytes());
        req.extend_from_slice(b);
    } else {
        req.extend_from_slice(b"\r\n");
    }
    let tcp = TcpStream::connect((ep.host.trim_matches(['[', ']']), ep.port))
        .await
        .map_err(|e| format!("{}:{}: {e}", ep.host, ep.port))?;
    if !ep.tls {
        return exchange(tcp, &req, max).await;
    }
    let name = ServerName::try_from(ep.host.trim_matches(['[', ']']).to_string())
        .map_err(|e| format!("имя сервера: {e}"))?;
    let connector = TlsConnector::from(shared_config(ep.pin)?);
    let tls = connector.connect(name, tcp).await.map_err(|e| {
        // Ошибка проверщика приходит внутри ошибки ввода-вывода — достаём текст.
        let s = e.to_string();
        s.split_once("General(\"")
            .map(|(_, t)| t.trim_end_matches("\")").to_string())
            .unwrap_or_else(|| s.trim_start_matches("unexpected error: ").to_string())
    })?;
    exchange(tls, &req, max).await
}

/// Отправить запрос и прочитать ответ до закрытия соединения.
async fn exchange<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    mut stream: S,
    req: &[u8],
    max: usize,
) -> Result<Vec<u8>, String> {
    stream.write_all(req).await.map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        match stream.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if raw.len() > max {
                    return Err("ответ слишком большой".into());
                }
            }
            // Сервер закрыл без close_notify — ответ уже есть.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(raw)
}

/// Код ответа и тело (с разбором `Transfer-Encoding: chunked`).
fn parse_response(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("ответ без заголовков")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let code: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or("нет кода ответа")?;
    let body = &raw[split + 4..];
    let chunked = head
        .lines()
        .any(|l| l.to_ascii_lowercase().replace(' ', "") == "transfer-encoding:chunked");
    if !chunked {
        return Ok((code, body.to_vec()));
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("обрезанный ответ")?;
        let size_text = String::from_utf8_lossy(&rest[..line_end]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "размер куска")?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            break;
        }
        if rest.len() < size {
            return Err("обрезанный ответ".into());
        }
        out.extend_from_slice(&rest[..size]);
        rest = rest.get(size + 2..).unwrap_or(&[]);
    }
    Ok((code, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_fingerprints_and_bodies() {
        let e = Endpoint::parse("https://192.168.1.20:8006/", None).unwrap();
        assert_eq!((e.host.as_str(), e.port), ("192.168.1.20", 8006));
        assert_eq!(
            Endpoint::parse("https://pve.example", None).unwrap().port,
            443
        );
        assert!(Endpoint::parse("http://pve.example", None).is_err());
        let (e, path) = Endpoint::parse_api("http://10.0.0.50/zabbix", None).unwrap();
        assert!(!e.tls && e.port == 80 && path == "/zabbix");
        assert!(
            Endpoint::parse_api("http://zabbix.example.com", None).is_err(),
            "снаружи — только https"
        );
        let (e, path) = Endpoint::parse_api("https://zbx.example.com:8443", None).unwrap();
        assert!(e.tls && e.port == 8443 && path.is_empty());

        let fp = parse_fingerprint(
            "12:E3:FF:0E:A6:8E:E8:C5:F9:4A:75:D1:88:A0:5C:8C:51:0B:31:E0:82:67:98:AF:2A:86:86:49:88:7E:F0:38",
        )
        .unwrap();
        assert_eq!(fp[0], 0x12);
        assert!(fingerprint_text(&fp).starts_with("12:E3:FF"));
        assert!(parse_fingerprint("12:E3").is_err());

        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(parse_response(plain).unwrap(), (200, b"{}".to_vec()));
        let chunked =
            b"HTTP/1.1 401 No\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n";
        assert_eq!(parse_response(chunked).unwrap(), (401, b"abcde".to_vec()));
        let moved = b"HTTP/1.1 302 Found\r\nlocation: https://cdn.example/f?a=1\r\n\r\n";
        assert_eq!(
            header(moved, "Location").as_deref(),
            Some("https://cdn.example/f?a=1")
        );
        assert_eq!(header(plain, "location"), None);
    }
}
