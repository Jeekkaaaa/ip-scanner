//! LTE-модем в самом компьютере на Windows: ответы Mobile Broadband.
//! Без вызовов системы: на входе — значения, которые она отдала.
//!
//! Источников два. COM (`IMbnInterface`): сеть, технология, SIM, APN. WinRT
//! (`MobileBroadbandModem`): то же и сота с RSRP, но доступ к нему Windows
//! может не дать, поэтому он только дополняет первый.

use super::info::{Info, Origin, plmn, text};

/// Что отдала система, как есть.
#[derive(Clone, Debug, Default)]
pub struct Raw {
    pub operator: Option<String>,
    /// MCC и MNC слитно: «25001».
    pub provider_id: Option<String>,
    /// Биты `MBN_DATA_CLASS`; у WinRT `DataClasses` значения те же.
    pub data_class: u32,
    pub subscriber: Option<String>,
    pub apn: Option<String>,
    pub cell: Option<Cell>,
}

/// Обслуживающая сота (LTE или 5G).
#[derive(Clone, Copy, Debug, Default)]
pub struct Cell {
    pub id: Option<i64>,
    pub pci: Option<i32>,
    pub rsrp: Option<f64>,
    pub rsrq: Option<f64>,
    pub sinr: Option<f64>,
}

/// Самая новая технология из битов; CDMA и «прочее» не называем.
fn tech(bits: u32) -> Option<&'static str> {
    [
        (0x80, "5G SA"),
        (0x40, "5G NSA"),
        (0x20, "LTE"),
        (0x18, "HSPA"),
        (0x04, "UMTS"),
        (0x02, "EDGE"),
        (0x01, "GPRS"),
    ]
    .into_iter()
    .find(|(mask, _)| bits & mask != 0)
    .map(|(_, name)| name)
}

/// APN из XML профиля подключения: `<AccessString>internet</AccessString>`.
pub fn profile_apn(xml: &str) -> Option<String> {
    let s = xml.split("<AccessString>").nth(1)?;
    text(s.split("</AccessString>").next()?)
}

/// Значения системы → сведения о LTE. `None` — модем ничего не сказал.
pub fn info(r: Raw) -> Option<Info> {
    let mut l = Info::new(Origin::Modem);
    l.operator = r.operator.as_deref().and_then(text);
    l.plmn = r.provider_id.as_deref().and_then(plmn);
    l.tech = tech(r.data_class).map(String::from);
    l.imsi = r
        .subscriber
        .as_deref()
        .and_then(text)
        .filter(|s| (14..=15).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit()));
    l.apn = r.apn.as_deref().and_then(text);
    if let Some(c) = r.cell {
        // Вне пределов стандарта — «неизвестно» у драйвера, а не измерение.
        l.rsrp = c
            .rsrp
            .filter(|v| (-156.0..=-31.0).contains(v))
            .map(|v| v.round() as i32);
        l.rsrq = c
            .rsrq
            .filter(|v| (-43.0..=20.0).contains(v))
            .map(|v| v as f32);
        l.sinr = c
            .sinr
            .filter(|v| (-23.0..=40.0).contains(v))
            .map(|v| v as f32);
        l.pci = c.pci.filter(|v| (0..=1007).contains(v)).map(|v| v as u32);
        l.cell =
            c.id.filter(|v| *v > 0 && *v != i64::from(i32::MAX))
                .map(|v| v.to_string());
    }
    (!l.is_empty()).then_some(l)
}

/// COM дополняется из WinRT. Модемов может быть два, а WinRT отвечает про
/// «основной»: SIM разные — чужое не подмешиваем.
pub fn merge(com: Option<Info>, winrt: Option<Info>) -> Option<Info> {
    let (mut a, b) = match (com, winrt) {
        (Some(a), Some(b)) => (a, b),
        (a, b) => return a.or(b),
    };
    if a.imsi.is_some() && b.imsi.is_some() && a.imsi != b.imsi {
        return Some(a);
    }
    a.operator = a.operator.or(b.operator);
    a.plmn = a.plmn.or(b.plmn);
    a.tech = a.tech.or(b.tech);
    a.imsi = a.imsi.or(b.imsi);
    a.apn = a.apn.or(b.apn);
    a.rsrp = a.rsrp.or(b.rsrp);
    a.rsrq = a.rsrq.or(b.rsrq);
    a.sinr = a.sinr.or(b.sinr);
    a.cell = a.cell.or(b.cell);
    a.pci = a.pci.or(b.pci);
    Some(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn com() -> Raw {
        Raw {
            operator: Some("MTS RUS".into()),
            provider_id: Some("25001".into()),
            data_class: 0x20 | 0x18 | 0x04,
            subscriber: Some("250010000000001".into()),
            apn: profile_apn(
                "<MBNProfile><Context><AccessString>internet.mts.ru</AccessString></Context></MBNProfile>",
            ),
            cell: None,
        }
    }

    fn cell() -> Raw {
        Raw {
            subscriber: Some("250010000000001".into()),
            cell: Some(Cell {
                id: Some(197_121),
                pci: Some(12),
                rsrp: Some(-95.4),
                rsrq: Some(-11.0),
                sinr: None,
            }),
            ..Raw::default()
        }
    }

    #[test]
    fn network_sim_and_apn() {
        let l = info(com()).unwrap();
        assert_eq!(
            l.network_text().as_deref(),
            Some("MTS RUS · PLMN 250-01 · LTE")
        );
        assert_eq!(l.imsi.as_deref(), Some("250010000000001"));
        assert_eq!(l.apn.as_deref(), Some("internet.mts.ru"));
        assert_eq!(l.rsrp, None);
    }

    #[test]
    fn cell_fills_the_same_sim_only() {
        let l = merge(info(com()), info(cell())).unwrap();
        assert_eq!((l.rsrp, l.rsrq, l.pci), (Some(-95), Some(-11.0), Some(12)));
        assert_eq!(l.cell.as_deref(), Some("197121"));
        assert_eq!(l.operator.as_deref(), Some("MTS RUS"));
        // Другая SIM — другой модем.
        let mut other = cell();
        other.subscriber = Some("250020000000002".into());
        assert_eq!(merge(info(com()), info(other)).unwrap().rsrp, None);
        // Один источник молчит — хватает второго.
        assert!(merge(None, info(cell())).is_some());
        assert!(merge(info(com()), None).is_some());
    }

    #[test]
    fn unknown_values_are_dropped() {
        assert!(info(Raw::default()).is_none());
        let l = info(Raw {
            operator: Some(" ".into()),
            subscriber: Some("нет".into()),
            data_class: 0x8000_0000,
            cell: Some(Cell {
                id: Some(-1),
                pci: Some(65535),
                rsrp: Some(0.0),
                rsrq: Some(255.0),
                sinr: Some(255.0),
            }),
            ..Raw::default()
        });
        assert!(l.is_none());
        assert_eq!(tech(0x40 | 0x20), Some("5G NSA"));
        assert_eq!(profile_apn("<AccessString></AccessString>"), None);
    }
}
