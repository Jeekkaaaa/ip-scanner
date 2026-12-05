//! Холст из символов: рамки и линии псевдографикой, стыки линий, цвета.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use crate::labels::{INK, Rgb};

pub(super) fn rgb((r, g, b): Rgb) -> Color {
    Color::Rgb(r, g, b)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Cell {
    ch: char,
    color: Rgb,
    bold: bool,
}

pub(super) const BLANK: Cell = Cell {
    ch: ' ',
    color: INK,
    bold: false,
};

pub(super) struct Canvas {
    w: usize,
    rows: Vec<Vec<Cell>>,
}

impl Canvas {
    pub(super) fn new(w: usize) -> Self {
        Self { w, rows: vec![] }
    }

    pub(super) fn cell(&mut self, x: usize, y: usize) -> Option<&mut Cell> {
        if x >= self.w {
            return None;
        }
        while self.rows.len() <= y {
            self.rows.push(vec![BLANK; self.w]);
        }
        Some(&mut self.rows[y][x])
    }

    pub(super) fn put(&mut self, x: usize, y: usize, ch: char, color: Rgb) {
        if let Some(c) = self.cell(x, y) {
            *c = Cell {
                ch,
                color,
                bold: false,
            };
        }
    }

    /// Строка в одну клетку на знак: широкие знаки (иероглифы, эмодзи) — «?»,
    /// иначе поедут рамки.
    pub(super) fn text(&mut self, x: usize, y: usize, s: &str, color: Rgb, bold: bool) {
        for (i, ch) in s.chars().enumerate() {
            let ch = if ch.width() == Some(1) { ch } else { '?' };
            if let Some(c) = self.cell(x + i, y) {
                *c = Cell { ch, color, bold };
            }
        }
    }

    /// Линии сливаются: «─» поверх «│» даёт «┼» и т. д.
    pub(super) fn line_char(&mut self, x: usize, y: usize, add: u8, color: Rgb) {
        // Биты: 1 — вверх, 2 — вниз, 4 — влево, 8 — вправо.
        let have = self.cell(x, y).map(|c| bits(c.ch)).unwrap_or(0);
        self.put(x, y, glyph(have | add), color);
    }

    pub(super) fn hline(&mut self, x1: usize, x2: usize, y: usize, color: Rgb) {
        let (a, b) = (x1.min(x2), x1.max(x2));
        for x in a..=b {
            let mut add = 0;
            if x > a {
                add |= 4;
            }
            if x < b {
                add |= 8;
            }
            self.line_char(x, y, add, color);
        }
    }

    pub(super) fn vline(&mut self, x: usize, y1: usize, y2: usize, color: Rgb) {
        let (a, b) = (y1.min(y2), y1.max(y2));
        for y in a..=b {
            let mut add = 0;
            if y > a {
                add |= 1;
            }
            if y < b {
                add |= 2;
            }
            self.line_char(x, y, add, color);
        }
    }

    pub(super) fn frame(&mut self, x: usize, y: usize, w: usize, h: usize, color: Rgb) {
        self.put(x, y, '╭', color);
        self.put(x + w - 1, y, '╮', color);
        self.put(x, y + h - 1, '╰', color);
        self.put(x + w - 1, y + h - 1, '╯', color);
        for i in x + 1..x + w - 1 {
            self.put(i, y, '─', color);
            self.put(i, y + h - 1, '─', color);
        }
        for j in y + 1..y + h - 1 {
            self.put(x, j, '│', color);
            self.put(x + w - 1, j, '│', color);
        }
    }

    pub(super) fn lines(self) -> Vec<Line<'static>> {
        self.rows
            .into_iter()
            .map(|row| {
                let mut spans: Vec<Span> = Vec::new();
                let mut cur = String::new();
                let mut style: Option<(Rgb, bool)> = None;
                for c in row {
                    let s = (c.color, c.bold);
                    if style != Some(s) && !cur.is_empty() {
                        spans.push(span(
                            std::mem::take(&mut cur),
                            style.unwrap_or((INK, false)),
                        ));
                    }
                    style = Some(s);
                    cur.push(c.ch);
                }
                if !cur.is_empty() {
                    spans.push(span(
                        cur.trim_end().to_string(),
                        style.unwrap_or((INK, false)),
                    ));
                }
                Line::from(spans)
            })
            .collect()
    }
}

pub(super) fn span(s: String, (color, bold): (Rgb, bool)) -> Span<'static> {
    let mut st = Style::new().fg(rgb(color));
    if bold {
        st = st.add_modifier(Modifier::BOLD);
    }
    Span::styled(s, st)
}

pub(super) fn bits(ch: char) -> u8 {
    match ch {
        '╵' => 1,
        '╷' => 2,
        '╴' => 4,
        '╶' => 8,
        '│' => 3,
        '─' => 12,
        '┬' => 14,
        '┴' => 13,
        '├' => 11,
        '┤' => 7,
        '┼' => 15,
        '╭' | '┌' => 10,
        '╮' | '┐' => 6,
        '╰' | '└' => 9,
        '╯' | '┘' => 5,
        _ => 0,
    }
}

pub(super) fn glyph(b: u8) -> char {
    match b {
        1 => '╵',
        2 => '╷',
        3 => '│',
        4 => '╴',
        8 => '╶',
        12 => '─',
        14 => '┬',
        13 => '┴',
        11 => '├',
        7 => '┤',
        15 => '┼',
        10 => '╭',
        6 => '╮',
        9 => '╰',
        5 => '╯',
        _ => ' ',
    }
}
