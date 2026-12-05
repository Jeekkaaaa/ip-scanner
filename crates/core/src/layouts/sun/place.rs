//! Поиск места для вложенного солнца: перебор расстояний и углов со штрафами.

use super::geom::*;
use super::*;

/// Что уже стоит и чего держаться при поиске места.
pub(super) struct Env<'p> {
    pub(super) res: &'p Part,
    pub(super) guard: &'p Line,
    /// Желаемое отношение ширины к высоте; 0 — без ограничения.
    pub(super) wide: f32,
}

/// Штраф за то, что вместе с новым солнцем всё стало выше, чем нужно для `wide`.
fn tall(env: &Env, m: &Part) -> u32 {
    if env.wide <= 0.0 {
        return 0;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for r in env.res.rects.iter().chain(&m.rects) {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.w);
        y1 = y1.max(r.y + r.h);
    }
    (((y1 - y0) * env.wide - (x1 - x0)).max(0.0) * 0.5) as u32
}

pub(super) struct Spot {
    pub(super) part: Part,
    pub(super) da: f32,
    pub(super) cross: u32,
    pub(super) score: u32,
}

/// Сначала все углы с формой «как задумано», затем повёрнутая форма — только для
/// победителя, и из прямой и повёрнутой берём чище.
pub(super) fn settle(
    shape: &mut impl FnMut(f32) -> Part,
    a: f32,
    env: &Env,
    angles: &[f32],
    reach: f32,
) -> Option<Spot> {
    let rough = scan(shape, a, env, angles, false, reach)?;
    if rough.da == 0.0 {
        return Some(rough);
    }
    let straight = scan(shape, a, env, &[0.0], true, reach);
    let turned = scan(shape, a, env, &[rough.da], true, reach);
    match (straight, turned) {
        (Some(s), Some(t)) => Some(if t.score < s.score { t } else { s }),
        (s, t) => s.or(t),
    }
}

pub(super) fn scan(
    shape: &mut impl FnMut(f32) -> Part,
    a: f32,
    env: &Env,
    angles: &[f32],
    exact: bool,
    reach: f32,
) -> Option<Spot> {
    let (res, guard) = (env.res, env.guard);
    let mut best: Option<Spot> = None;
    let mut first_free: Option<f32> = None;
    let base = shape(0.0);
    let mut d = H;
    while d < 8000.0 {
        if first_free.is_some_and(|f| d > f + reach) {
            break;
        }
        for &da in angles {
            let s = if exact { shape(da) } else { base.clone() };
            let ang = a + da;
            let (hx, hy) = (d * ASP * ang.cos(), d * ang.sin());
            let m = s.moved(hx, hy);
            if m.rects.iter().any(|r| res.rects.iter().any(|t| hit(r, t))) {
                continue;
            }
            first_free.get_or_insert(d);
            let trunk = line(0.0, 0.0, hx, hy, Link::Auto, true);
            let (cross, pen) = penalty(&m, &trunk, res, guard);
            let tall = tall(env, &m);
            let score = d as u32 + pen + tall;
            if best.as_ref().is_none_or(|b| score < b.score) {
                best = Some(Spot {
                    part: m,
                    da,
                    cross,
                    score,
                });
            }
            if pen == 0 && tall == 0 {
                return best;
            }
        }
        d += 16.0;
    }
    best
}

/// (штраф за пересечения линий, весь штраф).
pub(super) fn penalty(m: &Part, trunk: &Line, res: &Part, guard: &Line) -> (u32, u32) {
    let (bx0, by0, bx1, by1) = m.bounds(trunk);
    let near: Vec<&Line> = res
        .lines
        .iter()
        .filter(|h| {
            h.x1.max(h.x2) >= bx0 - 8.0
                && h.x1.min(h.x2) <= bx1 + 8.0
                && h.y1.max(h.y2) >= by0 - 8.0
                && h.y1.min(h.y2) <= by1 + 8.0
        })
        .collect();
    let mut x = 0;
    for g in std::iter::once(trunk).chain(&m.lines) {
        for h in &near {
            if seg_cross(g, h) {
                x += if g.trunk || h.trunk {
                    P_TRUNK_CROSS
                } else {
                    P_CROSS
                };
            }
        }
        if seg_cross(g, guard) {
            x += P_TRUNK_CROSS;
        }
    }
    for h in &m.lines {
        if seg_cross(trunk, h) {
            x += P_TRUNK_CROSS;
        }
    }
    let card_pen = |g: &Line| if g.trunk { P_TRUNK_CARD } else { P_CARD };
    let mut p = x;
    for g in &near {
        p += m.rects.iter().filter(|r| seg_hit(g, r)).count() as u32 * card_pen(g);
    }
    for g in &m.lines {
        p += res.rects.iter().filter(|r| seg_hit(g, r)).count() as u32 * card_pen(g);
    }
    p += res.rects[1..].iter().filter(|r| seg_hit(trunk, r)).count() as u32 * P_TRUNK_CARD;
    p += m.rects[1..].iter().filter(|r| seg_hit(trunk, r)).count() as u32 * P_TRUNK_CARD;
    (x, p)
}
