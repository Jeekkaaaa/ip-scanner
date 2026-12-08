//! SNMP: кто за каким портом. Community живёт только в памяти.

use super::*;

impl Ctl {
    pub(super) fn set_snmp(&self, text: &str) {
        let text = text.trim();
        if text.len() > 64 {
            return self.toast("error", "community длиннее 64 знаков", true);
        }
        *self.snmp_community.borrow_mut() = text.to_string();
        self.remember_key(crate::secrets::Key::Snmp, text);
        if let Some(ui) = self.ui() {
            ui.set_snmp_on(!text.is_empty());
        }
        if text.is_empty() {
            let mut st = self.st.borrow_mut();
            for h in st.hosts.values_mut() {
                h.uplink = None;
            }
            st.subnets.clear();
            drop(st);
            self.wiring_changed();
        } else {
            self.start_snmp();
        }
    }

    pub(super) fn start_snmp(&self) {
        let community = self.snmp_community.borrow().clone();
        let st = self.st.borrow();
        if community.is_empty() || st.scanning || st.hosts.is_empty() || self.is_demo() {
            return;
        }
        let nets = st.enabled_nets();
        let hosts: Vec<Host> = st.hosts.values().cloned().collect();
        drop(st);
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.rt.spawn(async move {
            let probes = SystemProbes::new(&nets);
            let r = scanner_core::snmp::poll(&probes, &hosts, &community).await;
            let _ = tx.send(r);
        });
        *self.snmp_rx.borrow_mut() = Some(rx);
        self.toast("snmp-asking", "", false);
    }

    pub(super) fn take_snmp(&self) {
        let r = {
            let mut slot = self.snmp_rx.borrow_mut();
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
        {
            let mut st = self.st.borrow_mut();
            for h in st.hosts.values_mut() {
                r.apply(h);
            }
            st.subnets = r.subnets.clone();
        }
        self.refresh_nets();
        if r.answered == 0 {
            self.toast("snmp-none", "", true);
        } else {
            self.toast("snmp-done", &r.answered.to_string(), false);
        }
        self.wiring_changed();
    }
}
