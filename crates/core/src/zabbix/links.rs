//! Связи карты окрашиваются по триггеру «Link down» порта коммутатора. Триггеры
//! портов Zabbix заводит сам, когда SNMP-шаблон найдёт интерфейсы, — после
//! первой выгрузки их ещё нет, поэтому окраска ставится после импорта по API
//! и появляется со следующей выгрузки. Подпись связи — имя порта (тег `port`).

use serde_json::{Value, json};

/// Триггер из `trigger.get` с `selectHosts: ["hostid"]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub id: String,
    pub description: String,
    pub hostids: Vec<String>,
}

/// Цвет связи, пока порт лежит.
const DOWN: &str = "DD0000";

pub fn parse_triggers(v: &Value) -> Vec<Trigger> {
    v.as_array()
        .map(|l| {
            l.iter()
                .filter_map(|t| {
                    Some(Trigger {
                        id: t.get("triggerid")?.as_str()?.to_string(),
                        description: t.get("description")?.as_str()?.to_string(),
                        hostids: t
                            .get("hosts")
                            .and_then(Value::as_array)
                            .map(|h| {
                                h.iter()
                                    .filter_map(|x| Some(x.get("hostid")?.as_str()?.to_string()))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Триггер падения порта. Имена в шаблонах разные: «Interface Gi0/2(описание):
/// Link down», «Linux: Interface eth0: Link down», «PFSense: Interface
/// [ix1(LAN)]: Link down» — ищем «interface », за ним (после «[») имя порта
/// и сразу «(», «:», «]» или пробел.
pub fn port_trigger<'a>(
    port: &str,
    hostids: &[&str],
    triggers: &'a [Trigger],
) -> Option<&'a Trigger> {
    let port = port.to_lowercase();
    triggers.iter().find(|t| {
        let d = t.description.to_lowercase();
        d.contains("link down")
            && t.hostids.iter().any(|h| hostids.contains(&h.as_str()))
            && d.match_indices("interface ").any(|(i, m)| {
                let rest = &d[i + m.len()..];
                let rest = rest.strip_prefix('[').unwrap_or(rest);
                rest.strip_prefix(port.as_str())
                    .is_some_and(|after| after.starts_with(['(', ':', ']', ' ']))
            })
    })
}

/// Хосты элементов карты из `map.get` (`selectSelements`): selementid → hostid.
fn element_host<'a>(map: &'a Value, selementid: &str) -> Option<&'a str> {
    map.get("selements")?.as_array()?.iter().find_map(|e| {
        if e.get("selementid")?.as_str()? != selementid {
            return None;
        }
        // elementtype 0 — узел.
        if e.get("elementtype").and_then(Value::as_str).unwrap_or("0") != "0" {
            return None;
        }
        e.get("elements")?
            .as_array()?
            .first()?
            .get("hostid")?
            .as_str()
    })
}

/// Хосты, чьи триггеры нужны: оба конца каждой подписанной связи.
pub fn link_hosts(map: &Value) -> Vec<String> {
    let mut out: Vec<String> = links(map)
        .iter()
        .filter(|l| !label(l).is_empty())
        .flat_map(|l| ends(map, l))
        .map(str::to_string)
        .collect();
    out.sort();
    out.dedup();
    out
}

fn links(map: &Value) -> Vec<Value> {
    map.get("links")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn label(l: &Value) -> &str {
    l.get("label").and_then(Value::as_str).unwrap_or("").trim()
}

fn ends<'a>(map: &'a Value, l: &Value) -> Vec<&'a str> {
    ["selementid1", "selementid2"]
        .iter()
        .filter_map(|k| element_host(map, l.get(*k)?.as_str()?))
        .collect()
}

/// Связи для `map.update` с триггерами портов и сколько связей получили новый
/// триггер. Нечего добавить — `None`, карту не трогаем.
pub fn colored(map: &Value, triggers: &[Trigger]) -> Option<(Value, usize)> {
    let mut added = 0;
    let out: Vec<Value> = links(map)
        .iter()
        .map(|l| {
            let mut lt: Vec<Value> = l
                .get("linktriggers")
                .and_then(Value::as_array)
                .map(|v| {
                    v.iter()
                        .map(|t| {
                            json!({
                                "triggerid": t.get("triggerid").cloned().unwrap_or_default(),
                                "drawtype": t.get("drawtype").cloned().unwrap_or(json!("0")),
                                "color": t.get("color").cloned().unwrap_or(json!(DOWN)),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let port = label(l);
            let hosts = ends(map, l);
            if !port.is_empty()
                && let Some(t) = port_trigger(port, &hosts, triggers)
                && !lt.iter().any(|x| x["triggerid"] == json!(t.id))
            {
                lt.push(json!({"triggerid": t.id, "drawtype": "0", "color": DOWN}));
                added += 1;
            }
            let mut link = json!({
                "selementid1": l.get("selementid1").cloned().unwrap_or_default(),
                "selementid2": l.get("selementid2").cloned().unwrap_or_default(),
                "drawtype": l.get("drawtype").cloned().unwrap_or(json!("0")),
                "color": l.get("color").cloned().unwrap_or(json!("00CC00")),
                "label": l.get("label").cloned().unwrap_or(json!("")),
                "linktriggers": lt,
            });
            // Zabbix 7.2+: цвет по триггерам включается видом индикатора.
            if let Some(kind) = l.get("indicator_type") {
                let has = !link["linktriggers"].as_array().is_none_or(Vec::is_empty);
                link["indicator_type"] = if has { json!("1") } else { kind.clone() };
            }
            link
        })
        .collect();
    (added > 0).then_some((Value::Array(out), added))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(indicator: bool) -> Value {
        let mut l = json!({"selementid1": "1", "selementid2": "2", "label": "Gi0/2",
            "color": "00CC00", "drawtype": "0", "linktriggers": []});
        if indicator {
            l["indicator_type"] = json!("0");
        }
        json!({
            "selements": [
                {"selementid": "1", "elementtype": "0", "elements": [{"hostid": "100"}]},
                {"selementid": "2", "elementtype": "0", "elements": [{"hostid": "200"}]},
                {"selementid": "3", "elementtype": "4", "elements": []}
            ],
            "links": [l, {"selementid1": "3", "selementid2": "1", "label": ""}]
        })
    }

    fn triggers() -> Vec<Trigger> {
        parse_triggers(&json!([
            {"triggerid": "7", "description": "Interface Gi0/20(): Link down", "hosts": [{"hostid": "100"}]},
            {"triggerid": "8", "description": "Interface Gi0/2(каб. 214): Link down", "hosts": [{"hostid": "100"}]},
            {"triggerid": "9", "description": "Interface Gi0/2(): Link down", "hosts": [{"hostid": "999"}]}
        ]))
    }

    /// Имена из живого Zabbix 7.0: префикс шаблона, порт в скобках.
    #[test]
    fn real_template_names() {
        let t = parse_triggers(&json!([
            {"triggerid": "1", "description": "PFSense: Interface [ix1(LAN)]: Link down", "hosts": [{"hostid": "5"}]},
            {"triggerid": "2", "description": "Linux: Interface eth0: Link down", "hosts": [{"hostid": "5"}]},
            {"triggerid": "3", "description": "Interface ix10(): Link down", "hosts": [{"hostid": "5"}]}
        ]));
        assert_eq!(
            port_trigger("ix1", &["5"], &t).map(|t| t.id.as_str()),
            Some("1")
        );
        assert_eq!(
            port_trigger("eth0", &["5"], &t).map(|t| t.id.as_str()),
            Some("2")
        );
        assert_eq!(
            port_trigger("ix10", &["5"], &t).map(|t| t.id.as_str()),
            Some("3")
        );
        assert!(port_trigger("ix", &["5"], &t).is_none());
        assert!(port_trigger("eth0", &["6"], &t).is_none());
    }

    #[test]
    fn port_link_gets_its_trigger() {
        let m = map(false);
        assert_eq!(link_hosts(&m), ["100", "200"]);
        let (links, n) = colored(&m, &triggers()).unwrap();
        assert_eq!(n, 1);
        assert_eq!(
            links[0]["linktriggers"][0]["triggerid"], "8",
            "Gi0/2, не Gi0/20 и не чужой хост"
        );
        assert!(links[0].get("indicator_type").is_none());
        assert_eq!(links[1]["linktriggers"], json!([]));
        // Уже окрашена — второй раз не добавляем.
        let mut again = m.clone();
        again["links"][0]["linktriggers"] = links[0]["linktriggers"].clone();
        assert!(colored(&again, &triggers()).is_none());
    }

    #[test]
    fn indicator_type_on_new_zabbix() {
        let (links, _) = colored(&map(true), &triggers()).unwrap();
        assert_eq!(links[0]["indicator_type"], "1");
        assert_eq!(links[1].get("indicator_type"), None);
    }
}
