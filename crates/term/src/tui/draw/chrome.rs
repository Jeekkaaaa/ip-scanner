//! Шапка (сети, ход скана, вкладки, поиск) и строка подсказок.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use scanner_core::query::SortKey;

use super::rgb;
use crate::labels::{DANGER, INK, INK_2, INK_3, PRIMARY, SUCCESS};
use crate::tui::app::ports_label;
use crate::tui::app::{App, Input, Tab, Tone};

pub fn header(f: &mut Frame, area: Rect, app: &App) {
    let [top, bottom] = Layout::vertical([Constraint::Length(1); 2]).areas(area);
    let nets: Vec<String> = app
        .nets
        .iter()
        .map(|n| format!("{} {}", n.cidr(), n.name))
        .collect();
    let left = Line::from(vec![
        Span::styled(
            " IP Scanner",
            Style::new().fg(rgb(PRIMARY)).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  {}", nets.join(" · ")),
            Style::new().fg(rgb(INK_2)),
        ),
    ]);
    f.render_widget(Paragraph::new(left), top);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            status(app),
            Span::raw("   "),
            tab_span("1 таблица", app.tab == Tab::Table),
            Span::raw(" "),
            tab_span("2 карта", app.tab == Tab::Map),
            Span::raw(" "),
            tab_span("3 схема", app.tab == Tab::Scheme),
            Span::raw(" "),
        ]))
        .alignment(Alignment::Right),
        top,
    );

    let editing = app.input == Input::Filter;
    let mut search = vec![Span::styled(" / ", Style::new().fg(rgb(INK_3)))];
    if app.filter.is_empty() && !editing {
        search.push(Span::styled("поиск", Style::new().fg(rgb(INK_3))));
    } else {
        search.push(Span::styled(app.filter.clone(), Style::new().fg(rgb(INK))));
    }
    if editing {
        search.push(Span::styled("▏", Style::new().fg(rgb(PRIMARY))));
    }
    f.render_widget(Paragraph::new(Line::from(search)), bottom);
    let arrow = if app.asc { "▲" } else { "▼" };
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!("{} из {}", app.view.len(), app.hosts.len()),
                Style::new().fg(rgb(INK_3)),
            ),
            Span::styled(
                format!(
                    "   сорт: {} {arrow}   ssh: {} ",
                    sort_name(app.sort),
                    app.user
                ),
                Style::new().fg(rgb(INK_3)),
            ),
        ]))
        .alignment(Alignment::Right),
        bottom,
    );
}

fn status(app: &App) -> Span<'static> {
    let s = &app.scan;
    if app.demo {
        return Span::styled("демо-данные", Style::new().fg(rgb(INK_3)));
    }
    if s.running {
        return Span::styled(
            format!(
                "скан {}/{} · порты {}",
                s.done,
                s.total,
                ports_label(app.ports)
            ),
            Style::new().fg(rgb(PRIMARY)),
        );
    }
    let word = if s.cancelled {
        "прерван"
    } else {
        "готово"
    };
    Span::styled(
        format!("{word} за {:.1} с", s.elapsed_ms as f32 / 1000.0),
        Style::new().fg(rgb(SUCCESS)),
    )
}

fn tab_span(text: &'static str, active: bool) -> Span<'static> {
    if active {
        Span::styled(
            format!(" {text} "),
            Style::new()
                .fg(rgb((0x07, 0x10, 0x1f)))
                .bg(rgb(PRIMARY))
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(format!(" {text} "), Style::new().fg(rgb(INK_2)))
    }
}

pub fn sort_name(k: SortKey) -> &'static str {
    match k {
        SortKey::Ip => "IP",
        SortKey::Name => "имя",
        SortKey::Vendor => "производитель",
        SortKey::Mac => "MAC",
        SortKey::Kind => "тип",
        SortKey::Ports => "порты",
        SortKey::Rtt => "отклик",
        SortKey::Port => "порт",
        SortKey::Vlan => "VLAN",
    }
}

pub fn footer(f: &mut Frame, area: Rect, app: &App) {
    let line = if app.input == Input::User {
        Line::from(vec![
            Span::styled(" пользователь SSH: ", Style::new().fg(rgb(INK_2))),
            Span::styled(app.draft.clone(), Style::new().fg(rgb(INK))),
            Span::styled("▏", Style::new().fg(rgb(PRIMARY))),
            Span::styled(
                "   Enter сохранить  Esc отмена",
                Style::new().fg(rgb(INK_3)),
            ),
        ])
    } else if let Some((text, tone)) = app.message() {
        let c = match tone {
            Tone::Ok => SUCCESS,
            Tone::Error => DANGER,
            Tone::Info => INK_2,
        };
        Line::from(Span::styled(format!(" {text}"), Style::new().fg(rgb(c))))
    } else {
        hints(app)
    };
    f.render_widget(Paragraph::new(line), area);
}

fn hints(app: &App) -> Line<'static> {
    let mut keys: Vec<(&str, &str)> = match app.input {
        Input::Filter => vec![("Enter", "готово"), ("Esc", "сбросить")],
        _ => {
            let mut k = if app.tab == Tab::Scheme {
                vec![("↑↓ PgUp PgDn", "прокрутка"), ("1 2", "таблица, карта")]
            } else {
                vec![
                    ("Enter", "карточка"),
                    ("s", "SSH"),
                    ("w", "веб"),
                    ("c", "IP"),
                ]
            };
            if app.tab == Tab::Scheme {
            } else if app.tab == Tab::Map {
                k.push(("←→", "свернуть"));
            } else {
                k.push(("o", "сорт"));
            }
            k.extend([
                ("/", "поиск"),
                ("R", "скан"),
                ("?", "все клавиши"),
                ("q", "выход"),
            ]);
            k
        }
    };
    let mut spans = vec![Span::raw(" ")];
    for (key, what) in keys.drain(..) {
        spans.push(Span::styled(key.to_string(), Style::new().fg(rgb(INK))));
        spans.push(Span::styled(
            format!(" {what}  "),
            Style::new().fg(rgb(INK_3)),
        ));
    }
    Line::from(spans)
}
