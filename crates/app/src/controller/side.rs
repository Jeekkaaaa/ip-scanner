//! Боковая колонка: ветки дерева, фильтр по группе «Найдено», скрытие колонки.

use super::*;
use crate::side::{self, Open};
use scanner_core::groups::Group;

impl Ctl {
    pub(super) fn refresh_side(&self) {
        let st = self.st.borrow();
        let flipped = self.side_flipped.borrow();
        let open = Open { flipped: &flipped };
        set_if_changed(&self.side_nets, side::networks(&st, &open));
        set_if_changed(&self.side_found, side::found(&st, &open));
        if let Some(ui) = self.ui() {
            ui.set_group(st.group.map(|g| g.key()).unwrap_or_default().into());
        }
    }

    pub(super) fn side_toggle(&self, id: &str) {
        {
            let mut f = self.side_flipped.borrow_mut();
            if !f.remove(id) {
                f.insert(id.to_string());
            }
        }
        self.refresh_side();
    }

    /// Та же группа повторно или пустой ключ — снять фильтр.
    pub(super) fn set_group(&self, key: &str) {
        {
            let mut st = self.st.borrow_mut();
            let g = Group::parse(key);
            st.group = if g == st.group { None } else { g };
            st.rebuild_view();
        }
        self.refresh_hosts();
        self.map_refit.set(true);
        self.map_dirty.set(true);
        self.map_at.set(None);
        self.maybe_relayout();
    }

    pub(super) fn toggle_sidebar(&self) {
        let hidden = {
            let mut s = self.settings.borrow_mut();
            s.sidebar_hidden = !s.sidebar_hidden;
            s.save();
            s.sidebar_hidden
        };
        if let Some(ui) = self.ui() {
            ui.set_sidebar_hidden(hidden);
        }
    }
}

/// Не пересоздаём модель без изменений: иначе мигают строки и сбивается прокрутка.
fn set_if_changed(model: &VecModel<SideRow>, rows: Vec<SideRow>) {
    let same = model.row_count() == rows.len()
        && rows
            .iter()
            .enumerate()
            .all(|(i, r)| model.row_data(i).as_ref() == Some(r));
    if !same {
        model.set_vec(rows);
    }
}
