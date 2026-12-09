//! Откуда берутся устройства: настоящий скан или демо-данные.

use std::sync::Arc;

use scanner_core::{CancelToken, Host, NetworkInfo, PortMode, ScanEvent, ScanOptions, demo, scan};
use scanner_probes::{SystemProbes, list_networks};
use tokio::sync::{mpsc, oneshot};

/// Сети компьютера с учётом `--net`: имя интерфейса, его адрес или подсеть.
/// Подсеть, которой нет на интерфейсах (за роутером, VPN), сканируется диапазоном.
pub fn networks(wanted: &[String]) -> Result<Vec<NetworkInfo>, String> {
    let all = list_networks();
    if wanted.is_empty() {
        return Ok(all);
    }
    let mut picked: Vec<NetworkInfo> = all
        .iter()
        .filter(|n| wanted.iter().any(|w| net_matches(n, w)))
        .cloned()
        .collect();
    // Каждое имя из `--net` должно что-то найти: опечатка в одном из
    // нескольких не должна молча сузить скан до остальных.
    let mut unknown = Vec::new();
    for w in wanted {
        if all.iter().any(|n| net_matches(n, w)) {
            continue;
        }
        let looks_like_range = w.chars().next().is_some_and(|c| c.is_ascii_digit());
        if looks_like_range {
            picked.push(NetworkInfo::range(w).map_err(|e| format!("{w}: {e}"))?);
        } else {
            unknown.push(w.as_str());
        }
    }
    if !unknown.is_empty() {
        let names: Vec<String> = all
            .iter()
            .map(|n| format!("{} {}", n.name, n.cidr()))
            .collect();
        return Err(format!(
            "нет такой сети: {}. Есть: {}",
            unknown.join(", "),
            if names.is_empty() {
                "ни одной".into()
            } else {
                names.join(", ")
            }
        ));
    }
    Ok(picked)
}

fn net_matches(n: &NetworkInfo, w: &str) -> bool {
    n.name.eq_ignore_ascii_case(w)
        || n.id == w
        || n.cidr() == w
        || w.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip == n.addr)
}

pub fn demo(count: usize) -> (Vec<NetworkInfo>, Vec<Host>) {
    let d = demo::generate(count);
    (d.nets, d.hosts)
}

/// Опрос коммутаторов по SNMP после скана: сколько ответило и кто за каким портом.
pub type SnmpResult = scanner_core::snmp::Report;

pub fn snmp(
    rt: &tokio::runtime::Handle,
    nets: &[NetworkInfo],
    hosts: Vec<Host>,
    community: String,
) -> oneshot::Receiver<SnmpResult> {
    let (tx, rx) = oneshot::channel();
    let _guard = rt.enter();
    let probes = SystemProbes::new(nets);
    rt.spawn(async move {
        let r = scanner_core::snmp::poll(&probes, &hosts, &community).await;
        let _ = tx.send(r);
    });
    rx
}

/// Ответ Proxmox: кластер и адрес API (узел с этим адресом получает имя узла).
pub type PveResult = Result<(scanner_core::pve::Cluster, Option<std::net::Ipv4Addr>), String>;

/// Имена из Proxmox после скана. Токен — только из IPSCAN_PVE_TOKEN.
pub fn proxmox(
    rt: &tokio::runtime::Handle,
    url: &str,
    pin: Option<[u8; 32]>,
) -> Result<oneshot::Receiver<PveResult>, String> {
    let token = std::env::var("IPSCAN_PVE_TOKEN")
        .map_err(|_| "Proxmox: задайте токен в IPSCAN_PVE_TOKEN (пользователь@realm!имя=секрет)")?;
    let access = scanner_probes::pve::Access::new(url, &token, pin)?;
    let api_ip = access.endpoint.host.parse().ok();
    let (tx, rx) = oneshot::channel();
    rt.spawn(async move {
        let r = scanner_probes::pve::fetch(&access)
            .await
            .map(|c| (c, api_ip));
        let _ = tx.send(r);
    });
    Ok(rx)
}

pub type PtResult = Result<Vec<scanner_core::docker::Env>, String>;

/// Сети и контейнеры Docker из Portainer. Ключ — только из IPSCAN_PORTAINER_KEY.
pub fn portainer(
    rt: &tokio::runtime::Handle,
    url: &str,
    pin: Option<[u8; 32]>,
) -> Result<oneshot::Receiver<PtResult>, String> {
    let key = std::env::var("IPSCAN_PORTAINER_KEY")
        .map_err(|_| "Portainer: задайте ключ в IPSCAN_PORTAINER_KEY (ptr_…)")?;
    let access = scanner_probes::portainer::Access::new(url, &key, pin)?;
    let (tx, rx) = oneshot::channel();
    rt.spawn(async move {
        let _ = tx.send(scanner_probes::portainer::fetch(&access).await);
    });
    Ok(rx)
}

/// Итог Portainer для человека.
pub fn portainer_summary(r: &PtResult) -> String {
    match r {
        Ok(envs) => {
            let ctrs: usize = envs.iter().map(|e| e.containers.len()).sum();
            let up: usize = envs
                .iter()
                .flat_map(|e| &e.containers)
                .filter(|c| c.running)
                .count();
            format!(
                "Portainer: окружений {}, контейнеров {ctrs}, запущено {up}",
                envs.len()
            )
        }
        Err(e) => format!("Portainer: {e}"),
    }
}

/// Имена из Proxmox в устройства; сообщение для человека.
pub fn apply_proxmox<'a>(hosts: impl Iterator<Item = &'a mut Host>, r: PveResult) -> String {
    match r {
        Ok((cluster, api_ip)) => {
            let n = scanner_core::pve::apply(hosts, &cluster, api_ip);
            format!(
                "Proxmox {}: узлов {}, ВМ и контейнеров {}, найдено среди устройств {n}",
                cluster.version.as_deref().unwrap_or("?"),
                cluster.nodes.len(),
                cluster.guests.len()
            )
        }
        Err(e) => format!("Proxmox: {e}"),
    }
}

/// Привязки SNMP в устройства; сообщение для человека. Подсети, которые знают
/// роутеры, а программа нет, — в конце: их можно добавить диапазоном.
pub fn apply_snmp<'a>(
    hosts: impl Iterator<Item = &'a mut Host>,
    r: &SnmpResult,
    nets: &[NetworkInfo],
) -> String {
    let mut linked = 0;
    let mut names = std::collections::HashMap::new();
    let mut cores = Vec::new();
    for h in hosts {
        r.apply(h);
        if h.kind == scanner_core::DeviceKind::LteCore {
            cores.push(h.clone());
        }
        linked += usize::from(h.uplink.is_some());
        if let Some(n) = h.display_name() {
            names.insert(h.ip, n.to_string());
        }
    }
    let mut out = match r.answered {
        0 => "SNMP: никто из оборудования не ответил (не та community или SNMP выключен)".into(),
        n => format!("SNMP: ответило {n}, привязано к портам {linked}"),
    };
    let found = scanner_core::lte::with_pools(&r.subnets, &cores);
    let unknown = scanner_core::snmp::routes::unknown(&found, nets);
    if !unknown.is_empty() {
        let list: Vec<String> = unknown
            .iter()
            .map(|s| {
                let router = names
                    .get(&s.router)
                    .cloned()
                    .unwrap_or_else(|| s.router.to_string());
                format!("{} ({} {router})", s.cidr(), s.source.why())
            })
            .collect();
        out.push_str(&format!(
            "; у роутеров есть ещё подсети: {} — добавьте диапазоном: -n {}",
            list.join(", "),
            unknown[0].cidr()
        ));
    }
    out
}

/// Запускает скан в рантайме и отдаёт канал событий.
pub fn start(
    rt: &tokio::runtime::Handle,
    nets: Vec<NetworkInfo>,
    ports: PortMode,
    extra_ports: &[u16],
    cancel: CancelToken,
) -> mpsc::UnboundedReceiver<ScanEvent> {
    let (tx, rx) = mpsc::unbounded_channel();
    // Клиент ping на Linux создаёт сокет tokio — только внутри рантайма.
    let _guard = rt.enter();
    let probes = Arc::new(SystemProbes::new(&nets));
    rt.spawn(scan(
        probes,
        nets,
        ScanOptions::new(ports).with_extra_ports(extra_ports),
        tx,
        cancel,
    ));
    rx
}
