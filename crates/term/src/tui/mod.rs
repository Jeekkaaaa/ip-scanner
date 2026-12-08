//! Полноэкранный режим: таблица, карта деревом, карточка и действия.
//! Скан идёт в рантайме tokio, интерфейс забирает события раз в 100 мс.

mod actions;
mod app;
mod draw;
mod keys;
mod tree;

use std::io;
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use scanner_core::{CancelToken, ScanEvent};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::args::Args;
use crate::source;
use app::{App, Tone};
use keys::Effect;

const TICK: Duration = Duration::from_millis(100);

struct Scan {
    rx: Option<UnboundedReceiver<ScanEvent>>,
    cancel: CancelToken,
    snmp: Option<tokio::sync::oneshot::Receiver<source::SnmpResult>>,
    pve: Option<tokio::sync::oneshot::Receiver<source::PveResult>>,
    pt: Option<tokio::sync::oneshot::Receiver<source::PtResult>>,
}

pub fn run(args: &Args, rt: &tokio::runtime::Runtime) -> Result<(), String> {
    let (nets, demo_hosts) = match args.demo {
        Some(n) => {
            let (nets, hosts) = source::demo(n);
            (nets, Some(hosts))
        }
        None => (source::networks(&args.nets)?, None),
    };
    let mut app = App::new(nets, args);
    let mut scan = Scan {
        rx: None,
        cancel: CancelToken::default(),
        snmp: None,
        pve: None,
        pt: None,
    };
    match demo_hosts {
        Some(hosts) => {
            for h in hosts {
                app.apply(ScanEvent::Host(Box::new(h)));
            }
        }
        None => start(&mut app, &mut scan, rt),
    }
    app.refresh();

    let mut term = ratatui::try_init().map_err(|e| format!("терминал: {e}"))?;
    let result = event_loop(&mut term, &mut app, &mut scan, rt);
    ratatui::restore();
    scan.cancel.cancel();
    result.map_err(|e| e.to_string())
}

fn start(app: &mut App, scan: &mut Scan, rt: &tokio::runtime::Runtime) {
    scan.cancel.cancel();
    scan.cancel = CancelToken::default();
    app.hosts.clear();
    scan.rx = Some(source::start(
        rt.handle(),
        app.nets.clone(),
        app.ports,
        &app.extra_ports,
        scan.cancel.clone(),
    ));
}

fn event_loop(
    term: &mut DefaultTerminal,
    app: &mut App,
    scan: &mut Scan,
    rt: &tokio::runtime::Runtime,
) -> io::Result<()> {
    loop {
        if drain(app, scan, rt) {
            app.refresh();
        }
        term.draw(|f| draw::frame(f, app))?;
        if !event::poll(TICK)? {
            continue;
        }
        let Event::Key(k) = event::read()? else {
            continue;
        };
        // На Windows приходят и отпускания клавиш.
        if k.kind != KeyEventKind::Press {
            continue;
        }
        match keys::handle(app, k) {
            Effect::None => {}
            Effect::Quit => return Ok(()),
            Effect::Rescan if app.demo => app.say("В демо-режиме скана нет", Tone::Info),
            Effect::Rescan => {
                start(app, scan, rt);
                app.refresh();
            }
            Effect::Run(cmd) => {
                let (text, tone) = run_here(term, &cmd)?;
                app.say(text, tone);
            }
        }
    }
}

/// Забрать накопившиеся события скана; `true`, если что-то изменилось.
fn drain(app: &mut App, scan: &mut Scan, rt: &tokio::runtime::Runtime) -> bool {
    let mut changed = false;
    if let Some(rx) = scan.snmp.as_mut()
        && let Ok(r) = rx.try_recv()
    {
        let text = source::apply_snmp(app.hosts.values_mut(), &r, &app.nets);
        app.say(text, Tone::Info);
        scan.snmp = None;
        changed = true;
    }
    if let Some(rx) = scan.pve.as_mut()
        && let Ok(r) = rx.try_recv()
    {
        let text = source::apply_proxmox(app.hosts.values_mut(), r);
        app.say(text, Tone::Info);
        scan.pve = None;
        app.refresh();
        changed = true;
    }
    if let Some(rx) = scan.pt.as_mut()
        && let Ok(r) = rx.try_recv()
    {
        let tone = if r.is_ok() { Tone::Info } else { Tone::Error };
        app.say(source::portainer_summary(&r), tone);
        scan.pt = None;
        changed = true;
    }
    let Some(rx) = scan.rx.as_mut() else {
        return changed;
    };
    while let Ok(ev) = rx.try_recv() {
        let finished = matches!(ev, ScanEvent::Finished { .. });
        app.apply(ev);
        changed = true;
        if finished {
            scan.rx = None;
            // После скана — коммутаторы по SNMP, если дали community.
            if let Some(c) = app.snmp.clone() {
                let hosts = app.hosts.values().cloned().collect();
                scan.snmp = Some(source::snmp(rt.handle(), &app.nets, hosts, c));
                app.say("Спрашиваю коммутаторы по SNMP…", Tone::Info);
            }
            // И имена из Proxmox, если дан адрес.
            if let Some((url, pin)) = app.proxmox.clone() {
                match source::proxmox(rt.handle(), &url, pin) {
                    Ok(rx) => scan.pve = Some(rx),
                    Err(e) => app.say(e, Tone::Error),
                }
            }
            if let Some((url, pin)) = app.portainer.clone() {
                match source::portainer(rt.handle(), &url, pin) {
                    Ok(rx) => scan.pt = Some(rx),
                    Err(e) => app.say(e, Tone::Error),
                }
            }
            break;
        }
    }
    changed
}

/// Отдать терминал программе (ssh) и вернуться, когда она закончит.
fn run_here(term: &mut DefaultTerminal, cmd: &[String]) -> io::Result<(String, Tone)> {
    disable_raw_mode()?;
    execute!(io::stdout(), LeaveAlternateScreen)?;
    println!("{}  (выход из сессии вернёт в сканер)\n", cmd.join(" "));
    let status = std::process::Command::new(&cmd[0]).args(&cmd[1..]).status();
    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen)?;
    term.clear()?;
    Ok(match status {
        Ok(s) if s.success() => (format!("{} закрыт", cmd[0]), Tone::Ok),
        Ok(s) => (
            format!("{} завершился с кодом {}", cmd[0], s.code().unwrap_or(-1)),
            Tone::Error,
        ),
        Err(e) => (format!("не запустился {}: {e}", cmd[0]), Tone::Error),
    })
}
