//! Настройки вида: сети, тема, язык, вид, порты для проверки.

use super::*;

impl Ctl {
    pub(super) fn toggle_network(&self, i: usize) {
        {
            let mut st = self.st.borrow_mut();
            let Some(id) = st.nets.get(i).map(|n| n.id.clone()) else {
                return;
            };
            if !st.disabled.remove(&id) {
                st.disabled.insert(id);
            }
            let mut s = self.settings.borrow_mut();
            s.disabled_networks = st.disabled.clone();
            s.save();
        }
        self.refresh_nets();
    }

    pub(super) fn set_theme(&self, mode: i32) {
        if let Some(ui) = self.ui() {
            ui.global::<Theme>().set_mode(mode);
        }
        let mut s = self.settings.borrow_mut();
        s.theme = mode;
        s.save();
    }

    pub(super) fn set_language(&self, lang: &str) {
        crate::i18n::apply(lang);
        if let Some(ui) = self.ui() {
            ui.set_language(lang.into());
        }
        {
            let mut s = self.settings.borrow_mut();
            s.language = lang.to_string();
            s.save();
        }
        self.refresh_all();
        self.wiring_changed();
    }

    pub(super) fn set_view(&self, view: i32) {
        if let Some(ui) = self.ui() {
            ui.set_view(view);
        }
        {
            let mut s = self.settings.borrow_mut();
            s.view = view;
            s.save();
        }
        self.refresh_journal();
        self.map_at.set(None);
        self.maybe_relayout();
    }

    pub(super) fn set_extra_ports(&self, text: &str) {
        match scanner_core::ports::parse_list(text) {
            Ok(list) => {
                if let Some(ui) = self.ui() {
                    ui.set_extra_ports(ports_text(&list).into());
                }
                let mut s = self.settings.borrow_mut();
                s.extra_ports = list;
                s.save();
            }
            Err(e) => self.toast("error", &e, true),
        }
    }

    pub(super) fn set_port_mode(&self, index: i32) {
        let mode = match index {
            1 => PortMode::Fast,
            2 => PortMode::Off,
            3 => PortMode::Stealth,
            _ => PortMode::Quiet,
        };
        if let Some(ui) = self.ui() {
            ui.set_port_mode(port_mode_index(mode));
        }
        let mut s = self.settings.borrow_mut();
        s.port_mode = mode;
        s.save();
    }
}
