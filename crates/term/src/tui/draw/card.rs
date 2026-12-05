//! Карточка устройства: всё, что о нём известно, и действия.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};
use scanner_core::Host;

use super::rgb;
use crate::labels::{self, INK, INK_2, INK_3};
use crate::tui::app::App;

pub fn draw(f: &mut Frame, area: Rect, app: &App, h: &Host, overlay: bool) {
    let tint = labels::color(h.kind);
    let mut lines = vec![];
    let mut fact = |k: &str, v: String| {
        if !v.is_empty() {
            lines.push(Line::from(vec![
                Span::styled(format!("{k:<10}"), Style::new().fg(rgb(INK_3))),
                Span::styled(v, Style::new().fg(rgb(INK))),
            ]));
        }
    };
    fact("IP", h.ip.to_string());
    fact(
        "MAC",
        h.mac
            .map(|m| format!("{m}  {}", labels::vendor(h)))
            .unwrap_or_default(),
    );
    fact("Тип", labels::label(h.kind).to_string());
    fact(
        "DNS",
        h.hostname.as_deref().map(labels::clean).unwrap_or_default(),
    );
    fact(
        "NetBIOS",
        h.netbios.as_deref().map(labels::clean).unwrap_or_default(),
    );
    for w in &h.http {
        let title = w.title.as_deref().map(labels::clean).unwrap_or_default();
        let server = w.server.as_deref().map(labels::clean).unwrap_or_default();
        let both = [title, server]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        fact(&format!("Веб :{}", w.port), both);
    }
    fact(
        "SSH",
        h.ssh_banner
            .as_deref()
            .map(labels::clean)
            .unwrap_or_default(),
    );
    let ttl = h.ttl.map(|t| format!(", TTL {t}")).unwrap_or_default();
    fact("Отклик", format!("{}{ttl}", labels::rtt(h)));
    fact("Порты", labels::ports_named(h));
    if let Some(n) = app.network_of(h) {
        fact("Сеть", format!("{} {}", n.name, n.cidr()));
    }
    if let Some(u) = &h.uplink {
        let parent = app
            .hosts
            .get(&u.parent)
            .map(labels::name)
            .unwrap_or_else(|| u.parent.to_string());
        let mut port = vec![parent];
        port.extend(u.port.clone());
        port.extend(u.alias.as_deref().map(labels::clean));
        port.extend(
            u.speed_mbps
                .map(|s| scanner_core::snmp::speed_text(s, false)),
        );
        if u.poe == Some(true) {
            port.push("PoE".into());
        }
        fact("Порт", port.join(" · "));
        fact(
            "VLAN",
            u.vlan_text().map(|t| labels::clean(&t)).unwrap_or_default(),
        );
    }
    if !h.panel.is_empty() {
        let up = h.panel.iter().filter(|p| p.up == Some(true)).count();
        let free = h.panel.iter().filter(|p| p.up == Some(false)).count();
        fact(
            "Порты SW",
            format!("{} всего, включено {up}, свободно {free}", h.panel.len()),
        );
    }
    if !h.complete {
        lines.push(Line::styled(
            "собираю подробности…",
            Style::new().fg(rgb(INK_3)),
        ));
    }
    lines.push(Line::raw(""));
    lines.extend(actions(h, &app.user));

    let title = labels::name(h);
    let title = if title.is_empty() {
        h.ip.to_string()
    } else {
        title
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(rgb(tint)))
        .title(Span::styled(
            format!(
                " {} ",
                labels::fit(&title, area.width.saturating_sub(6) as usize)
            ),
            Style::new().fg(rgb(tint)).add_modifier(Modifier::BOLD),
        ))
        .title_bottom(Line::from(" Esc закрыть ").right_aligned())
        .padding(Padding::horizontal(1));
    if overlay {
        f.render_widget(Clear, area);
    }
    f.render_widget(
        Paragraph::new(lines)
            .block(block)
            .wrap(Wrap { trim: false }),
        area,
    );
}

/// Действия столбиком; доступные ярче, остальные приглушённо (запустить можно всё равно).
fn actions(h: &Host, user: &str) -> Vec<Line<'static>> {
    let web = h.web_url();
    let mac = h.mac.map(|m| m.to_string());
    let items = [
        ("s", format!("SSH {user}@{}", h.ip), h.has_port(22)),
        (
            "w",
            web.clone().unwrap_or_else(|| "веб-интерфейс".into()),
            web.is_some(),
        ),
        ("r", "RDP".to_string(), h.has_port(3389)),
        ("f", "общие папки".to_string(), h.has_port(445)),
        ("W", "разбудить по сети".to_string(), mac.is_some()),
        ("c m", "скопировать IP, MAC".to_string(), true),
    ];
    items
        .into_iter()
        .map(|(k, what, on)| {
            let (kc, wc) = if on { (INK, INK_2) } else { (INK_3, INK_3) };
            Line::from(vec![
                Span::styled(format!("{k:<4}"), Style::new().fg(rgb(kc))),
                Span::styled(what, Style::new().fg(rgb(wc))),
            ])
        })
        .collect()
}
