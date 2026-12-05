//! Ближайший коммутатор для каждого устройства и панели портов по прочитанным таблицам.

use super::*;

/// Ближайший коммутатор для каждого устройства и панели портов.
pub fn infer(switches: &[SwitchData], hosts: &[Host]) -> Report {
    let ports: Vec<HashMap<Mac, u32>> = switches
        .iter()
        .map(|s| s.fdb.iter().copied().collect())
        .collect();
    let gw_mac = hosts.iter().find(|h| h.is_gateway).and_then(|h| h.mac);
    // Порт к шлюзу; если шлюза в таблице нет — порт, где больше всего MAC.
    let gw_port: Vec<Option<u32>> = switches
        .iter()
        .zip(&ports)
        .map(|(s, map)| {
            if s.mac.is_some() && s.mac == gw_mac {
                return None;
            }
            gw_mac.and_then(|m| map.get(&m).copied()).or_else(|| {
                let mut count: HashMap<u32, usize> = HashMap::new();
                for p in map.values() {
                    *count.entry(*p).or_default() += 1;
                }
                count.into_iter().max_by_key(|(_, n)| *n).map(|(p, _)| p)
            })
        })
        .collect();
    let down = |i: usize, mac: &Mac| -> Option<u32> {
        let p = ports[i].get(mac).copied()?;
        (Some(p) != gw_port[i]).then_some(p)
    };

    let mut report = Report {
        answered: switches.len(),
        responders: switches.iter().map(|s| s.ip).collect(),
        ..Default::default()
    };
    for h in hosts.iter().filter(|h| !h.is_gateway) {
        let Some(mac) = h.mac else { continue };
        let cands: Vec<usize> = (0..switches.len())
            .filter(|&i| switches[i].ip != h.ip && down(i, &mac).is_some())
            .collect();
        // Ближайший — тот, у кого ниже по его портам нет других кандидатов.
        let Some(&best) = cands.iter().find(|&&x| {
            cands
                .iter()
                .all(|&y| y == x || switches[y].mac.is_none_or(|ym| down(x, &ym).is_none()))
        }) else {
            continue;
        };
        let sw = &switches[best];
        let port = down(best, &mac).unwrap_or(0);
        let info = sw.ports.get(&port);
        // VLAN из таблицы MAC точнее: на транке PVID порта ничего не говорит.
        let vlan = sw.vlan_of.get(&mac).copied().or(info.and_then(|i| i.pvid));
        let mut link = Uplink {
            parent: sw.ip,
            port: Some(info.map_or_else(|| format!("#{port}"), |i| i.name.clone())),
            vlan,
            vlan_name: vlan.and_then(|v| sw.vlan_names.get(&v).cloned()),
            alias: info.and_then(|i| i.alias.clone()),
            speed_mbps: info.and_then(|i| i.speed_mbps),
            poe: info.and_then(|i| i.poe),
        };
        // На том же порту гипервизор или точка доступа — ВМ и беспроводные
        // клиенты висят на них, а не прямо на порту. VLAN остаётся.
        let behind = hosts.iter().find(|o| {
            o.ip != h.ip
                && o.mac.is_some_and(|om| down(best, &om) == Some(port))
                && match o.kind {
                    DeviceKind::Hypervisor => h.virtual_platform().is_some(),
                    DeviceKind::AccessPoint => wireless_like(h),
                    _ => false,
                }
        });
        if let Some(o) = behind {
            link = Uplink {
                vlan: link.vlan,
                vlan_name: link.vlan_name,
                ..Uplink::to(o.ip, None)
            };
        }
        report.uplinks.insert(h.ip, link);
    }

    // Панели: все порты коммутатора, сколько MAC и кто из найденных на каждом.
    let by_mac: HashMap<Mac, Ipv4Addr> = hosts
        .iter()
        .filter_map(|h| h.mac.map(|m| (m, h.ip)))
        .collect();
    for (i, sw) in switches.iter().enumerate() {
        let mut panel: Vec<PortInfo> = sw.ports.values().cloned().collect();
        for p in &mut panel {
            p.uplink = gw_port[i] == Some(p.num);
            let macs: Vec<Mac> = sw
                .fdb
                .iter()
                .filter(|(_, port)| *port == p.num)
                .map(|(m, _)| *m)
                .collect();
            p.macs = macs.len();
            p.devices = macs.iter().filter_map(|m| by_mac.get(m).copied()).collect();
            p.devices.sort();
        }
        panel.sort_by_key(|p| p.num);
        report.panels.insert(sw.ip, panel);
    }
    report
}

pub(super) fn wireless_like(h: &Host) -> bool {
    h.private_mac()
        || matches!(
            h.kind,
            DeviceKind::Phone | DeviceKind::Iot | DeviceKind::Media | DeviceKind::Unknown
        )
}
