//! История между сканами: когда устройство впервые и в последний раз было в
//! сети. Хранит её окно в своём файле рядом с настройками, только на этом
//! компьютере; ядро лишь сверяет скан с историей.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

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
        let known_nets: std::collections::HashSet<String> =
            self.devices.values().map(|s| s.network.clone()).collect();

        let mut report = Report::default();
        let mut present = std::collections::HashSet::new();
        for h in hosts.iter().filter(|h| scanned.contains_key(&h.network_id)) {
            let Some(net) = keys.get(h.network_id.as_str()) else {
                continue;
            };
            let key = h.key();
            present.insert(key.clone());
            match self.devices.get_mut(&key) {
                Some(s) => {
                    s.last = now;
                    s.ip = h.ip;
                    s.network = net.clone();
                    s.name = h.display_name().map(str::to_owned).or(s.name.take());
                    s.vendor = h.vendor.clone().or(s.vendor.take());
                    s.kind = h.kind;
                }
                None => {
                    if known_nets.contains(net) {
                        report.new.push(key.clone());
                    }
                    self.devices.insert(
                        key,
                        Seen {
                            first: now,
                            last: now,
                            ip: h.ip,
                            mac: h.mac,
                            network: net.clone(),
                            name: h.display_name().map(str::to_owned),
                            vendor: h.vendor.clone(),
                            kind: h.kind,
                        },
                    );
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
        self.trim();
        report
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

    #[test]
    fn ago_words() {
        assert_eq!(ago(0, 30, false), "только что");
        assert_eq!(ago(0, 7200, false), "2 ч назад");
        assert_eq!(ago(0, 3 * 86400, false), "3 дн назад");
        assert_eq!(ago(0, 7200, true), "2 h ago");
    }
}
