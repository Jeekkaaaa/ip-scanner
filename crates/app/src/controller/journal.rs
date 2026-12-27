//! Журнал (ui/views/journal.slint): события сканов по дням, фильтр и поиск. Находит
//! события сверка с историей (`scanner_core::history`) после каждого скана.

use super::*;
use crate::{Journal as Ui, JournalRow};
use chrono::{DateTime, Datelike, Local, NaiveDate};
use scanner_core::journal::{Event, Journal};

/// Раздел «Журнал» в `AppWindow.view`.
const VIEW: i32 = 3;

pub(super) fn wire(ui: &AppWindow, ctl: &Rc<Ctl>) {
    let g = ui.global::<Ui>();
    let w = Rc::downgrade(ctl);
    g.on_show_only(move |what| {
        if let Some(ui) = w.upgrade().and_then(|c| c.ui()) {
            ui.global::<Ui>().set_only(what);
        }
        if let Some(c) = w.upgrade() {
            c.refresh_journal();
        }
    });
    let w = Rc::downgrade(ctl);
    g.on_pick(move |key| {
        if let Some(c) = w.upgrade() {
            c.pick_event(&key);
        }
    });
}

impl Ctl {
    pub(super) fn add_events(&self, events: Vec<Event>) {
        if !events.is_empty() {
            let mut j = self.journal.borrow_mut();
            j.add(events, unix_now());
            crate::settings::save_journal(&j);
        }
        self.refresh_journal();
    }

    pub(super) fn forget_journal(&self) {
        *self.journal.borrow_mut() = Journal::default();
        crate::settings::forget_journal();
    }

    /// Список собирается, только когда он на экране: в нём бывают тысячи строк.
    pub(super) fn refresh_journal(&self) {
        let Some(ui) = self.ui() else { return };
        if ui.get_view() != VIEW {
            return;
        }
        let g = ui.global::<Ui>();
        let only = g.get_only();
        let st = self.st.borrow();
        let names: HashMap<String, Option<String>> = st
            .hosts
            .values()
            .map(|h| (h.key(), h.display_name().map(str::to_owned)))
            .collect();
        let j = self.journal.borrow();
        let shown = j.events.iter().rev().filter(|e| {
            let name = names.get(&e.key).and_then(|n| n.as_deref());
            (only.is_empty() || only == e.what.key()) && e.matches(&st.filter, name)
        });
        let rows = rows(
            shown,
            &names,
            Local::now().date_naive(),
            crate::i18n::is_en(),
        );
        g.set_any(!j.events.is_empty());
        g.set_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// Карточка устройства из события — по нынешнему адресу.
    fn pick_event(&self, key: &str) {
        let ip = {
            let st = self.st.borrow();
            st.hosts.values().find(|h| h.key() == key).map(|h| h.ip)
        };
        if let Some(ip) = ip {
            self.select(&ip.to_string());
        }
    }
}

/// Строки списка: новые сверху, перед каждым днём — его заголовок. `names` — имена
/// устройств, которые сейчас в таблице.
fn rows<'a>(
    events: impl Iterator<Item = &'a Event>,
    names: &HashMap<String, Option<String>>,
    today: NaiveDate,
    en: bool,
) -> Vec<JournalRow> {
    let mut out = Vec::new();
    let mut day = None;
    for e in events {
        let Some(at) = DateTime::from_timestamp(e.at, 0).map(|t| t.with_timezone(&Local)) else {
            continue;
        };
        if day != Some(at.date_naive()) {
            day = Some(at.date_naive());
            out.push(JournalRow {
                what: "day".into(),
                title: day_text(at.date_naive(), today, en).into(),
                ..Default::default()
            });
        }
        let now = names.get(&e.key);
        let name = now.cloned().flatten().or_else(|| e.name.clone());
        // Без имени устройство называет производитель — второй раз его не пишем.
        let (title, vendor) = match (name, e.vendor.clone()) {
            (Some(n), v) => (n, v.unwrap_or_default()),
            (None, Some(v)) => (v, String::new()),
            (None, None) => (e.ip.to_string(), String::new()),
        };
        out.push(JournalRow {
            what: e.what.key().into(),
            time: at.format("%H:%M").to_string().into(),
            title: title.into(),
            kind: e.kind.key().into(),
            address: match e.was {
                Some(was) => format!("{was} → {}", e.ip),
                None => e.ip.to_string(),
            }
            .into(),
            vendor: vendor.into(),
            key: e.key.clone().into(),
            known: now.is_some(),
        });
    }
    out
}

/// «Сегодня», «Вчера», «24 декабря», а в другом году — с годом.
fn day_text(day: NaiveDate, today: NaiveDate, en: bool) -> String {
    const RU: [&str; 12] = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    match (today - day).num_days() {
        0 => return if en { "Today" } else { "Сегодня" }.into(),
        1 => return if en { "Yesterday" } else { "Вчера" }.into(),
        _ => {}
    }
    let mut text = if en {
        day.format("%-d %B").to_string()
    } else {
        format!("{} {}", day.day(), RU[day.month0() as usize])
    };
    if day.year() != today.year() {
        text.push_str(&format!(" {}", day.year()));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use scanner_core::DeviceKind;
    use scanner_core::journal::What;

    #[test]
    fn days() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let today = d(2027, 1, 2);
        assert_eq!(day_text(today, today, false), "Сегодня");
        assert_eq!(day_text(d(2027, 1, 1), today, true), "Yesterday");
        assert_eq!(day_text(d(2026, 12, 24), today, false), "24 декабря 2026");
        assert_eq!(
            day_text(d(2026, 12, 24), d(2026, 12, 27), true),
            "24 December"
        );
    }

    #[test]
    fn grouped_by_day_with_current_name() {
        let event = |at, key: &str, was| Event {
            at,
            what: What::Back,
            key: key.into(),
            ip: Ipv4Addr::new(10, 0, 0, 7),
            was,
            name: None,
            vendor: Some("Brother".into()),
            kind: DeviceKind::Printer,
        };
        let noon = 1_798_000_000;
        let list = [
            event(noon, "a", Some(Ipv4Addr::new(10, 0, 0, 5))),
            event(noon, "b", None),
            event(noon - 3 * 86400, "b", None),
        ];
        let names = HashMap::from([("a".to_string(), Some("Принтер в холле".to_string()))]);
        let today = NaiveDate::from_ymd_opt(2027, 5, 1).unwrap();
        let r = rows(list.iter(), &names, today, false);
        let what: Vec<_> = r.iter().map(|r| r.what.as_str()).collect();
        assert_eq!(what, ["day", "back", "back", "day", "back"]);
        assert_eq!(r[1].title, "Принтер в холле");
        assert_eq!(r[1].address, "10.0.0.5 → 10.0.0.7");
        assert_eq!((r[2].title.as_str(), r[2].known), ("Brother", false));
        assert_eq!(
            (r[1].vendor.as_str(), r[2].vendor.as_str()),
            ("Brother", "")
        );
        assert!(r[1].known);
    }
}
