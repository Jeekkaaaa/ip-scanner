//! Подписи и цвета для терминала. Цвета — тёмный вариант «Ночной смены»
//! из `crates/app/ui/theme.slint`, чтобы окно и терминал читались одинаково.

use scanner_core::{DeviceKind, Host, ports};

pub type Rgb = (u8, u8, u8);

pub const PRIMARY: Rgb = (0x5b, 0x93, 0xff);
pub const INK: Rgb = (0xe2, 0xe9, 0xf6);
pub const INK_2: Rgb = (0xa3, 0xad, 0xc0);
pub const INK_3: Rgb = (0x7c, 0x86, 0x9a);
pub const OVERLAY: Rgb = (0x1c, 0x29, 0x42);
pub const SUCCESS: Rgb = (0x3e, 0xd3, 0x9a);
pub const DANGER: Rgb = (0xff, 0x6b, 0x6b);

pub fn color(kind: DeviceKind) -> Rgb {
    match kind {
        DeviceKind::ThisPc => PRIMARY,
        DeviceKind::Router => (0x64, 0xa8, 0xee),
        DeviceKind::Switch | DeviceKind::AccessPoint => (0x64, 0xa8, 0xee),
        DeviceKind::Hypervisor => (0xa9, 0x93, 0xff),
        DeviceKind::Server => (0x3f, 0xb6, 0xa8),
        DeviceKind::Nas => (0xe2, 0xb0, 0x4a),
        DeviceKind::Pc => (0x93, 0xa7, 0xbd),
        DeviceKind::Phone => (0xe5, 0x8c, 0xc6),
        DeviceKind::Printer => (0xd0, 0xa8, 0x77),
        DeviceKind::Camera | DeviceKind::Recorder => (0xef, 0x6b, 0x5b),
        DeviceKind::LteCore | DeviceKind::Enb | DeviceKind::LteUe => (0xf2, 0x9e, 0x4c),
        DeviceKind::Media => (0x7f, 0xcb, 0xe9),
        DeviceKind::Iot => (0x8f, 0xcf, 0x5a),
        DeviceKind::Unknown => (0x9a, 0xa3, 0xab),
    }
}

pub fn label(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::ThisPc => "этот компьютер",
        DeviceKind::Router => "маршрутизатор",
        DeviceKind::Switch => "коммутатор",
        DeviceKind::AccessPoint => "точка доступа",
        DeviceKind::Hypervisor => "гипервизор",
        DeviceKind::Server => "сервер",
        DeviceKind::Nas => "хранилище",
        DeviceKind::Pc => "компьютер",
        DeviceKind::Phone => "телефон",
        DeviceKind::Printer => "принтер",
        DeviceKind::Camera => "камера",
        DeviceKind::Recorder => "регистратор",
        DeviceKind::LteCore => "ядро LTE",
        DeviceKind::Enb => "базовая станция LTE",
        DeviceKind::LteUe => "LTE-абонент",
        DeviceKind::Media => "ТВ и медиа",
        DeviceKind::Iot => "умный дом",
        DeviceKind::Unknown => "неизвестно",
    }
}

/// Название группы на карте.
pub fn group(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::ThisPc => "этот компьютер",
        DeviceKind::Router => "маршрутизаторы",
        DeviceKind::Switch => "коммутаторы",
        DeviceKind::AccessPoint => "точки доступа",
        DeviceKind::Hypervisor => "гипервизоры",
        DeviceKind::Server => "серверы",
        DeviceKind::Nas => "хранилища",
        DeviceKind::Pc => "компьютеры",
        DeviceKind::Phone => "телефоны",
        DeviceKind::Printer => "принтеры",
        DeviceKind::Camera => "камеры",
        DeviceKind::Recorder => "регистраторы",
        DeviceKind::LteCore => "ядро LTE",
        DeviceKind::Enb => "станции LTE",
        DeviceKind::LteUe => "LTE-абоненты",
        DeviceKind::Media => "ТВ и медиа",
        DeviceKind::Iot => "умный дом",
        DeviceKind::Unknown => "неизвестные",
    }
}

/// Строки с устройств (имена, заголовки, баннеры) — чужие данные. Управляющие
/// символы выбрасываем: иначе устройство может прислать escape-последовательность
/// и перенастроить терминал.
pub fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn name(h: &Host) -> String {
    h.display_name().map(clean).unwrap_or_default()
}

pub fn vendor(h: &Host) -> String {
    match h.vendor.as_deref() {
        Some(v) => clean(v),
        None if h.private_mac() => "(случайный MAC)".into(),
        None => String::new(),
    }
}

pub fn ports(h: &Host) -> String {
    h.ports
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn ports_named(h: &Host) -> String {
    h.ports
        .iter()
        .map(|p| match ports::name(*p) {
            Some(n) => format!("{p} {n}"),
            None => p.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn rtt(h: &Host) -> String {
    match h.rtt_ms {
        Some(r) if r < 1.0 => "<1 мс".into(),
        Some(r) => format!("{r:.0} мс"),
        None => String::new(),
    }
}

/// Обрезать до ширины в колонках терминала с многоточием.
pub fn fit(s: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let mut out = String::new();
    let mut w = 0;
    let total: usize = s.chars().map(|c| c.width().unwrap_or(0)).sum();
    if total <= width {
        return s.to_string();
    }
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if w + cw + 1 > width {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_escape_sequences() {
        assert_eq!(clean("\u{1b}]0;pwned\u{7}nas"), "]0;pwned nas");
        assert_eq!(clean("  router\r\n"), "router");
    }

    #[test]
    fn fits_by_columns() {
        assert_eq!(fit("proxmox", 10), "proxmox");
        assert_eq!(fit("маршрутизатор", 6), "маршр…");
    }
}
