//! Таблица и обновление моделей окна: фильтр, сортировка, выбор, карточка.

use super::*;

impl Ctl {
    pub(super) fn set_filter(&self, text: &str) {
        let mut st = self.st.borrow_mut();
        st.filter = text.to_string();
        st.rebuild_view();
        drop(st);
        self.map_refit.set(true);
        self.refresh_hosts();
        self.refresh_journal();
        self.map_dirty.set(true);
        self.map_at.set(None);
        self.maybe_relayout();
    }

    pub(super) fn sort_by(&self, key: &str) {
        let key = SortKey::parse(key);
        {
            let mut st = self.st.borrow_mut();
            if st.sort == key {
                st.asc = !st.asc;
            } else {
                st.sort = key;
                st.asc = true;
            }
            st.rebuild_view();
        }
        if let Some(ui) = self.ui() {
            let st = self.st.borrow();
            ui.set_sort_key(st.sort.key().into());
            ui.set_sort_asc(st.asc);
        }
        self.refresh_hosts();
    }

    pub(super) fn select(&self, ip: &str) {
        let ip_new = ip.parse::<Ipv4Addr>().ok();
        // Другое устройство — его путь показываем, только если попросят.
        if ip_new != self.st.borrow().selected
            && let Some(ui) = self.ui()
        {
            ui.global::<crate::Reach>().set_open(false);
        }
        self.st.borrow_mut().selected = ip_new;
        if let Some(ui) = self.ui() {
            ui.set_selected_ip(ip.into());
        }
        self.refresh_detail();
        self.refresh_reach();
        self.set_focus(true);
        self.ask_lte();
    }

    /// Двойной щелчок: веб-интерфейс, если есть, иначе SSH.
    pub(super) fn open(&self, ip: &str) {
        self.select(ip);
        let (web, ssh) = match self.st.borrow().selected_host() {
            Some(h) => (h.web_url().is_some(), h.has_port(22)),
            None => return,
        };
        if web {
            self.action("web");
        } else if ssh {
            self.action("ssh");
        }
    }

    pub(super) fn refresh_all(&self) {
        self.refresh_nets();
        self.refresh_hosts();
        self.refresh_progress();
        self.refresh_detail();
        self.refresh_journal();
        self.map_dirty.set(true);
        self.map_at.set(None);
        self.maybe_relayout();
    }

    pub(super) fn refresh_hosts(&self) {
        let st = self.st.borrow();
        let rows: Vec<HostRow> = st
            .view
            .iter()
            .filter_map(|ip| st.hosts.get(ip))
            .map(|h| {
                let mut r = rows::host_row(h);
                r.stale = st.stale.contains(&h.ip);
                r
            })
            .collect();
        self.hosts.set_vec(rows);
        if let Some(ui) = self.ui() {
            ui.set_snmp_cols(st.hosts.values().any(|h| h.uplink.is_some()));
        }
        drop(st);
        self.refresh_side();
        self.sync_cams();
        self.portainer_hint();
    }

    pub(super) fn refresh_nets(&self) {
        self.refresh_this_pc();
        let st = self.st.borrow();
        let rows: Vec<NetRow> = st
            .nets
            .iter()
            .map(|n| rows::net_row(n, !st.disabled.contains(&n.id), st.found_in(&n.id)))
            .collect();
        // Не пересоздаём модель, если ничего не поменялось: иначе мигают карточки.
        let same = self.nets.row_count() == rows.len()
            && rows
                .iter()
                .enumerate()
                .all(|(i, r)| self.nets.row_data(i).as_ref() == Some(r));
        if !same {
            self.nets.set_vec(rows);
        }
        drop(st);
        self.refresh_side();
    }

    pub(super) fn refresh_progress(&self) {
        let Some(ui) = self.ui() else { return };
        let st = self.st.borrow();
        ui.set_scanning(st.scanning);
        ui.set_scanned(st.scanned as i32);
        ui.set_total(st.total as i32);
        ui.set_found((st.hosts.len() - st.stale.len()) as i32);
        ui.set_progress(if st.total == 0 {
            0.0
        } else {
            st.scanned as f32 / st.total as f32
        });
        if let Some(last) = st.last {
            ui.set_has_last(true);
            ui.set_last_found(last.found as i32);
            ui.set_last_seconds(format!("{:.1}", last.elapsed_ms as f32 / 1000.0).into());
            ui.set_last_cancelled(last.cancelled);
            ui.set_last_new(last.new as i32);
            ui.set_last_gone(last.gone as i32);
        }
        ui.set_has_history(!self.history.borrow().devices.is_empty());
    }

    pub(super) fn refresh_detail(&self) {
        let Some(ui) = self.ui() else { return };
        let st = self.st.borrow();
        match st.selected_host() {
            Some(h) => {
                let also = map_view::same_mac(&st.hosts, h);
                let mut d = rows::detail(h, &st.nets, &also);
                let (panel, summary) = rows::panel(
                    h,
                    |ip| {
                        st.hosts
                            .get(&ip)
                            .and_then(|o| o.display_name().map(str::to_owned))
                            .unwrap_or_else(|| ip.to_string())
                    },
                    crate::i18n::is_en(),
                );
                d.panel = ModelRc::new(VecModel::from(panel));
                d.panel_summary = summary.into();
                if let Some(u) = &h.uplink {
                    let parent = st
                        .hosts
                        .get(&u.parent)
                        .and_then(|p| p.display_name().map(str::to_owned))
                        .unwrap_or_else(|| u.parent.to_string());
                    let mut parts = vec![parent];
                    parts.extend(u.port.clone());
                    parts.extend(u.alias.clone());
                    parts.extend(
                        u.speed_mbps
                            .map(|s| scanner_core::snmp::speed_text(s, crate::i18n::is_en())),
                    );
                    if u.poe == Some(true) {
                        parts.push("PoE".into());
                    }
                    let mut facts: Vec<InfoLine> = d.facts.iter().collect();
                    facts.push(InfoLine {
                        label: "switch-port".into(),
                        value: parts.join(" · ").into(),
                        level: 0,
                    });
                    if let Some(v) = u.vlan_text() {
                        facts.push(InfoLine {
                            label: "vlan".into(),
                            value: v.into(),
                            level: 0,
                        });
                    }
                    d.facts = ModelRc::new(VecModel::from(facts));
                }
                if let Some(seen) = self.history.borrow().get(h) {
                    let now = unix_now();
                    let mut facts: Vec<InfoLine> = d.facts.iter().collect();
                    facts.push(InfoLine {
                        label: "first-seen".into(),
                        value: history::ago(seen.first, now, crate::i18n::is_en()).into(),
                        level: 0,
                    });
                    if h.offline {
                        facts.push(InfoLine {
                            label: "last-seen".into(),
                            value: history::ago(seen.last, now, crate::i18n::is_en()).into(),
                            level: 0,
                        });
                    }
                    d.facts = ModelRc::new(VecModel::from(facts));
                }
                ui.set_detail(d);
                let c = map_view::choices(&st.nets, &st.hosts, &self.settings.borrow().wiring, h);
                let labels: Vec<SharedString> = c.labels.into_iter().map(Into::into).collect();
                ui.set_link_options(ModelRc::new(VecModel::from(labels)));
                ui.set_link_index(c.index as i32);
                *self.link_items.borrow_mut() = c.items;
            }
            None => ui.set_selected_ip("".into()),
        }
    }
}
