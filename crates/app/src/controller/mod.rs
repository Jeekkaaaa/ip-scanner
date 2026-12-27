//! Связка окна и сканера: обработчики кнопок, приём событий скана пачками,
//! обновление моделей Slint.
//!
//! События скана копятся в канале и забираются таймером раз в 100 мс: окно
//! перерисовывается пачками, а не на каждое устройство.

mod actions;
pub(crate) mod cams;
mod chrome;
mod conn_status;
mod edit;
mod journal;
mod keys;
mod lte;
mod map;
mod portainer;
mod prefs;
mod pve;
mod reach;
mod scan;
mod side;
mod snmp;
mod update;
mod view;
mod zabbix;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use scanner_core::history::{self, History};
use scanner_core::journal::Journal;
use scanner_core::{CancelToken, Host, NetworkInfo, PortMode, ScanEvent, ScanOptions};
use scanner_probes::SystemProbes;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use tokio::sync::mpsc;

use crate::map_view::{self, Choice};
use crate::settings::Settings;
use crate::state::{Changes, State, Summary};
use crate::{AppWindow, HostRow, InfoLine, MapEdge, MapNode, NetRow, SideRow, Theme, Zbx, rows};
use scanner_core::query::SortKey;

const TICK: Duration = Duration::from_millis(100);
const MAP_EVERY: Duration = Duration::from_millis(600);
const TOAST_FOR: Duration = Duration::from_millis(2600);
/// Ошибку читают и что-то с ней делают: держится дольше, закрыть можно крестиком.
const TOAST_ERROR_FOR: Duration = Duration::from_millis(8000);

pub struct Ctl {
    ui: slint::Weak<AppWindow>,
    st: RefCell<State>,
    hosts: Rc<VecModel<HostRow>>,
    nets: Rc<VecModel<NetRow>>,
    side_nets: Rc<VecModel<SideRow>>,
    side_found: Rc<VecModel<SideRow>>,
    /// Ветки колонки, раскрытые или свёрнутые человеком вопреки умолчанию.
    side_flipped: RefCell<HashSet<String>>,
    map_nodes: Rc<VecModel<MapNode>>,
    map_edges: Rc<VecModel<MapEdge>>,
    rt: tokio::runtime::Handle,
    rx: RefCell<Option<mpsc::UnboundedReceiver<ScanEvent>>>,
    settings: RefCell<Settings>,
    clipboard: RefCell<Option<arboard::Clipboard>>,
    tick: Timer,
    toast_timer: Timer,
    map_dirty: Cell<bool>,
    map_at: Cell<Option<Instant>>,
    /// Фильтр сменился: после раскладки вписать карту заново.
    map_refit: Cell<bool>,
    /// Пункты «Подключён к» для открытой карточки, по порядку списка.
    link_items: RefCell<Vec<Choice>>,
    /// Подсказанные промежуточные узлы для открытой карточки, по порядку списка.
    jump_items: RefCell<Vec<Ipv4Addr>>,
    /// Свёрнутые ветки карты (id узлов); живут, пока открыто окно.
    collapsed: RefCell<HashSet<String>>,
    /// Карта «по VLAN» вместо «по коммутаторам».
    by_vlan: Cell<bool>,
    history: RefCell<History>,
    journal: RefCell<Journal>,
    /// Community SNMP: только в памяти, на диск не пишется.
    snmp_community: RefCell<String>,
    snmp_rx: RefCell<Option<SnmpRx>>,
    /// LTE по открытой карточке.
    lte: RefCell<lte::LteAsk>,
    /// Токен Proxmox: только в памяти, на диск не пишется.
    pve_token: RefCell<String>,
    pve_rx: RefCell<Option<pve::PveRx>>,
    /// Отпечаток сертификата, который ждёт решения человека.
    pve_fp: RefCell<Option<[u8; 32]>>,
    /// Ключ Portainer: только в памяти.
    pt_key: RefCell<String>,
    pt_rx: RefCell<Option<portainer::PtRx>>,
    pt_fp: RefCell<Option<[u8; 32]>>,
    /// Токен Zabbix: только в памяти.
    zbx_token: RefCell<String>,
    zbx_rx: RefCell<Option<zabbix::StateRx>>,
    zbx_send_rx: RefCell<Option<zabbix::SendRx>>,
    zbx_fp: RefCell<Option<[u8; 32]>>,
    /// Показанный предпросмотр — уйдёт по кнопке «Отправить».
    zbx_pending: RefCell<Option<zabbix::Pending>>,
    upd_rx: RefCell<Option<update::CheckRx>>,
    /// Проверку запустил человек — ошибку показать тостом.
    upd_by_hand: Cell<bool>,
    upd_install_rx: RefCell<Option<update::InstallRx>>,
    /// Новее установленной: её ставит кнопка.
    upd_release: RefCell<Option<scanner_core::update::Release>>,
    /// Вкладка «Камеры»: кадры, пароль (только в памяти).
    cams: cams::CamState,
    /// Хранилище ключей системы: ответы из своего потока.
    keys: keys::KeyStore,
}

type SnmpRx = tokio::sync::oneshot::Receiver<scanner_core::snmp::Report>;

pub fn install(
    ui: &AppWindow,
    rt: tokio::runtime::Handle,
    demo: Option<crate::demo::Demo>,
) -> Rc<Ctl> {
    let (settings, mut broken) = Settings::load();
    let (nets, demo_hosts, demo_subnets) = match demo {
        Some(d) => (d.nets, Some(d.hosts), d.subnets),
        None => (all_networks(&settings), None, Vec::new()),
    };

    let journal = match &demo_hosts {
        Some(hosts) => crate::demo::journal(hosts, unix_now()),
        None => {
            let (j, note) = crate::settings::load_journal();
            broken = broken.or(note);
            j
        }
    };
    let ctl = Rc::new(Ctl {
        ui: ui.as_weak(),
        st: RefCell::new(State::new(nets, settings.disabled_networks.clone())),
        hosts: Rc::new(VecModel::default()),
        nets: Rc::new(VecModel::default()),
        side_nets: Rc::new(VecModel::default()),
        side_found: Rc::new(VecModel::default()),
        side_flipped: RefCell::new(HashSet::new()),
        map_nodes: Rc::new(VecModel::default()),
        map_edges: Rc::new(VecModel::default()),
        rt,
        rx: RefCell::new(None),
        settings: RefCell::new(settings),
        clipboard: RefCell::new(None),
        tick: Timer::default(),
        toast_timer: Timer::default(),
        map_dirty: Cell::new(true),
        map_at: Cell::new(None),
        map_refit: Cell::new(false),
        link_items: RefCell::new(Vec::new()),
        jump_items: RefCell::new(Vec::new()),
        collapsed: RefCell::new(HashSet::new()),
        by_vlan: Cell::new(false),
        snmp_community: RefCell::new(String::new()),
        snmp_rx: RefCell::new(None),
        lte: RefCell::default(),
        pve_token: RefCell::new(String::new()),
        pve_rx: RefCell::new(None),
        pve_fp: RefCell::new(None),
        pt_key: RefCell::new(String::new()),
        pt_rx: RefCell::new(None),
        pt_fp: RefCell::new(None),
        zbx_token: RefCell::new(String::new()),
        zbx_rx: RefCell::new(None),
        zbx_send_rx: RefCell::new(None),
        zbx_fp: RefCell::new(None),
        zbx_pending: RefCell::new(None),
        upd_rx: RefCell::new(None),
        upd_by_hand: Cell::new(false),
        upd_install_rx: RefCell::new(None),
        upd_release: RefCell::new(None),
        cams: cams::CamState::new(),
        keys: keys::KeyStore::new(),
        history: RefCell::new(if demo_hosts.is_some() {
            History::default()
        } else {
            let (h, note) = crate::settings::load_history();
            broken = broken.or(note);
            h
        }),
        journal: RefCell::new(journal),
    });

    ctl.st.borrow_mut().notes = ctl.settings.borrow().notes.clone();
    ui.set_hosts(ModelRc::from(ctl.hosts.clone()));
    ui.set_networks(ModelRc::from(ctl.nets.clone()));
    ui.set_side_nets(ModelRc::from(ctl.side_nets.clone()));
    ui.set_side_found(ModelRc::from(ctl.side_found.clone()));
    ui.set_map_nodes(ModelRc::from(ctl.map_nodes.clone()));
    ui.set_map_edges(ModelRc::from(ctl.map_edges.clone()));
    {
        let s = ctl.settings.borrow();
        ui.global::<Theme>().set_mode(s.theme);
        ui.set_view(s.view);
        ui.set_map_style(s.map_style.key().into());
        let lang = crate::i18n::choose(&s.language);
        crate::i18n::apply(lang);
        ui.set_language(lang.into());
        ui.set_port_mode(port_mode_index(s.port_mode));
        ui.set_extra_ports(ports_text(&s.extra_ports).into());
        ui.set_pve_url(s.pve_url.clone().into());
        ui.set_pt_url(s.pt_url.clone().into());
        ui.global::<Zbx>().set_url(s.zbx_url.clone().into());
        ui.global::<Zbx>()
            .set_plain(s.zbx_url.starts_with("http://"));
        if let Some(u) = &s.ssh_user {
            ui.set_ssh_user(u.into());
        }
    }

    if let Some(hosts) = demo_hosts {
        let mut st = ctl.st.borrow_mut();
        let mut ch = Changes::default();
        for h in hosts {
            st.upsert(h, &mut ch);
        }
        st.subnets = demo_subnets;
        st.last = Some(Summary {
            found: st.hosts.len(),
            elapsed_ms: 0,
            cancelled: false,
            ..Default::default()
        });
    }
    ctl.st.borrow_mut().rebuild_view();
    ctl.refresh_all();
    wire(&ctl, ui);
    ctl.init_updates();
    ctl.load_keys();
    if let Some(note) = broken {
        ctl.toast("error", &note, true);
    }

    let weak = Rc::downgrade(&ctl);
    ctl.tick.start(TimerMode::Repeated, TICK, move || {
        if let Some(c) = weak.upgrade() {
            c.on_tick();
        }
    });
    ctl
}

fn wire(ctl: &Rc<Ctl>, ui: &AppWindow) {
    macro_rules! on {
        ($setter:ident, |$c:ident $(, $arg:ident)*| $body:expr) => {{
            let w = Rc::downgrade(ctl);
            ui.$setter(move |$($arg),*| {
                if let Some($c) = w.upgrade() {
                    $body
                }
            });
        }};
    }
    on!(on_start_scan, |c| c.start_scan());
    on!(on_stop_scan, |c| c.stop_scan());
    on!(on_toggle_network, |c, i| c.toggle_network(i as usize));
    on!(on_select_host, |c, ip| c.select(&ip));
    on!(on_open_host, |c, ip| c.open(&ip));
    on!(on_filter_changed, |c, text| c.set_filter(&text));
    on!(on_sort_by, |c, key| c.sort_by(&key));
    on!(on_action, |c, kind| c.action(&kind));
    on!(on_ssh_user_edited, |c, user| {
        c.remember_user(&user);
        c.refresh_reach();
    });
    on!(on_set_theme, |c, mode| c.set_theme(mode));
    on!(on_set_view, |c, view| c.set_view(view));
    on!(on_set_language, |c, lang| c.set_language(&lang));
    on!(on_set_port_mode, |c, mode| c.set_port_mode(mode));
    on!(on_set_extra_ports, |c, text| c.set_extra_ports(&text));
    on!(on_set_snmp, |c, text| c.set_snmp(&text));
    on!(on_set_link, |c, i| c.set_link(i as usize));
    on!(on_remove_node, |c, id| c.remove_node(&id));
    on!(on_set_alias, |c, text| c.set_alias(&text));
    let w = Rc::downgrade(ctl);
    ui.on_add_range(move |text| w.upgrade().is_some_and(|c| c.add_range_typed(&text)));
    on!(on_range_edited, |c| c.range_edited());
    on!(on_toast_folder, |c, p| c.show_folder(&p));
    on!(on_toast_copy, |c, p| c.copy(&p));
    on!(on_fold_node, |c, id| c.fold_node(&id));
    on!(on_toggle_vlan_view, |c| c.toggle_vlan_view());
    on!(on_set_map_style, |c, s| c.set_map_style(&s));
    on!(on_forget_history, |c| c.forget_history());
    on!(on_export_map, |c| c.export_map());
    on!(on_export_csv, |c| c.export_csv());
    on!(on_export_zabbix, |c, v| c.export_zabbix(&v));
    on!(on_set_pve_url, |c, t| c.set_pve_url(&t));
    on!(on_set_pve_token, |c, t| c.set_pve_token(&t));
    on!(on_trust_pve, |c| c.trust_pve());
    on!(on_set_pt_url, |c, t| c.set_pt_url(&t));
    on!(on_set_pt_key, |c, t| c.set_pt_key(&t));
    on!(on_trust_pt, |c| c.trust_pt());
    on!(on_remove_range, |c, id| c.remove_range(&id));
    on!(on_scan_subnet, |c, cidr| c.scan_subnet(&cidr));
    on!(on_set_kind, |c, i| c.set_kind(i as usize));
    on!(on_side_toggle, |c, id| c.side_toggle(&id));
    on!(on_set_group, |c, key| c.set_group(&key));
    chrome::wire(ui, ctl);
    journal::wire(ui, ctl);
    zabbix::wire(ui, ctl);
    reach::wire(ui, ctl);
    cams::wire(ui, ctl);
    keys::wire(ui, ctl);
    update::wire(ui, ctl);
}

impl Ctl {
    fn ui(&self) -> Option<AppWindow> {
        self.ui.upgrade()
    }

    fn toast(&self, key: &str, arg: &str, error: bool) {
        let Some(ui) = self.ui() else { return };
        let arg = if key == "error" {
            crate::i18n::error(arg)
        } else {
            arg.to_string()
        };
        let arg = arg.as_str();
        ui.set_toast_file("".into());
        ui.set_toast_key(key.into());
        ui.set_toast_arg(arg.into());
        ui.set_toast_error(error);
        let weak = self.ui.clone();
        self.toast_timer.start(
            TimerMode::SingleShot,
            if error { TOAST_ERROR_FOR } else { TOAST_FOR },
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast_key("".into());
                }
            },
        );
    }
}

fn port_mode_index(m: PortMode) -> i32 {
    match m {
        PortMode::Quiet => 0,
        PortMode::Fast => 1,
        PortMode::Off => 2,
        PortMode::Stealth => 3,
    }
}

/// Сети на интерфейсах и диапазоны, добавленные вручную.
fn all_networks(settings: &Settings) -> Vec<NetworkInfo> {
    let mut nets = scanner_probes::list_networks();
    nets.extend(
        settings
            .ranges
            .iter()
            .filter_map(|r| NetworkInfo::range(r).ok()),
    );
    nets
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn ports_text(list: &[u16]) -> String {
    list.iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
