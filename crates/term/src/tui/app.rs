//! Состояние полноэкранного режима без привязки к отрисовке.

use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use scanner_core::query::{self, SortKey};
use scanner_core::{Host, NetworkInfo, PortMode, ScanEvent};

use super::tree::{self, Row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Table,
    Map,
    /// Схема рамками: только смотреть, курсора нет.
    Scheme,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    None,
    Filter,
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Ok,
    Error,
}

#[derive(Clone, Debug, Default)]
pub struct ScanStatus {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub elapsed_ms: u64,
    pub cancelled: bool,
}

pub struct App {
    pub nets: Vec<NetworkInfo>,
    pub hosts: HashMap<Ipv4Addr, Host>,
    /// Видимые устройства в порядке таблицы.
    pub view: Vec<Ipv4Addr>,
    pub rows: Vec<Row>,
    pub tab: Tab,
    pub input: Input,
    pub filter: String,
    pub draft: String,
    pub sort: SortKey,
    pub asc: bool,
    pub table_sel: Option<Ipv4Addr>,
    pub tree_sel: Option<String>,
    pub collapsed: HashSet<String>,
    pub card: bool,
    pub help: bool,
    pub scan: ScanStatus,
    pub msg: Option<(String, Tone, Instant)>,
    pub user: String,
    pub demo: bool,
    /// Как проверять порты при следующем скане (клавиша `p`).
    pub ports: PortMode,
    pub extra_ports: Vec<u16>,
    /// Прокрутка схемы, строк сверху.
    pub scheme_scroll: usize,
    pub snmp: Option<String>,
    /// API Proxmox: адрес и отпечаток; токен — из IPSCAN_PVE_TOKEN.
    pub proxmox: Option<(String, Option<[u8; 32]>)>,
    pub portainer: Option<(String, Option<[u8; 32]>)>,
}

const MSG_TTL: Duration = Duration::from_secs(5);

/// Порядок ключей сортировки по клавише `o`.
const SORTS: [SortKey; 7] = [
    SortKey::Ip,
    SortKey::Name,
    SortKey::Vendor,
    SortKey::Kind,
    SortKey::Ports,
    SortKey::Rtt,
    SortKey::Mac,
];

impl App {
    pub fn new(nets: Vec<NetworkInfo>, args: &crate::args::Args) -> Self {
        Self {
            nets,
            hosts: HashMap::new(),
            view: vec![],
            rows: vec![],
            tab: Tab::Table,
            input: Input::None,
            filter: args.filter.clone(),
            draft: String::new(),
            sort: args.sort,
            asc: args.asc,
            table_sel: None,
            tree_sel: None,
            collapsed: HashSet::new(),
            card: false,
            help: false,
            scan: ScanStatus::default(),
            msg: None,
            user: args.user.clone(),
            demo: args.demo.is_some(),
            ports: args.ports,
            extra_ports: args.extra_ports.clone(),
            scheme_scroll: 0,
            snmp: args.snmp.clone(),
            proxmox: args.proxmox.clone().map(|u| (u, args.proxmox_pin)),
            portainer: args.portainer.clone().map(|u| (u, args.portainer_pin)),
        }
    }

    /// Файл импорта Zabbix 7.0 по найденному — в текущую папку.
    pub fn export_zabbix(&mut self) {
        use scanner_core::zabbix;
        let hosts: Vec<Host> = self.hosts.values().cloned().collect();
        if hosts.is_empty() {
            return self.say("Пока нечего выгружать: запустите скан, R", Tone::Error);
        }
        let opts = zabbix::Options::default();
        let plan = zabbix::plan(&self.nets, &hosts, &Default::default(), &opts);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = format!("zabbix-{}-{stamp}.yaml", opts.version.key());
        match std::fs::write(&path, zabbix::yaml(&plan, opts.version)) {
            Ok(()) => self.say(
                format!(
                    "Zabbix {}: {path} — узлов {}. Импорт: Data collection → Hosts → Import",
                    opts.version.key(),
                    plan.hosts.len()
                ),
                Tone::Ok,
            ),
            Err(e) => self.say(format!("{path}: {e}"), Tone::Error),
        }
    }

    pub fn apply(&mut self, ev: ScanEvent) {
        match ev {
            ScanEvent::Started { total } => {
                self.scan = ScanStatus {
                    running: true,
                    total,
                    ..Default::default()
                };
            }
            ScanEvent::Progress { done, total } => {
                self.scan.done = done;
                self.scan.total = total;
            }
            ScanEvent::Host(h) => {
                self.hosts.insert(h.ip, *h);
            }
            ScanEvent::Finished {
                elapsed_ms,
                cancelled,
                ..
            } => {
                self.scan.running = false;
                self.scan.elapsed_ms = elapsed_ms;
                self.scan.cancelled = cancelled;
            }
        }
    }

    /// Пересобрать таблицу и дерево после новых данных, поиска или сворачивания.
    pub fn refresh(&mut self) {
        self.view = query::view(self.hosts.values(), &self.filter, self.sort, self.asc);
        let visible: HashSet<Ipv4Addr> = self.view.iter().copied().collect();
        self.rows = tree::rows(&self.nets, &self.hosts, &visible, &self.collapsed);
        if self.table_sel.is_none_or(|ip| !visible.contains(&ip)) {
            self.table_sel = self.view.first().copied();
        }
        if self
            .tree_sel
            .as_ref()
            .is_none_or(|k| !self.rows.iter().any(|r| &r.node.key() == k))
        {
            self.tree_sel = self.rows.first().map(|r| r.node.key());
        }
    }

    pub fn table_index(&self) -> Option<usize> {
        self.table_sel
            .and_then(|ip| self.view.iter().position(|v| *v == ip))
    }

    pub fn tree_index(&self) -> Option<usize> {
        let key = self.tree_sel.as_ref()?;
        self.rows.iter().position(|r| &r.node.key() == key)
    }

    /// Устройство под курсором на текущей вкладке.
    pub fn current(&self) -> Option<&Host> {
        let ip = match self.tab {
            Tab::Table => self.table_sel,
            Tab::Map => self.tree_index().and_then(|i| self.rows[i].node.ip()),
            Tab::Scheme => None,
        }?;
        self.hosts.get(&ip)
    }

    pub fn network_of(&self, h: &Host) -> Option<&NetworkInfo> {
        self.nets.iter().find(|n| n.id == h.network_id)
    }

    /// Сдвиг курсора на `delta` строк (большие числа — «до края»).
    pub fn move_by(&mut self, delta: isize) {
        match self.tab {
            Tab::Table => {
                let i = step(self.table_index(), delta, self.view.len());
                self.table_sel = i.map(|i| self.view[i]);
            }
            Tab::Map => {
                let i = step(self.tree_index(), delta, self.rows.len());
                self.tree_sel = i.map(|i| self.rows[i].node.key());
            }
            // Верхнюю границу прокрутки знает отрисовка: там видна длина схемы.
            Tab::Scheme => {
                self.scheme_scroll = self.scheme_scroll.saturating_add_signed(delta);
            }
        }
    }

    /// `open = None` — переключить; `Some` — открыть или закрыть.
    /// Закрывать лист — значит перейти к его ветке.
    pub fn fold(&mut self, open: Option<bool>) {
        let Some(i) = self.tree_index() else { return };
        let row = &self.rows[i];
        let key = row.node.key();
        match (row.open, open) {
            (Some(now), want) => {
                let target = want.unwrap_or(!now);
                if !target && !now {
                    self.select_parent(i);
                    return;
                }
                if target {
                    self.collapsed.remove(&key);
                } else {
                    self.collapsed.insert(key);
                }
                self.refresh();
            }
            (None, Some(false)) => self.select_parent(i),
            _ => {}
        }
    }

    fn select_parent(&mut self, i: usize) {
        let depth = self.rows[i].prefix.chars().count();
        if let Some(p) = self.rows[..i]
            .iter()
            .rposition(|r| r.prefix.chars().count() < depth)
        {
            self.tree_sel = Some(self.rows[p].node.key());
        }
    }

    pub fn next_sort(&mut self) {
        let i = SORTS.iter().position(|k| *k == self.sort).unwrap_or(0);
        self.sort = SORTS[(i + 1) % SORTS.len()];
        self.refresh();
    }

    /// Тихо → быстро → без портов → без следов. Действует со следующего скана.
    pub fn next_ports(&mut self) {
        self.ports = match self.ports {
            PortMode::Quiet => PortMode::Fast,
            PortMode::Fast => PortMode::Off,
            PortMode::Off => PortMode::Stealth,
            PortMode::Stealth => PortMode::Quiet,
        };
        let text = format!(
            "Порты: {}. Применится при скане, R",
            ports_label(self.ports)
        );
        self.say(text, Tone::Ok);
    }

    pub fn say(&mut self, text: impl Into<String>, tone: Tone) {
        self.msg = Some((text.into(), tone, Instant::now()));
    }

    pub fn message(&self) -> Option<(&str, Tone)> {
        self.msg
            .as_ref()
            .filter(|(_, _, at)| at.elapsed() < MSG_TTL)
            .map(|(t, tone, _)| (t.as_str(), *tone))
    }
}

fn step(cur: Option<usize>, delta: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let cur = cur.unwrap_or(0) as isize;
    Some((cur + delta).clamp(0, len as isize - 1) as usize)
}

pub fn ports_label(m: PortMode) -> &'static str {
    match m {
        PortMode::Quiet => "тихо",
        PortMode::Fast => "быстро",
        PortMode::Off => "без портов",
        PortMode::Stealth => "без следов",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::{Args, Mode};
    use scanner_core::demo;

    fn app() -> App {
        let d = demo::generate(40);
        let args = Args {
            mode: Mode::Tui,
            demo: Some(40),
            filter: String::new(),
            sort: SortKey::Ip,
            asc: true,
            nets: vec![],
            user: "root".into(),
            color: false,
            ports: scanner_core::PortMode::Quiet,
            extra_ports: vec![],
            snmp: None,
            proxmox: None,
            proxmox_pin: None,
            portainer: None,
            portainer_pin: None,
            zabbix_api: None,
            yes: false,
        };
        let mut a = App::new(d.nets, &args);
        for h in d.hosts {
            a.apply(ScanEvent::Host(Box::new(h)));
        }
        a.refresh();
        a
    }

    #[test]
    fn selection_survives_filter() {
        let mut a = app();
        a.move_by(3);
        let ip = a.table_sel.unwrap();
        a.filter = ip.to_string();
        a.refresh();
        assert_eq!(a.table_sel, Some(ip));
        a.filter = "нет такого".into();
        a.refresh();
        assert_eq!(a.table_sel, None);
        assert!(a.current().is_none());
    }

    #[test]
    fn fold_and_back_select_parent() {
        let mut a = app();
        a.tab = Tab::Map;
        let before = a.rows.len();
        let g = a
            .rows
            .iter()
            .position(|r| matches!(r.node, tree::Node::Group { .. }))
            .unwrap();
        a.tree_sel = Some(a.rows[g].node.key());
        a.fold(Some(false));
        assert!(a.rows.len() < before);
        // На закрытой ветке «влево» уходит к родителю: подсети или коммутатору.
        a.fold(Some(false));
        let sel = a.tree_index().unwrap();
        assert!(matches!(
            a.rows[sel].node,
            tree::Node::Network(_) | tree::Node::Device(_)
        ));
    }
}
