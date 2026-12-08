//! Контейнеры из Portainer текстом — после таблицы устройств (`--cli --portainer`).

use std::fmt::Write;

use scanner_core::docker::Env;
use unicode_width::UnicodeWidthStr;

use crate::labels;

const NAME_MAX: usize = 32;
const IMAGE_MAX: usize = 40;

pub fn render(envs: &[Env]) -> String {
    let mut rows: Vec<[String; 5]> = Vec::new();
    for e in envs {
        let host = e.host.map(|h| h.to_string()).unwrap_or_default();
        for c in &e.containers {
            let addr = c
                .nets
                .iter()
                .find_map(|(n, ip, _)| ip.map(|ip| format!("{ip} ({n})")))
                .unwrap_or_default();
            rows.push([
                format!("{} {host}", e.name).trim().to_string(),
                labels::fit(&labels::clean(&c.name), NAME_MAX),
                labels::fit(&labels::clean(&c.image), IMAGE_MAX),
                addr,
                if c.running {
                    "работает"
                } else {
                    "остановлен"
                }
                .to_string(),
            ]);
        }
    }
    if rows.is_empty() {
        return String::new();
    }
    let head = ["Окружение", "Контейнер", "Образ", "Адрес", "Состояние"];
    let mut w: Vec<usize> = head.iter().map(|h| h.width()).collect();
    for r in &rows {
        for (i, cell) in r.iter().enumerate() {
            w[i] = w[i].max(cell.width());
        }
    }
    let line = |cells: &[&str]| {
        let mut s = String::new();
        for (i, c) in cells.iter().enumerate() {
            let pad = w[i].saturating_sub(c.width());
            let _ = write!(s, "{c}{}", " ".repeat(pad + 2));
        }
        s.trim_end().to_string() + "\n"
    };
    let mut out = String::from("\nDocker (Portainer)\n");
    out += &line(&head);
    for r in &rows {
        let cells: Vec<&str> = r.iter().map(String::as_str).collect();
        out += &line(&cells);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use scanner_core::docker::Container;

    #[test]
    fn lists_containers_with_address() {
        let env = Env {
            id: 1,
            name: "local".into(),
            host: Some("10.0.0.5".parse().unwrap()),
            networks: vec![],
            containers: vec![Container {
                id: "a".into(),
                name: "nginx".into(),
                image: "nginx:1.27".into(),
                running: true,
                stack: None,
                nets: vec![("web".into(), Some("172.18.0.2".parse().unwrap()), None)],
                ports: vec![],
            }],
        };
        let t = render(&[env]);
        assert!(t.contains("local 10.0.0.5") && t.contains("172.18.0.2 (web)"));
        assert!(t.contains("работает"));
        assert_eq!(render(&[]), "");
    }
}
