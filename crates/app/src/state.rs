//! Состояние окна без привязки к Slint: устройства, фильтр, сортировка, выбор.

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;

use scanner_core::groups::Group;
use scanner_core::notes::Notes;
use scanner_core::query::{self, SortKey};
use scanner_core::{CancelToken, Host, NetworkInfo};

#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    pub found: usize,
    pub elapsed_ms: u64,
    pub cancelled: bool,
    /// По истории: появились впервые и были, но не ответили.
    pub new: usize,
    pub gone: usize,
}

pub struct State {
    pub nets: Vec<NetworkInfo>,
    pub disabled: HashSet<String>,
    pub hosts: HashMap<Ipv4Addr, Host>,
    /// Окружения Portainer после последнего опроса.
    pub docker: Vec<scanner_core::docker::Env>,
    /// Подсети, которые знают роутеры (SNMP); незнакомые — подсказкой в колонке.
    pub subnets: Vec<scanner_core::snmp::routes::RouterNet>,
    /// Видимые устройства в порядке таблицы.
    pub view: Vec<Ipv4Addr>,
    pub index: HashMap<Ipv4Addr, usize>,
    pub filter: String,
    /// Группа «Найдено», выбранная в боковой колонке: сужает таблицу и карту.
    pub group: Option<Group>,
    /// Открыт «Как попасть»: на карте только этот путь.
    pub path: Option<HashSet<Ipv4Addr>>,
    pub sort: SortKey,
    pub asc: bool,
    pub selected: Option<Ipv4Addr>,
    pub scanning: bool,
    pub scanned: usize,
    pub total: usize,
    pub cancel: Option<CancelToken>,
    pub last: Option<Summary>,
    /// Найдены прошлым сканом, этим ещё не подтверждены: бледные, пока идёт скан.
    pub stale: HashSet<Ipv4Addr>,
    /// Свои названия и типы: накладываются на каждое пришедшее устройство.
    pub notes: Notes,
}

/// Что изменилось после пачки событий.
#[derive(Default)]
pub struct Changes {
    pub inserted: bool,
    pub updated: Vec<Ipv4Addr>,
}

impl State {
    pub fn new(nets: Vec<NetworkInfo>, disabled: HashSet<String>) -> Self {
        Self {
            nets,
            disabled,
            hosts: HashMap::new(),
            docker: vec![],
            subnets: vec![],
            view: vec![],
            index: HashMap::new(),
            filter: String::new(),
            group: None,
            path: None,
            sort: SortKey::Ip,
            asc: true,
            selected: None,
            scanning: false,
            scanned: 0,
            total: 0,
            cancel: None,
            last: None,
            stale: HashSet::new(),
            notes: Notes::default(),
        }
    }

    pub fn enabled_nets(&self) -> Vec<NetworkInfo> {
        self.nets
            .iter()
            .filter(|n| !self.disabled.contains(&n.id))
            .cloned()
            .collect()
    }

    pub fn upsert(&mut self, mut host: Host, changes: &mut Changes) {
        self.notes.apply(&mut host);
        let ip = host.ip;
        self.stale.remove(&ip);
        if self.hosts.insert(ip, host).is_none() {
            changes.inserted = true;
        } else {
            changes.updated.push(ip);
        }
    }

    /// После правки заметок: заново наложить на всё найденное.
    pub fn reapply_notes(&mut self) {
        for h in self.hosts.values_mut() {
            self.notes.apply(h);
        }
        self.rebuild_view();
    }

    pub fn rebuild_view(&mut self) {
        let hosts = &self.hosts;
        let group = self.group;
        let shown = hosts
            .values()
            .filter(|h| group.is_none_or(|g| g.contains(h, hosts)));
        self.view = query::view(shown, &self.filter, self.sort, self.asc);
        // По IP сначала сеть этого компьютера, за ней другие его сети, потом диапазоны.
        // Сортировка устойчивая: внутри сети порядок по IP сохраняется.
        if self.sort == SortKey::Ip {
            let rank: HashMap<&str, u8> = self
                .nets
                .iter()
                .map(|n| {
                    let r = if n.is_routed() {
                        2
                    } else if n.is_default {
                        0
                    } else {
                        1
                    };
                    (n.id.as_str(), r)
                })
                .collect();
            let hosts = &self.hosts;
            self.view.sort_by_key(|ip| {
                hosts
                    .get(ip)
                    .and_then(|h| rank.get(h.network_id.as_str()))
                    .copied()
                    .unwrap_or(3)
            });
        }
        self.index = self
            .view
            .iter()
            .enumerate()
            .map(|(i, ip)| (*ip, i))
            .collect();
    }

    pub fn selected_host(&self) -> Option<&Host> {
        self.selected.and_then(|ip| self.hosts.get(&ip))
    }

    /// Таблица и карта показывают не всё: поиск или группа.
    pub fn narrowed(&self) -> bool {
        !self.filter.trim().is_empty() || self.group.is_some() || self.path.is_some()
    }

    /// Новый скан: найденное прошлым остаётся в таблице бледным, пока не подтвердится.
    pub fn begin_rescan(&mut self) {
        self.stale = self
            .hosts
            .values()
            .filter(|h| !h.offline)
            .map(|h| h.ip)
            .collect();
    }

    /// Скан кончился. Доведён до конца — прежние неподтверждённые и пропавшие по
    /// истории убираются (история вернёт пропавших заново). Остановлен — прежний
    /// результат остаётся как был: его просто не успели проверить.
    pub fn settle(&mut self, cancelled: bool) {
        let stale = std::mem::take(&mut self.stale);
        if !cancelled {
            self.hosts.retain(|ip, h| !stale.contains(ip) && !h.offline);
            if self
                .selected
                .is_some_and(|ip| !self.hosts.contains_key(&ip))
            {
                self.selected = None;
            }
        }
        self.rebuild_view();
    }

    pub fn found_in(&self, net_id: &str) -> usize {
        self.hosts
            .values()
            .filter(|h| h.network_id == net_id && !self.stale.contains(&h.ip))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scanner_core::DeviceKind;

    fn host(last: u8, name: Option<&str>) -> Host {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, last), "n");
        h.hostname = name.map(str::to_owned);
        h
    }

    #[test]
    fn rescan_keeps_rows_until_finished() {
        let mut s = State::new(vec![], HashSet::new());
        let mut c = Changes::default();
        s.upsert(host(1, None), &mut c);
        s.upsert(host(2, None), &mut c);
        let mut gone = host(3, None);
        gone.offline = true;
        s.upsert(gone, &mut c);
        s.selected = Some(Ipv4Addr::new(10, 0, 0, 2));

        // Остановили: всё на месте, бледность снята.
        s.begin_rescan();
        assert_eq!(s.stale.len(), 2);
        s.upsert(host(1, None), &mut c);
        assert_eq!(s.stale.len(), 1);
        s.settle(true);
        assert!(s.stale.is_empty());
        assert_eq!(s.hosts.len(), 3);
        assert!(s.selected.is_some());

        // Довели до конца: неподтверждённый и пропавший ушли, выбор снят.
        s.begin_rescan();
        s.upsert(host(1, None), &mut c);
        s.settle(false);
        assert_eq!(s.view, vec![Ipv4Addr::new(10, 0, 0, 1)]);
        assert_eq!(s.selected, None);
    }

    #[test]
    fn sorts_names_with_empty_last() {
        let mut s = State::new(vec![], HashSet::new());
        let mut c = Changes::default();
        s.upsert(host(3, None), &mut c);
        s.upsert(host(2, Some("beta")), &mut c);
        s.upsert(host(1, Some("Alpha")), &mut c);
        s.sort = SortKey::Name;
        s.rebuild_view();
        assert_eq!(
            s.view.iter().map(|ip| ip.octets()[3]).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        s.asc = false;
        s.rebuild_view();
        assert_eq!(
            s.view.iter().map(|ip| ip.octets()[3]).collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
    }

    #[test]
    fn filters_by_russian_kind_and_port() {
        let mut s = State::new(vec![], HashSet::new());
        let mut c = Changes::default();
        let mut printer = host(5, None);
        printer.kind = DeviceKind::Printer;
        printer.ports = vec![9100];
        s.upsert(printer, &mut c);
        s.upsert(host(6, Some("nas")), &mut c);
        s.filter = "Принтер".into();
        s.rebuild_view();
        assert_eq!(s.view.len(), 1);
        s.filter = "9100".into();
        s.rebuild_view();
        assert_eq!(s.view.len(), 1);
        assert!(c.inserted);
    }

    #[test]
    fn own_network_goes_first_by_ip() {
        let mut lan = NetworkInfo::range("192.168.1.0/24").unwrap();
        lan.id = "eth0".into();
        lan.if_index = 2;
        lan.is_default = true;
        let mut lab = NetworkInfo::range("10.0.0.0/24").unwrap();
        lab.id = "eth1".into();
        lab.if_index = 3;
        let mut s = State::new(vec![lab, lan], HashSet::new());
        let mut c = Changes::default();
        s.upsert(Host::new(Ipv4Addr::new(10, 0, 0, 2), "eth1"), &mut c);
        s.upsert(Host::new(Ipv4Addr::new(192, 168, 1, 9), "eth0"), &mut c);
        s.upsert(Host::new(Ipv4Addr::new(192, 168, 1, 3), "eth0"), &mut c);
        s.rebuild_view();
        let last: Vec<u8> = s.view.iter().map(|ip| ip.octets()[3]).collect();
        assert_eq!(last, vec![3, 9, 2]);
        // По убыванию своя сеть всё равно первая, внутри — наоборот.
        s.asc = false;
        s.rebuild_view();
        let last: Vec<u8> = s.view.iter().map(|ip| ip.octets()[3]).collect();
        assert_eq!(last, vec![9, 3, 2]);
    }

    #[test]
    fn group_narrows_view_together_with_filter() {
        let mut s = State::new(vec![], HashSet::new());
        let mut c = Changes::default();
        let mut sw = host(2, Some("core"));
        sw.kind = DeviceKind::Switch;
        s.upsert(sw, &mut c);
        let mut pr = host(3, Some("core-print"));
        pr.kind = DeviceKind::Printer;
        s.upsert(pr, &mut c);
        s.group = Group::parse("switches");
        s.rebuild_view();
        assert_eq!(s.view, vec![Ipv4Addr::new(10, 0, 0, 2)]);
        s.filter = "print".into();
        s.rebuild_view();
        assert!(s.view.is_empty());
        assert!(s.narrowed());
    }
}
