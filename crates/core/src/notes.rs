//! Заметки пользователя об устройствах: своё название и тип, если угадан неверно.
//! Ключ — [`Host::key`] (MAC, без него IP). Хранит их окно в своих настройках;
//! ядро только накладывает на найденные устройства.

use std::collections::BTreeMap;

use crate::classify::classify;
use crate::model::{DeviceKind, Host};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Notes {
    pub names: BTreeMap<String, String>,
    pub kinds: BTreeMap<String, DeviceKind>,
}

/// Длиннее не храним: это подпись на карточке, а не описание.
pub const MAX_NAME: usize = 64;

impl Notes {
    /// Накладывает заметки. Без заметки тип угадывается заново: так снятие
    /// ручного типа возвращает угаданный.
    pub fn apply(&self, h: &mut Host) {
        let key = h.key();
        h.alias = self.names.get(&key).cloned();
        match self.kinds.get(&key) {
            Some(k) => {
                h.kind = *k;
                h.kind_set = true;
            }
            None if h.kind_set => {
                h.kind_set = false;
                h.kind = classify(h);
            }
            None => {}
        }
    }

    /// Пустое имя снимает заметку. Управляющие символы выбрасываются.
    pub fn set_name(&mut self, key: &str, name: &str) {
        let clean: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_NAME)
            .collect();
        let clean = clean.trim();
        if clean.is_empty() {
            self.names.remove(key);
        } else {
            self.names.insert(key.to_string(), clean.to_string());
        }
    }

    pub fn set_kind(&mut self, key: &str, kind: Option<DeviceKind>) {
        match kind {
            Some(k) => self.kinds.insert(key.to_string(), k),
            None => self.kinds.remove(key),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mac::Mac;
    use std::net::Ipv4Addr;

    #[test]
    fn name_and_kind_follow_mac() {
        let mut h = Host::new(Ipv4Addr::new(10, 0, 0, 7), "eth0");
        h.mac = Some(Mac([0, 0x11, 0x32, 1, 2, 3]));
        h.ports = vec![22];
        h.kind = classify(&h);
        let mut n = Notes::default();
        n.set_name(&h.key(), "  k3s-1\u{1b}[31m ");
        n.set_kind(&h.key(), Some(DeviceKind::Hypervisor));

        // Тот же MAC с другим адресом — заметки те же.
        let mut moved = h.clone();
        moved.ip = Ipv4Addr::new(10, 0, 0, 99);
        n.apply(&mut moved);
        assert_eq!(moved.display_name(), Some("k3s-1[31m"));
        assert_eq!((moved.kind, moved.kind_set), (DeviceKind::Hypervisor, true));

        n.set_kind(&h.key(), None);
        n.set_name(&h.key(), "");
        n.apply(&mut moved);
        assert_eq!(moved.alias, None);
        assert_eq!(moved.kind, classify(&h));
        assert!(!moved.kind_set);
    }
}
