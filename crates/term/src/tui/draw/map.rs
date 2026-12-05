//! Вкладка «Карта»: дерево сети строками с линиями.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{HighlightSpacing, List, ListItem, ListState};

use super::rgb;
use crate::labels::{self, INK, INK_2, INK_3, OVERLAY, PRIMARY};
use crate::tui::app::App;
use crate::tui::tree::{Node, Row};

const NAME_WIDTH: usize = 24;

pub fn draw(f: &mut Frame, area: Rect, app: &App) {
    let items: Vec<ListItem> = app
        .rows
        .iter()
        .map(|r| ListItem::new(line(r, app)))
        .collect();
    let list = List::new(items)
        .highlight_style(Style::new().bg(rgb(OVERLAY)).add_modifier(Modifier::BOLD))
        .highlight_symbol("▌")
        .highlight_spacing(HighlightSpacing::Always);
    let mut state = ListState::default().with_selected(app.tree_index());
    f.render_stateful_widget(list, area, &mut state);
}

fn line(r: &Row, app: &App) -> Line<'static> {
    let dim = Style::new().fg(rgb(INK_3));
    let mut s = vec![Span::styled(r.prefix.clone(), dim)];
    let fold = match r.open {
        Some(true) => "▾ ",
        Some(false) => "▸ ",
        None => "",
    };
    match &r.node {
        Node::Internet => s.push(Span::styled(
            format!("{fold}Интернет"),
            Style::new().fg(rgb(INK)).add_modifier(Modifier::BOLD),
        )),
        Node::Gateway(ip) => {
            s.push(Span::styled(
                format!("{fold}шлюз "),
                Style::new().fg(rgb(INK_2)),
            ));
            s.push(Span::styled(
                ip.to_string(),
                Style::new().fg(rgb(labels::color(scanner_core::DeviceKind::Router))),
            ));
            if let Some(h) = app.hosts.get(ip) {
                s.push(Span::styled(
                    format!("  {}  {}", labels::name(h), labels::vendor(h)),
                    Style::new().fg(rgb(INK_2)),
                ));
            }
        }
        Node::Network(id) => {
            if let Some(n) = app.nets.iter().find(|n| &n.id == id) {
                let found = app.hosts.values().filter(|h| &h.network_id == id).count();
                s.push(Span::styled(
                    format!("{fold}{}", n.cidr()),
                    Style::new().fg(rgb(PRIMARY)).add_modifier(Modifier::BOLD),
                ));
                s.push(Span::styled(
                    format!("  {} · это ПК {} · найдено {found}", n.name, n.addr),
                    Style::new().fg(rgb(INK_2)),
                ));
            }
        }
        Node::Group { kind, count, .. } => s.push(Span::styled(
            format!("{fold}{} ({count})", labels::group(*kind)),
            Style::new().fg(rgb(labels::color(*kind))),
        )),
        Node::Device(ip) => {
            let Some(h) = app.hosts.get(ip) else {
                return Line::from(s);
            };
            s.push(Span::styled(
                format!("{fold}{:<15}", ip.to_string()),
                Style::new().fg(rgb(labels::color(h.kind))),
            ));
            let name = labels::fit(&labels::name(h), NAME_WIDTH);
            let pad =
                NAME_WIDTH.saturating_sub(unicode_width::UnicodeWidthStr::width(name.as_str()));
            s.push(Span::styled(
                format!("  {name}{}", " ".repeat(pad)),
                Style::new().fg(rgb(INK)),
            ));
            s.push(Span::styled(format!("  {}", labels::ports(h)), dim));
            if let Some(v) = h.virtual_platform() {
                s.push(Span::styled(format!("  ВМ {v}"), dim));
            }
            let also: Vec<String> = app
                .hosts
                .values()
                .filter(|o| {
                    o.ip != h.ip
                        && o.mac.is_some()
                        && o.mac == h.mac
                        && o.network_id == h.network_id
                })
                .map(|o| o.ip.to_string())
                .collect();
            if !also.is_empty() && also.len() < scanner_core::topology::MAX_SHARED {
                s.push(Span::styled(
                    format!("  тот же MAC: {}", also.join(", ")),
                    dim,
                ));
            }
        }
    }
    Line::from(s)
}
