//! Настройки: тема, вид, пользователь SSH, выключенные сети, режим портов,
//! ручная разводка карты (кто к чему подключён, коммутаторы без IP), свои
//! названия и типы устройств. На сервер ничего не уходит.
//!
//! Программа портативная: файл `ip-scanner.json` лежит рядом с exe и переезжает
//! вместе с ним (флешка, сетевая папка). Если рядом с exe писать нельзя —
//! например, Program Files, — файл уходит в папку настроек пользователя.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: i32,
    pub view: i32,
    /// Левая колонка свёрнута до значков.
    pub sidebar_hidden: bool,
    /// Ширина левой колонки; 0 — по умолчанию.
    pub sidebar_width: u32,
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
/// Второе — что сказать человеку, если файл не разобрался.
pub fn load_history() -> (scanner_core::history::History, Option<String>) {
    match sibling(HISTORY_FILE) {
        Some(p) => load_json(&p),
        None => Default::default(),
    }
}

pub fn save_history(h: &scanner_core::history::History) {
    let Some(p) = sibling(HISTORY_FILE) else {
        return;
    };
    if let Ok(text) = serde_json::to_string(h) {
        let _ = write_atomic(&p, text.as_bytes());
    }
}

const JOURNAL_FILE: &str = "ip-scanner-journal.json";

/// Журнал изменений в сети: там же и так же, как история.
pub fn load_journal() -> (scanner_core::journal::Journal, Option<String>) {
    match sibling(JOURNAL_FILE) {
        Some(p) => load_json(&p),
        None => Default::default(),
    }
}

pub fn save_journal(j: &scanner_core::journal::Journal) {
    if let (Some(p), Ok(text)) = (sibling(JOURNAL_FILE), serde_json::to_string(j)) {
        let _ = write_atomic(&p, text.as_bytes());
    }
}

pub fn forget_journal() {
    if let Some(p) = sibling(JOURNAL_FILE) {
        let _ = std::fs::remove_file(p);
    }
}

const WINDOW_FILE: &str = "ip-scanner-window.json";

/// Место окна; испорченный файл — как будто его нет: терять в нём нечего.
pub fn load_window<T: DeserializeOwned>() -> Option<T> {
    serde_json::from_slice(&std::fs::read(sibling(WINDOW_FILE)?).ok()?).ok()
}

pub fn save_window<T: serde::Serialize>(place: &T) -> bool {
    let (Some(p), Ok(text)) = (sibling(WINDOW_FILE), serde_json::to_vec(place)) else {
        return false;
    };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    write_atomic(&p, &text).is_ok()
}

/// Файл JSON или значение по умолчанию. Нет файла — молча по умолчанию.
/// Не разобрался (обрезан, испорчен) — копия рядом с `.bak`, чтобы первое же
/// сохранение не стёрло ручные связи, имена и диапазоны, и текст для человека.
fn load_json<T: DeserializeOwned + Default>(p: &Path) -> (T, Option<String>) {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let text = match std::fs::read_to_string(p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Default::default(),
        Err(e) => {
            return (
                T::default(),
                Some(format!("не прочитался файл {name}: {e}")),
            );
        }
    };
    match serde_json::from_str(&text) {
        Ok(v) => (v, None),
        Err(_) => {
            let bak = p.with_file_name(format!("{name}.bak"));
            let note = match std::fs::copy(p, &bak) {
                Ok(_) => format!(
                    "не разобрался файл {name}: копия в {name}.bak, остальное — по умолчанию"
                ),
                Err(e) => format!("не разобрался файл {name}, копию сделать не вышло: {e}"),
            };
            (T::default(), Some(note))
        }
    }
}

/// Запись без полузаписанного файла: во временный рядом, на диск, затем
/// переименование поверх (на Windows `rename` заменяет существующий файл).
fn write_atomic(p: &Path, data: &[u8]) -> std::io::Result<()> {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let tmp = p.with_file_name(format!("{name}.tmp"));
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()
    })();
    let done = written.and_then(|()| std::fs::rename(&tmp, p));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

pub fn forget_history() {
    if let Some(p) = sibling(HISTORY_FILE) {
        let _ = std::fs::remove_file(p);
    }
}

impl Settings {
    /// Настройки и, если файл не разобрался, что сказать человеку.
    pub fn load() -> (Self, Option<String>) {
        match path() {
            Some(p) => load_json(&p),
            None => Default::default(),
        }
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = write_atomic(&p, text.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ipscan-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_file_is_quiet_default() {
        let d = dir("missing");
        let (s, note): (Settings, _) = load_json(&d.join(FILE));
        assert!(note.is_none() && s.ranges.is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn broken_file_is_kept_as_bak() {
        for (case, text) in [
            ("cut", r#"{"ranges": ["10.10.0.0/24"], "lang"#),
            ("junk", "\0\0 мусор"),
        ] {
            let d = dir(case);
            let p = d.join(FILE);
            std::fs::write(&p, text).unwrap();
            let (s, note): (Settings, _) = load_json(&p);
            assert!(s.ranges.is_empty());
            assert!(note.unwrap().contains("ip-scanner.json.bak"));
            assert_eq!(
                std::fs::read_to_string(d.join("ip-scanner.json.bak")).unwrap(),
                text
            );
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_tmp() {
        let d = dir("atomic");
        let p = d.join(FILE);
        std::fs::write(&p, "old").unwrap();
        let s = Settings {
            ranges: vec!["10.10.0.0/24".into()],
            ..Settings::default()
        };
        write_atomic(&p, serde_json::to_string(&s).unwrap().as_bytes()).unwrap();
        let (back, note): (Settings, _) = load_json(&p);
        assert!(note.is_none());
        assert_eq!(back.ranges, s.ranges);
        assert!(!d.join("ip-scanner.json.tmp").exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
