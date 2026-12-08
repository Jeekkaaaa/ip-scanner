//! Настройки: тема, вид, пользователь SSH, выключенные сети, режим портов,
//! ручная разводка карты (кто к чему подключён, коммутаторы без IP), свои
//! названия и типы устройств. На сервер ничего не уходит.
//!
//! Программа портативная: файл `ip-scanner.json` лежит рядом с exe и переезжает
//! вместе с ним (флешка, сетевая папка). Если рядом с exe писать нельзя —
//! например, Program Files, — файл уходит в папку настроек пользователя.

use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: i32,
    pub view: i32,
    /// Боковая колонка скрыта кнопкой слева вверху.
    pub sidebar_hidden: bool,
    pub ssh_user: Option<String>,
    pub disabled_networks: HashSet<String>,
    pub port_mode: scanner_core::PortMode,
    pub wiring: scanner_core::topology::Wiring,
    /// Свои названия и типы устройств.
    pub notes: scanner_core::notes::Notes,
    /// Диапазоны за роутером или VPN: `10.10.0.0/24`.
    pub ranges: Vec<String>,
    /// «Как попасть»: устройство → промежуточный узел (ключи по MAC, как в разводке).
    pub jumps: std::collections::BTreeMap<String, String>,
    /// Свои порты сверх стандартного списка.
    pub extra_ports: Vec<u16>,
    /// «ru», «en» или пусто — по языку системы.
    pub language: String,
    /// Вид карты: дерево, слева направо, группами, солнце.
    pub map_style: scanner_core::layouts::Style,
    /// API Proxmox: адрес узла и отпечаток его сертификата (не секрет).
    /// Токен в файл не пишется.
    pub pve_url: String,
    pub pve_pin: String,
    /// Portainer: адрес и отпечаток сертификата; ключ API в файл не пишется.
    pub pt_url: String,
    pub pt_pin: String,
    /// Zabbix: адрес веб-интерфейса и отпечаток; токен в файл не пишется.
    pub zbx_url: String,
    pub zbx_pin: String,
    /// Не проверять обновления при запуске (кнопка «Проверить» работает всегда).
    pub updates_off: bool,
    /// Когда окно последний раз спрашивало GitHub (секунды Unix).
    pub update_checked_at: i64,
    /// Не запоминать ключи в хранилище системы (по умолчанию запоминаем).
    pub secrets_off: bool,
    /// Пользователь камер (не секрет; пароль — в хранилище системы).
    pub camera_user: String,
}

const FILE: &str = "ip-scanner.json";

fn portable_path() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let file = dir.join(FILE);
    if file.exists() {
        return Some(file);
    }
    // Проверяем, можно ли писать рядом с exe, пробным файлом.
    let probe = dir.join(".ip-scanner-write-test");
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok.then_some(file)
}

fn user_path() -> Option<PathBuf> {
    let dirs = directories::ProjectDirs::from("", "", "IP Scanner")?;
    Some(dirs.config_dir().join(FILE))
}

fn path() -> Option<PathBuf> {
    portable_path().or_else(user_path)
}

/// Файл рядом с настройками (та же папка: у exe или у пользователя).
fn sibling(name: &str) -> Option<PathBuf> {
    path().map(|p| p.with_file_name(name))
}

const HISTORY_FILE: &str = "ip-scanner-history.json";

/// История сканов: только на этом компьютере, рядом с настройками.
pub fn load_history() -> scanner_core::history::History {
    sibling(HISTORY_FILE)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_history(h: &scanner_core::history::History) {
    let Some(p) = sibling(HISTORY_FILE) else {
        return;
    };
    if let Ok(text) = serde_json::to_string(h) {
        let _ = std::fs::write(p, text);
    }
}

pub fn forget_history() {
    if let Some(p) = sibling(HISTORY_FILE) {
        let _ = std::fs::remove_file(p);
    }
}

impl Settings {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, text);
        }
    }
}
