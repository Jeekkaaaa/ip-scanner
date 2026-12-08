//! Отрисовка: шапка с поиском, таблица или карта, карточка, подсказки.

mod card;
mod chrome;
mod help;
mod map;
mod scheme;
mod table;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Color;

use super::app::App;
use crate::labels::Rgb;

/// Ширина, с которой карточка встаёт справа, а не поверх списка.
const SIDE_CARD_MIN: u16 = 120;
const CARD_WIDTH: u16 = 48;

pub fn frame(f: &mut Frame, app: &App) {
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(f.area());
    chrome::header(f, head, app);
    chrome::footer(f, foot, app);

    let side = app.card && app.current().is_some() && body.width >= SIDE_CARD_MIN;
    let (list, card_area) = if side {
        let [l, c] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(CARD_WIDTH)]).areas(body);
        (l, Some(c))
    } else {
        (body, None)
    };
    match app.tab {
        super::app::Tab::Table => table::draw(f, list, app),
        super::app::Tab::Map => map::draw(f, list, app),
        super::app::Tab::Scheme => scheme::draw(f, list, app),
    }
    if let Some(h) = app.card.then(|| app.current()).flatten() {
        let area = card_area.unwrap_or_else(|| centered(body, CARD_WIDTH + 4, 20));
        card::draw(f, area, app, h, card_area.is_none());
    }
    if app.help {
        help::draw(f, centered(body, 64, 22));
    }
}

pub fn rgb((r, g, b): Rgb) -> Color {
    Color::Rgb(r, g, b)
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::{Args, Mode};
    use crate::tui::app::Tab;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use scanner_core::{ScanEvent, demo, query::SortKey};

    fn app() -> App {
        let d = demo::generate(60);
        let args = Args {
            mode: Mode::Tui,
            demo: Some(60),
            filter: String::new(),
            sort: SortKey::Ip,
            asc: true,
            nets: vec![],
            user: "root".into(),
            color: false,
            ports: scanner_core::PortMode::Quiet,
            extra_ports: vec![],
            snmp: None,
            proxmox: None,
            proxmox_pin: None,
            portainer: None,
            portainer_pin: None,
            zabbix_api: None,
            yes: false,
        };
        let mut a = App::new(d.nets, &args);
        for h in d.hosts {
            a.apply(ScanEvent::Host(Box::new(h)));
        }
        a.refresh();
        a
    }

    pub fn screen(app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| frame(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        let mut out = String::new();
        for y in 0..h {
            let mut line = String::new();
            for x in 0..w {
                line.push_str(buf[(x, y)].symbol());
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }

    #[test]
    fn table_card_and_map_render() {
        let mut a = app();
        a.move_by(2);
        a.card = true;
        let s = screen(&a, 140, 30);
        println!("{s}");
        assert!(s.contains("IP Scanner"));
        assert!(s.contains("Производитель"));
        assert!(s.contains("Esc закрыть"));

        a.card = false;
        a.tab = Tab::Map;
        a.refresh();
        let s = screen(&a, 100, 30);
        println!("{s}");
        assert!(s.contains("Интернет"));
        assert!(s.contains("шлюз 10.20.0.1"));
        assert!(s.contains("гипервизоры ("));

        a.help = true;
        let s = screen(&a, 80, 26);
        println!("{s}");
        assert!(s.contains("Клавиши"));
    }
}
