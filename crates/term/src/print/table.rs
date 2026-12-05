//! Таблица текстом. Колонки выравниваются по ширине в терминале, тип
//! устройства подкрашен его цветом, если вывод идёт в терминал.

use std::fmt::Write;

use scanner_core::{Host, NetworkInfo};
use unicode_width::UnicodeWidthStr;

use crate::labels::{self, Rgb};

const NAME_MAX: usize = 32;
const VENDOR_MAX: usize = 26;

struct Col {
    title: &'static str,
    cells: Vec<String>,
    tint: Vec<Option<Rgb>>,
}

pub fn render(nets: &[NetworkInfo], hosts: &[&Host], color: bool) -> String {
    let net_name = |h: &Host| {
        nets.iter()
            .find(|n| n.id == h.network_id)
            .map(|n| n.name.clone())
            .unwrap_or_default()
    };
    let mut cols = vec![
        col("IP", hosts, |h| h.ip.to_string()),
        col("Имя", hosts, |h| labels::fit(&labels::name(h), NAME_MAX)),
        col("Производитель", hosts, |h| {
            labels::fit(&labels::vendor(h), VENDOR_MAX)
        }),
        col("Тип", hosts, |h| labels::label(h.kind).to_string()),
        col("Порты", hosts, labels::ports),
        col("Отклик", hosts, labels::rtt),
    ];
    cols[3].tint = hosts.iter().map(|h| Some(labels::color(h.kind))).collect();
    // Порт и VLAN — только если SNMP что-то нашёл.
    if hosts.iter().any(|h| h.uplink.is_some()) {
        let at = cols.len() - 1;
        cols.insert(
            at,
            col("Порт", hosts, |h| {
                h.uplink
                    .as_ref()
                    .and_then(|u| u.port.clone())
                    .unwrap_or_default()
            }),
        );
        cols.insert(
            at + 1,
            col("VLAN", hosts, |h| {
                h.uplink
                    .as_ref()
                    .and_then(|u| u.vlan)
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            }),
        );
    }
    if nets.len() > 1 {
        cols.insert(1, col("Сеть", hosts, net_name));
    }
    let widths: Vec<usize> = cols
        .iter()
        .map(|c| {
            c.cells
                .iter()
                .map(|s| s.width())
                .chain([c.title.width()])
                .max()
                .unwrap_or(0)
        })
        .collect();

    let mut out = String::new();
    let header: Vec<(String, Option<Rgb>)> = cols
        .iter()
        .map(|c| (c.title.to_string(), Some(labels::INK_3)))
        .collect();
    line(&mut out, &header, &widths, color);
    for i in 0..hosts.len() {
        let row: Vec<(String, Option<Rgb>)> = cols
            .iter()
            .map(|c| (c.cells[i].clone(), c.tint[i]))
            .collect();
        line(&mut out, &row, &widths, color);
    }
    out
}

fn col(title: &'static str, hosts: &[&Host], f: impl Fn(&Host) -> String) -> Col {
    Col {
        title,
        cells: hosts.iter().map(|h| f(h)).collect(),
        tint: vec![None; hosts.len()],
    }
}

fn line(out: &mut String, cells: &[(String, Option<Rgb>)], widths: &[usize], color: bool) {
    let last = cells.len() - 1;
    let mut s = String::new();
    for (i, ((text, tint), w)) in cells.iter().zip(widths).enumerate() {
        let pad = if i == last {
            0
        } else {
            w.saturating_sub(text.width()) + 2
        };
        match tint {
            Some((r, g, b)) if color => {
                let _ = write!(s, "\x1b[38;2;{r};{g};{b}m{text}\x1b[0m");
            }
            _ => s.push_str(text),
        }
        s.extend(std::iter::repeat_n(' ', pad));
    }
    out.push_str(s.trim_end());
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn aligns_cyrillic_and_skips_color_in_pipe() {
        let mut a = Host::new(Ipv4Addr::new(10, 0, 0, 1), "n");
        a.hostname = Some("роутер".into());
        a.ports = vec![22, 80];
        let b = Host::new(Ipv4Addr::new(10, 0, 0, 12), "n");
        let s = render(&[], &[&a, &b], false);
        let rows: Vec<&str> = s.lines().collect();
        assert_eq!(rows.len(), 3);
        assert!(!s.contains('\x1b'));
        // «Имя» начинается в одной колонке во всех строках.
        let col = |r: &str| r.chars().position(|c| c == 'И' || c == 'р');
        assert_eq!(col(rows[0]), col(rows[1]));
    }
}
