//! Строка состояния под карточкой подключения: сохранено, спрашиваю, ответил,
//! ошибка. Тексты — в `connections.slint` по ключу.

use super::*;
use crate::ConnState;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Conn {
    Pve,
    Pt,
    Zbx,
}

impl Ctl {
    pub(super) fn conn(&self, c: Conn, key: &str, arg: &str) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<ConnState>();
        let arg = if key == "error" {
            crate::i18n::error(arg)
        } else {
            arg.to_string()
        };
        let (key, arg) = (key.into(), arg.into());
        match c {
            Conn::Pve => {
                g.set_pve_key(key);
                g.set_pve_arg(arg);
            }
            Conn::Pt => {
                g.set_pt_key(key);
                g.set_pt_arg(arg);
            }
            Conn::Zbx => {
                g.set_zbx_key(key);
                g.set_zbx_arg(arg);
            }
        }
    }

    /// После правки адреса или ключа: чего не хватает или «сохранено».
    pub(super) fn conn_saved(&self, c: Conn, url: &str, secret: &str) {
        let key = match (url.is_empty(), secret.is_empty()) {
            (true, true) => "",
            (true, false) => "need-url",
            (false, true) => "need-key",
            _ if c == Conn::Zbx => "saved-send",
            _ => "saved",
        };
        self.conn(c, key, "");
    }
}
