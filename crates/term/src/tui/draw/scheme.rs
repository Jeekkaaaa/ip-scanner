//! Вкладка «Схема»: готовые строки из `tui::scheme`, с прокруткой.

use std::collections::HashSet;
use std::net::Ipv4Addr;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;

use crate::scheme;
use crate::tui::app::App;

pub fn draw(f: &mut Frame, area: Rect, app: &App) {
    let visible: HashSet<Ipv4Addr> = app.view.iter().copied().collect();
    let lines = scheme::build(&app.nets, &app.hosts, &visible, area.width as usize);
    let max = lines.len().saturating_sub(area.height as usize);
    let scroll = app.scheme_scroll.min(max);
    let shown: Vec<_> = lines.into_iter().skip(scroll).collect();
    f.render_widget(Paragraph::new(shown), area);
}
