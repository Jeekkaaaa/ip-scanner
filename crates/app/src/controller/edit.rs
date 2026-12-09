//! Правки человека: подключение, диапазоны за роутером, свои названия и типы.

use super::*;

impl Ctl {
    pub(super) fn set_link(&self, i: usize) {
        let Some(choice) = self.link_items.borrow().get(i).cloned() else {
            return;
        };
        {
            let st = self.st.borrow();
            let Some(h) = st.selected_host() else { return };
            let mut s = self.settings.borrow_mut();
            map_view::apply(&st.nets, &mut s.wiring, h, &choice);
            s.save();
        }
        self.wiring_changed();
    }

    /// Диапазон, введённый в поле: ошибка — под полем, текст остаётся (false).
    pub(super) fn add_range_typed(&self, text: &str) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        let err = match self.add_range(text) {
            Ok(()) => String::new(),
            Err(e) => crate::i18n::error(&e),
        };
        let ok = err.is_empty();
        if let Some(ui) = self.ui() {
            ui.set_range_error(err.into());
        }
        ok
    }

    pub(super) fn range_edited(&self) {
        if let Some(ui) = self.ui()
            && !ui.get_range_error().is_empty()
        {
            ui.set_range_error("".into());
        }
    }

    /// Добавить диапазон; уже есть — ошибка «уже есть».
    pub(super) fn add_range(&self, text: &str) -> Result<(), String> {
        let net = NetworkInfo::range(text)?;
        {
            let mut st = self.st.borrow_mut();
            if st
                .nets
                .iter()
                .any(|n| n.id == net.id || n.cidr() == net.name)
            {
                return Err(format!("уже есть: {}", net.name));
            }
            let mut s = self.settings.borrow_mut();
            s.ranges.push(net.name.clone());
            s.save();
            st.nets.push(net);
        }
        self.refresh_nets();
        Ok(())
    }

    /// Подсеть, найденная у роутера: добавить диапазоном и сразу сканировать —
    /// это и есть команда человека на скан.
    pub(super) fn scan_subnet(&self, cidr: &str) {
        // Уже добавлен — просто сканируем.
        let _ = self.add_range(cidr);
        if self.st.borrow().nets.iter().any(|n| n.cidr() == cidr) {
            self.start_scan();
        }
    }

    pub(super) fn remove_range(&self, id: &str) {
        // Строки колонки помечены «net:», чтобы не путаться с другими ветками.
        let id = id.strip_prefix("net:").unwrap_or(id);
        {
            let mut st = self.st.borrow_mut();
            st.nets.retain(|n| n.id != id);
            st.hosts.retain(|_, h| h.network_id != id);
            st.rebuild_view();
            let mut s = self.settings.borrow_mut();
            s.ranges.retain(|r| format!("range:{r}") != id);
            s.save();
        }
        self.refresh_all();
        self.wiring_changed();
    }

    pub(super) fn set_alias(&self, text: &str) {
        self.edit_notes(|n, key| n.set_name(key, text));
    }

    pub(super) fn set_kind(&self, i: usize) {
        // 0 — «как угадано», дальше типы по порядку списка.
        let kind = i
            .checked_sub(1)
            .and_then(|k| rows::KIND_CHOICES.get(k))
            .copied();
        self.edit_notes(|n, key| n.set_kind(key, kind));
    }

    pub(super) fn edit_notes(&self, f: impl FnOnce(&mut scanner_core::notes::Notes, &str)) {
        {
            let mut st = self.st.borrow_mut();
            let Some(key) = st.selected_host().map(|h| h.key()) else {
                return;
            };
            f(&mut st.notes, &key);
            st.reapply_notes();
            let mut s = self.settings.borrow_mut();
            s.notes = st.notes.clone();
            s.save();
        }
        self.refresh_hosts();
        self.wiring_changed();
    }

    pub(super) fn remove_node(&self, id: &str) {
        {
            let mut s = self.settings.borrow_mut();
            s.wiring.remove_node(id);
            s.save();
        }
        self.wiring_changed();
    }

    pub(super) fn wiring_changed(&self) {
        self.map_dirty.set(true);
        self.map_at.set(None);
        self.maybe_relayout();
        self.refresh_detail();
    }
}
