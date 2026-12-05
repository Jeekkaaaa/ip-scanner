//! Что устройство говорит о себе: заголовок веб-страницы, `Server`, баннер SSH.

use std::net::Ipv4Addr;
use std::time::Duration;

use scanner_core::HttpInfo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::ports::{CONNECT_TIMEOUT, connect};

const READ_TIMEOUT: Duration = Duration::from_millis(1800);
const HTTP_LIMIT: usize = 32 * 1024;

pub async fn http_info(ip: Ipv4Addr, port: u16) -> Option<HttpInfo> {
    let first = fetch(ip, port, "/").await?;
    let mut info = HttpInfo {
        port,
        title: None,
        server: header(&first, "server"),
    };
    if !is_redirect(&first) {
        info.title = title(&first);
        return Some(info);
    }
    // Один шаг по перенаправлению внутри того же устройства и порта; на https не идём.
    if let Some(path) = header(&first, "location").and_then(|l| same_host_path(&l, ip, port))
        && let Some(next) = fetch(ip, port, &path).await
    {
        if !is_redirect(&next) {
            info.title = title(&next);
        }
        info.server = info.server.or_else(|| header(&next, "server"));
    }
    Some(info)
}

fn is_redirect(text: &str) -> bool {
    text.split_whitespace()
        .nth(1)
        .is_some_and(|code| code.starts_with('3'))
}

fn same_host_path(location: &str, ip: Ipv4Addr, port: u16) -> Option<String> {
    if location.starts_with('/') {
        return Some(location.to_string());
    }
    let rest = location.strip_prefix("http://")?;
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    let same = host == ip.to_string() || host == format!("{ip}:{port}");
    same.then_some(path)
}

async fn fetch(ip: Ipv4Addr, port: u16, path: &str) -> Option<String> {
    let mut s = connect(ip, port, CONNECT_TIMEOUT).await?;
    let req = format!(
        "GET {path} HTTP/1.0\r\nHost: {ip}\r\nUser-Agent: ip-scanner\r\nAccept: text/html\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.ok()?;
    let mut buf = Vec::with_capacity(4096);
    let read = async {
        let mut chunk = [0u8; 4096];
        while buf.len() < HTTP_LIMIT {
            match s.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
    };
    let _ = tokio::time::timeout(READ_TIMEOUT, read).await;
    let text = String::from_utf8_lossy(&buf).into_owned();
    text.starts_with("HTTP/").then_some(text)
}

fn header(text: &str, name: &str) -> Option<String> {
    let head = text.split("\r\n\r\n").next()?;
    head.lines().skip(1).find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case(name)
            .then(|| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
}

fn title(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = start + lower[start..].find('>')? + 1;
    let close = open_end + lower[open_end..].find("</title")?;
    let raw = &text[open_end..close];
    let t = decode_entities(&raw.split_whitespace().collect::<Vec<_>>().join(" "));
    let t: String = t.chars().take(80).collect();
    (!t.is_empty()).then_some(t)
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

pub async fn ssh_banner(ip: Ipv4Addr) -> Option<String> {
    let mut s = connect(ip, 22, CONNECT_TIMEOUT).await?;
    let mut buf = [0u8; 256];
    let n = tokio::time::timeout(READ_TIMEOUT, s.read(&mut buf))
        .await
        .ok()?
        .ok()?;
    let line = String::from_utf8_lossy(&buf[..n]);
    let line = line.lines().next()?.trim();
    line.starts_with("SSH-").then(|| line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_title_and_server() {
        let page = "HTTP/1.1 200 OK\r\nServer: nginx/1.25\r\nContent-Type: text/html\r\n\r\n<html><head><TITLE>\n  Synology &amp; Co\n</TITLE></head>";
        assert_eq!(title(page).as_deref(), Some("Synology & Co"));
        assert_eq!(header(page, "server").as_deref(), Some("nginx/1.25"));
        assert!(is_redirect("HTTP/1.1 301 Moved Permanently\r\n"));
    }

    #[test]
    fn follows_only_same_host() {
        let ip = Ipv4Addr::new(10, 0, 0, 1);
        assert_eq!(
            same_host_path("/webfig/", ip, 80).as_deref(),
            Some("/webfig/")
        );
        assert_eq!(
            same_host_path("http://10.0.0.1/a", ip, 80).as_deref(),
            Some("/a")
        );
        assert_eq!(same_host_path("https://10.0.0.1/", ip, 80), None);
        assert_eq!(same_host_path("http://evil.example/", ip, 80), None);
    }
}
