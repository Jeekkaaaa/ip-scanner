//! «Группы»: под каждой подсетью рамки — коммутатор, точка, гипервизор со своими устройствами.

use super::*;

/// Внутренний отступ рамки и промежуток между рамками.
pub(super) const FRAME_PAD: f32 = 14.0;
pub(super) const FRAME_GAP: f32 = 24.0;
/// Подпись над рамкой.
pub(super) const LABEL_H: f32 = 18.0;
/// Устройств в ряду внутри рамки и ширина секции подсети.
pub(super) const GROUP_COLS: usize = 3;
pub(super) const SECTION_MAX_W: f32 = 1500.0;

/// Сверху интернет → шлюз → подсети, как в дереве; под каждой подсетью —
/// рамки: коммутатор, точка, гипервизор со своими устройствами. Вложенные
/// идут отдельной рамкой с подписью, куда подключены.
pub(super) fn groups(topo: &[TopoNode]) -> Layout {
    let kids = children(topo);
    let by_id: HashMap<&str, &TopoNode> = topo.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut out = Layout::default();

    let networks: Vec<&TopoNode> = topo.iter().filter(|n| n.role == Role::Network).collect();
    let gateways: Vec<&TopoNode> = topo.iter().filter(|n| n.role == Role::Gateway).collect();
    let internet = topo.iter().find(|n| n.role == Role::Internet);
    let y_gw = PAD
        + if internet.is_some() {
            H + layout::LEVEL
        } else {
            0.0
        };
    let y_net = y_gw
        + if gateways.is_empty() {
            0.0
        } else {
            H + layout::LEVEL
        };

    let mut x = PAD;
    let mut net_cx = Vec::new();
    for net in &networks {
        out.nodes.push(node(net, x, y_net));
        net_cx.push(x + W / 2.0);
        // Рамки: листья прямо под подсетью — одной рамкой без шапки, потом ветки.
        let mut clusters: Vec<(Option<&TopoNode>, Vec<&TopoNode>, String)> = Vec::new();
        let direct: Vec<&TopoNode> = kids
            .get(net.id.as_str())
            .into_iter()
            .flatten()
            .copied()
            .filter(|k| !kids.contains_key(k.id.as_str()))
            .collect();
        if !direct.is_empty() {
            clusters.push((None, direct, String::new()));
        }
        let mut queue: Vec<(&TopoNode, String)> = kids
            .get(net.id.as_str())
            .into_iter()
            .flatten()
            .copied()
            .filter(|k| kids.contains_key(k.id.as_str()))
            .map(|k| (k, String::new()))
            .collect();
        while !queue.is_empty() {
            let (b, label) = queue.remove(0);
            let mut leaves = Vec::new();
            for c in kids.get(b.id.as_str()).into_iter().flatten() {
                if kids.contains_key(c.id.as_str()) {
                    queue.push((c, format!("на {}", label_of(b, &by_id))));
                } else {
                    leaves.push(*c);
                }
            }
            clusters.push((Some(b), leaves, label));
        }

        // Рамки рядами, перенос по ширине секции.
        let top = y_net + H + layout::LEVEL * 0.75;
        let (mut cx, mut cy, mut row_h, mut sec_w) = (x, top, 0.0f32, W);
        for (head, leaves, label) in clusters {
            let cols = leaves.len().clamp(1, GROUP_COLS);
            let rows = leaves.len().div_ceil(cols);
            let inner_w = (cols as f32 * W + (cols as f32 - 1.0) * GX).max(W);
            let fw = inner_w + 2.0 * FRAME_PAD;
            let head_h = if head.is_some() { H + GY } else { 0.0 };
            let fh =
                2.0 * FRAME_PAD + head_h + rows as f32 * (H + GY) - if rows > 0 { GY } else { 0.0 };
            if cx > x && cx + fw > x + SECTION_MAX_W {
                cx = x;
                cy += row_h + FRAME_GAP;
                row_h = 0.0;
            }
            let label_h = if label.is_empty() { 0.0 } else { LABEL_H };
            out.frames.push(Frame {
                x: cx,
                y: cy + label_h,
                w: fw,
                h: fh,
                label,
            });
            let mut iy = cy + label_h + FRAME_PAD;
            if let Some(h) = head {
                out.nodes.push(node(h, cx + FRAME_PAD, iy));
                iy += H + GY;
            }
            for (i, l) in leaves.iter().enumerate() {
                let (r, c) = (i / cols, i % cols);
                out.nodes.push(node(
                    l,
                    cx + FRAME_PAD + c as f32 * (W + GX),
                    iy + r as f32 * (H + GY),
                ));
            }
            sec_w = sec_w.max(cx + fw - x);
            row_h = row_h.max(fh + label_h);
            cx += fw + FRAME_GAP;
        }
        x += sec_w + layout::BLOCK_GAP;
    }

    // Шлюз и интернет над подсетями, как в дереве.
    if !net_cx.is_empty() {
        let gx = (net_cx.iter().copied().fold(f32::MAX, f32::min)
            + net_cx.iter().copied().fold(f32::MIN, f32::max))
            / 2.0;
        let mid = y_net - layout::LEVEL / 2.0;
        if !gateways.is_empty() {
            // Несколько шлюзов — в ряд по центру.
            let total = gateways.len() as f32 * (W + GX) - GX;
            for (i, g) in gateways.iter().enumerate() {
                out.nodes
                    .push(node(g, gx - total / 2.0 + i as f32 * (W + GX), y_gw));
            }
            out.segs.push(vline(gx, y_gw + H, mid));
            out.segs.push(hline(
                net_cx[0].min(gx),
                net_cx.iter().copied().fold(gx, f32::max),
                mid,
            ));
            for c in &net_cx {
                out.segs.push(vline(*c, mid, y_net));
            }
        }
        if let Some(i) = internet {
            out.nodes.push(node(i, gx - W / 2.0, PAD));
            if !gateways.is_empty() {
                out.segs.push(vline(gx, PAD + H, y_gw));
            }
        }
    }
    finish(out)
}

pub(super) fn label_of(n: &TopoNode, _by_id: &HashMap<&str, &TopoNode>) -> String {
    n.name
        .clone()
        .or_else(|| n.ip.clone())
        .unwrap_or_else(|| n.id.clone())
}
