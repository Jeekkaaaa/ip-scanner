//! Геометрия «Солнца»: карточки, линии, пересечения, кусок раскладки.

use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Rect {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
}

pub(super) fn card(cx: f32, cy: f32) -> Rect {
    Rect {
        x: cx - W / 2.0,
        y: cy - H / 2.0,
        w: W,
        h: H,
    }
}

pub(super) fn hit(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w + PADR
        && b.x < a.x + a.w + PADR
        && a.y < b.y + b.h + PADR
        && b.y < a.y + a.h + PADR
}

/// Линия задевает карточку (с запасом 4).
pub(super) fn seg_hit(g: &Line, r: &Rect) -> bool {
    let (x0, y0, x1, y1) = (r.x - 4.0, r.y - 4.0, r.x + r.w + 4.0, r.y + r.h + 4.0);
    let (dx, dy) = (g.x2 - g.x1, g.y2 - g.y1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, g.x1 - x0),
        (dx, x1 - g.x1),
        (-dy, g.y1 - y0),
        (dy, y1 - g.y1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            if t > t1 {
                return false;
            }
            t0 = t0.max(t);
        } else {
            if t < t0 {
                return false;
            }
            t1 = t1.min(t);
        }
    }
    true
}

/// Линии пересекаются; общий конец — не пересечение (так сходятся лучи к центру).
pub(super) fn seg_cross(g: &Line, h: &Line) -> bool {
    let near = |ax: f32, ay: f32, bx: f32, by: f32| (ax - bx).abs() < 1.0 && (ay - by).abs() < 1.0;
    if near(g.x1, g.y1, h.x1, h.y1)
        || near(g.x1, g.y1, h.x2, h.y2)
        || near(g.x2, g.y2, h.x1, h.y1)
        || near(g.x2, g.y2, h.x2, h.y2)
    {
        return false;
    }
    let side = |ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32| {
        ((bx - ax) * (cy - ay) - (by - ay) * (cx - ax)).signum()
    };
    side(g.x1, g.y1, g.x2, g.y2, h.x1, h.y1) * side(g.x1, g.y1, g.x2, g.y2, h.x2, h.y2) < 0.0
        && side(h.x1, h.y1, h.x2, h.y2, g.x1, g.y1) * side(h.x1, h.y1, h.x2, h.y2, g.x2, g.y2) < 0.0
}

pub(super) fn line(x1: f32, y1: f32, x2: f32, y2: f32, link: Link, trunk: bool) -> Line {
    Line {
        x1,
        y1,
        x2,
        y2,
        link,
        trunk,
    }
}

/// Солнце со всем вложенным; центр — в (0, 0), первая карточка — центр.
#[derive(Clone, Default)]
pub(super) struct Part {
    pub(super) nodes: Vec<Node>,
    pub(super) lines: Vec<Line>,
    pub(super) rects: Vec<Rect>,
}

impl Part {
    pub(super) fn moved(&self, dx: f32, dy: f32) -> Part {
        Part {
            nodes: self
                .nodes
                .iter()
                .map(|n| Node {
                    x: n.x + dx,
                    y: n.y + dy,
                    ..n.clone()
                })
                .collect(),
            lines: self
                .lines
                .iter()
                .map(|l| Line {
                    x1: l.x1 + dx,
                    y1: l.y1 + dy,
                    x2: l.x2 + dx,
                    y2: l.y2 + dy,
                    ..*l
                })
                .collect(),
            rects: self
                .rects
                .iter()
                .map(|r| Rect {
                    x: r.x + dx,
                    y: r.y + dy,
                    ..*r
                })
                .collect(),
        }
    }

    /// Рамка всех карточек и линий (и ещё одной линии).
    pub(super) fn bounds(&self, extra: &Line) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for r in &self.rects {
            b = (
                b.0.min(r.x),
                b.1.min(r.y),
                b.2.max(r.x + r.w),
                b.3.max(r.y + r.h),
            );
        }
        for l in self.lines.iter().chain(std::iter::once(extra)) {
            b = (
                b.0.min(l.x1.min(l.x2)),
                b.1.min(l.y1.min(l.y2)),
                b.2.max(l.x1.max(l.x2)),
                b.3.max(l.y1.max(l.y2)),
            );
        }
        b
    }
}
