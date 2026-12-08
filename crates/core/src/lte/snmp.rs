//! LTE по SNMP у роутеров с модемом: таблица модема Teltonika (TELTONIKA-MIB,
//! RutOS) и `mtxrLTEModemTable` MikroTik (MIKROTIK-MIB). Без сети: на входе —
//! строки обхода поддерева.

use std::collections::BTreeMap;

use super::info::{Info, Origin, num, plmn, text};
use crate::snmp::SnmpValue;

/// `modemEntry` Teltonika: столбец, затем номер модема (обычно 1).
pub const TELTONIKA: [u32; 10] = [1, 3, 6, 1, 4, 1, 48690, 2, 2, 1];
/// `mtxrLTEModemEntry` MikroTik: столбец, затем номер интерфейса LTE.
pub const MIKROTIK: [u32; 12] = [1, 3, 6, 1, 4, 1, 14988, 1, 1, 16, 1, 1];

type Rows = Vec<(Vec<u32>, SnmpValue)>;

/// Строки обхода → модем (по номеру) → столбец → значение.
fn table(rows: &Rows, root: &[u32]) -> BTreeMap<Vec<u32>, BTreeMap<u32, SnmpValue>> {
    let mut out: BTreeMap<Vec<u32>, BTreeMap<u32, SnmpValue>> = BTreeMap::new();
    for (o, v) in rows {
        if o.len() <= root.len() + 1 || !o.starts_with(root) {
            continue;
        }
        let col = o[root.len()];
        let idx = o[root.len() + 1..].to_vec();
        out.entry(idx).or_default().insert(col, v.clone());
    }
    out
}

fn s(row: &BTreeMap<u32, SnmpValue>, col: u32) -> Option<String> {
    match row.get(&col)? {
        SnmpValue::Bytes(b) => text(&String::from_utf8_lossy(b)),
        SnmpValue::Int(n) => Some(n.to_string()),
        _ => None,
    }
}

fn i(row: &BTreeMap<u32, SnmpValue>, col: u32) -> Option<i64> {
    match row.get(&col)? {
        SnmpValue::Int(n) => Some(*n),
        SnmpValue::Bytes(b) => num(&String::from_utf8_lossy(b)).map(|f| f as i64),
        _ => None,
    }
}

/// Первый модем, о котором есть что сказать.
fn first(infos: impl Iterator<Item = Info>) -> Option<Info> {
    infos.into_iter().find(|i| !i.is_empty())
}

/// Teltonika: IMSI .8, оператор .13, MCC+MNC .14, тип связи .16, сота .18,
/// SINR .19, RSRP .20, RSRQ .21 (последние четыре — строками).
pub fn teltonika(rows: &Rows) -> Option<Info> {
    first(table(rows, &TELTONIKA).values().map(|r| {
        let mut l = Info::new(Origin::Snmp);
        l.imsi = s(r, 8);
        l.operator = s(r, 13);
        l.plmn = s(r, 14).and_then(|p| plmn(&p));
        l.tech = s(r, 16);
        l.cell = s(r, 18);
        l.sinr = s(r, 19).and_then(|v| num(&v));
        l.rsrp = s(r, 20).and_then(|v| num(&v)).map(|v| v as i32);
        l.rsrq = s(r, 21).and_then(|v| num(&v));
        l
    }))
}

/// Технология по `mtxrLTEModemAccessTechnology` (как в +CREG).
fn access_tech(n: i64) -> Option<&'static str> {
    Some(match n {
        7 => "LTE",
        11 => "5G SA",
        13 => "5G NSA",
        2 | 4..=6 => "3G",
        0 | 1 | 3 => "2G",
        _ => return None,
    })
}

/// MikroTik: RSRP .4 (дБм), RSRQ .25 (десятые дБ) или .3, сота .5, технология
/// .14 (строкой) или .6, SINR .7 (дБ), IMSI .12. Оператора и APN в таблице нет.
pub fn mikrotik(rows: &Rows) -> Option<Info> {
    first(table(rows, &MIKROTIK).values().map(|r| {
        let mut l = Info::new(Origin::Snmp);
        l.rsrp = i(r, 4).map(|v| v as i32);
        l.rsrq = i(r, 25)
            .map(|v| v as f32 / 10.0)
            .or_else(|| i(r, 3).map(|v| v as f32));
        l.cell = i(r, 5).filter(|c| *c > 0).map(|c| c.to_string());
        l.tech = s(r, 14).or_else(|| i(r, 6).and_then(access_tech).map(str::to_string));
        l.sinr = i(r, 7).map(|v| v as f32);
        l.imsi = s(r, 12);
        l
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oid(root: &[u32], col: u32, idx: u32) -> Vec<u32> {
        let mut o = root.to_vec();
        o.extend([col, idx]);
        o
    }

    fn b(s: &str) -> SnmpValue {
        SnmpValue::Bytes(s.as_bytes().to_vec())
    }

    #[test]
    fn teltonika_modem_row() {
        let t = &TELTONIKA;
        let rows = vec![
            (oid(t, 8, 1), b("001010000012345")),
            (oid(t, 12, 1), SnmpValue::Int(-61)),
            (oid(t, 13, 1), b("Open5GS")),
            (oid(t, 14, 1), b("00101")),
            (oid(t, 16, 1), b("LTE")),
            (oid(t, 18, 1), b("19")),
            (oid(t, 19, 1), b("17")),
            (oid(t, 20, 1), b("-88")),
            (oid(t, 21, 1), b("-9")),
        ];
        let l = teltonika(&rows).unwrap();
        assert_eq!(l.imsi.as_deref(), Some("001010000012345"));
        assert_eq!(l.plmn.as_deref(), Some("001-01"));
        assert_eq!(
            (l.rsrp, l.sinr, l.rsrq),
            (Some(-88), Some(17.0), Some(-9.0))
        );
        assert_eq!(
            (l.cell.as_deref(), l.tech.as_deref()),
            (Some("19"), Some("LTE"))
        );
        assert!(teltonika(&vec![]).is_none());
    }

    #[test]
    fn mikrotik_modem_row() {
        let m = &MIKROTIK;
        // Номер строки — номер интерфейса lte1, не 1.
        let rows = vec![
            (oid(m, 3, 7), SnmpValue::Int(-10)),
            (oid(m, 4, 7), SnmpValue::Int(-97)),
            (oid(m, 5, 7), SnmpValue::Int(0x1A2B)),
            (oid(m, 6, 7), SnmpValue::Int(7)),
            (oid(m, 7, 7), SnmpValue::Int(12)),
            (oid(m, 12, 7), b("250010000000001")),
            (oid(m, 25, 7), SnmpValue::Int(-105)),
        ];
        let l = mikrotik(&rows).unwrap();
        assert_eq!(
            (l.rsrp, l.sinr, l.rsrq),
            (Some(-97), Some(12.0), Some(-10.5))
        );
        assert_eq!(l.cell.as_deref(), Some("6699"));
        assert_eq!(l.tech.as_deref(), Some("LTE"));
        assert_eq!(l.imsi.as_deref(), Some("250010000000001"));
    }
}
