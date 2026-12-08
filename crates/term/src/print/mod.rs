//! Режимы `--cli` и `--json`: скан до конца, затем вывод одним куском.
//! Ход скана — в stderr, чтобы stdout оставался чистым для конвейера.

mod docker;
mod json;
mod table;

use std::collections::HashMap;
use std::io::{IsTerminal, Write};
use std::net::Ipv4Addr;
use std::time::Instant;

use scanner_core::{CancelToken, Host, NetworkInfo, PortMode, ScanEvent, query};

use crate::args::{Args, Mode};
use crate::{labels, source};

pub fn run(args: &Args, rt: &tokio::runtime::Runtime) -> Result<(), String> {
    let started = Instant::now();
    let mut envs = Vec::new();
    let (nets, hosts) = match args.demo {
        Some(n) => source::demo(n),
        None => {
            let nets = source::networks(&args.nets)?;
            let mut hosts = rt.block_on(collect(rt, nets.clone(), args.ports, &args.extra_ports));
            if let Some(c) = &args.snmp {
                let rx = source::snmp(rt.handle(), &nets, hosts.clone(), c.clone());
                if let Ok(r) = rt.block_on(rx) {
                    eprintln!("{}", source::apply_snmp(hosts.iter_mut(), &r, &nets));
                }
            }
            if let Some(url) = &args.proxmox {
                eprintln!("{}", proxmox(rt, url, args.proxmox_pin, &mut hosts));
            }
            if let Some(url) = &args.portainer {
                let r = match source::portainer(rt.handle(), url, args.portainer_pin) {
                    Ok(rx) => rt
                        .block_on(rx)
                        .unwrap_or_else(|_| Err("запрос прервался".into())),
                    Err(e) => Err(e),
                };
                eprintln!("{}", source::portainer_summary(&r));
                envs = r.unwrap_or_default();
            }
            if let Some(url) = &args.zabbix_api {
                eprintln!("{}", zabbix_api(rt, url, args.yes, &nets, &hosts));
            }
            (nets, hosts)
        }
    };
    let by_ip: HashMap<Ipv4Addr, &Host> = hosts.iter().map(|h| (h.ip, h)).collect();
    let view: Vec<&Host> = query::view(hosts.iter(), &args.filter, args.sort, args.asc)
        .iter()
        .map(|ip| by_ip[ip])
        .collect();

    let out = match args.mode {
        Mode::Json => json::render(&nets, &view, &envs)?,
        Mode::Zabbix(version) => {
            use scanner_core::zabbix;
            let opts = zabbix::Options {
                version,
                ..zabbix::Options::default()
            };
            let wiring = scanner_core::topology::Wiring::default();
            let plan = zabbix::plan(&nets, &hosts, &wiring, &opts);
            eprintln!(
                "Zabbix {}: узлов {}, групп {}, ждут пароля или токена {}. Импорт: Data collection → Hosts → Import (картинки не отмечать)",
                version.key(),
                plan.hosts.len(),
                plan.groups.len(),
                plan.waiting_secrets()
            );
            zabbix::yaml(&plan, version)
        }
        Mode::Scheme => {
            let all: HashMap<Ipv4Addr, Host> = hosts.iter().map(|h| (h.ip, h.clone())).collect();
            let visible = view.iter().map(|h| h.ip).collect();
            let width = term_width().unwrap_or(120);
            ansi(
                &crate::scheme::build(&nets, &all, &visible, width),
                args.color,
            )
        }
        Mode::Csv => scanner_core::csv::render(
            &scanner_core::csv::HEADER,
            view.iter().copied(),
            |h| labels::label(h.kind).to_string(),
            |h| {
                nets.iter()
                    .find(|n| n.id == h.network_id)
                    .map(|n| format!("{} {}", n.name, n.cidr()))
                    .unwrap_or_default()
            },
        ),
        _ => table::render(&nets, &view, args.color) + &docker::render(&envs),
    };
    let mut stdout = std::io::stdout().lock();
    // Закрытый конвейер (`| head`) — не ошибка.
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    if args.mode == Mode::Table {
        eprintln!(
            "{} из {} устройств, {:.1} с",
            view.len(),
            hosts.len(),
            started.elapsed().as_secs_f32()
        );
    }
    Ok(())
}

/// Сравнение с Zabbix и, с `--yes`, отправка. Токен — только из окружения.
fn zabbix_api(
    rt: &tokio::runtime::Runtime,
    url: &str,
    yes: bool,
    nets: &[NetworkInfo],
    hosts: &[Host],
) -> String {
    use scanner_core::zabbix::{self, sync};
    use scanner_probes::zabbix as api;
    let Ok(token) = std::env::var("ZABBIX_TOKEN") else {
        return "Zabbix: задайте токен в ZABBIX_TOKEN (Users → API tokens)".into();
    };
    let access = match api::Access::new(url, &token, None) {
        Ok(a) => a,
        Err(e) => return e,
    };
    let map_name = zabbix::Options::default().map_name;
    let state = match rt.block_on(api::state(&access, &map_name)) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let opts = zabbix::Options {
        version: state.format,
        ..zabbix::Options::default()
    };
    let far: Vec<String> = zabbix::reach::far_nets(nets, state.server)
        .iter()
        .filter_map(|id| nets.iter().find(|n| &n.id == id).map(|n| n.cidr()))
        .collect();
    let plan = zabbix::plan(nets, hosts, &Default::default(), &opts);
    let diff = sync::diff(&plan, &state.existing, &state.templates);
    let (add, update, keep) = diff.count();
    let mut out = format!(
        "Zabbix {}: добавлю {add}, обновлю {update}, не трону {keep}",
        state.version
    );
    if keep > 0 {
        out.push_str(&format!(" (уже есть: {})", diff.kept().join(", ")));
    }
    if !diff.missing_templates.is_empty() {
        out.push_str(&format!(
            "; нет шаблонов, пропущу: {}",
            diff.missing_templates.join(", ")
        ));
    }
    if access.plain() {
        out.push_str("; внимание: HTTP — токен идёт по сети открытым текстом");
    }
    if state.map_exists {
        out.push_str(&format!(
            "; карта «{map_name}» уже есть и будет перезаписана, ручные правки на ней пропадут"
        ));
    }
    if !far.is_empty() {
        out.push_str(&format!(
            "; сервер Zabbix не в сетях {}: если он до них не достаёт, нужен Zabbix proxy",
            far.join(", ")
        ));
    }
    if !yes {
        out.push_str(". Отправить: то же с --yes");
        return out;
    }
    let to_send = sync::for_import(&plan, &diff);
    let yaml = zabbix::yaml(&to_send, state.format);
    if let Err(e) = rt.block_on(api::import(&access, state.format, &yaml)) {
        return format!("{out}. Импорт не прошёл: {e}");
    }
    let colored = match rt.block_on(api::color_links(&access, state.format, &opts.map_name)) {
        Ok(0) => String::new(),
        Ok(n) => format!(", связей с триггером порта: {n}"),
        Err(e) => format!(", связи не окрашены: {e}"),
    };
    match rt.block_on(api::dashboard(&access, state.format, &opts.map_name)) {
        Ok(()) => format!(
            "{out}. Отправлено, дашборд «{}» с картой готов{colored}",
            opts.map_name
        ),
        Err(e) => format!("{out}. Отправлено, но дашборд не создан: {e}"),
    }
}

/// Имена из Proxmox; токен — только из окружения, чтобы не светить в истории команд.
fn proxmox(
    rt: &tokio::runtime::Runtime,
    url: &str,
    pin: Option<[u8; 32]>,
    hosts: &mut [Host],
) -> String {
    match source::proxmox(rt.handle(), url, pin) {
        Ok(rx) => {
            let r = rt
                .block_on(rx)
                .unwrap_or_else(|_| Err("запрос прервался".into()));
            source::apply_proxmox(hosts.iter_mut(), r)
        }
        Err(e) => e,
    }
}

async fn collect(
    rt: &tokio::runtime::Runtime,
    nets: Vec<NetworkInfo>,
    ports: PortMode,
    extra_ports: &[u16],
) -> Vec<Host> {
    let progress = std::io::stderr().is_terminal();
    let mut rx = source::start(
        rt.handle(),
        nets,
        ports,
        extra_ports,
        CancelToken::default(),
    );
    let mut hosts: HashMap<Ipv4Addr, Host> = HashMap::new();
    while let Some(ev) = rx.recv().await {
        match ev {
            ScanEvent::Host(h) => {
                hosts.insert(h.ip, *h);
            }
            ScanEvent::Started { total } => {
                if let Some(t) = scanner_core::ScanOptions::new(ports).estimate(total) {
                    eprintln!(
                        "без следов: адресов {total}, по одному с паузой, около {} с",
                        t.as_secs()
                    );
                }
            }
            ScanEvent::Progress { done, total } if progress => {
                eprint!("\rскан {done}/{total}, найдено {}   ", hosts.len());
            }
            ScanEvent::Finished { .. } => break,
            _ => {}
        }
    }
    if progress {
        eprint!("\r\x1b[2K");
    }
    hosts.into_values().collect()
}

fn term_width() -> Option<usize> {
    if let Ok(c) = std::env::var("COLUMNS") {
        return c.parse().ok();
    }
    ratatui::crossterm::terminal::size()
        .ok()
        .map(|(w, _)| w as usize)
}

/// Строки ratatui в текст: с цветом — escape-последовательностями, без — как есть.
fn ansi(lines: &[ratatui::text::Line<'_>], color: bool) -> String {
    use ratatui::style::{Color, Modifier};
    let mut out = String::new();
    for l in lines {
        for s in &l.spans {
            match (color, s.style.fg) {
                (true, Some(Color::Rgb(r, g, b))) => {
                    let bold = if s.style.add_modifier.contains(Modifier::BOLD) {
                        "1;"
                    } else {
                        ""
                    };
                    out.push_str(&format!("\x1b[{bold}38;2;{r};{g};{b}m{}\x1b[0m", s.content));
                }
                _ => out.push_str(&s.content),
            }
        }
        out.push('\n');
    }
    out
}
