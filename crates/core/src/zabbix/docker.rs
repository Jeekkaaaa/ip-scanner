//! Группа «Контейнеры Docker» из Portainer (по умолчанию выключена). Контейнер —
//! узел учёта без интерфейса и шаблонов: образ, стек, хост и порты в тегах и
//! инвентаре. Контейнер со своим адресом в сети (macvlan) уже найден сканом:
//! его узел получает группу и теги, второго узла нет.

use std::collections::HashSet;

use super::names::tech_name;
use super::{HostPlan, Plan};
use crate::category::Category;
use crate::docker::Env;

pub const GROUP: &str = "Контейнеры Docker";

pub(super) fn add(plan: &mut Plan, envs: &[Env], used: &mut HashSet<String>) {
    let mut any = false;
    for env in envs {
        let Some(host_ip) = env.host else { continue };
        for c in env.containers.iter().filter(|c| c.running) {
            any = true;
            let tags = tags(&env.name, c);
            let own_ip = c.nets.iter().find_map(|(_, ip, _)| {
                let ip = (*ip)?;
                plan.hosts.iter().position(|h| h.ip == ip && !h.container)
            });
            if let Some(i) = own_ip {
                let h = &mut plan.hosts[i];
                h.groups.push(GROUP.into());
                h.tags
                    .extend(tags.into_iter().filter(|(k, _)| k != "source"));
                continue;
            }
            let shown = format!("{} / {}", env.name, c.name);
            let mut tech = tech_name(&format!("docker {} {}", env.name, c.name));
            if tech.is_empty() || !used.insert(tech.clone()) {
                tech = tech_name(&format!("{tech} {}", short(&c.id)));
                used.insert(tech.clone());
            }
            plan.hosts.push(HostPlan {
                host: tech,
                name: shown,
                ip: host_ip,
                key: format!("docker:{}", c.id),
                category: Category::Servers,
                groups: vec![GROUP.into()],
                templates: Vec::new(),
                interfaces: Vec::new(),
                tags,
                inventory: vec![("software", c.image.clone())],
                container: true,
            });
        }
    }
    if any && !plan.groups.iter().any(|g| g == GROUP) {
        plan.groups.push(GROUP.into());
        plan.groups.sort();
    }
}

fn tags(env: &str, c: &crate::docker::Container) -> Vec<(String, String)> {
    let mut t = vec![
        ("source".to_string(), "ip-scanner".to_string()),
        ("type".to_string(), "container".to_string()),
        ("docker-host".to_string(), env.to_string()),
        ("image".to_string(), c.image.clone()),
    ];
    if let Some(s) = &c.stack {
        t.push(("stack".into(), s.clone()));
    }
    if !c.ports.is_empty() {
        t.push(("ports".into(), c.ports.join(", ")));
    }
    t
}

fn short(id: &str) -> &str {
    &id[..id.len().min(12)]
}

/// Сколько работающих контейнеров попадёт в группу.
pub fn count(envs: &[Env]) -> usize {
    envs.iter()
        .filter(|e| e.host.is_some())
        .flat_map(|e| &e.containers)
        .filter(|c| c.running)
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docker::Container;
    use crate::topology::Wiring;
    use crate::zabbix::{Options, plan, yaml};
    use std::net::Ipv4Addr;

    fn ctr(name: &str, ip: Option<Ipv4Addr>) -> Container {
        Container {
            id: format!("{name}0123456789abcdef"),
            name: name.into(),
            image: "nginx:1.27".into(),
            running: true,
            stack: Some("web".into()),
            nets: vec![("bridge".into(), ip, None)],
            ports: vec!["80→8080".into()],
        }
    }

    #[test]
    fn containers_become_inventory_hosts() {
        let d = crate::demo::generate(10);
        let first = d
            .hosts
            .iter()
            .filter(|h| !h.is_self)
            .min_by_key(|h| h.ip)
            .unwrap();
        let env = Env {
            name: "docker1".into(),
            host: Some(Ipv4Addr::new(10, 20, 0, 5)),
            containers: vec![
                ctr("nginx", Some(Ipv4Addr::new(172, 17, 0, 2))),
                ctr("macvlan", Some(first.ip)),
                Container {
                    running: false,
                    ..ctr("stopped", None)
                },
            ],
            ..Env::default()
        };
        let mut opts = Options {
            docker: vec![env],
            ..Options::default()
        };
        opts.categories = crate::category::ALL.into_iter().collect();
        let p = plan(&d.nets, &d.hosts, &Wiring::default(), &opts);
        let c: Vec<_> = p.hosts.iter().filter(|h| h.container).collect();
        assert_eq!(
            c.len(),
            1,
            "остановленный не попал, macvlan — не второй узел"
        );
        assert_eq!(c[0].name, "docker1 / nginx");
        assert!(c[0].interfaces.is_empty() && c[0].templates.is_empty());
        let own = p
            .hosts
            .iter()
            .find(|h| h.ip == first.ip && !h.container)
            .unwrap();
        assert!(own.groups.iter().any(|g| g == GROUP));
        assert!(p.groups.iter().any(|g| g == GROUP));
        let y = yaml(&p, opts.version);
        assert!(y.contains("docker1 / nginx"));
        let m = p.map.unwrap();
        assert!(
            !m.elements.iter().any(|e| e.host == c[0].host),
            "контейнеры не на карте"
        );
        assert_eq!(count(&opts.docker), 2);
    }
}
