//! LTE по запросу человека (открыл карточку): веб-страница абонента без пароля
//! (Huawei HiLink, ZTE), метрики ядра Open5GS, модем этого компьютера через
//! ModemManager. Разбор ответов — в `scanner_core::lte`.

use std::net::Ipv4Addr;
#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg(target_os = "linux")]
use scanner_core::lte::modem;
use scanner_core::lte::{Info, Origin, web};

use crate::http_auth::{Resp, get_with};

fn body(r: &Resp) -> String {
    String::from_utf8_lossy(&r.body).into_owned()
}

/// `Set-Cookie: SessionID=…; path=/` → «SessionID=…».
fn cookie(r: &Resp) -> Option<String> {
    let c = r.header("set-cookie")?.split(';').next()?.trim();
    (!c.is_empty()).then(|| c.to_string())
}

/// Huawei HiLink: токен со стартовой страницы (или SesTokInfo), затем сигнал,
/// сеть и APN. `None` — это не Huawei или без входа ничего не дал.
async fn huawei(ip: Ipv4Addr) -> Option<Info> {
    let start = get_with(ip, 80, "/", "").await?;
    let (mut ck, mut tok) = (cookie(&start), web::huawei_token(&body(&start)));
    if tok.is_none() {
        let st = get_with(ip, 80, "/api/webserver/SesTokInfo", "").await?;
        let b = body(&st);
        tok = web::huawei_token(&b);
        ck = ck.or_else(|| {
            let s = b.split("<SesInfo>").nth(1)?.split("</SesInfo>").next()?;
            Some(s.trim().to_string())
        });
    }
    let mut h = String::new();
    if let Some(c) = &ck {
        h += &format!("Cookie: {c}\r\n");
    }
    if let Some(t) = &tok {
        h += &format!("__RequestVerificationToken: {t}\r\n");
    }
    let mut l = Info::new(Origin::Web);
    let sig = get_with(ip, 80, "/api/device/signal", &h).await?;
    if !web::huawei_signal(&body(&sig), &mut l) {
        return None;
    }
    if let Some(r) = get_with(ip, 80, "/api/net/current-plmn", &h).await {
        web::huawei_plmn(&body(&r), &mut l);
    }
    if let Some(r) = get_with(ip, 80, "/api/dialup/profiles", &h).await {
        web::huawei_apn(&body(&r), &mut l);
    }
    Some(l)
}

/// ZTE MF: один запрос с нужными полями; без `Referer` роутер не отвечает.
async fn zte(ip: Ipv4Addr) -> Option<Info> {
    let path = format!(
        "/goform/goform_get_cmd_process?isTest=false&multi_data=1&cmd={}",
        web::ZTE_FIELDS
    );
    let r = get_with(
        ip,
        80,
        &path,
        &format!("Referer: http://{ip}/index.html\r\n"),
    )
    .await?;
    (r.status == 200).then(|| web::zte(&body(&r)))?
}

/// Абонент с веб-страницей на 80: Huawei, затем ZTE.
pub async fn subscriber(ip: Ipv4Addr) -> Option<Info> {
    match huawei(ip).await {
        Some(l) => Some(l),
        None => zte(ip).await,
    }
}

/// Ядро Open5GS: метрики MME на 9090 (если открыты наружу).
pub async fn core(ip: Ipv4Addr) -> Option<Info> {
    let r = get_with(ip, 9090, "/metrics", "").await?;
    (r.status == 200).then(|| web::open5gs_metrics(&body(&r)))?
}

/// Ответ `mmcli … -J`; нет ModemManager или долго — `None`.
#[cfg(target_os = "linux")]
async fn mmcli(args: &[&str]) -> Option<String> {
    let run = tokio::process::Command::new("mmcli")
        .args(args)
        .arg("-J")
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(Duration::from_secs(5), run)
        .await
        .ok()?
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// LTE-модем этого компьютера (Linux, ModemManager). Только чтение: опрос
/// сигнала модему не включаем — RSRP будет, если его уже включили.
#[cfg(target_os = "linux")]
pub async fn local_modem() -> Option<Info> {
    let (mut l, next) = modem::modem(&mmcli(&["-m", "any"]).await?)?;
    if let Some(s) = mmcli(&["-m", "any", "--signal-get"]).await {
        modem::signal(&s, &mut l);
    }
    if let Some(p) = &next.sim
        && let Some(s) = mmcli(&["-i", p]).await
    {
        modem::sim(&s, &mut l);
    }
    if let Some(p) = &next.bearer
        && let Some(s) = mmcli(&["-b", p]).await
    {
        modem::bearer(&s, &mut l);
    }
    Some(l)
}

/// На Windows и macOS модем пока не спрашиваем: вывод `netsh mbn` зависит от
/// языка системы, разбор будет по образцу с настоящего модема.
#[cfg(not(target_os = "linux"))]
pub async fn local_modem() -> Option<Info> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Свои заголовки уходят в запрос, cookie из ответа читается.
    #[tokio::test]
    async fn get_with_sends_headers() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = vec![0u8; 2048];
            let n = s.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            s.write_all(b"HTTP/1.0 200 OK\r\nSet-Cookie: SessionID=abc; path=/\r\n\r\nok")
                .await
                .unwrap();
            req
        });
        let r = get_with(Ipv4Addr::LOCALHOST, port, "/x", "Referer: http://h/\r\n")
            .await
            .unwrap();
        assert_eq!(cookie(&r).as_deref(), Some("SessionID=abc"));
        assert!(srv.await.unwrap().contains("Referer: http://h/\r\n"));
    }
}
