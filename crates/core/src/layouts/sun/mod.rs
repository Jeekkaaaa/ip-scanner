//! «Солнце»: устройства лучами вокруг своего центра (коммутатор, точка,
//! гипервизор, подсеть), центры связаны магистралями.
//!
//! Раскладка по месту, как в демо:
//! - кольцо устройств растёт, пока карточки не перестанут задевать друг друга,
//!   а лучи к родителю и к вложенным центрам — проходить по карточкам;
//! - вложенный центр уходит в свою сторону (кроме стороны родителя) на ближайшее
//!   место, где карточки не наезжают (обязательно), а линии не пересекаются и не
//!   идут по карточкам (штрафы); не нашлось чистого рядом — ищем шире;
//! - к каждому солнцу ведёт «охранный» луч от родителя: он не рисуется, но
//!   внутренние солнца его обходят, чтобы магистраль не легла поверх них.
//!
//! Zabbix рисует связи прямыми, поэтому для его карты этот вид — по умолчанию.

use std::f32::consts::PI;

mod geom;
mod place;

use geom::*;
use place::*;

use super::*;

/// Эллипс шире, чем выше: карточки широкие.
pub(super) const ASP: f32 = 1.9;
/// Зазор между карточками.
pub(super) const PADR: f32 = 12.0;
/// Сектор к родителю, где устройств нет (радианы).
const GAP: f32 = 0.9;
/// Больше стольких устройств — два ряда через одно.
const RING2: usize = 12;
/// Штрафы при выборе места.
pub(super) const P_TRUNK_CROSS: u32 = 5000;
pub(super) const P_CROSS: u32 = 600;
pub(super) const P_TRUNK_CARD: u32 = 3000;
pub(super) const P_CARD: u32 = 900;

struct Item<'a> {
    n: &'a TopoNode,
    w: f32,
    sub: bool,
    a: f32,
}

struct Ctx<'a> {
    kids: HashMap<&'a str, Vec<&'a TopoNode>>,
    /// Желаемое отношение ширины к высоте (карта Zabbix под широкий экран); 0 — нет.
    wide: f32,
}

impl<'a> Ctx<'a> {
    fn kids(&self, id: &str) -> &[&'a TopoNode] {
        self.kids.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    fn size(&self, id: &str) -> usize {
        self.kids(id).iter().map(|k| 1 + self.size(&k.id)).sum()
    }

    /// Солнце вокруг `hub`; родитель — в направлении `up` (радианы, y вниз).
    fn sun(&self, hub: &TopoNode, up: f32) -> Part {
        let mut res = Part {
            nodes: vec![node(hub, -W / 2.0, -H / 2.0)],
            lines: vec![],
            rects: vec![card(0.0, 0.0)],
        };
        let ks = self.kids(&hub.id);
        if ks.is_empty() {
            return res;
        }
        let leaves: Vec<&TopoNode> = ks
            .iter()
            .copied()
            .filter(|k| self.kids(&k.id).is_empty())
            .collect();
        let subs: Vec<&TopoNode> = ks
            .iter()
            .copied()
            .filter(|k| !self.kids(&k.id).is_empty())
            .collect();
        let leaf = |n: &&'a TopoNode| Item {
            n,
            w: 1.0,
            sub: false,
            a: 0.0,
        };
        let center = |n: &&'a TopoNode| Item {
            n,
            w: (1.2 + self.size(&n.id) as f32 * 0.08).min(3.0),
            sub: true,
            a: 0.0,
        };
        let mut items: Vec<Item> = if self.wide > 0.0 {
            // Под широкий экран: вложенные центры — справа и слева, устройства — между.
            let q = leaves.len().div_ceil(4);
            let (l1, rest) = leaves.split_at(q.min(leaves.len()));
            let (l23, l4) = rest.split_at(rest.len().saturating_sub(q));
            let (s1, s2) = subs.split_at(subs.len().div_ceil(2));
            l1.iter()
                .map(leaf)
                .chain(s1.iter().map(center))
                .chain(l23.iter().map(leaf))
                .chain(s2.iter().map(center))
                .chain(l4.iter().map(leaf))
                .collect()
        } else {
            // Вложенные центры — напротив родителя, устройства — по бокам от них.
            let half = leaves.len().div_ceil(2);
            leaves[..half]
                .iter()
                .map(leaf)
                .chain(subs.iter().map(center))
                .chain(leaves[half..].iter().map(leaf))
                .collect()
        };
        let total = 2.0 * PI - GAP;
        let sum_w: f32 = items.iter().map(|i| i.w).sum();
        let mut acc = 0.0;
        for it in &mut items {
            it.a = up + GAP / 2.0 + total * (acc + it.w / 2.0) / sum_w;
            acc += it.w;
        }

        // Кольцо устройств: радиус растёт, пока всё не встанет чисто.
        let ray = |a: f32| {
            line(
                0.0,
                0.0,
                9000.0 * ASP * a.cos(),
                9000.0 * a.sin(),
                Link::Auto,
                true,
            )
        };
        let rays: Vec<Line> = std::iter::once(ray(up))
            .chain(items.iter().filter(|i| i.sub).map(|i| ray(i.a)))
            .collect();
        let ls: Vec<&Item> = items.iter().filter(|i| !i.sub).collect();
        let two = ls.len() > RING2;
        let mut pos: Vec<(f32, f32)> = Vec::new();
        let mut r = H;
        while r < 4000.0 {
            pos = ls
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    let rr = r + if two && i % 2 == 1 { H + 28.0 } else { 0.0 };
                    (rr * ASP * it.a.cos(), rr * it.a.sin())
                })
                .collect();
            let rs: Vec<Rect> = pos.iter().map(|&(x, y)| card(x, y)).collect();
            let ok = rs.iter().enumerate().all(|(i, a)| {
                let g = line(0.0, 0.0, pos[i].0, pos[i].1, Link::Auto, false);
                !hit(a, &res.rects[0])
                    && rs[i + 1..].iter().all(|b| !hit(a, b))
                    && !rays.iter().any(|ray| seg_hit(ray, a))
                    && rs
                        .iter()
                        .enumerate()
                        .all(|(j, b)| j == i || !seg_hit(&g, b))
            });
            if ok {
                break;
            }
            r += 6.0;
        }
        for (it, &(x, y)) in ls.iter().zip(&pos) {
            res.nodes.push(node(it.n, x - W / 2.0, y - H / 2.0));
            res.lines.push(line(0.0, 0.0, x, y, it.n.link, false));
            res.rects.push(card(x, y));
        }

        // Вложенные солнца, каждое на своё место.
        let guard = ray(up);
        for it in items.iter().filter(|i| i.sub) {
            let placed = self.place(it.n, it.a, &res, &guard);
            let (hx, hy) = (placed.nodes[0].x + W / 2.0, placed.nodes[0].y + H / 2.0);
            res.lines.push(line(0.0, 0.0, hx, hy, it.n.link, true));
            res.lines.extend(placed.lines);
            res.nodes.extend(placed.nodes);
            res.rects.extend(placed.rects);
        }
        res
    }

    /// Место для вложенного солнца в направлении `a`.
    fn place(&self, sub: &TopoNode, a: f32, res: &Part, guard: &Line) -> Part {
        let mut shapes: HashMap<u32, Part> = HashMap::new();
        let mut shape = |da: f32| {
            shapes
                .entry(da.to_bits())
                .or_insert_with(|| self.sun(sub, a + da + PI))
                .clone()
        };
        let near_angles = [0.0, 0.25, -0.25, 0.5, -0.5, 0.8, -0.8];
        let wide_angles = [0.0, 0.5, -0.5, 1.0, -1.0, 1.4, -1.4, 1.8, -1.8, 2.2, -2.2];
        let env = Env {
            res,
            guard,
            wide: self.wide,
        };
        let best = match settle(&mut shape, a, &env, &near_angles, 800.0) {
            // Широкий поиск — только чтобы убрать пересечения линий.
            Some(n) if n.cross > 0 => match settle(&mut shape, a, &env, &wide_angles, 2400.0) {
                Some(w) if (w.cross, w.score) < (n.cross, n.score) => w,
                _ => n,
            },
            Some(n) => n,
            None => {
                // Свободного места не нашлось — далеко в своей стороне.
                return shape(0.0).moved(8000.0 * ASP * a.cos(), 8000.0 * a.sin());
            }
        };
        best.part
    }
}

pub(super) fn sun(topo: &[TopoNode]) -> Layout {
    sun_wide(topo, 0.0)
}

/// «Солнце» с желаемым отношением ширины к высоте (`wide`, 0 — как получится).
pub(super) fn sun_wide(topo: &[TopoNode], wide: f32) -> Layout {
    let ctx = Ctx {
        kids: children(topo),
        wide,
    };
    // Корни — то, у чего нет родителя (обычно интернет); родитель «сверху».
    let mut x = 0.0;
    let mut all = Part::default();
    for root in topo.iter().filter(|n| n.parent.is_none()) {
        let p = ctx.sun(root, -PI / 2.0);
        let min_x = p.rects.iter().map(|r| r.x).fold(f32::MAX, f32::min);
        let max_x = p.rects.iter().map(|r| r.x + r.w).fold(f32::MIN, f32::max);
        let p = p.moved(x - min_x, 0.0);
        x += max_x - min_x + 2.0 * W;
        all.nodes.extend(p.nodes);
        all.lines.extend(p.lines);
        all.rects.extend(p.rects);
    }
    if all.nodes.is_empty() {
        return finish(Layout::default());
    }
    let min_x = all.nodes.iter().map(|n| n.x).fold(f32::MAX, f32::min);
    let min_y = all.nodes.iter().map(|n| n.y).fold(f32::MAX, f32::min);
    let all = all.moved(PAD - min_x, PAD - min_y);
    finish(Layout {
        nodes: all.nodes,
        lines: all.lines,
        ..Layout::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topology::Wiring;

    /// Сколько пар линий пересекаются и сколько линий идут по чужим карточкам.
    fn defects(l: &Layout) -> (usize, usize) {
        let mut cross = 0;
        for (i, a) in l.lines.iter().enumerate() {
            cross += l.lines[i + 1..].iter().filter(|b| seg_cross(a, b)).count();
        }
        let inside = |x: f32, y: f32, n: &Node| {
            x > n.x - 1.0 && x < n.x + W + 1.0 && y > n.y - 1.0 && y < n.y + H + 1.0
        };
        let mut over = 0;
        for g in &l.lines {
            for n in &l.nodes {
                if inside(g.x1, g.y1, n) || inside(g.x2, g.y2, n) {
                    continue;
                }
                let r = Rect {
                    x: n.x + 6.0,
                    y: n.y + 6.0,
                    w: W - 12.0,
                    h: H - 12.0,
                };
                if seg_hit(g, &r) {
                    over += 1;
                }
            }
        }
        (cross, over)
    }

    #[test]
    fn demo_network_without_crossings() {
        let d = crate::demo::generate(30);
        let topo = crate::topology::build(&d.nets, &d.hosts, &Wiring::default());
        let l = sun(&topo);
        assert_eq!(l.nodes.len(), topo.len());
        for (i, a) in l.nodes.iter().enumerate() {
            for b in &l.nodes[i + 1..] {
                assert!(
                    !(a.x < b.x + W && b.x < a.x + W && a.y < b.y + H && b.y < a.y + H),
                    "{} и {} наезжают",
                    a.id,
                    b.id
                );
            }
        }
        let (cross, over) = defects(&l);
        assert_eq!(cross, 0, "линии пересекаются");
        assert!(over <= 3, "линий по карточкам: {over}");
    }

    #[test]
    fn wide_sun_is_wider_and_still_clean() {
        let d = crate::demo::generate(30);
        let topo = crate::topology::build(&d.nets, &d.hosts, &Wiring::default());
        let narrow = sun(&topo);
        let wide = sun_wide(&topo, 4.0);
        assert_eq!(wide.nodes.len(), topo.len());
        let ratio = |l: &Layout| l.width / l.height;
        // Обычное солнце тоже бывает широким (ветка LTE в демо): сравниваем не
        // с ним, а с целью — заметно шире, чем выше.
        assert!(ratio(&wide) >= 2.0, "под широкий экран — шире");
        assert!(narrow.width > 0.0);
        let (cross, _) = defects(&wide);
        assert_eq!(cross, 0, "линии пересекаются");
    }
}
