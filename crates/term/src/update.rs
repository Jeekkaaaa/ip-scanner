//! `ipscan --update`: спросить GitHub о последнем выпуске и, если он новее,
//! поставить его на место этого файла. Сам `ipscan` в интернет не ходит —
//! только по этой команде.

use std::process::ExitCode;

use scanner_core::update::{Program, is_newer};
use scanner_probes::update as net;

pub fn run() -> ExitCode {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match rt.block_on(update()) {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn update() -> Result<String, String> {
    net::remove_leftovers();
    let current = env!("CARGO_PKG_VERSION");
    let Some(release) = net::latest().await? else {
        return Ok("выпусков пока нет".into());
    };
    if !is_newer(&release.version, current) {
        return Ok(format!("ipscan {current} — последняя версия"));
    }
    let Some(name) = net::asset_for(Program::Terminal).filter(|n| release.asset(n).is_some())
    else {
        return Err(format!(
            "есть {} (у вас {current}), но готового файла для этой системы нет: {}",
            release.version, release.page
        ));
    };
    eprintln!("скачиваю {} {}…", name, release.version);
    let bytes = net::fetch_verified(&release, name).await?;
    let path = net::replace_self(&bytes)?;
    Ok(format!(
        "ipscan обновлён: {current} → {} ({})",
        release.version,
        path.display()
    ))
}
