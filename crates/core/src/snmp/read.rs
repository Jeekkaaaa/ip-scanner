//! Какие таблицы читать у коммутатора и как их разбирать (OID, битовые маски, MAC из индекса).

use super::*;

pub(super) const SYS_NAME: [u32; 8] = [1, 3, 6, 1, 2, 1, 1, 5];
pub(super) const BASE_PORT_IFINDEX: [u32; 11] = [1, 3, 6, 1, 2, 1, 17, 1, 4, 1, 2];
pub(super) const IF_NAME: [u32; 11] = [1, 3, 6, 1, 2, 1, 31, 1, 1, 1, 1];
pub(super) const IF_DESCR: [u32; 10] = [1, 3, 6, 1, 2, 1, 2, 2, 1, 2];
pub(super) const Q_FDB_PORT: [u32; 13] = [1, 3, 6, 1, 2, 1, 17, 7, 1, 2, 2, 1, 2];
pub(super) const FDB_PORT: [u32; 11] = [1, 3, 6, 1, 2, 1, 17, 4, 3, 1, 2];
pub(super) const LLDP_REM_CHASSIS: [u32; 11] = [1, 0, 8802, 1, 1, 2, 1, 4, 1, 1, 5];
pub(super) const IF_OPER_STATUS: [u32; 10] = [1, 3, 6, 1, 2, 1, 2, 2, 1, 8];
pub(super) const IF_HIGH_SPEED: [u32; 11] = [1, 3, 6, 1, 2, 1, 31, 1, 1, 1, 15];
pub(super) const IF_ALIAS: [u32; 11] = [1, 3, 6, 1, 2, 1, 31, 1, 1, 1, 18];
pub(super) const Q_PVID: [u32; 13] = [1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 5, 1, 1];
pub(super) const Q_VLAN_NAME: [u32; 13] = [1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 3, 1, 1];
pub(super) const Q_VLAN_EGRESS: [u32; 13] = [1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 2, 1, 4];
pub(super) const Q_VLAN_UNTAGGED: [u32; 13] = [1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 2, 1, 5];
/// pethPsePortDetectionStatus: 3 — питание подаётся.
pub(super) const POE_STATUS: [u32; 11] = [1, 3, 6, 1, 2, 1, 105, 1, 1, 1, 6];

/// Порты из битовой маски PortList: старший бит первого байта — порт 1.
pub(super) fn ports_in(bitmap: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    for (i, byte) in bitmap.iter().enumerate() {
        for bit in 0..8u32 {
            if byte & (0x80 >> bit) != 0 {
                out.push(i as u32 * 8 + bit + 1);
            }
        }
    }
    out
}

/// Последний номер в OID → целое значение.
pub(super) fn int_by_last(rows: Vec<(Vec<u32>, SnmpValue)>) -> HashMap<u32, i64> {
    rows.into_iter()
        .filter_map(|(o, v)| match v {
            SnmpValue::Int(n) => o.last().map(|l| (*l, n)),
            _ => None,
        })
        .collect()
}

pub(super) fn mac_from_index(oid: &[u32]) -> Option<Mac> {
    let tail = oid.get(oid.len().checked_sub(6)?..)?;
    let bytes: Vec<u8> = tail
        .iter()
        .map(|x| u8::try_from(*x).ok())
        .collect::<Option<_>>()?;
    Mac::from_slice(&bytes)
}

pub(super) fn text(v: &SnmpValue) -> Option<String> {
    match v {
        SnmpValue::Bytes(b) => {
            let s: String = String::from_utf8_lossy(b)
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect();
            let s = s.trim().to_string();
            (!s.is_empty()).then_some(s)
        }
        _ => None,
    }
}

/// Читает таблицы одного устройства. `None` — SNMP не ответил.
pub async fn read_switch<P: Probes>(p: &P, host: &Host, community: &str) -> Option<SwitchData> {
    let ip = host.ip;
    let sys = p.snmp_walk(ip, community, &SYS_NAME).await?;
    let mut d = SwitchData {
        ip,
        mac: host.mac,
        name: sys.first().and_then(|(_, v)| text(v)),
        ports: HashMap::new(),
        fdb: Vec::new(),
        vlan_of: HashMap::new(),
        vlan_names: HashMap::new(),
    };
    let walk = |root: &'static [u32]| p.snmp_walk(ip, community, root);

    let mut if_names: HashMap<u32, String> = HashMap::new();
    for root in [&IF_DESCR[..], &IF_NAME[..]] {
        for (o, v) in walk(root).await.unwrap_or_default() {
            if let (Some(i), Some(name)) = (o.last(), text(&v)) {
                if_names.insert(*i, name);
            }
        }
    }
    let aliases: HashMap<u32, String> = walk(&IF_ALIAS)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(o, v)| Some((*o.last()?, text(&v)?)))
        .collect();
    let status = int_by_last(walk(&IF_OPER_STATUS).await.unwrap_or_default());
    let speed = int_by_last(walk(&IF_HIGH_SPEED).await.unwrap_or_default());
    let pvid = int_by_last(walk(&Q_PVID).await.unwrap_or_default());
    // Индекс PoE — группа и номер порта; номер обычно совпадает с портом моста.
    let poe = int_by_last(walk(&POE_STATUS).await.unwrap_or_default());
    for (o, v) in walk(&Q_VLAN_NAME).await.unwrap_or_default() {
        if let (Some(vid), Some(name)) = (o.last(), text(&v))
            && let Ok(vid) = u16::try_from(*vid)
        {
            d.vlan_names.insert(vid, name);
        }
    }
    // Транк: порт с тегами хотя бы в одном VLAN или сразу в нескольких.
    let untagged: HashMap<u32, Vec<u32>> = walk(&Q_VLAN_UNTAGGED)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(o, v)| match v {
            SnmpValue::Bytes(b) => Some((*o.last()?, ports_in(&b))),
            _ => None,
        })
        .collect();
    let mut member: HashMap<u32, usize> = HashMap::new();
    let mut tagged: HashSet<u32> = HashSet::new();
    for (o, v) in walk(&Q_VLAN_EGRESS).await.unwrap_or_default() {
        if let (Some(vid), SnmpValue::Bytes(b)) = (o.last(), v) {
            let plain = untagged.get(vid).cloned().unwrap_or_default();
            for port in ports_in(&b) {
                *member.entry(port).or_default() += 1;
                if !plain.contains(&port) {
                    tagged.insert(port);
                }
            }
        }
    }
    for (o, v) in walk(&BASE_PORT_IFINDEX).await.unwrap_or_default() {
        let (Some(&port), SnmpValue::Int(ifi)) = (o.last(), v) else {
            continue;
        };
        let Ok(ifi) = u32::try_from(ifi) else {
            continue;
        };
        let pv = pvid.get(&port).and_then(|v| u16::try_from(*v).ok());
        d.ports.insert(
            port,
            PortInfo {
                num: port,
                name: if_names
                    .get(&ifi)
                    .cloned()
                    .unwrap_or_else(|| format!("#{port}")),
                alias: aliases.get(&ifi).cloned(),
                up: status.get(&ifi).map(|s| *s == 1),
                speed_mbps: speed
                    .get(&ifi)
                    .and_then(|s| u32::try_from(*s).ok())
                    .filter(|s| *s > 0),
                pvid: pv,
                vlan_name: pv.and_then(|v| d.vlan_names.get(&v).cloned()),
                trunk: tagged.contains(&port) || member.get(&port).is_some_and(|n| *n > 1),
                poe: poe.get(&port).map(|s| *s == 3),
                ..Default::default()
            },
        );
    }

    let mut fdb = p
        .snmp_walk(ip, community, &Q_FDB_PORT)
        .await
        .unwrap_or_default();
    if fdb.is_empty() {
        fdb = p
            .snmp_walk(ip, community, &FDB_PORT)
            .await
            .unwrap_or_default();
    }
    let mut seen = HashSet::new();
    for (o, v) in fdb {
        if let (Some(mac), SnmpValue::Int(port)) = (mac_from_index(&o), v)
            && port > 0
            && seen.insert(mac)
        {
            d.fdb.push((mac, port as u32));
            // Q-BRIDGE: …, fdbId, MAC(6). fdbId почти всегда равен номеру VLAN.
            if o.len() == Q_FDB_PORT.len() + 7
                && o.starts_with(&Q_FDB_PORT)
                && let Ok(vid) = u16::try_from(o[Q_FDB_PORT.len()])
            {
                d.vlan_of.insert(mac, vid);
            }
        }
    }
    // Соседи LLDP: MAC шасси соседа на локальном порту. Помогает связать
    // коммутаторы, когда их собственные MAC не попали в таблицу.
    for (o, v) in p
        .snmp_walk(ip, community, &LLDP_REM_CHASSIS)
        .await
        .unwrap_or_default()
    {
        let local_port = o.get(LLDP_REM_CHASSIS.len() + 1).copied();
        if let (Some(port), SnmpValue::Bytes(b)) = (local_port, v)
            && b.len() == 6
            && let Some(mac) = Mac::from_slice(&b)
            && seen.insert(mac)
        {
            d.fdb.push((mac, port));
        }
    }
    Some(d)
}

/// Модем роутера: таблица Teltonika или MikroTik — по марке, иначе обе.
async fn read_lte<P: Probes>(p: &P, h: &Host, community: &str) -> Option<crate::lte::Info> {
    use crate::lte::snmp::{MIKROTIK, TELTONIKA, mikrotik, teltonika};
    use crate::model::DeviceKind;
    let vendor = h.vendor.as_deref().unwrap_or("").to_lowercase();
    let mt = vendor.contains("mikrotik") || vendor.contains("routerboard");
    let tt = vendor.contains("teltonika");
    if !(mt || tt || h.kind == DeviceKind::LteUe) {
        return None;
    }
    if !mt && let Some(l) = teltonika(&p.snmp_walk(h.ip, community, &TELTONIKA).await?) {
        return Some(l);
    }
    if tt {
        return None;
    }
    mikrotik(&p.snmp_walk(h.ip, community, &MIKROTIK).await?)
}

/// Кого спрашивать: сетевое оборудование, шлюз, ядро LTE (его пулы) и
/// LTE-абоненты (их модем).
pub fn candidates(hosts: &[Host]) -> Vec<&Host> {
    use crate::model::DeviceKind;
    hosts
        .iter()
        .filter(|h| {
            !h.offline
                && (h.kind.is_network_gear()
                    || h.is_gateway
                    || matches!(h.kind, DeviceKind::LteCore | DeviceKind::LteUe))
        })
        .collect()
}

/// Опрашивает оборудование и раскладывает устройства по коммутаторам.
/// Возвращает, сколько устройств ответило, и привязки.
pub async fn poll<P: Probes>(p: &P, hosts: &[Host], community: &str) -> Report {
    let mut switches = Vec::new();
    let mut subnets = Vec::new();
    let mut lte = std::collections::HashMap::new();
    for h in candidates(hosts) {
        if let Some(d) = read_switch(p, h, community).await {
            if super::routes::is_router(h) {
                subnets.extend(super::routes::read_routes(p, h.ip, community).await);
            }
            if let Some(l) = read_lte(p, h, community).await {
                lte.insert(h.ip, l);
            }
            switches.push(d);
        }
    }
    let mut r = infer(&switches, hosts);
    r.subnets = subnets;
    r.lte = lte;
    r
}
