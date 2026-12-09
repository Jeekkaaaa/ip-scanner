//! Запросы к API Proxmox VE: только чтение (хватает роли PVEAuditor).
//! Разбор ответов и сопоставление с устройствами — в `scanner_core::pve`.

use std::sync::Arc;

use scanner_core::pve::{self, Cluster};
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::https::{self, Endpoint};

/// Адрес и токен. Токен — как в заголовке Proxmox: `пользователь@realm!имя=секрет`.
#[derive(Clone)]
pub struct Access {
    pub endpoint: Endpoint,
    pub token: String,
}

impl Access {
    /// `token` можно и с приставкой `PVEAPIToken=` — как его выдаёт интерфейс Proxmox.
    pub fn new(url: &str, token: &str, pin: Option<[u8; 32]>) -> Result<Self, String> {
        let token = token.trim().trim_start_matches("PVEAPIToken=").to_string();
        let valid = token
            .split_once('!')
            .is_some_and(|(user, rest)| user.contains('@') && rest.contains('='));
        if !valid {
            return Err("токен Proxmox: пользователь@realm!имя=секрет".into());
        }
        Ok(Self {
            endpoint: Endpoint::parse(url, pin)?,
            token,
        })
    }
}

async fn get(a: &Access, path: &str) -> Result<Value, String> {
    let auth = format!("PVEAPIToken={}", a.token);
    let (code, body) = https::get(&a.endpoint, path, &[("Authorization", &auth)]).await?;
    match code {
        200 => serde_json::from_slice(&body).map_err(|e| format!("ответ Proxmox: {e}")),
        401 => Err("Proxmox: токен не подходит".into()),
        403 => Err(format!(
            "Proxmox: нет прав на {path} (нужна роль PVEAuditor на /)"
        )),
        c => Err(format!("Proxmox: {path} — ответ {c}")),
    }
}

/// Сколько конфигураций гостей спрашиваем одновременно.
const PARALLEL: usize = 4;

/// Версия, узлы, ВМ и контейнеры с MAC. Без конфигурации гостя (нет прав) — без MAC.
/// Конфигурации — по [`PARALLEL`] сразу: у кластера их бывают сотни.
pub async fn fetch(a: &Access) -> Result<Cluster, String> {
    let version = get(a, "/api2/json/version")
        .await?
        .pointer("/data/version")
        .and_then(Value::as_str)
        .map(str::to_string);
    let nodes = pve::parse_nodes(&get(a, "/api2/json/nodes").await?);
    let mut guests = pve::parse_resources(&get(a, "/api2/json/cluster/resources?type=vm").await?);
    let shared = Arc::new(a.clone());
    let sem = Arc::new(Semaphore::new(PARALLEL));
    let mut asks = JoinSet::new();
    for (i, g) in guests.iter().enumerate() {
        let kind = match g.info.kind {
            pve::Kind::Lxc => "lxc",
            pve::Kind::Qemu => "qemu",
            pve::Kind::Node => continue,
        };
        let path = format!(
            "/api2/json/nodes/{}/{kind}/{}/config",
            g.info.node, g.info.vmid
        );
        let (a, sem) = (shared.clone(), sem.clone());
        asks.spawn(async move {
            let _permit = sem.acquire_owned().await;
            (
                i,
                get(&a, &path).await.ok().map(|cfg| pve::parse_macs(&cfg)),
            )
        });
    }
    while let Some(done) = asks.join_next().await {
        if let Ok((i, Some(macs))) = done {
            guests[i].macs = macs;
        }
    }
    Ok(Cluster {
        version,
        nodes,
        guests,
    })
}
