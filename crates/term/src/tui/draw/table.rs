//! Вкладка «Таблица»: виртуальная прокрутка у ratatui, рисуются только видимые строки.

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Cell, Paragraph, Row, Table, TableState};
use scanner_core::query::SortKey;

use super::rgb;
use crate::labels::{self, INK, INK_2, INK_3, OVERLAY, PRIMARY};
use crate::tui::app::App;

/// Уже этой ширины колонку производителя прячем.
const VENDOR_MIN_WIDTH: u16 = 88;

pub fn draw(f: &mut Frame, area: Rect, app: &App) {
    if app.view.is_empty() {
        let text = if app.hosts.is_empty() {
            "Ищу устройства…"
        } else {
            "Ничего не найдено. Esc — сбросить поиск"
        };
        f.render_widget(
            Paragraph::new(Line::styled(
                format!(" {text}"),
                Style::new().fg(rgb(INK_3)),
            )),
            area,
        );
        return;
    }
    let wide = area.width >= VENDOR_MIN_WIDTH;
    let mut cols = vec![
        ("IP", SortKey::Ip, Constraint::Length(15)),
        ("Имя", SortKey::Name, Constraint::Fill(2)),
    ];
    if wide {
        cols.push(("Производитель", SortKey::Vendor, Constraint::Fill(2)));
    }
    cols.extend([
        ("Тип", SortKey::Kind, Constraint::Length(14)),
        ("Порты", SortKey::Ports, Constraint::Min(16)),
        ("Отклик", SortKey::Rtt, Constraint::Length(7)),
    ]);
    let arrow = if app.asc { " ▲" } else { " ▼" };
    let header = Row::new(cols.iter().map(|(t, k, _)| {
        if *k == app.sort {
            Cell::from(format!("{t}{arrow}")).style(Style::new().fg(rgb(PRIMARY)))
        } else {
            Cell::from(*t).style(Style::new().fg(rgb(INK_3)))
        }
    }));

    let rows = app.view.iter().map(|ip| {
        let h = &app.hosts[ip];
        let mut cells = vec![
            Cell::from(h.ip.to_string()).style(Style::new().fg(rgb(INK))),
            Cell::from(labels::name(h)).style(Style::new().fg(rgb(INK))),
        ];
        if wide {
            cells.push(Cell::from(labels::vendor(h)).style(Style::new().fg(rgb(INK_2))));
        }
        cells.extend([
            Cell::from(labels::label(h.kind)).style(Style::new().fg(rgb(labels::color(h.kind)))),
            Cell::from(labels::ports(h)).style(Style::new().fg(rgb(INK_2))),
            Cell::from(labels::rtt(h)).style(Style::new().fg(rgb(INK_3))),
        ]);
        Row::new(cells)
    });

    let widths: Vec<Constraint> = cols.iter().map(|c| c.2).collect();
    let table = Table::new(rows, widths)
        .header(header)
        .column_spacing(2)
        .row_highlight_style(Style::new().bg(rgb(OVERLAY)).add_modifier(Modifier::BOLD))
        .highlight_symbol("▌")
        .highlight_spacing(ratatui::widgets::HighlightSpacing::Always);
    let mut state = TableState::default().with_selected(app.table_index());
    f.render_stateful_widget(table, area, &mut state);
}
