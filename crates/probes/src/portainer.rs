//! Запросы к API Portainer: только чтение. Разбор ответов и достройка карты —
//! в `scanner_core::docker`.

use std::net::Ipv4Addr;

use scanner_core::docker::{self, Env};
use serde_json::Value;

use crate::https::{self, Endpoint};

/// Адрес Portainer и ключ API (My account → Access tokens).
#[derive(Clone)]
pub struct Access {
    pub endpoint: Endpoint,
    pub key: String,
}

impl Access {
    pub fn new(url: &str, key: &str, pin: Option<[u8; 32]>) -> Result<Self, String> {
        let key = key.trim().to_string();
        if key.is_empty() || key.contains(char::is_whitespace) {
            return Err("ключ Portainer: одна строка без пробелов (ptr_…)".into());
        }
        Ok(Self {
            endpoint: Endpoint::parse(url, pin)?,
            key,
        })
    }
}

async fn get(a: &Access, path: &str) -> Result<Value, String> {
    let (code, body) = https::get(&a.endpoint, path, &[("X-API-Key", a.key.as_str())]).await?;
    match code {
        200 => serde_json::from_slice(&body).map_err(|e| format!("ответ Portainer: {e}")),
        401 => Err("Portainer: ключ не подходит".into()),
        403 => Err(format!("Portainer: нет прав на {path}")),
        c => Err(format!("Portainer: {path} — ответ {c}")),
    }
}

/// Адрес самого Portainer: по нему стоит локальное окружение (Docker на том же хосте).
async fn own_ip(host: &str) -> Option<Ipv4Addr> {
    if let Ok(ip) = host.parse() {
        return Some(ip);
    }
    tokio::net::lookup_host((host, 443))
        .await
        .ok()?
        .find_map(|a| match a.ip() {
            std::net::IpAddr::V4(v4) => Some(v4),
            _ => None,
        })
}

/// Окружения с сетями и контейнерами. Недоступное окружение пропускаем.
pub async fn fetch(a: &Access) -> Result<Vec<Env>, String> {
    let endpoints = docker::parse_endpoints(&get(a, "/api/endpoints").await?);
    let portainer = own_ip(&a.endpoint.host).await;
    let mut out = Vec::new();
    for ep in endpoints.into_iter().filter(|e| e.up) {
        let base = format!("/api/endpoints/{}/docker", ep.id);
        let Ok(nets) = get(a, &format!("{base}/networks")).await else {
            continue;
        };
        let Ok(ctrs) = get(a, &format!("{base}/containers/json?all=1")).await else {
            continue;
        };
        out.push(Env {
            id: ep.id,
            host: docker::endpoint_host(&ep.url, portainer),
            name: ep.name,
            networks: docker::parse_networks(&nets),
            containers: docker::parse_containers(&ctrs),
        });
    }
    Ok(out)
}
