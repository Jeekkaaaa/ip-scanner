//! Отправка через API: что уже есть в Zabbix и что с этим делать.
//!
//! Свои узлы (тег `source: ip-scanner`) обновляем, новые добавляем. Узел, который
//! человек завёл в Zabbix сам (тот же IP или то же техническое имя, но без нашего
//! тега), не трогаем: на карте он остаётся под своим именем. Шаблоны, которых в
//! этом Zabbix нет, из плана убираем — иначе импорт падает целиком.

use std::collections::HashSet;
use std::net::Ipv4Addr;

use serde_json::Value;

use super::Plan;

/// Узел, который уже есть в Zabbix.
#[derive(Clone, Debug, PartialEq)]
pub struct Existing {
    pub hostid: String,
    pub host: String,
    pub name: String,
    pub ips: Vec<Ipv4Addr>,
    /// Наш: с тегом `source: ip-scanner`.
    pub ours: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Add,
    /// Наш узел — обновим (по техническому имени из Zabbix).
    Update {
        host: String,
    },
    /// Чужой узел с тем же адресом или именем — не трогаем, на карте под его именем.
    Keep {
        host: String,
        name: String,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Diff {
    /// Для каждого узла плана по порядку.
    pub actions: Vec<Action>,
    /// Шаблоны плана, которых нет в этом Zabbix.
    pub missing_templates: Vec<&'static str>,
}

impl Diff {
    pub fn count(&self) -> (usize, usize, usize) {
        let mut c = (0, 0, 0);
        for a in &self.actions {
            match a {
                Action::Add => c.0 += 1,
                Action::Update { .. } => c.1 += 1,
                Action::Keep { .. } => c.2 += 1,
            }
        }
        c
    }

    /// Имена чужих узлов, которые не трогаем.
    pub fn kept(&self) -> Vec<&str> {
        self.actions
            .iter()
            .filter_map(|a| match a {
                Action::Keep { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect()
    }
}

/// `host.get` с `selectInterfaces: [ip]` и `selectTags: extend`.
pub fn parse_hosts(v: &Value) -> Vec<Existing> {
    let Some(list) = v.as_array() else {
        return vec![];
    };
    list.iter()
        .filter_map(|h| {
            Some(Existing {
                hostid: h.get("hostid")?.as_str()?.to_string(),
                host: h.get("host")?.as_str()?.to_string(),
                name: h
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                ips: h
                    .get("interfaces")
                    .and_then(Value::as_array)
                    .map(|l| {
                        l.iter()
                            .filter_map(|i| i.get("ip")?.as_str()?.parse().ok())
                            .collect()
                    })
                    .unwrap_or_default(),
                ours: h.get("tags").and_then(Value::as_array).is_some_and(|l| {
                    l.iter().any(|t| {
                        t.get("tag").and_then(Value::as_str) == Some("source")
                            && t.get("value").and_then(Value::as_str) == Some("ip-scanner")
                    })
                }),
            })
        })
        .collect()
}

/// Что делать с каждым узлом плана.
pub fn diff(plan: &Plan, existing: &[Existing], templates: &HashSet<String>) -> Diff {
    let actions = plan
        .hosts
        .iter()
        .map(|p| {
            let same = existing
                .iter()
                // У контейнера адрес — его хоста: сверяем только по имени.
                .filter(|e| (!p.container && e.ips.contains(&p.ip)) || e.host == p.host)
                // Свой — важнее: обновим его, а не оставим чужой.
                .max_by_key(|e| (e.ours, e.ips.contains(&p.ip)));
            match same {
                Some(e) if e.ours => Action::Update {
                    host: e.host.clone(),
                },
                Some(e) => Action::Keep {
                    host: e.host.clone(),
                    name: if e.name.is_empty() {
                        e.host.clone()
                    } else {
                        e.name.clone()
                    },
                },
                None => Action::Add,
            }
        })
        .collect();
    let mut missing: Vec<&'static str> = plan
        .hosts
        .iter()
        .flat_map(|h| h.templates.iter().map(|t| t.name))
        .filter(|n| !templates.contains(*n))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    Diff {
        actions,
        missing_templates: missing,
    }
}

/// План для импорта: добавляемые и свои обновляемые узлы (обновляемые — под
/// именем из Zabbix), без недостающих шаблонов. Чужие узлы в файл не попадают,
/// а на карте ссылаются на свои технические имена.
pub fn for_import(plan: &Plan, d: &Diff) -> Plan {
    let mut out = plan.clone();
    let missing: HashSet<&str> = d.missing_templates.iter().copied().collect();
    let mut hosts = Vec::new();
    for (h, a) in plan.hosts.iter().zip(&d.actions) {
        let mut h = h.clone();
        h.templates.retain(|t| !missing.contains(t.name));
        match a {
            Action::Add => hosts.push(h),
            Action::Update { host } => {
                h.host = host.clone();
                hosts.push(h);
            }
            Action::Keep { .. } => {}
        }
    }
    out.hosts = hosts;
    out.groups = out
        .hosts
        .iter()
        .flat_map(|h| h.groups.iter().cloned())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if let Some(m) = &mut out.map {
        for e in &mut m.elements {
            let idx = plan.hosts.iter().position(|h| h.host == e.host);
            if let Some(Action::Update { host } | Action::Keep { host, .. }) =
                idx.map(|i| &d.actions[i])
            {
                e.host = host.clone();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topology::Wiring;
    use crate::zabbix::{Options, plan};
    use serde_json::json;

    #[test]
    fn keeps_foreign_updates_ours_adds_rest() {
        let d = crate::demo::generate(10);
        let p = plan(&d.nets, &d.hosts, &Wiring::default(), &Options::default());
        let a = &p.hosts[0];
        let b = &p.hosts[1];
        let existing = parse_hosts(&json!([
            {"hostid": "10", "host": "pfsense", "name": "pfSense", "interfaces": [{"ip": a.ip.to_string()}], "tags": []},
            {"hostid": "11", "host": "old-name", "name": "", "interfaces": [{"ip": b.ip.to_string()}],
             "tags": [{"tag": "source", "value": "ip-scanner"}]}
        ]));
        assert!(existing[1].ours && !existing[0].ours);
        let templates: HashSet<String> = ["ICMP Ping", "Network Generic Device by SNMP"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let diff = diff(&p, &existing, &templates);
        assert_eq!(
            diff.actions[0],
            Action::Keep {
                host: "pfsense".into(),
                name: "pfSense".into()
            }
        );
        assert_eq!(
            diff.actions[1],
            Action::Update {
                host: "old-name".into()
            }
        );
        assert!(diff.actions[2..].iter().all(|a| *a == Action::Add));
        assert_eq!(diff.kept(), vec!["pfSense"]);

        let imp = for_import(&p, &diff);
        assert_eq!(imp.hosts.len(), p.hosts.len() - 1, "чужой не в файле");
        assert_eq!(imp.hosts[0].host, "old-name", "свой — под именем из Zabbix");
        assert!(
            imp.hosts
                .iter()
                .all(|h| h.templates.iter().all(|t| templates.contains(t.name)))
        );
        let m = imp.map.unwrap();
        assert!(
            m.elements.iter().any(|e| e.host == "pfsense"),
            "чужой на карте под своим именем"
        );
    }
}
