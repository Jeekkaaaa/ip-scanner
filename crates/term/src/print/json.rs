//! JSON для скриптов: те же поля, что в модели ядра.

use scanner_core::{Host, NetworkInfo};

#[derive(serde::Serialize)]
struct Out<'a> {
    networks: &'a [NetworkInfo],
    hosts: &'a [&'a Host],
}

pub fn render(nets: &[NetworkInfo], hosts: &[&Host]) -> Result<String, String> {
    let mut s = serde_json::to_string_pretty(&Out {
        networks: nets,
        hosts,
    })
    .map_err(|e| e.to_string())?;
    s.push('\n');
    Ok(s)
}
