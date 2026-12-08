//! JSON для скриптов: те же поля, что в модели ядра.

use scanner_core::docker::Env;
use scanner_core::{Host, NetworkInfo};

#[derive(serde::Serialize)]
struct Out<'a> {
    networks: &'a [NetworkInfo],
    hosts: &'a [&'a Host],
    /// Окружения Portainer (`--portainer`): сети и контейнеры Docker.
    #[serde(skip_serializing_if = "<[Env]>::is_empty")]
    docker: &'a [Env],
}

pub fn render(nets: &[NetworkInfo], hosts: &[&Host], docker: &[Env]) -> Result<String, String> {
    let mut s = serde_json::to_string_pretty(&Out {
        networks: nets,
        hosts,
        docker,
    })
    .map_err(|e| e.to_string())?;
    s.push('\n');
    Ok(s)
}
