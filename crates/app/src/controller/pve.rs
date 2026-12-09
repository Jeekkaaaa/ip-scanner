//! Proxmox: имена ВМ и контейнеров после ручного скана. Адрес и отпечаток
//! сертификата — в настройках, токен — только в памяти, как community SNMP.

use super::conn_status::Conn;
use super::*;
use scanner_probes::https;

type PveResult = Result<(scanner_core::pve::Cluster, Option<Ipv4Addr>), String>;
pub(super) type PveRx = tokio::sync::oneshot::Receiver<PveResult>;

/// Отпечаток из ошибки «сертификат не подтверждён цепочкой… SHA-256 XX:…».
pub(super) fn cert_fp(e: &str) -> Option<[u8; 32]> {
    if !e.contains("не подтверждён") {
        return None;
    }
    let (_, rest) = e.split_once("SHA-256 ")?;
    https::parse_fingerprint(rest.split(' ').next()?).ok()
}

impl Ctl {
    pub(super) fn set_pve_url(&self, text: &str) {
        let url = text.trim().to_string();
        if !url.is_empty()
            && let Err(e) = https::Endpoint::parse(&url, None)
        {
            self.conn(Conn::Pve, "error", &e);
            return self.toast("error", &e, true);
        }
        {
            let mut s = self.settings.borrow_mut();
            if s.pve_url != url {
                // Другой узел — прежний отпечаток к нему не относится.
                s.pve_pin.clear();
            }
            s.pve_url = url.clone();
            s.save();
        }
        self.conn_saved(Conn::Pve, &url, &self.pve_token.borrow().clone());
        self.start_pve();
    }

    pub(super) fn set_pve_token(&self, text: &str) {
        *self.pve_token.borrow_mut() = text.trim().to_string();
        self.remember_key(crate::secrets::Key::Proxmox, text.trim());
        if let Some(ui) = self.ui() {
            ui.set_pve_on(!text.trim().is_empty());
        }
        let url = self.settings.borrow().pve_url.clone();
        self.conn_saved(Conn::Pve, &url, text.trim());
        self.start_pve();
    }

    /// Человек сверил отпечаток и доверяет сертификату узла.
    pub(super) fn trust_pve(&self) {
        let fp = self.pve_fp.borrow_mut().take();
        if let Some(fp) = fp {
            let mut s = self.settings.borrow_mut();
            s.pve_pin = https::fingerprint_text(&fp);
            s.save();
        }
        if let Some(ui) = self.ui() {
            ui.set_pve_fp("".into());
        }
        self.start_pve();
    }

    pub(super) fn start_pve(&self) {
        let token = self.pve_token.borrow().clone();
        let (url, pin) = {
            let s = self.settings.borrow();
            (s.pve_url.clone(), s.pve_pin.clone())
        };
        let st = self.st.borrow();
        if token.is_empty()
            || url.is_empty()
            || st.scanning
            || st.hosts.is_empty()
            || self.is_demo()
        {
            return;
        }
        drop(st);
        let pin = (!pin.is_empty())
            .then(|| https::parse_fingerprint(&pin).ok())
            .flatten();
        let access = match scanner_probes::pve::Access::new(&url, &token, pin) {
            Ok(a) => a,
            Err(e) => {
                self.conn(Conn::Pve, "error", &e);
                return self.toast("error", &e, true);
            }
        };
        let api_ip = access.endpoint.host.parse().ok();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let r = scanner_probes::pve::fetch(&access)
                .await
                .map(|c| (c, api_ip));
            let _ = tx.send(r);
        });
        *self.pve_rx.borrow_mut() = Some(rx);
        self.conn(Conn::Pve, "asking", "");
        self.toast("pve-asking", "", false);
    }

    pub(super) fn take_pve(&self) {
        let r = {
            let mut slot = self.pve_rx.borrow_mut();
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
            Ok((cluster, api_ip)) => {
                let n = {
                    let mut st = self.st.borrow_mut();
                    scanner_core::pve::apply(st.hosts.values_mut(), &cluster, api_ip)
                };
                self.conn(Conn::Pve, "ok-pve", &n.to_string());
                self.toast("pve-done", &n.to_string(), false);
                self.refresh_all();
            }
            Err(e) => match cert_fp(&e) {
                // Самоподписанный сертификат: показываем отпечаток и кнопку «Доверять».
                Some(fp) => {
                    if let Some(ui) = self.ui() {
                        ui.set_pve_fp(https::fingerprint_text(&fp).into());
                    }
                    *self.pve_fp.borrow_mut() = Some(fp);
                    self.conn(Conn::Pve, "cert", "");
                }
                None => {
                    self.conn(Conn::Pve, "error", &e);
                    self.toast("error", &e, true);
                }
            },
        }
    }
}
