//! LTE по открытой карточке, пока о нём ничего не известно. Абонент с
//! веб-страницей (Huawei, ZTE), ядро (метрики Open5GS), этот компьютер (модем).
//! Сеть не трогаем сами — только когда человек открыл карточку.

use super::*;
use scanner_core::DeviceKind;
use scanner_core::lte::Info;

type Reply = (Ipv4Addr, Option<Info>);

/// Кого спрашиваем сейчас и куда приходят ответы.
pub(super) struct LteAsk {
    asking: HashSet<Ipv4Addr>,
    tx: mpsc::UnboundedSender<Reply>,
    rx: mpsc::UnboundedReceiver<Reply>,
}

impl Default for LteAsk {
    fn default() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            asking: HashSet::new(),
            tx,
            rx,
        }
    }
}

/// Что спросить у этого устройства, если есть что.
enum Ask {
    Subscriber,
    Core,
    Modem,
}

/// Уже знаем (по SNMP или прошлому ответу) — не спрашиваем; не ответил —
/// спросим снова, когда карточку откроют ещё раз.
fn what(h: &Host) -> Option<Ask> {
    if h.lte.is_some() {
        return None;
    }
    if h.is_self {
        return Some(Ask::Modem);
    }
    match h.kind {
        DeviceKind::LteUe if h.has_port(80) => Some(Ask::Subscriber),
        DeviceKind::LteCore if h.has_port(9090) => Some(Ask::Core),
        _ => None,
    }
}

impl Ctl {
    /// Открыли карточку: спросить LTE, если о нём ничего не известно.
    pub(super) fn ask_lte(&self) {
        if self.is_demo() {
            return;
        }
        let Some(h) = self.st.borrow().selected_host().cloned() else {
            return;
        };
        let Some(ask) = what(&h) else { return };
        let mut st = self.lte.borrow_mut();
        if !st.asking.insert(h.ip) {
            return;
        }
        let (tx, ip) = (st.tx.clone(), h.ip);
        self.rt.spawn(async move {
            let info = match ask {
                Ask::Subscriber => scanner_probes::lte::subscriber(ip).await,
                Ask::Core => scanner_probes::lte::core(ip).await,
                Ask::Modem => scanner_probes::lte::local_modem().await,
            };
            let _ = tx.send((ip, info));
        });
    }

    /// Ответы пришли: в устройство и в открытую карточку.
    pub(super) fn take_lte(&self) {
        let mut got = false;
        loop {
            let Ok((ip, info)) = self.lte.borrow_mut().rx.try_recv() else {
                break;
            };
            self.lte.borrow_mut().asking.remove(&ip);
            if let Some(l) = info
                && let Some(h) = self.st.borrow_mut().hosts.get_mut(&ip)
            {
                h.lte = Some(l);
                got = true;
            }
        }
        if got {
            self.refresh_detail();
        }
    }
}
