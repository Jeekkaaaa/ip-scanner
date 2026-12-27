//! История между сканами: когда устройство впервые и в последний раз было в
//! сети. Хранит её окно в своём файле рядом с настройками, только на этом
//! компьютере; ядро лишь сверяет скан с историей.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use crate::journal::{Event, What};
use crate::mac::Mac;
use crate::model::{DeviceKind, Host, NetworkInfo};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Seen {
    /// Секунды Unix.
    pub first: i64,
    pub last: i64,
    pub ip: Ipv4Addr,
    pub mac: Option<Mac>,
    /// [`NetworkInfo::wiring_key`] сети, где видели.
    pub network: String,
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub kind: DeviceKind,
    /// Пропажа уже записана в журнал.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub away: bool,
}

impl Seen {
    fn event(&self, key: &str, what: What, at: i64) -> Event {
        Event {
            at,
            what,
            key: key.to_string(),
            ip: self.ip,
            was: None,
            name: self.name.clone(),
            vendor: self.vendor.clone(),
            kind: self.kind,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct History {
    /// Ключ — [`Host::key`].
    pub devices: BTreeMap<String, Seen>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    /// Ключи устройств, которых раньше в этой сети не было.
    pub new: Vec<String>,
    /// Были в просканированных сетях, а сейчас не ответили.
    pub gone: Vec<Seen>,
    /// Что изменилось с прошлого скана — в журнал.
    pub events: Vec<Event>,
}

/// Устройств больше не помним: старые вытесняются.
pub const MAX_DEVICES: usize = 5000;

impl History {
    /// Сверяет законченный скан с историей и дописывает её. В сети, которую
    /// видим впервые, новым ничего не считаем: иначе новым было бы всё.
    pub fn record(&mut self, nets: &[NetworkInfo], hosts: &[Host], now: i64) -> Report {
        let scanned: BTreeMap<String, &NetworkInfo> =
            nets.iter().map(|n| (n.id.clone(), n)).collect();
        let keys: BTreeMap<&str, String> = nets
            .iter()
            .map(|n| (n.id.as_str(), n.wiring_key()))
            .collect();
        // Когда каждую известную сеть сканировали в прошлый раз.
        let mut last_scan: BTreeMap<String, i64> = BTreeMap::new();
        for s in self.devices.values() {
            let at = last_scan.entry(s.network.clone()).or_insert(s.last);
            *at = s.last.max(*at);
        }
        // У одного MAC бывает несколько адресов: смена — только если прежний не ответил.
        let mut addrs: BTreeMap<String, Vec<Ipv4Addr>> = BTreeMap::new();
        for h in hosts {
            addrs.entry(h.key()).or_default().push(h.ip);
        }

        let mut report = Report::default();
        let mut present = std::collections::HashSet::new();
        for h in hosts.iter().filter(|h| scanned.contains_key(&h.network_id)) {
            let Some(net) = keys.get(h.network_id.as_str()) else {
                continue;
            };
            let key = h.key();
            match self.devices.get_mut(&key) {
                // Второй адрес того же устройства: оно уже записано этим сканом.
                Some(_) if !present.insert(key.clone()) => {}
                Some(s) => {
                    let back = s.away || last_scan.get(&s.network).is_some_and(|at| s.last < *at);
                    let was = (!addrs[&key].contains(&s.ip)).then_some(s.ip);
                    s.last = now;
                    s.away = false;
                    if was.is_some() {
                        s.ip = h.ip;
                    }
                    s.network = net.clone();
                    s.name = h.display_name().map(str::to_owned).or(s.name.take());
                    s.vendor = h.vendor.clone().or(s.vendor.take());
                    s.kind = h.kind;
                    if back || was.is_some() {
                        let what = if back { What::Back } else { What::Moved };
                        report.events.push(Event {
                            was,
                            ..s.event(&key, what, now)
                        });
                    }
                }
                None => {
                    let seen = Seen {
                        first: now,
                        last: now,
                        ip: h.ip,
                        mac: h.mac,
                        network: net.clone(),
                        name: h.display_name().map(str::to_owned),
                        vendor: h.vendor.clone(),
                        kind: h.kind,
                        away: false,
                    };
                    if last_scan.contains_key(net) {
                        report.new.push(key.clone());
                        report.events.push(seen.event(&key, What::New, now));
                    }
                    present.insert(key.clone());
                    self.devices.insert(key, seen);
                }
            }
        }
        let scanned_keys: std::collections::HashSet<&String> = keys.values().collect();
        report.gone = self
            .devices
            .iter()
            .filter(|(k, s)| scanned_keys.contains(&s.network) && !present.contains(*k))
            .map(|(_, s)| s.clone())
            .collect();
        for net in scanned_keys {
            self.mark_gone(net, &present, last_scan.get(net), now, &mut report.events);
        }
        self.trim();
        report
    }

    /// Пропавшие с прошлого скана сети — в журнал, каждое один раз. Не ответил никто
    /// из нескольких устройств — пропала связь с сетью (VPN, кабель), а не устройства.
    fn mark_gone(
        &mut self,
        net: &str,
        present: &std::collections::HashSet<String>,
        last_scan: Option<&i64>,
        now: i64,
        events: &mut Vec<Event>,
    ) {
        let mut here: Vec<(&String, &mut Seen)> = self
            .devices
            .iter_mut()
            .filter(|(_, s)| s.network == net)
            .collect();
        if here.len() > 1 && !here.iter().any(|(k, _)| present.contains(*k)) {
            return;
        }
        for (k, s) in here.iter_mut().filter(|(k, _)| !present.contains(*k)) {
            // Пропавшие до появления журнала событием не считаются.
            if !s.away && last_scan == Some(&s.last) {
                events.push(s.event(k, What::Gone, now));
            }
            s.away = true;
        }
    }

    fn trim(&mut self) {
        if self.devices.len() <= MAX_DEVICES {
            return;
        }
        let mut by_age: Vec<(i64, String)> = self
            .devices
            .iter()
            .map(|(k, s)| (s.last, k.clone()))
            .collect();
        by_age.sort();
        for (_, k) in by_age.iter().take(self.devices.len() - MAX_DEVICES) {
            self.devices.remove(k);
        }
    }

    pub fn get(&self, h: &Host) -> Option<&Seen> {
        self.devices.get(&h.key())
    }
}

/// «5 мин назад», «3 ч назад», «2 дн назад» — без часового пояса; `en` — по-английски.
pub fn ago(then: i64, now: i64, en: bool) -> String {
    let d = (now - then).max(0);
    match (d, en) {
        (0..60, false) => "только что".into(),
        (0..60, true) => "just now".into(),
        (60..3600, false) => format!("{} мин назад", d / 60),
        (60..3600, true) => format!("{} min ago", d / 60),
        (3600..86400, false) => format!("{} ч назад", d / 3600),
        (3600..86400, true) => format!("{} h ago", d / 3600),
        (_, false) => format!("{} дн назад", d / 86400),
        (_, true) => format!("{} d ago", d / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net() -> NetworkInfo {
        NetworkInfo {
            id: "eth0".into(),
            name: "eth0".into(),
            addr: Ipv4Addr::new(10, 0, 0, 5),
            prefix: 24,
            mac: None,
            gateway: Some(Ipv4Addr::new(10, 0, 0, 1)),
            gateway_mac: Some(Mac([1, 2, 3, 4, 5, 6])),
            dns: vec![],
            is_default: true,
            if_index: 1,
        }
    }

    fn host(last: u8) -> Host {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, last), "eth0");
        h.mac = Some(Mac([0, 0x11, 0x32, 0, 0, last]));
        h
    }

    #[test]
    fn new_and_gone() {
        let mut hist = History::default();
        // Первый скан сети: новых нет.
        let r = hist.record(&[net()], &[host(2), host(3)], 100);
        assert!(r.new.is_empty() && r.gone.is_empty());

        // Второй: .4 появился, .3 пропал.
        let r = hist.record(&[net()], &[host(2), host(4)], 200);
        assert_eq!(r.new, vec![host(4).key()]);
        assert_eq!(r.gone.len(), 1);
        assert_eq!(r.gone[0].ip, Ipv4Addr::new(10, 0, 0, 3));
        assert_eq!(hist.get(&host(2)).unwrap().first, 100);
        assert_eq!(hist.get(&host(2)).unwrap().last, 200);

        // Другая сеть не трогает пропавших этой.
        let mut other = net();
        other.id = "wlan0".into();
        other.gateway_mac = Some(Mac([9, 9, 9, 9, 9, 9]));
        let r = hist.record(&[other], &[], 300);
        assert!(r.gone.is_empty());
    }

    fn log(r: &Report) -> Vec<(What, u8)> {
        let e = r.events.iter();
        e.map(|e| (e.what, e.ip.octets()[3])).collect()
    }

    #[test]
    fn events_only_on_change() {
        let mut hist = History::default();
        let mut scan = |hosts: &[Host], now| hist.record(&[net()], hosts, now);
        assert!(scan(&[host(2), host(3)], 100).events.is_empty());
        let r = scan(&[host(2), host(4)], 200);
        assert_eq!(log(&r), [(What::New, 4), (What::Gone, 3)]);
        // Всё ещё нет: в «пропавших» остаётся, но второй раз не пишем.
        let r = scan(&[host(2), host(4)], 300);
        assert_eq!((r.gone.len(), r.events.len()), (1, 0));
        // Вернулось с другим адресом — одно событие, с прежним адресом.
        let mut moved = host(3);
        moved.ip = Ipv4Addr::new(10, 0, 0, 33);
        let r = scan(&[host(2), host(4), moved.clone()], 400);
        assert_eq!(log(&r), [(What::Back, 33)]);
        assert_eq!(r.events[0].was, Some(Ipv4Addr::new(10, 0, 0, 3)));
        let r = scan(&[host(2), host(4), host(3)], 500);
        assert_eq!(log(&r), [(What::Moved, 3)]);
        assert_eq!(r.events[0].was, Some(moved.ip));
    }

    #[test]
    fn two_addresses_of_one_mac_are_not_a_move() {
        let mut hist = History::default();
        let mut second = host(2);
        second.ip = Ipv4Addr::new(10, 0, 0, 20);
        for now in [100, 200, 300] {
            let r = hist.record(&[net()], &[host(2), second.clone()], now);
            assert!(r.events.is_empty() && r.gone.is_empty());
        }
        assert_eq!(hist.get(&host(2)).unwrap().ip, host(2).ip);
    }

    #[test]
    fn silent_network_is_not_everyone_gone() {
        let mut hist = History::default();
        hist.record(&[net()], &[host(2), host(3)], 100);
        let r = hist.record(&[net()], &[], 200);
        assert_eq!((r.gone.len(), r.events.len()), (2, 0));
        // Связь вернулась, а .3 — нет: вот теперь он пропал.
        let r = hist.record(&[net()], &[host(2)], 300);
        assert_eq!(log(&r), [(What::Gone, 3)]);
    }

    #[test]
    fn history_before_journal() {
        let mut hist = History::default();
        hist.record(&[net()], &[host(2), host(3), host(4)], 100);
        hist.record(&[net()], &[host(2), host(4)], 200);
        // Файл прошлой версии: отметки «пропажа записана» в нём нет.
        let old = serde_json::to_string(&hist)
            .unwrap()
            .replace(r#","away":true"#, "");
        assert!(!old.contains("away"));
        let mut hist: History = serde_json::from_str(&old).unwrap();
        // Давно пропавший .3 молчит, свежая пропажа .4 — пишется.
        let r = hist.record(&[net()], &[host(2)], 300);
        assert_eq!(log(&r), [(What::Gone, 4)]);
        let r = hist.record(&[net()], &[host(2), host(3)], 400);
        assert_eq!(log(&r), [(What::Back, 3)]);
    }

    #[test]
    fn ago_words() {
        assert_eq!(ago(0, 30, false), "только что");
        assert_eq!(ago(0, 7200, false), "2 ч назад");
        assert_eq!(ago(0, 3 * 86400, false), "3 дн назад");
        assert_eq!(ago(0, 7200, true), "2 h ago");
    }
}
