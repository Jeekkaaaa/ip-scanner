//! ModemManager: `mmcli -J`.

use std::time::Duration;

use scanner_core::lte::{Info, modem};

/// Ответ `mmcli … -J`; нет ModemManager или долго — `None`.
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

/// LTE-модем этого компьютера. Только чтение: опрос
/// сигнала модему не включаем — RSRP будет, если его уже включили.
pub async fn local() -> Option<Info> {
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
