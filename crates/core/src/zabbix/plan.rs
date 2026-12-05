//! Что заводить: узлы, их группы, шаблоны, теги и инвентарь.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::Ipv4Addr;

use super::map::map_plan;
use super::names::tech_name;
use super::templates::{SNMP_MACROS, templates};
use super::{HostPlan, Interface, Options, Plan};
use crate::category;
use crate::model::{DeviceKind, Host, NetworkInfo};
use crate::topology::Wiring;

pub fn plan(nets: &[NetworkInfo], hosts: &[Host], wiring: &Wiring, opts: &Options) -> Plan {
    let by_ip: HashMap<Ipv4Addr, &Host> = hosts.iter().map(|h| (h.ip, h)).collect();
    let mut used = HashSet::new();
    // Видимое имя в Zabbix тоже уникально: повтор получает IP в скобках.
    let mut shown_used = HashSet::new();
    let mut out: Vec<HostPlan> = Vec::new();
    let mut sorted: Vec<&Host> = hosts.iter().filter(|h| !h.offline && !h.is_self).collect();
    sorted.sort_by_key(|h| h.ip);
    for h in sorted {
        let cat = category::of(h, behind_ap(h, &by_ip));
        if !opts.categories.contains(&cat) {
            continue;
        }
        let shown = h
            .display_name()
            .map(str::to_owned)
            .unwrap_or_else(|| h.ip.to_string());
        let mut tech = tech_name(&shown);
        if tech.is_empty() || !used.insert(tech.clone()) {
            tech = tech_name(&format!("{tech} {}", h.ip));
            used.insert(tech.clone());
        }
        let mut groups = vec![format!("Сканер/{}", cat.title())];
        if let Some(n) = nets.iter().find(|n| n.id == h.network_id) {
            groups.push(format!("Сеть {}", n.cidr()));
        }
        let templates = templates(h);
        let interfaces = interfaces(&templates);
        out.push(HostPlan {
            host: tech,
            name: if shown_used.insert(shown.clone()) {
                shown
            } else {
                let n = format!("{shown} ({})", h.ip);
                shown_used.insert(n.clone());
                n
            },
            ip: h.ip,
            key: h.key(),
            category: cat,
            groups,
            templates,
            interfaces,
            tags: tags(h, &by_ip),
            inventory: inventory(h, &by_ip),
        });
    }
    let groups: Vec<String> = out
        .iter()
        .flat_map(|h| h.groups.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let map = opts.map.then(|| map_plan(nets, hosts, wiring, &out, opts));
    Plan {
        groups,
        hosts: out,
        map,
    }
}

/// SNMP-шаблону нужен SNMP-интерфейс, шаблону агента — интерфейс агента: без него
/// импорт не привяжет элементы шаблона. Одним ICMP и HTTP-шаблонам хватает любого.
fn interfaces(templates: &[super::TemplateUse]) -> Vec<Interface> {
    let snmp = templates.iter().any(|t| t.macros == SNMP_MACROS);
    let agent = templates
        .iter()
        .any(|t| t.name.ends_with("by Zabbix agent"));
    let mut out = Vec::new();
    if agent || !snmp {
        out.push(Interface::Agent);
    }
    if snmp {
        out.push(Interface::Snmp);
    }
    out
}

/// Устройство висит на точке доступа: привязка без порта к точке.
fn behind_ap(h: &Host, by_ip: &HashMap<Ipv4Addr, &Host>) -> bool {
    h.uplink.as_ref().is_some_and(|u| {
        u.port.is_none()
            && by_ip
                .get(&u.parent)
                .is_some_and(|p| p.kind == DeviceKind::AccessPoint)
    })
}

fn switch_name(ip: Ipv4Addr, by_ip: &HashMap<Ipv4Addr, &Host>) -> String {
    by_ip
        .get(&ip)
        .and_then(|s| s.display_name().map(str::to_owned))
        .unwrap_or_else(|| ip.to_string())
}

fn tags(h: &Host, by_ip: &HashMap<Ipv4Addr, &Host>) -> Vec<(String, String)> {
    let mut tags = vec![
        ("source".to_string(), "ip-scanner".to_string()),
        ("type".to_string(), h.kind.key().to_string()),
    ];
    if let Some(u) = &h.uplink {
        if let Some(v) = u.vlan {
            tags.push(("vlan".into(), v.to_string()));
        }
        if let Some(p) = &u.port {
            tags.push(("switch".into(), switch_name(u.parent, by_ip)));
            tags.push(("port".into(), p.clone()));
        }
    }
    if let Some(v) = h.virtual_platform() {
        tags.push(("vm".into(), v.to_lowercase()));
    }
    if let Some(p) = &h.pve {
        tags.push(("pve-node".into(), p.node.clone()));
        if p.vmid > 0 {
            tags.push(("vmid".into(), p.vmid.to_string()));
        }
    }
    if h.is_new {
        tags.push(("new".into(), String::new()));
    }
    tags
}

fn inventory(h: &Host, by_ip: &HashMap<Ipv4Addr, &Host>) -> Vec<(&'static str, String)> {
    let mut inv = vec![("type", crate::query::kind_title(h.kind).to_string())];
    if let Some(m) = h.mac {
        inv.push(("macaddress_a", m.to_string()));
    }
    if let Some(v) = &h.vendor {
        inv.push(("vendor", v.clone()));
    }
    if let Some(u) = &h.uplink
        && let Some(p) = &u.port
    {
        inv.push(("location", format!("{} {p}", switch_name(u.parent, by_ip))));
    }
    inv
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zabbix::ICMP;

    #[test]
    fn plan_from_demo() {
        let d = crate::demo::generate(30);
        let p = plan(&d.nets, &d.hosts, &Wiring::default(), &Options::default());
        assert!(!p.hosts.is_empty());
        // Без телефонов и умного дома по умолчанию, у всех ICMP Ping, тег source.
        assert!(p.hosts.iter().all(|h| h.category.monitored_by_default()));
        // Пинг есть у всех: «ICMP Ping» или SNMP-шаблон, в котором он уже есть.
        assert!(p.hosts.iter().all(|h| {
            h.templates.contains(&ICMP) || h.templates.iter().any(|t| t.name.ends_with("by SNMP"))
        }));
        assert!(!p.hosts.iter().any(|h| {
            h.templates.contains(&ICMP) && h.templates.iter().any(|t| t.name.ends_with("by SNMP"))
        }));
        assert!(p.hosts.iter().all(|h| {
            h.tags
                .iter()
                .any(|(k, v)| k == "source" && v == "ip-scanner")
        }));
        // У коммутаторов демо — SNMP, у их устройств — порт и VLAN.
        let sw = p.hosts.iter().find(|h| h.name == "sw-core").unwrap();
        assert_eq!(sw.interfaces, vec![Interface::Snmp]);
        assert!(p.hosts.iter().all(|h| !h.interfaces.is_empty()));
        assert!(
            p.hosts
                .iter()
                .any(|h| h.tags.iter().any(|(k, _)| k == "port"))
        );
        // Технические имена уникальны и латиницей.
        let names: HashSet<_> = p.hosts.iter().map(|h| h.host.clone()).collect();
        assert_eq!(names.len(), p.hosts.len());
        assert!(p.hosts.iter().all(|h| h.host.is_ascii()));
        let shown: HashSet<_> = p.hosts.iter().map(|h| h.name.clone()).collect();
        assert_eq!(shown.len(), p.hosts.len(), "видимые имена тоже уникальны");
        // Карта: каждый узел на карте, связи есть.
        let m = p.map.as_ref().unwrap();
        let hosts_on_map = m.elements.iter().filter(|e| e.image.is_none()).count();
        assert_eq!(hosts_on_map, p.hosts.len());
        // Подсети — картинками с подписью, узлы подсети связаны с ней, а не со шлюзом.
        assert!(m.elements.iter().any(|e| e.image.is_some()));
        assert!(!m.links.is_empty());
    }
}
