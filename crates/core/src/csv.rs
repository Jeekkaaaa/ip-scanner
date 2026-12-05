//! Таблица устройств в CSV для Excel и LibreOffice: разделитель «;» (так её
//! открывает Excel с русскими настройками), UTF-8 с BOM, поля в кавычках по нужде.

use crate::model::Host;

pub const HEADER: [&str; 11] = [
    "IP",
    "Имя",
    "MAC",
    "Производитель",
    "Тип",
    "Порты",
    "Отклик, мс",
    "Сеть",
    "Виртуальная машина",
    "Порт коммутатора",
    "VLAN",
];

fn field(s: &str) -> String {
    // Формулы из чужих имён не должны исполняться в таблице: = + - @ в начале экранируем.
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    let s = if s.starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s
    };
    if s.contains([';', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// `kind` — подпись типа на нужном языке, `net` — понятное имя сети.
pub fn render<'a>(
    header: &[&str],
    hosts: impl IntoIterator<Item = &'a Host>,
    kind: impl Fn(&Host) -> String,
    net: impl Fn(&Host) -> String,
) -> String {
    let mut out = String::from("\u{feff}");
    out.push_str(&header.join(";"));
    out.push_str("\r\n");
    for h in hosts {
        let row = [
            h.ip.to_string(),
            h.display_name().unwrap_or("").to_string(),
            h.mac.map(|m| m.to_string()).unwrap_or_default(),
            h.vendor.clone().unwrap_or_default(),
            kind(h),
            h.ports
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(" "),
            h.rtt_ms
                .map(|r| format!("{r:.1}").replace('.', ","))
                .unwrap_or_default(),
            net(h),
            h.virtual_platform().unwrap_or("").to_string(),
            h.uplink
                .as_ref()
                .and_then(|u| u.port.clone())
                .unwrap_or_default(),
            h.uplink
                .as_ref()
                .and_then(|u| u.vlan_text())
                .unwrap_or_default(),
        ];
        out.push_str(&row.iter().map(|f| field(f)).collect::<Vec<_>>().join(";"));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn quotes_and_formula_guard() {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, 2), "eth0");
        h.hostname = Some("=HYPERLINK(\"x\";1)".into());
        h.ports = vec![22, 80];
        h.rtt_ms = Some(1.25);
        let t = render(&HEADER, [&h], |_| "сервер".into(), |_| "eth0".into());
        assert!(t.starts_with('\u{feff}'));
        let line = t.lines().nth(1).unwrap();
        assert!(line.starts_with("10.0.0.2;\"'=HYPERLINK(\"\"x\"\";1)\";"));
        assert!(line.contains(";22 80;1,2"));
    }
}
