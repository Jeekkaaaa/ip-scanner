//! Журнал: что менялось в сети от скана к скану — устройство появилось, пропало,
//! вернулось, сменило адрес. События находит [`crate::history`], хранит окно своим
//! файлом рядом с настройками.

use std::net::Ipv4Addr;

use crate::model::DeviceKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    /// Раньше в этой сети не было.
    New,
    /// Было в прошлом скане, в этом не ответило.
    Gone,
    /// Пропадало и снова ответило.
    Back,
    /// Ответило с другого адреса.
    Moved,
}

impl What {
    pub fn key(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Gone => "gone",
            Self::Back => "back",
            Self::Moved => "moved",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Event {
    /// Секунды Unix: когда закончился скан, который это заметил.
    pub at: i64,
    pub what: What,
    /// [`crate::Host::key`]: MAC, а за маршрутизатором — адрес.
    pub key: String,
    pub ip: Ipv4Addr,
    /// Прежний адрес, если он сменился (бывает и у вернувшегося).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<Ipv4Addr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    pub kind: DeviceKind,
}

impl Event {
    /// Подходит под поиск: имя, адреса, MAC, производитель. `name` — имя сейчас.
    pub fn matches(&self, query: &str, name: Option<&str>) -> bool {
        let q = query.trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&q);
        q.is_empty()
            || has(&self.key)
            || has(&self.ip.to_string())
            || self.was.is_some_and(|ip| has(&ip.to_string()))
            || [name, self.name.as_deref(), self.vendor.as_deref()]
                .into_iter()
                .flatten()
                .any(has)
    }
}

/// События по порядку, новые — в конце.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Journal {
    pub events: Vec<Event>,
}

pub const KEEP_DAYS: i64 = 90;
/// Больше событий не держим: старые вытесняются.
pub const MAX_EVENTS: usize = 5000;

impl Journal {
    /// Дописать события скана и убрать устаревшие.
    pub fn add(&mut self, events: Vec<Event>, now: i64) {
        self.events.extend(events);
        self.events.retain(|e| now - e.at <= KEEP_DAYS * 86400);
        let extra = self.events.len().saturating_sub(MAX_EVENTS);
        self.events.drain(..extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(at: i64) -> Event {
        Event {
            at,
            what: What::Moved,
            key: "mac:00:11:32:00:00:07".into(),
            ip: Ipv4Addr::new(10, 0, 0, 7),
            was: Some(Ipv4Addr::new(10, 0, 0, 90)),
            name: Some("Принтер".into()),
            vendor: None,
            kind: DeviceKind::Printer,
        }
    }

    #[test]
    fn old_and_extra_events_leave() {
        let mut j = Journal::default();
        j.add(vec![event(0), event(86400)], KEEP_DAYS * 86400 + 1);
        assert_eq!(j.events.len(), 1);
        j.add(
            (0..MAX_EVENTS as i64).map(|i| event(90_000 + i)).collect(),
            100_000,
        );
        assert_eq!(j.events.len(), MAX_EVENTS);
        assert_eq!(j.events[0].at, 90_000);
    }

    #[test]
    fn search() {
        let e = event(0);
        for q in ["", " принтер ", "0.7", "10.0.0.90", "00:11:32", "касса"] {
            assert!(e.matches(q, Some("Касса")), "{q}");
        }
        assert!(!e.matches("камера", None));
    }

    #[test]
    fn stored_shape() {
        let mut e = event(5);
        e.was = None;
        let text = serde_json::to_string(&e).unwrap();
        assert!(text.contains(r#""what":"moved""#) && !text.contains("was"));
        assert_eq!(serde_json::from_str::<Event>(&text).unwrap(), e);
    }
}
