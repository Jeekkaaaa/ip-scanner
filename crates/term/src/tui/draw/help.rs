//! Окно со всеми клавишами.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};

use super::rgb;
use crate::labels::{INK, INK_2, INK_3, PRIMARY};

const KEYS: &[(&str, &str)] = &[
    ("1 2 Tab", "таблица / карта"),
    ("↑↓ j k", "по строкам; PgUp PgDn, g G — страница, края"),
    ("Enter", "карточка устройства; на ветке карты — свернуть"),
    ("← → пробел", "свернуть и развернуть ветку карты"),
    ("/", "поиск: IP, имя, производитель, тип, порт"),
    ("o  O", "следующая сортировка, обратный порядок"),
    ("s", "SSH в этом терминале"),
    ("u", "пользователь SSH"),
    ("w", "веб-интерфейс (без графики — копирует адрес)"),
    ("r  f", "RDP, общие папки"),
    ("W", "разбудить по сети (Wake-on-LAN)"),
    ("c  m", "скопировать IP, MAC"),
    ("3", "схема рамками; ↑↓ прокручивают"),
    ("R", "сканировать заново"),
    ("p", "порты: тихо, быстро, без них, без следов"),
    ("Z", "файл импорта Zabbix 7.0 в текущую папку"),
    ("Esc", "закрыть, сбросить поиск"),
    ("q", "выход"),
];

pub fn draw(f: &mut Frame, area: Rect) {
    let mut lines: Vec<Line> = KEYS
        .iter()
        .map(|(k, what)| {
            Line::from(vec![
                Span::styled(format!(" {k:<12}"), Style::new().fg(rgb(INK))),
                Span::styled(what.to_string(), Style::new().fg(rgb(INK_2))),
            ])
        })
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(
        " Копирование работает через терминал (OSC 52), в том числе по SSH.",
        Style::new().fg(rgb(INK_3)),
    )));
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(Style::new().fg(rgb(PRIMARY)))
                .title(" Клавиши ")
                .title_bottom(Line::from(" Esc закрыть ").right_aligned()),
        ),
        area,
    );
}
