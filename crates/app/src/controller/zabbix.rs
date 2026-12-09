//! Zabbix через API: предпросмотр и отправка по кнопке. Адрес и отпечаток —
//! в настройках, токен — только в памяти.

use super::conn_status::Conn;
use super::*;
use scanner_core::zabbix::{self, sync};
use scanner_probes::{https, zabbix as api};

pub(super) type StateRx = tokio::sync::oneshot::Receiver<Result<api::State, String>>;
pub(super) type SendRx = tokio::sync::oneshot::Receiver<Result<Option<usize>, String>>;

/// Что знаем о Zabbix для предпросмотра; план строится по флажкам заново.
pub(super) struct Pending {
    access: api::Access,
    state: api::State,
    /// Сети под вопросом (id) — по порядку строк `Zbx.far`.
    far: Vec<String>,
    far_rows: Rc<VecModel<crate::ZbxNet>>,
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
    on!(on_changed, |c| c.zabbix_counts());
    on!(on_toggle_net, |c, i| c.zabbix_toggle_net(i));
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
            self.conn(Conn::Zbx, "error", &e);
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
            ui.global::<Zbx>().set_url(url.clone().into());
        }
        self.conn_saved(Conn::Zbx, &url, &self.zbx_token.borrow().clone());
    }

    pub(super) fn set_zbx_token(&self, text: &str) {
        *self.zbx_token.borrow_mut() = text.trim().to_string();
        self.remember_key(crate::secrets::Key::Zabbix, text.trim());
        if let Some(ui) = self.ui() {
            ui.global::<Zbx>().set_on(!text.trim().is_empty());
        }
        let url = self.settings.borrow().zbx_url.clone();
        self.conn_saved(Conn::Zbx, &url, text.trim());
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
        let map_name = zabbix::Options::default().map_name;
        self.rt.spawn(async move {
            let _ = tx.send(api::state(&access, &map_name).await);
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
        let (key, arg) = match &r {
            Ok(None) => ("zbx-sent-hosts", String::new()),
            Ok(Some(0)) => ("zbx-sent", String::new()),
            Ok(Some(n)) => ("zbx-sent-links", n.to_string()),
            Err(e) => {
                self.conn(Conn::Zbx, "error", e);
                return self.toast("error", e, true);
            }
        };
        self.conn(Conn::Zbx, "sent", "");
        self.toast(key, &arg, false);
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
                        self.conn(Conn::Zbx, "cert", "");
                    }
                    None => {
                        self.conn(Conn::Zbx, "error", &e);
                        self.toast("error", &e, true);
                    }
                }
                return;
            }
        };
        self.conn(Conn::Zbx, "ok-zbx", "");
        let Ok(access) = self.zbx_access() else {
            return;
        };
        let far = {
            let st = self.st.borrow();
            zabbix::reach::far_nets(&st.enabled_nets(), state.server)
        };
        let rows: Vec<crate::ZbxNet> = {
            let st = self.st.borrow();
            far.iter()
                .filter_map(|id| st.nets.iter().find(|n| &n.id == id))
                .map(|n| crate::ZbxNet {
                    label: if n.name == n.cidr() {
                        n.cidr().into()
                    } else {
                        format!("{} {}", n.name, n.cidr()).into()
                    },
                    on: true,
                })
                .collect()
        };
        let far_rows = Rc::new(VecModel::from(rows));
        let containers = zabbix::docker::count(&self.st.borrow().docker);
        if let Some(ui) = self.ui() {
            let z = ui.global::<Zbx>();
            z.set_version(state.version.clone().into());
            z.set_map_exists(state.map_exists);
            z.set_map_name(zabbix::Options::default().map_name.into());
            z.set_keep_map(false);
            z.set_server(
                state
                    .server
                    .map(|ip| ip.to_string())
                    .unwrap_or_default()
                    .into(),
            );
            z.set_far(ModelRc::from(far_rows.clone()));
            z.set_containers(containers as i32);
            z.set_docker(false);
            z.set_plain(access.plain());
        }
        *self.zbx_pending.borrow_mut() = Some(Pending {
            access,
            state,
            far,
            far_rows,
        });
        self.zabbix_counts();
        if let Some(ui) = self.ui() {
            ui.global::<Zbx>().set_dialog(true);
        }
    }

    /// Выгрузка по флажкам предпросмотра: вид карты — как в окне.
    fn zabbix_options(&self, p: &Pending) -> zabbix::Options {
        let mut opts = zabbix::Options {
            version: p.state.format,
            style: self.settings.borrow().map_style,
            ..zabbix::Options::default()
        };
        if let Some(ui) = self.ui() {
            let z = ui.global::<Zbx>();
            opts.map = !z.get_keep_map();
            if z.get_docker() {
                opts.docker = self.st.borrow().docker.clone();
            }
        }
        for (i, id) in p.far.iter().enumerate() {
            if p.far_rows.row_data(i).is_some_and(|r| !r.on) {
                opts.skip_nets.insert(id.clone());
            }
        }
        opts
    }

    /// План и сравнение с Zabbix по текущим флажкам.
    fn zabbix_plan(&self, p: &Pending) -> (zabbix::Plan, sync::Diff, zabbix::Options) {
        let opts = self.zabbix_options(p);
        let st = self.st.borrow();
        let hosts: Vec<Host> = st.hosts.values().cloned().collect();
        let plan = zabbix::plan(&st.nets, &hosts, &self.settings.borrow().wiring, &opts);
        let diff = sync::diff(&plan, &p.state.existing, &p.state.templates);
        (plan, diff, opts)
    }

    fn zabbix_counts(&self) {
        let pending = self.zbx_pending.borrow();
        let Some(p) = pending.as_ref() else { return };
        let (_, diff, _) = self.zabbix_plan(p);
        let (add, update, keep) = diff.count();
        if let Some(ui) = self.ui() {
            let z = ui.global::<Zbx>();
            z.set_add(add as i32);
            z.set_update(update as i32);
            z.set_keep(keep as i32);
            z.set_kept(diff.kept().join(", ").into());
            z.set_missing(diff.missing_templates.join(", ").into());
        }
    }

    fn zabbix_toggle_net(&self, i: i32) {
        {
            let pending = self.zbx_pending.borrow();
            let Some(p) = pending.as_ref() else { return };
            let i = i as usize;
            if let Some(mut r) = p.far_rows.row_data(i) {
                r.on = !r.on;
                p.far_rows.set_row_data(i, r);
            }
        }
        self.zabbix_counts();
    }

    /// Отправить то, что показали в предпросмотре: импорт и дашборд с картой.
    pub(super) fn zabbix_send(&self) {
        if let Some(ui) = self.ui() {
            ui.global::<Zbx>().set_dialog(false);
        }
        let Some(p) = self.zbx_pending.borrow_mut().take() else {
            return;
        };
        let (plan, diff, opts) = self.zabbix_plan(&p);
        let format = p.state.format;
        let yaml = zabbix::yaml(&sync::for_import(&plan, &diff), format);
        let access = p.access;
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let r = async {
                api::import(&access, format, &yaml).await?;
                if !opts.map {
                    return Ok(None);
                }
                // Окраска — не повод считать выгрузку неудачной.
                let n = api::color_links(&access, format, &opts.map_name)
                    .await
                    .unwrap_or(0);
                api::dashboard(&access, format, &opts.map_name).await?;
                Ok(Some(n))
            }
            .await;
            let _ = tx.send(r);
        });
        *self.zbx_send_rx.borrow_mut() = Some(rx);
        self.toast("zbx-sending", "", false);
    }
}
