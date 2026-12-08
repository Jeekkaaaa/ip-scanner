//! «Вбок»: дерево лёжа — глубина колонкой, родитель посередине своих детей.

use super::*;

/// Промежуток между колонками: в нём идут линии.
pub(super) const COL_GAP: f32 = 72.0;
/// Больше листьев под одним узлом — сеткой в несколько колонок, а не столбиком.
const TALL: usize = 8;
const MAX_COLS: usize = 4;

/// Дерево лёжа: глубина — колонка, листья друг под другом, родитель посередине своих детей.
pub(super) fn left_right(topo: &[TopoNode]) -> Layout {
    let kids = children(topo);
    let mut out = Layout::default();
    let mut cursor = PAD;
    let roots: Vec<&TopoNode> = topo.iter().filter(|n| n.parent.is_none()).collect();
    for r in roots {
        place_lr(r, 0, &kids, &mut cursor, &mut out);
        cursor += GY;
    }
    finish(out)
}

/// Ставит узел и его поддерево; возвращает центр узла по вертикали.
pub(super) fn place_lr(
    n: &TopoNode,
    depth: usize,
    kids: &HashMap<&str, Vec<&TopoNode>>,
    cursor: &mut f32,
    out: &mut Layout,
) -> f32 {
    let x = PAD + depth as f32 * (W + COL_GAP);
    let ks = kids.get(n.id.as_str()).cloned().unwrap_or_default();
    if ks.is_empty() {
        let y = *cursor;
        *cursor += H + GY / 2.0;
        out.nodes.push(node(n, x, y));
        return y + H / 2.0;
    }
    let (branches, leaves): (Vec<&TopoNode>, Vec<&TopoNode>) = ks
        .iter()
        .partition(|k| kids.get(k.id.as_str()).is_some_and(|v| !v.is_empty()));
    // Длинный столбик листьев не помещается в окно: кладём их сеткой, по линии на ряд.
    let grid = leaves.len() > TALL;
    let mut centers: Vec<(f32, Link)> = Vec::new();
    for k in if grid { &branches } else { &ks } {
        centers.push((place_lr(k, depth + 1, kids, cursor, out), k.link));
    }
    if grid {
        let cx = x + W + COL_GAP;
        let cols = leaves.len().div_ceil(TALL).min(MAX_COLS);
        for row in leaves.chunks(cols) {
            let y = *cursor;
            for (c, k) in row.iter().enumerate() {
                out.nodes.push(node(k, cx + c as f32 * (W + GX), y));
            }
            let link = if row.iter().all(|k| k.link == row[0].link) {
                row[0].link
            } else {
                Link::Auto
            };
            centers.push((y + H / 2.0, link));
            *cursor += H + GY / 2.0;
        }
    }
    let first = centers.first().map_or(0.0, |c| c.0);
    let last = centers.last().map_or(0.0, |c| c.0);
    let cy = (first + last) / 2.0;
    out.nodes.push(node(n, x, cy - H / 2.0));

    let px = x + W;
    let mx = px + COL_GAP / 2.0;
    let cx = x + W + COL_GAP;
    let common = if centers.iter().all(|c| c.1 == centers[0].1) {
        centers[0].1
    } else {
        Link::Auto
    };
    out.segs.push(hline(px, mx, cy).styled(common));
    if last > first {
        out.segs.push(vline(mx, first, last).styled(common));
    }
    for (c, link) in centers {
        out.segs.push(hline(mx, cx, c).styled(link));
    }
    cy
}
