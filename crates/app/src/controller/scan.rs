//! Скан: запуск, остановка, приём событий пачками и сверка с историей после скана.

use super::*;

impl Ctl {
    pub(super) fn start_scan(&self) {
        if self.st.borrow().scanning {
            return;
        }
        // Сети могли поменяться (Wi-Fi, VPN) — перечитываем перед каждым сканом.
        if !self.is_demo() {
            let nets = all_networks(&self.settings.borrow());
            self.st.borrow_mut().nets = nets;
        }
        let nets = self.st.borrow().enabled_nets();
        if nets.is_empty() {
            self.refresh_nets();
            self.toast("no-networks", "", true);
            return;
        }
        if self.is_demo() {
            self.toast("error", "демо-режим: скан выключен", true);
            return;
        }

        let (tx, rx) = mpsc::unbounded_channel();
        let cancel = CancelToken::default();
        let ports = self.settings.borrow().port_mode;
        let extra = self.settings.borrow().extra_ports.clone();
        {
            // Прежний результат не стираем: он бледнеет и сменяется найденным,
            // выбранное устройство и карточка остаются.
            let mut st = self.st.borrow_mut();
            st.begin_rescan();
            st.scanning = true;
            st.scanned = 0;
            st.total = nets.iter().map(|n| n.scan_targets().len()).sum();
            st.cancel = Some(cancel.clone());
            st.rebuild_view();
        }
        *self.rx.borrow_mut() = Some(rx);
        // Пробы создаём внутри рантайма: ICMP-сокет на Linux регистрируется в нём.
        self.rt.spawn(async move {
            let probes = SystemProbes::new(&nets);
            scanner_core::scan(
                Arc::new(probes),
                nets,
                ScanOptions::new(ports).with_extra_ports(&extra),
                tx,
                cancel,
            )
            .await;
        });
        self.map_dirty.set(true);
        self.refresh_all();
    }

    pub(super) fn stop_scan(&self) {
        if let Some(c) = &self.st.borrow().cancel {
            c.cancel();
        }
    }

    pub(super) fn is_demo(&self) -> bool {
        self.st
            .borrow()
            .nets
            .iter()
            .any(|n| n.id.starts_with("demo"))
    }

    pub(super) fn on_tick(&self) {
        self.take_snmp();
        self.take_lte();
        self.take_pve();
        self.take_portainer();
        self.take_zabbix();
        self.take_update();
        self.tick_cams();
        self.take_keys();
        let mut changes = Changes::default();
        let finished;
        {
            let mut rx_slot = self.rx.borrow_mut();
            let Some(rx) = rx_slot.as_mut() else { return };
            finished = drain(rx, &mut self.st.borrow_mut(), &mut changes);
            if finished {
                *rx_slot = None;
                // Строки поменялись разом (убраны прежние, сняты бледные).
                changes.inserted = true;
            }
        }

        if changes.inserted {
            self.st.borrow_mut().rebuild_view();
            self.refresh_hosts();
        } else if !changes.updated.is_empty() {
            let st = self.st.borrow();
            for ip in &changes.updated {
                if let (Some(i), Some(h)) = (st.index.get(ip), st.hosts.get(ip)) {
                    let mut r = rows::host_row(h);
                    r.stale = st.stale.contains(ip);
                    self.hosts.set_row_data(*i, r);
                }
            }
        }
        if changes.inserted || !changes.updated.is_empty() {
            self.map_dirty.set(true);
            self.refresh_nets();
            let sel = self.st.borrow().selected;
            if sel.is_some_and(|ip| changes.updated.contains(&ip)) {
                self.refresh_detail();
            }
        }
        if finished {
            self.after_scan();
            self.map_dirty.set(true);
            self.map_at.set(None);
        }
        self.refresh_progress();
        self.maybe_relayout();
    }

    /// После законченного скана: сверка с историей, отметка новых, пропавшие —
    /// бледными строками (если их адрес никто не занял).
    pub(super) fn after_scan(&self) {
        if self.is_demo() {
            return;
        }
        let mut st = self.st.borrow_mut();
        if st.last.is_none_or(|l| l.cancelled) {
            return;
        }
        let nets = st.enabled_nets();
        let hosts: Vec<Host> = st.hosts.values().cloned().collect();
        let report = self.history.borrow_mut().record(&nets, &hosts, unix_now());
        crate::settings::save_history(&self.history.borrow());

        for h in st.hosts.values_mut() {
            h.is_new = report.new.contains(&h.key());
        }
        let mut gone = 0;
        for s in &report.gone {
            let Some(net) = nets.iter().find(|n| n.wiring_key() == s.network) else {
                continue;
            };
            if st.hosts.contains_key(&s.ip) {
                continue;
            }
            let mut h = Host::new(s.ip, net.id.clone());
            h.mac = s.mac;
            h.vendor = s.vendor.clone();
            h.hostname = s.name.clone();
            h.kind = s.kind;
            h.offline = true;
            h.complete = true;
            st.notes.apply(&mut h);
            st.hosts.insert(h.ip, h);
            gone += 1;
        }
        if let Some(last) = st.last.as_mut() {
            last.new = report.new.len();
            last.gone = gone;
        }
        st.rebuild_view();
        drop(st);
        self.add_events(report.events);
        self.refresh_hosts();
        self.refresh_progress();
        self.start_snmp();
        self.start_pve();
        self.start_portainer();
    }

    pub(super) fn forget_history(&self) {
        *self.history.borrow_mut() = History::default();
        crate::settings::forget_history();
        self.forget_journal();
        {
            let mut st = self.st.borrow_mut();
            st.hosts.retain(|_, h| !h.offline);
            for h in st.hosts.values_mut() {
                h.is_new = false;
            }
            if let Some(last) = st.last.as_mut() {
                last.new = 0;
                last.gone = 0;
            }
            st.rebuild_view();
        }
        self.refresh_all();
        self.wiring_changed();
    }
}

/// Забирает всё, что скан успел прислать к этому такту. `true` — скан закончен
/// (или его задача упала, не сказав «готово»): канал больше не читаем.
fn drain(
    rx: &mut mpsc::UnboundedReceiver<ScanEvent>,
    st: &mut State,
    changes: &mut Changes,
) -> bool {
    loop {
        let ev = match rx.try_recv() {
            Ok(ev) => ev,
            Err(mpsc::error::TryRecvError::Empty) => return false,
            // Задача скана упала, не сказав «готово»: как остановленный скан,
            // иначе окно навсегда застрянет в «Сканирую».
            Err(mpsc::error::TryRecvError::Disconnected) => ScanEvent::Finished {
                found: st.hosts.len() - st.stale.len(),
                elapsed_ms: 0,
                cancelled: true,
            },
        };
        match ev {
            ScanEvent::Started { total } => st.total = total,
            ScanEvent::Progress { done, total } => {
                st.scanned = done;
                st.total = total;
            }
            ScanEvent::Host(h) => st.upsert(*h, changes),
            // Сразу выходим: после «готово» задача закрывает канал, и следующий
            // try_recv вернул бы Disconnected — снова «готово», и так без конца.
            ScanEvent::Finished {
                found,
                elapsed_ms,
                cancelled,
            } => {
                st.scanning = false;
                st.cancel = None;
                st.settle(cancelled);
                st.last = Some(Summary {
                    found,
                    elapsed_ms,
                    cancelled,
                    ..Default::default()
                });
                return true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let mut st = State::new(vec![], HashSet::new());
        st.scanning = true;
        st
    }

    #[test]
    fn finished_then_closed_channel_ends_the_scan_once() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut st = state();
        let mut c = Changes::default();
        let h = Host::new(Ipv4Addr::new(10, 0, 0, 2), "n");
        tx.send(ScanEvent::Host(Box::new(h))).unwrap();
        tx.send(ScanEvent::Finished {
            found: 1,
            elapsed_ms: 1500,
            cancelled: false,
        })
        .unwrap();
        drop(tx);

        assert!(drain(&mut rx, &mut st, &mut c));
        assert!(!st.scanning);
        let last = st.last.unwrap();
        assert_eq!(
            (last.found, last.elapsed_ms, last.cancelled),
            (1, 1500, false)
        );
        assert_eq!(st.hosts.len(), 1);
    }

    #[test]
    fn dropped_task_counts_as_stopped_scan() {
        let (tx, mut rx) = mpsc::unbounded_channel::<ScanEvent>();
        drop(tx);
        let mut st = state();
        assert!(drain(&mut rx, &mut st, &mut Changes::default()));
        assert!(!st.scanning);
        assert!(st.last.unwrap().cancelled);
    }

    #[test]
    fn empty_channel_keeps_scanning() {
        let (_tx, mut rx) = mpsc::unbounded_channel::<ScanEvent>();
        let mut st = state();
        assert!(!drain(&mut rx, &mut st, &mut Changes::default()));
        assert!(st.scanning);
    }
}
