//! Ключи в хранилище системы и подсказка «найден Portainer».
//!
//! Токены, ключи, community и пароль камер окно держит в памяти, а копию —
//! в хранилище системы (если человек это не выключил). При запуске они
//! читаются оттуда; в `ip-scanner.json` не попадают никогда.

use std::sync::mpsc as std_mpsc;

use super::*;
use crate::Keys;
use crate::secrets::{self, Done, Key};

pub(super) struct KeyStore {
    tx: std_mpsc::Sender<Done>,
    rx: RefCell<std_mpsc::Receiver<Done>>,
    /// Идёт подстановка сохранённого: сохранять обратно незачем.
    restoring: Cell<bool>,
}

impl KeyStore {
    pub(super) fn new() -> Self {
        let (tx, rx) = std_mpsc::channel();
        Self {
            tx,
            rx: RefCell::new(rx),
            restoring: Cell::new(false),
        }
    }
}

pub(super) fn wire(ui: &AppWindow, ctl: &Rc<Ctl>) {
    let g = ui.global::<Keys>();
    let store = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    g.set_store(store.into());
    g.set_remember(!ctl.settings.borrow().secrets_off);
    let w = Rc::downgrade(ctl);
    g.on_set_remember(move |on| {
        if let Some(c) = w.upgrade() {
            c.set_remember(on);
        }
    });
    let w = Rc::downgrade(ctl);
    g.on_forget(move || {
        if let Some(c) = w.upgrade() {
            secrets::forget_all(c.keys.tx.clone());
            c.toast("keys-forgotten", "", false);
        }
    });
    let w = Rc::downgrade(ctl);
    g.on_use_pt_found(move || {
        if let Some(c) = w.upgrade()
            && let Some(ui) = c.ui()
        {
            let url = ui.global::<Keys>().get_pt_found().to_string();
            ui.set_pt_url(url.as_str().into());
            c.set_pt_url(&url);
        }
    });
}

impl Ctl {
    /// При запуске: прочитать сохранённое (в демо — нет).
    pub(super) fn load_keys(&self) {
        if !self.settings.borrow().secrets_off && !self.is_demo() {
            secrets::load(self.keys.tx.clone());
        }
    }

    /// Человек ввёл ключ: копию — в хранилище.
    pub(super) fn remember_key(&self, k: Key, value: &str) {
        if self.keys.restoring.get() || self.settings.borrow().secrets_off || self.is_demo() {
            return;
        }
        secrets::save(k, value.to_string(), self.keys.tx.clone());
    }

    /// Из `on_tick`: ответы хранилища.
    pub(super) fn take_keys(&self) {
        let done: Vec<Done> = {
            let rx = self.keys.rx.borrow();
            rx.try_iter().collect()
        };
        for d in done {
            match d {
                Done::Loaded(list) => {
                    self.keys.restoring.set(true);
                    for (k, v) in list {
                        match k {
                            Key::Proxmox => self.set_pve_token(&v),
                            Key::Portainer => self.set_pt_key(&v),
                            Key::Zabbix => self.set_zbx_token(&v),
                            Key::Snmp => self.set_snmp(&v),
                            Key::Camera => self.restore_cam_pass(&v),
                        }
                    }
                    self.keys.restoring.set(false);
                }
                Done::Unavailable => {
                    if let Some(ui) = self.ui() {
                        ui.global::<Keys>().set_broken(true);
                    }
                }
                Done::Failed(e) => {
                    let Some(ui) = self.ui() else { continue };
                    let g = ui.global::<Keys>();
                    if !g.get_broken() {
                        g.set_broken(true);
                        self.toast("error", &format!("хранилище ключей не ответило: {e}"), true);
                    }
                }
            }
        }
    }

    fn set_remember(&self, on: bool) {
        {
            let mut s = self.settings.borrow_mut();
            s.secrets_off = !on;
            s.save();
        }
        if let Some(ui) = self.ui() {
            ui.global::<Keys>().set_remember(on);
        }
        if !on {
            return secrets::forget_all(self.keys.tx.clone());
        }
        // Включили: сохранить то, что уже введено.
        let now = [
            (Key::Proxmox, self.pve_token.borrow().clone()),
            (Key::Portainer, self.pt_key.borrow().clone()),
            (Key::Zabbix, self.zbx_token.borrow().clone()),
            (Key::Snmp, self.snmp_community.borrow().clone()),
            (Key::Camera, self.cam_pass()),
        ];
        for (k, v) in now {
            if !v.is_empty() {
                self.remember_key(k, &v);
            }
        }
    }

    /// Подсказка под адресом Portainer: открыт 9443, а адрес ещё не задан.
    pub(super) fn portainer_hint(&self) {
        let Some(ui) = self.ui() else { return };
        let found = if self.settings.borrow().pt_url.is_empty() {
            let st = self.st.borrow();
            let mut ips: Vec<Ipv4Addr> = st
                .hosts
                .values()
                .filter(|h| h.has_port(scanner_core::ports::PORTAINER) && !h.offline)
                .map(|h| h.ip)
                .collect();
            ips.sort();
            ips.first()
                .map(|ip| format!("https://{ip}:{}", scanner_core::ports::PORTAINER))
        } else {
            None
        };
        ui.global::<Keys>()
            .set_pt_found(found.unwrap_or_default().into());
    }
}
