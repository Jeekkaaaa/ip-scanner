//! Portainer: сети и контейнеры Docker после ручного скана. Адрес и отпечаток
//! сертификата — в настройках, ключ API — только в памяти.

use super::conn_status::Conn;
use super::*;
use scanner_probes::https;

pub(super) type PtRx =
    tokio::sync::oneshot::Receiver<Result<Vec<scanner_core::docker::Env>, String>>;

impl Ctl {
    pub(super) fn set_pt_url(&self, text: &str) {
        let url = text.trim().to_string();
        if !url.is_empty()
            && let Err(e) = https::Endpoint::parse(&url, None)
        {
            self.conn(Conn::Pt, "error", &e);
            return self.toast("error", &e, true);
        }
        {
            let mut s = self.settings.borrow_mut();
            if s.pt_url != url {
                s.pt_pin.clear();
            }
            s.pt_url = url.clone();
            s.save();
        }
        self.conn_saved(Conn::Pt, &url, &self.pt_key.borrow().clone());
        self.start_portainer();
    }

    pub(super) fn set_pt_key(&self, text: &str) {
        *self.pt_key.borrow_mut() = text.trim().to_string();
        self.remember_key(crate::secrets::Key::Portainer, text.trim());
        if let Some(ui) = self.ui() {
            ui.set_pt_on(!text.trim().is_empty());
        }
        let url = self.settings.borrow().pt_url.clone();
        self.conn_saved(Conn::Pt, &url, text.trim());
        if text.trim().is_empty() {
            self.st.borrow_mut().docker.clear();
            self.wiring_changed();
        }
        self.start_portainer();
    }

    pub(super) fn trust_pt(&self) {
        if let Some(fp) = self.pt_fp.borrow_mut().take() {
            let mut s = self.settings.borrow_mut();
            s.pt_pin = https::fingerprint_text(&fp);
            s.save();
        }
        if let Some(ui) = self.ui() {
            ui.set_pt_fp("".into());
        }
        self.start_portainer();
    }

    pub(super) fn start_portainer(&self) {
        let key = self.pt_key.borrow().clone();
        let (url, pin) = {
            let s = self.settings.borrow();
            (s.pt_url.clone(), s.pt_pin.clone())
        };
        let st = self.st.borrow();
        if key.is_empty() || url.is_empty() || st.scanning || st.hosts.is_empty() || self.is_demo()
        {
            return;
        }
        drop(st);
        let pin = (!pin.is_empty())
            .then(|| https::parse_fingerprint(&pin).ok())
            .flatten();
        let access = match scanner_probes::portainer::Access::new(&url, &key, pin) {
            Ok(a) => a,
            Err(e) => {
                self.conn(Conn::Pt, "error", &e);
                return self.toast("error", &e, true);
            }
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let _ = tx.send(scanner_probes::portainer::fetch(&access).await);
        });
        *self.pt_rx.borrow_mut() = Some(rx);
        self.conn(Conn::Pt, "asking", "");
        self.toast("pt-asking", "", false);
    }

    pub(super) fn take_portainer(&self) {
        let r = {
            let mut slot = self.pt_rx.borrow_mut();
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
            Ok(envs) => {
                let ctrs: usize = envs.iter().map(|e| e.containers.len()).sum();
                self.st.borrow_mut().docker = envs;
                self.refresh_side();
                self.conn(Conn::Pt, "ok-pt", &ctrs.to_string());
                self.toast("pt-done", &ctrs.to_string(), false);
                self.wiring_changed();
            }
            Err(e) => match pve::cert_fp(&e) {
                Some(fp) => {
                    if let Some(ui) = self.ui() {
                        ui.set_pt_fp(https::fingerprint_text(&fp).into());
                    }
                    *self.pt_fp.borrow_mut() = Some(fp);
                    self.conn(Conn::Pt, "cert", "");
                }
                None => {
                    self.conn(Conn::Pt, "error", &e);
                    self.toast("error", &e, true);
                }
            },
        }
    }
}
