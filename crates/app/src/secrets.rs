//! Ключи и пароли в хранилище системы: Диспетчер учётных данных Windows,
//! Secret Service на Linux (GNOME Keyring, KWallet), Связка ключей macOS.
//! В `ip-scanner.json` они не попадают никогда.
//!
//! Хранилище может отвечать медленно (Linux: D-Bus, разблокировка связки),
//! поэтому всё — в отдельном потоке, результат забирает таймер окна.

use std::sync::mpsc;

const SERVICE: &str = "ip-scanner";

/// Что храним: имя записи в хранилище.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Proxmox,
    Portainer,
    Zabbix,
    Snmp,
    Camera,
}

impl Key {
    pub const ALL: [Key; 5] = [
        Key::Proxmox,
        Key::Portainer,
        Key::Zabbix,
        Key::Snmp,
        Key::Camera,
    ];

    fn account(self) -> &'static str {
        match self {
            Key::Proxmox => "proxmox-token",
            Key::Portainer => "portainer-key",
            Key::Zabbix => "zabbix-token",
            Key::Snmp => "snmp-community",
            Key::Camera => "camera-password",
        }
    }
}

pub enum Done {
    /// Сохранённые значения при запуске (только непустые).
    Loaded(Vec<(Key, String)>),
    /// Хранилище недоступно при запуске: ключи только в памяти, без шума.
    Unavailable,
    /// Не удалось сохранить или удалить ключ.
    Failed(String),
}

fn entry(k: Key) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, k.account())
}

/// Прочитать всё сохранённое.
pub fn load(tx: mpsc::Sender<Done>) {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        for k in Key::ALL {
            match entry(k).and_then(|e| e.get_password()) {
                Ok(v) if !v.is_empty() => out.push((k, v)),
                Ok(_) | Err(keyring::Error::NoEntry) => {}
                Err(_) => {
                    let _ = tx.send(Done::Unavailable);
                    return;
                }
            }
        }
        let _ = tx.send(Done::Loaded(out));
    });
}

/// Сохранить; пустое значение — удалить запись.
pub fn save(k: Key, value: String, tx: mpsc::Sender<Done>) {
    std::thread::spawn(move || {
        let r = entry(k).and_then(|e| {
            if value.is_empty() {
                e.delete_credential()
            } else {
                e.set_password(&value)
            }
        });
        match r {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => {
                let _ = tx.send(Done::Failed(e.to_string()));
            }
        }
    });
}

/// Удалить всё, что программа сохраняла.
pub fn forget_all(tx: mpsc::Sender<Done>) {
    for k in Key::ALL {
        save(k, String::new(), tx.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_are_distinct() {
        let mut names: Vec<&str> = Key::ALL.iter().map(|k| k.account()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), Key::ALL.len());
    }
}
