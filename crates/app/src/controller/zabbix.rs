//! Zabbix через API: предпросмотр и отправка по кнопке. Адрес и отпечаток —
//! в настройках, токен — только в памяти.

use super::*;
use scanner_core::zabbix::{self, sync};
use scanner_probes::{https, zabbix as api};

pub(super) type StateRx = tokio::sync::oneshot::Receiver<Result<api::State, String>>;
pub(super) type SendRx = tokio::sync::oneshot::Receiver<Result<(), String>>;

/// Что покажем в предпросмотре и отправим по кнопке.
pub(super) struct Pending {
    access: api::Access,
    format: zabbix::Version,
    yaml: String,
    map_name: String,
}

/// Обработчики глобального `Zbx` (карточка в настройках и предпросмотр).
pub(super) fn wire(ui: &AppWindow, ctl: &Rc<Ctl>) {
    let z = ui.global::<Zbx>();
    macro_rules! on {
        ($setter:ident, |$c:ident $(, $arg:ident)*| $body:expr) => {{
            let w = Rc::downgrade(ctl);
            z.$setter(move |$($arg),*| {
                if let Some($c) = w.upgrade() {
                    $body
                }
            });
        }};
    }
    on!(on_set_url, |c, t| c.set_zbx_url(&t));
    on!(on_set_token, |c, t| c.set_zbx_token(&t));
    on!(on_trust, |c| c.trust_zbx());
    on!(on_preview, |c| c.zabbix_preview());
    on!(on_send, |c| c.zabbix_send());
}

impl Ctl {
    fn zbx_access(&self) -> Result<api::Access, String> {
        let token = self.zbx_token.borrow().clone();
        let s = self.settings.borrow();
        if s.zbx_url.is_empty() || token.is_empty() {
            return Err("задайте адрес и токен Zabbix в настройках → Подключения".into());
        }
        let pin = (!s.zbx_pin.is_empty())
            .then(|| https::parse_fingerprint(&s.zbx_pin).ok())
            .flatten();
        api::Access::new(&s.zbx_url, &token, pin)
    }

    pub(super) fn set_zbx_url(&self, text: &str) {
        // Ссылку из браузера сводим к корню веб-интерфейса и показываем её такой.
        let url = if text.trim().is_empty() {
            String::new()
        } else {
            api::web_root(text)
        };
        if !url.is_empty()
            && let Err(e) = https::Endpoint::parse_api(&url, None)
        {
            return self.toast("error", &e, true);
        }
        {
            let mut s = self.settings.borrow_mut();
            if s.zbx_url != url {
                s.zbx_pin.clear();
            }
            s.zbx_url = url.clone();
            s.save();
        }
        if let Some(ui) = self.ui() {
            ui.global::<Zbx>().set_plain(url.starts_with("http://"));
            ui.global::<Zbx>().set_url(url.into());
        }
    }

    pub(super) fn set_zbx_token(&self, text: &str) {
        *self.zbx_token.borrow_mut() = text.trim().to_string();
        self.remember_key(crate::secrets::Key::Zabbix, text.trim());
        if let Some(ui) = self.ui() {
            ui.global::<Zbx>().set_on(!text.trim().is_empty());
        }
    }

    pub(super) fn trust_zbx(&self) {
        if let Some(fp) = self.zbx_fp.borrow_mut().take() {
            let mut s = self.settings.borrow_mut();
            s.zbx_pin = https::fingerprint_text(&fp);
            s.save();
        }
        if let Some(ui) = self.ui() {
            ui.global::<Zbx>().set_fp("".into());
        }
        self.zabbix_preview();
    }

    /// Спросить Zabbix, что в нём есть, и показать «добавлю, обновлю, не трону».
    pub(super) fn zabbix_preview(&self) {
        if self.st.borrow().hosts.is_empty() {
            return self.toast("error", "пока нечего отправлять: запустите скан", true);
        }
        let access = match self.zbx_access() {
            Ok(a) => a,
            Err(e) => {
                if let Some(ui) = self.ui() {
                    ui.set_settings_section(2);
                    ui.set_settings_open(true);
                }
                return self.toast("error", &e, true);
            }
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let _ = tx.send(api::state(&access).await);
        });
        *self.zbx_rx.borrow_mut() = Some(rx);
        self.toast("zbx-asking", "", false);
    }

    pub(super) fn take_zabbix(&self) {
        self.take_zabbix_state();
        let r = {
            let mut slot = self.zbx_send_rx.borrow_mut();
            let Some(rx) = slot.as_mut() else { return };
            match rx.try_recv() {
                Ok(r) => {
                    *slot = None;
                    r
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => return,
                Err(_) => {
                    *slot = None;
                    return;
                }
            }
        };
        match r {
            Ok(()) => self.toast("zbx-sent", "", false),
            Err(e) => self.toast("error", &e, true),
        }
    }

    fn take_zabbix_state(&self) {
        let r = {
            let mut slot = self.zbx_rx.borrow_mut();
            let Some(rx) = slot.as_mut() else { return };
            match rx.try_recv() {
                Ok(r) => {
                    *slot = None;
                    r
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => return,
                Err(_) => {
                    *slot = None;
                    return;
                }
            }
        };
        let state = match r {
            Ok(s) => s,
            Err(e) => {
                match super::pve::cert_fp(&e) {
                    Some(fp) => {
                        if let Some(ui) = self.ui() {
                            ui.global::<Zbx>()
                                .set_fp(https::fingerprint_text(&fp).into());
                            ui.set_settings_section(2);
                            ui.set_settings_open(true);
                        }
                        *self.zbx_fp.borrow_mut() = Some(fp);
                    }
                    None => self.toast("error", &e, true),
                }
                return;
            }
        };
        let Ok(access) = self.zbx_access() else {
            return;
        };
        let opts = zabbix::Options {
            version: state.format,
            ..zabbix::Options::default()
        };
        let (plan, diff) = {
            let st = self.st.borrow();
            let hosts: Vec<Host> = st.hosts.values().cloned().collect();
            let plan = zabbix::plan(&st.nets, &hosts, &self.settings.borrow().wiring, &opts);
            let diff = sync::diff(&plan, &state.existing, &state.templates);
            (plan, diff)
        };
        let (add, update, keep) = diff.count();
        if let Some(ui) = self.ui() {
            ui.global::<Zbx>().set_version(state.version.clone().into());
            ui.global::<Zbx>().set_add(add as i32);
            ui.global::<Zbx>().set_update(update as i32);
            ui.global::<Zbx>().set_keep(keep as i32);
            ui.global::<Zbx>().set_kept(diff.kept().join(", ").into());
            ui.global::<Zbx>()
                .set_missing(diff.missing_templates.join(", ").into());
            ui.global::<Zbx>().set_plain(access.plain());
            ui.global::<Zbx>().set_dialog(true);
        }
        let to_send = sync::for_import(&plan, &diff);
        *self.zbx_pending.borrow_mut() = Some(Pending {
            yaml: zabbix::yaml(&to_send, state.format),
            format: state.format,
            map_name: opts.map_name,
            access,
        });
    }

    /// Отправить то, что показали в предпросмотре: импорт и дашборд с картой.
    pub(super) fn zabbix_send(&self) {
        if let Some(ui) = self.ui() {
            ui.global::<Zbx>().set_dialog(false);
        }
        let Some(p) = self.zbx_pending.borrow_mut().take() else {
            return;
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let r = match api::import(&p.access, p.format, &p.yaml).await {
                Ok(()) => api::dashboard(&p.access, p.format, &p.map_name).await,
                Err(e) => Err(e),
            };
            let _ = tx.send(r);
        });
        *self.zbx_send_rx.borrow_mut() = Some(rx);
        self.toast("zbx-sending", "", false);
    }
}
