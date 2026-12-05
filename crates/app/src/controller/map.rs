//! Карта: вид раскладки, ветки, «по VLAN», перерисовка.

use super::*;

impl Ctl {
    pub(super) fn set_map_style(&self, key: &str) {
        let style = scanner_core::layouts::Style::parse(key);
        {
            let mut s = self.settings.borrow_mut();
            s.map_style = style;
            s.save();
        }
        if let Some(ui) = self.ui() {
            ui.set_map_style(style.key().into());
        }
        self.wiring_changed();
    }

    pub(super) fn toggle_vlan_view(&self) {
        self.by_vlan.set(!self.by_vlan.get());
        if let Some(ui) = self.ui() {
            ui.set_vlan_view(self.by_vlan.get());
        }
        self.wiring_changed();
    }

    pub(super) fn fold_node(&self, id: &str) {
        {
            let mut c = self.collapsed.borrow_mut();
            if !c.remove(id) {
                c.insert(id.to_string());
            }
        }
        self.map_dirty.set(true);
        self.map_at.set(None);
        self.maybe_relayout();
    }

    pub(super) fn maybe_relayout(&self) {
        let Some(ui) = self.ui() else { return };
        if ui.get_view() != 1 || !self.map_dirty.get() {
            return;
        }
        if let Some(at) = self.map_at.get()
            && at.elapsed() < MAP_EVERY
        {
            return;
        }
        self.relayout();
    }

    /// Разложить карту сейчас: из `maybe_relayout` и перед сохранением схемы
    /// из таблицы (тогда карта ещё не строилась).
    pub(super) fn relayout(&self) {
        let Some(ui) = self.ui() else { return };
        self.map_dirty.set(false);
        self.map_at.set(Some(Instant::now()));

        let st = self.st.borrow();
        let enabled: HashSet<&str> = st
            .nets
            .iter()
            .filter(|n| !st.disabled.contains(&n.id))
            .map(|n| n.id.as_str())
            .collect();
        let nets: Vec<NetworkInfo> = st
            .nets
            .iter()
            .filter(|n| enabled.contains(n.id.as_str()))
            .cloned()
            .collect();
        let found: HashSet<Ipv4Addr> = st.view.iter().copied().collect();
        let collapsed = self.collapsed.borrow();
        let settings = self.settings.borrow();
        let view = map_view::View {
            wiring: &settings.wiring,
            collapsed: &collapsed,
            found: (!st.filter.is_empty()).then_some(&found),
            by_vlan: self.by_vlan.get(),
            style: settings.map_style,
            docker: &st.docker,
        };
        let r = map_view::render(&nets, &st.hosts, &view);
        self.map_nodes.set_vec(r.nodes);
        self.map_edges.set_vec(r.edges);
        ui.set_map_frames(ModelRc::new(VecModel::from(r.frames)));
        let [auto, manual, virt, trunk] = r.lines;
        ui.set_map_lines(ModelRc::new(VecModel::from(vec![
            auto.into(),
            manual.into(),
            virt.into(),
            trunk.into(),
        ])));
        ui.set_map_width(r.width);
        ui.set_map_height(r.height);
    }
}
