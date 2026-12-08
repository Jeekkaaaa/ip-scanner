//! Схема карты в файл: SVG (векторно, для документации) и PNG (вставить в чат).
//! Рисуем из той же раскладки, что окно, цветами текущей темы и своими шрифтами.

use std::path::PathBuf;
use std::sync::Arc;

use slint::Model;

use crate::{MapEdge, MapFrame, MapNode};

struct Palette {
    canvas: &'static str,
    card: &'static str,
    widget: &'static str,
    border: &'static str,
    line: &'static str,
    ink: &'static str,
    ink3: &'static str,
    primary: &'static str,
    virt: &'static str,
}

const DARK: Palette = Palette {
    canvas: "#0a101c",
    card: "#121b2e",
    widget: "#172238",
    border: "#25324b",
    line: "#33415c",
    ink: "#e2e9f6",
    ink3: "#8792a6",
    primary: "#5b93ff",
    virt: "#a993ff",
};

const LIGHT: Palette = Palette {
    canvas: "#f1f4f9",
    card: "#fbfcfe",
    widget: "#e6ecf5",
    border: "#d8dee8",
    line: "#c3ccd9",
    ink: "#0f1830",
    ink3: "#6a7286",
    primary: "#2456d6",
    virt: "#5b45c4",
};

fn kind_color(kind: &str, dark: bool) -> &'static str {
    match (kind, dark) {
        ("router" | "switch" | "ap", true) => "#64a8ee",
        ("router" | "switch" | "ap", false) => "#2a64a8",
        ("hypervisor", true) => "#a993ff",
        ("hypervisor", false) => "#5b45c4",
        ("server", true) => "#3fb6a8",
        ("server", false) => "#0f766c",
        ("nas", true) => "#e2b04a",
        ("nas", false) => "#8a6100",
        ("this-pc", true) => "#5b93ff",
        ("this-pc", false) => "#2456d6",
        ("phone", true) => "#e58cc6",
        ("phone", false) => "#a3367f",
        ("camera" | "recorder", true) => "#ef6b5b",
        ("camera" | "recorder", false) => "#b3382b",
        ("lte-core" | "enb" | "lte", true) => "#f29e4c",
        ("lte-core" | "enb" | "lte", false) => "#b25e0b",
        ("iot", true) => "#8fcf5a",
        ("iot", false) => "#4b7a1c",
        (_, true) => "#93a7bd",
        (_, false) => "#4a5d72",
    }
}

pub fn kind_label(kind: &str) -> &'static str {
    use crate::i18n::t;
    t(match kind {
        "this-pc" => "Этот компьютер",
        "router" => "Маршрутизатор",
        "switch" => "Коммутатор",
        "ap" => "Точка доступа",
        "hypervisor" => "Гипервизор",
        "server" => "Сервер",
        "nas" => "Хранилище",
        "pc" => "Компьютер",
        "phone" => "Телефон",
        "printer" => "Принтер",
        "camera" => "Камера",
        "recorder" => "Регистратор",
        "lte-core" => "Ядро LTE",
        "enb" => "Станция LTE",
        "lte" => "LTE-абонент",
        "media" => "ТВ и медиа",
        "iot" => "Умный дом",
        "internet" => "Интернет",
        _ => "Неизвестно",
    })
}

fn esc(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// Обрезает подпись под ширину `room` в пикселях. Ширина знака — средняя
/// для Inter и Geist Mono при этом кегле; точнее без раскладки текста не нужно.
fn fit(s: &str, room: f32, size: f32, mono: bool) -> String {
    let per = size * if mono { 0.62 } else { 0.56 };
    let max = ((room / per) as usize).max(2);
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max - 1).collect();
        format!("{cut}…")
    }
}

/// Что лежит под плитками: рамки «Групп» и наклонные линии «Солнца»
/// (контуры SVG по цветам: обычные, вручную, ВМ, магистрали).
#[derive(Default)]
pub struct Under<'a> {
    pub frames: &'a [MapFrame],
    pub lines: &'a [String],
}

pub fn svg(
    nodes: &[MapNode],
    edges: &[MapEdge],
    under: &Under,
    w: f32,
    h: f32,
    dark: bool,
) -> String {
    let p = if dark { &DARK } else { &LIGHT };
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="Inter, sans-serif">
<rect width="100%" height="100%" fill="{}"/>
"#,
        p.canvas
    );
    for f in under.frames {
        out.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="16" fill="{}" fill-opacity="0.45" stroke="{}"/>
"#,
            f.x, f.y, f.w, f.h, p.widget, p.border
        ));
        if !f.label.is_empty() {
            out.push_str(&format!(
                r#"<text x="{}" y="{}" font-size="11" fill="{}">{}</text>
"#,
                f.x + 4.0,
                f.y - 5.0,
                p.ink3,
                esc(&f.label)
            ));
        }
    }
    for (i, d) in under
        .lines
        .iter()
        .enumerate()
        .filter(|(_, d)| !d.is_empty())
    {
        let (color, width) = match i {
            1 => (p.primary, 1.5),
            2 => (p.virt, 1.5),
            3 => (kind_color("router", dark), 3.0),
            _ => (p.line, 1.5),
        };
        out.push_str(&format!(
            r#"<path d="{}" fill="none" stroke="{color}" stroke-width="{width}"/>
"#,
            d.trim()
        ));
    }
    for e in edges {
        let color = match e.tone {
            1 => p.primary,
            2 => p.virt,
            _ => p.line,
        };
        out.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{color}"/>
"#,
            e.x, e.y, e.w, e.h
        ));
    }
    for n in nodes {
        let group = matches!(n.role.as_str(), "internet" | "network" | "more");
        let kind = n.kind.as_str();
        let (title, sub, title_mono, sub_mono) = if n.role == "more" {
            (
                format!("{} {}", crate::i18n::t("Ещё"), n.label),
                String::new(),
                false,
                false,
            )
        } else if !n.label.is_empty() {
            (
                n.label.to_string(),
                n.sub.to_string(),
                false,
                n.role != "manual",
            )
        } else if !n.ip.is_empty() {
            (n.ip.to_string(), kind_label(kind).to_string(), true, false)
        } else {
            (kind_label(kind).to_string(), n.sub.to_string(), false, true)
        };
        let title = match n.extra.as_str() {
            "" => title,
            extra => format!("{title} {extra}"),
        };
        let tint = if group {
            p.ink3
        } else {
            kind_color(kind, dark)
        };
        // Слева иконка (50 px), справа отступ или плашка «ВМ».
        let room = n.w - 50.0 - if n.virt.is_empty() { 12.0 } else { 44.0 };
        let border = if n.role == "manual" {
            p.primary
        } else {
            p.border
        };
        out.push_str(&format!(
            r#"<g transform="translate({},{})"{}>
<rect width="{}" height="{}" rx="12" fill="{}" stroke="{border}"/>
<rect x="10" y="11" width="30" height="30" rx="8" fill="{tint}" fill-opacity="0.16"/>
<circle cx="25" cy="26" r="5" fill="{tint}"/>
<text x="50" y="{}" font-size="12" font-weight="{}" fill="{}"{}>{}</text>
"#,
            n.x,
            n.y,
            if n.dim { r#" opacity="0.5""# } else { "" },
            n.w,
            n.h,
            if group { p.widget } else { p.card },
            if sub.is_empty() { 30 } else { 23 },
            if group { 600 } else { 500 },
            p.ink,
            if title_mono {
                r#" font-family="Geist Mono, monospace""#
            } else {
                ""
            },
            esc(&fit(&title, room, 12.0, title_mono)),
        ));
        if !sub.is_empty() {
            out.push_str(&format!(
                r#"<text x="50" y="38" font-size="11" fill="{}"{}>{}</text>
"#,
                p.ink3,
                if sub_mono {
                    r#" font-family="Geist Mono, monospace""#
                } else {
                    ""
                },
                esc(&fit(&sub, room, 11.0, sub_mono)),
            ));
        }
        if !n.virt.is_empty() {
            out.push_str(&format!(
                r#"<rect x="{}" y="17" width="26" height="18" rx="4" fill="{}" fill-opacity="0.16"/>
<text x="{}" y="30" font-size="10.5" font-weight="600" text-anchor="middle" fill="{}">ВМ</text>
"#,
                n.w - 36.0,
                p.virt,
                n.w - 23.0,
                p.virt
            ));
        }
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    out
}

/// PNG вдвое крупнее схемы: читается и на экранах с высокой плотностью.
pub fn png(svg: &str) -> Result<Vec<u8>, String> {
    let mut db = resvg::usvg::fontdb::Database::new();
    for font in FONTS {
        db.load_font_data(font.to_vec());
    }
    db.set_sans_serif_family("Inter");
    db.set_monospace_family("Geist Mono");
    let opt = resvg::usvg::Options {
        fontdb: Arc::new(db),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(svg, &opt).map_err(|e| e.to_string())?;
    let size = tree
        .size()
        .to_int_size()
        .scale_by(2.0)
        .ok_or("пустая схема")?;
    let mut pix = resvg::tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or("схема слишком большая")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(2.0, 2.0),
        &mut pix.as_mut(),
    );
    pix.encode_png().map_err(|e| e.to_string())
}

const FONTS: [&[u8]; 4] = [
    include_bytes!("../ui/fonts/Inter-Regular.ttf"),
    include_bytes!("../ui/fonts/Inter-Medium.ttf"),
    include_bytes!("../ui/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../ui/fonts/GeistMono.ttf"),
];

/// Куда сохранять: «Изображения», иначе «Документы», иначе домашняя папка.
pub fn target_dir() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    dirs.picture_dir()
        .or(dirs.document_dir())
        .map(PathBuf::from)
        .or_else(|| Some(dirs.home_dir().to_path_buf()))
}

/// Сохраняет SVG и PNG рядом; возвращает путь к PNG.
pub fn save(
    nodes: &slint::ModelRc<MapNode>,
    edges: &slint::ModelRc<MapEdge>,
    under: &Under,
    w: f32,
    h: f32,
    dark: bool,
) -> Result<PathBuf, String> {
    let nodes: Vec<MapNode> = nodes.iter().collect();
    let edges: Vec<MapEdge> = edges.iter().collect();
    if nodes.is_empty() {
        return Err("карта пустая".into());
    }
    let svg = svg(&nodes, &edges, under, w, h, dark);
    let png = png(&svg)?;
    let dir = target_dir().ok_or("не нашлась папка для сохранения")?;
    let base = dir.join(format!("network-map-{}", stamp()));
    std::fs::write(base.with_extension("svg"), svg).map_err(|e| e.to_string())?;
    let png_path = base.with_extension("png");
    std::fs::write(&png_path, png).map_err(|e| e.to_string())?;
    Ok(png_path)
}

pub fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Текстовый файл в «Документы»: `<имя>-<время>.<расширение>`; возвращает путь.
pub fn save_text(name: &str, ext: &str, text: &str) -> Result<PathBuf, String> {
    let dir = directories::UserDirs::new()
        .and_then(|d| d.document_dir().map(PathBuf::from))
        .or_else(target_dir)
        .ok_or("не нашлась папка для сохранения")?;
    let path = dir.join(format!("{name}-{}.{ext}", stamp()));
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Таблица в CSV (в порядке и с фильтром, как на экране); возвращает путь.
pub fn save_csv(
    hosts: &[&scanner_core::Host],
    nets: &[scanner_core::NetworkInfo],
) -> Result<PathBuf, String> {
    if hosts.is_empty() {
        return Err("таблица пустая".into());
    }
    let text = scanner_core::csv::render(
        &crate::i18n::csv_header(),
        hosts.iter().copied(),
        |h| kind_label(h.kind.key()).to_string(),
        |h| {
            nets.iter()
                .find(|n| n.id == h.network_id)
                .map(|n| format!("{} {}", n.name, n.cidr()))
                .unwrap_or_default()
        },
    );
    let dir = directories::UserDirs::new()
        .and_then(|d| d.document_dir().map(PathBuf::from))
        .or_else(target_dir)
        .ok_or("не нашлась папка для сохранения")?;
    let path = dir.join(format!("devices-{}.csv", stamp()));
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_escapes_and_renders() {
        let n = MapNode {
            id: "host:1".into(),
            role: "device".into(),
            kind: "server".into(),
            label: "<script>&".into(),
            sub: "10.0.0.1".into(),
            virt: "Proxmox".into(),
            w: 196.0,
            h: 52.0,
            ..Default::default()
        };
        let s = svg(&[n], &[], &Under::default(), 260.0, 120.0, true);
        assert!(s.contains("&lt;script&gt;&amp;"));
        assert!(!s.contains("<script>"));
        let png = png(&s).unwrap();
        assert_eq!(&png[1..4], b"PNG");
    }

    #[test]
    fn svg_keeps_frames_and_slanted_lines() {
        let frames = [MapFrame {
            x: 10.0,
            y: 30.0,
            w: 220.0,
            h: 80.0,
            label: "на sw-core".into(),
        }];
        let lines = [
            "M 0.0 0.0 L 50.0 40.0 ".to_string(),
            String::new(),
            String::new(),
            "M 10.0 10.0 L 90.0 10.0 ".to_string(),
        ];
        let under = Under {
            frames: &frames,
            lines: &lines,
        };
        let s = svg(&[], &[], &under, 260.0, 120.0, false);
        assert!(s.contains("на sw-core"));
        assert_eq!(s.matches("<path").count(), 2);
        assert!(s.contains(r#"stroke-width="3""#));
        assert!(png(&s).is_ok());
    }
}
