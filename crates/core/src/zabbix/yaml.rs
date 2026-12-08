//! Файл импорта (Data collection → Hosts → Import; карта — Monitoring → Maps →
//! Import). Формат зависит от версии: см. `version.rs`.

use std::collections::BTreeSet;
use std::fmt::Write;

use super::names::uuid;
use super::{Interface, Plan, Version};

fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn yaml(plan: &Plan, version: Version) -> String {
    let mut y = String::new();
    let _ = writeln!(y, "zabbix_export:\n  version: {}", q(version.key()));
    let _ = writeln!(y, "  {}:", version.groups_key());
    for g in &plan.groups {
        let _ = writeln!(y, "    - uuid: {}\n      name: {}", uuid(g), q(g));
    }
    hosts(&mut y, plan);
    map(&mut y, plan, version);
    y
}

fn hosts(y: &mut String, plan: &Plan) {
    let _ = writeln!(y, "  hosts:");
    for h in &plan.hosts {
        let _ = writeln!(y, "    - host: {}\n      name: {}", q(&h.host), q(&h.name));
        if !h.templates.is_empty() {
            let _ = writeln!(y, "      templates:");
        }
        for t in &h.templates {
            let _ = writeln!(y, "        - name: {}", q(t.name));
        }
        let _ = writeln!(y, "      groups:");
        for g in &h.groups {
            let _ = writeln!(y, "        - name: {}", q(g));
        }
        if !h.interfaces.is_empty() {
            let _ = writeln!(y, "      interfaces:");
        }
        for (i, iface) in h.interfaces.iter().enumerate() {
            let r = i + 1;
            match iface {
                Interface::Snmp => {
                    let _ = writeln!(
                        y,
                        "        - type: SNMP\n          ip: {}\n          port: '161'\n          details:\n            community: '{{$SNMP_COMMUNITY}}'\n          interface_ref: if{r}",
                        h.ip
                    );
                }
                Interface::Agent => {
                    let _ = writeln!(y, "        - ip: {}\n          interface_ref: if{r}", h.ip);
                }
            }
        }
        let macros: BTreeSet<&str> = h
            .templates
            .iter()
            .filter(|t| t.needs_secret)
            .flat_map(|t| t.macros.iter().copied())
            .collect();
        if !macros.is_empty() {
            let _ = writeln!(y, "      macros:");
            for m in macros {
                let _ = writeln!(
                    y,
                    "        - macro: {}\n          type: SECRET_TEXT\n          description: 'заполнить в Zabbix'",
                    q(m)
                );
            }
        }
        let _ = writeln!(y, "      tags:");
        for (k, v) in &h.tags {
            let _ = writeln!(y, "        - tag: {}", q(k));
            if !v.is_empty() {
                let _ = writeln!(y, "          value: {}", q(v));
            }
        }
        let _ = writeln!(y, "      inventory_mode: MANUAL\n      inventory:");
        for (k, v) in &h.inventory {
            let _ = writeln!(y, "        {k}: {}", q(v));
        }
    }
}

/// Карта. Импорт 6.0–7.2 требует все поля карты, элемента и связи, даже пустые
/// (`ui/include/classes/import/validators/C70XmlValidator.php`, XML_REQUIRED); 7.4 и 8.0
/// часть из них сделали необязательными, но принимают. Пишем полный набор.
fn map(y: &mut String, plan: &Plan, version: Version) {
    let Some(m) = &plan.map else {
        return;
    };
    // Иконки карта ищет только среди картинок раздела images этого же файла
    // (CConfigurationImport собирает ссылки на картинки оттуда). Перечисляем
    // стандартные по имени, без содержимого: при импорте «Картинки» не отмечать —
    // тогда содержимое не проверяется, а id берутся из своей базы Zabbix.
    let icons: std::collections::BTreeSet<&str> = m.elements.iter().map(|e| e.icon).collect();
    let _ = writeln!(y, "  images:");
    for i in icons {
        let _ = writeln!(
            y,
            "    - name: {}\n      imagetype: '1'\n      encodedImage: ''",
            q(i)
        );
    }
    let _ = writeln!(y, "  maps:\n    - name: {}", q(&m.name));
    let _ = writeln!(
        y,
        "      width: '{}'\n      height: '{}'",
        m.width.max(400),
        m.height.max(300)
    );
    for (k, v) in [
        ("label_type", "0"),
        ("label_location", "0"),
        ("highlight", "1"),
        // Под узлом — число проблем, а не их текст: длинные названия наезжают на соседей.
        ("expandproblem", "0"),
        ("markelements", "1"),
        ("show_unack", "0"),
        ("severity_min", "0"),
        ("show_suppressed", "0"),
        ("grid_size", "50"),
        ("grid_show", "0"),
        ("grid_align", "0"),
        ("label_format", "0"),
        ("label_type_host", "2"),
        ("label_type_hostgroup", "2"),
        ("label_type_trigger", "2"),
        ("label_type_map", "2"),
        ("label_type_image", "2"),
        ("label_string_host", ""),
        ("label_string_hostgroup", ""),
        ("label_string_trigger", ""),
        ("label_string_map", ""),
        ("label_string_image", ""),
        ("expand_macros", "1"),
    ] {
        let _ = writeln!(y, "      {k}: '{v}'");
    }
    let _ = writeln!(
        y,
        "      background: {{  }}\n      iconmap: {{  }}\n      urls: {{  }}"
    );
    let _ = writeln!(y, "      selements:");
    for (i, e) in m.elements.iter().enumerate() {
        if let Some(text) = &e.image {
            // Картинка с подписью (подсеть): без узла.
            let _ = writeln!(
                y,
                "        - elementtype: '4'\n          label: \"{}\"\n          label_location: '-1'\n          x: '{}'\n          y: '{}'\n          elementsubtype: '0'\n          areatype: '0'\n          width: '200'\n          height: '200'\n          viewtype: '0'\n          use_iconmap: '0'\n          selementid: '{}'\n          icon_off:\n            name: {}\n          icon_on: {{  }}\n          icon_disabled: {{  }}\n          icon_maintenance: {{  }}\n          urls: {{  }}\n          evaltype: '0'{}",
                text.replace('\\', "")
                    .replace('"', "'")
                    .replace('\n', "\\n"),
                e.x.max(0),
                e.y.max(0),
                i + 1,
                q(e.icon),
                if version.map_zindex() {
                    "\n          zindex: '0'"
                } else {
                    ""
                }
            );
            continue;
        }
        let _ = writeln!(
            y,
            "        - elementtype: '0'\n          elements:\n            - host: {}\n          label: {}\n          label_location: '-1'\n          x: '{}'\n          y: '{}'\n          elementsubtype: '0'\n          areatype: '0'\n          width: '200'\n          height: '200'\n          viewtype: '0'\n          use_iconmap: '0'\n          selementid: '{}'\n          icon_off:\n            name: {}\n          icon_on: {{  }}\n          icon_disabled: {{  }}\n          icon_maintenance: {{  }}\n          urls: {{  }}\n          evaltype: '0'{}",
            q(&e.host),
            if e.named {
                "\"{HOST.NAME}\\n{HOST.IP}\""
            } else {
                "'{HOST.IP}'"
            },
            e.x.max(0),
            e.y.max(0),
            i + 1,
            q(e.icon),
            if version.map_zindex() {
                "\n          zindex: '0'"
            } else {
                ""
            }
        );
    }
    let _ = writeln!(y, "      shapes: {{  }}\n      lines: {{  }}");
    if m.links.is_empty() {
        let _ = writeln!(y, "      links: {{  }}");
        return;
    }
    let _ = writeln!(y, "      links:");
    for l in &m.links {
        if version.map_links_named() {
            let _ = writeln!(
                y,
                "        - selementid1: '{}'\n          selementid2: '{}'\n          label: {}\n          drawtype: SINGLE_LINE\n          color: 00AA00",
                l.a + 1,
                l.b + 1,
                q(&l.label)
            );
        } else {
            let _ = writeln!(
                y,
                "        - drawtype: '0'\n          color: '00AA00'\n          label: {}\n          selementid1: '{}'\n          selementid2: '{}'\n          linktriggers: {{  }}",
                q(&l.label),
                l.a + 1,
                l.b + 1
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topology::Wiring;
    use crate::zabbix::{Options, plan, version};

    #[test]
    fn every_version_has_its_format() {
        let d = crate::demo::generate(30);
        let p = plan(&d.nets, &d.hosts, &Wiring::default(), &Options::default());
        for v in version::ALL {
            let y = yaml(&p, v);
            assert!(y.starts_with(&format!("zabbix_export:\n  version: '{}'", v.key())));
            assert!(y.contains(&format!("\n  {}:\n", v.groups_key())));
            assert!(y.contains("community: '{$SNMP_COMMUNITY}'"));
            assert!(!y.contains("public"), "секретов в файле нет");
        }
        assert!(yaml(&p, Version::V60).contains("\n  groups:\n"));
        // Иконки карты — только из стандартной поставки Zabbix.
        let y = yaml(&p, Version::V70);
        for line in y
            .lines()
            .filter(|l| l.trim_start().starts_with("name: '") && l.contains("_("))
        {
            let name = line
                .trim()
                .trim_start_matches("name: '")
                .trim_end_matches('\'');
            assert!(crate::zabbix::templates::ICONS.contains(&name), "{name}");
        }
        assert!(!yaml(&p, Version::V60).contains("host_groups"));
    }
}
