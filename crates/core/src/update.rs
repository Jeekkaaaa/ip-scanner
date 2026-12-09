//! Обновления: где лежат выпуски, какая версия новее, какой файл выпуска
//! нужен этой программе и что написано в списке сумм. Сеть, подпись и замена
//! файла — в `scanner-probes::update`.
//!
//! Выпуск на GitHub содержит программы, `SHA256SUMS` (SHA-256 каждого файла)
//! и `SHA256SUMS.sig` — подпись Ed25519 списка сумм ключом проекта. Программа
//! знает открытый ключ и ставит только то, что сходится с подписанным списком.

use serde_json::Value;

/// Репозиторий с выпусками.
pub const REPO: &str = "Jeekkaaaa/ip-scanner";
/// Страница всех выпусков — для тех, кому заменить файл нельзя.
pub const RELEASES_PAGE: &str = "https://github.com/Jeekkaaaa/ip-scanner/releases";
/// Страница проекта на Ko-fi — «Поддержать проект» в «Настройки → Обновления».
pub const SUPPORT_PAGE: &str = "https://ko-fi.com/jeekkaaaa";
pub const SUMS: &str = "SHA256SUMS";
pub const SUMS_SIG: &str = "SHA256SUMS.sig";
/// Окно проверяет само не чаще раза в сутки (с запасом, чтобы ежедневный
/// запуск в одно и то же время не пропускал день).
pub const CHECK_EVERY_SECS: i64 = 20 * 3600;

/// Какая из программ обновляется.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// Окно.
    Window,
    /// `ipscan`.
    Terminal,
}

/// Файл выпуска для этой программы на этой системе; `None` — готовой сборки
/// нет (окно под Linux и macOS собирают сами).
pub fn asset_name(program: Program, os: &str, arch: &str) -> Option<&'static str> {
    match (program, os, arch) {
        (Program::Window, "windows", "x86_64") => Some("ip-scanner.exe"),
        (Program::Terminal, "windows", "x86_64") => Some("ipscan.exe"),
        (Program::Terminal, "linux", "x86_64") => Some("ipscan-linux-x86_64"),
        _ => None,
    }
}

/// `v1.2.3` или `1.2.3` → (1, 2, 3). Хвост вроде `-rc1` не принимаем:
/// предварительные выпуски не предлагаются.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches('v');
    let mut it = s.split('.');
    let v = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    it.next().is_none().then_some(v)
}

/// `latest` новее `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Без `v`: `0.2.0`.
    pub version: String,
    /// Что нового — раздел CHANGELOG.
    pub notes: String,
    /// Страница выпуска.
    pub page: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

/// Ответ `GET /repos/{repo}/releases/latest`. Черновики и предварительные
/// выпуски GitHub в `latest` не отдаёт; тег не вида `vX.Y.Z` — ошибка.
pub fn parse_release(json: &[u8]) -> Result<Release, String> {
    let v: Value = serde_json::from_slice(json).map_err(|e| format!("ответ GitHub: {e}"))?;
    let tag = v["tag_name"]
        .as_str()
        .ok_or("в ответе GitHub нет tag_name")?;
    if parse_version(tag).is_none() {
        return Err(format!("непонятная версия выпуска: {tag}"));
    }
    let assets = v["assets"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    Some(Asset {
                        name: a["name"].as_str()?.to_string(),
                        url: a["browser_download_url"].as_str()?.to_string(),
                        size: a["size"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        version: tag.trim_start_matches('v').to_string(),
        notes: v["body"].as_str().unwrap_or("").trim().to_string(),
        page: v["html_url"].as_str().unwrap_or(RELEASES_PAGE).to_string(),
        assets,
    })
}

/// Сумма файла из `SHA256SUMS` (формат `sha256sum`: `<hex>  <имя>`, у
/// двоичного режима перед именем `*`).
pub fn sum_for(sums: &str, name: &str) -> Option<[u8; 32]> {
    sums.lines().find_map(|line| {
        let (hex, file) = line.trim().split_once(char::is_whitespace)?;
        if file.trim().trim_start_matches('*') != name {
            return None;
        }
        parse_hex32(hex)
    })
}

/// Версия выпуска из первой строки `SHA256SUMS`: `# ip-scanner v0.2.9` → «0.2.9».
pub fn sums_version(sums: &str) -> Option<&str> {
    let v = sums.lines().next()?.trim().strip_prefix("# ip-scanner v")?;
    parse_version(v).map(|_| v)
}

/// Подписанный список сумм — от этого выпуска. Списка без версии (выпуски до
/// v0.2.9) не принимаем: любой выпуск новее нашего её уже несёт, а без неё
/// старый подписанный выпуск можно выдать за новый.
pub fn check_sums_version(sums: &str, release: &str) -> Result<(), String> {
    match sums_version(sums) {
        Some(v) if v == release => Ok(()),
        Some(v) => Err(format!(
            "список сумм от версии {v}, а выпуск {release} — ставить не буду"
        )),
        None => Err("в списке сумм нет версии выпуска — ставить не буду".into()),
    }
}

fn parse_hex32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.2.10"), Some((0, 2, 10)));
        assert_eq!(parse_version("1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_version("v1.0.0-rc1"), None);
        assert_eq!(parse_version("v1.0"), None);
        assert!(is_newer("v0.2.10", "0.2.9"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.9", "0.2.0"));
        assert!(!is_newer("мусор", "0.2.0"));
    }

    #[test]
    fn assets_by_system() {
        assert_eq!(
            asset_name(Program::Window, "windows", "x86_64"),
            Some("ip-scanner.exe")
        );
        assert_eq!(
            asset_name(Program::Terminal, "linux", "x86_64"),
            Some("ipscan-linux-x86_64")
        );
        assert_eq!(asset_name(Program::Window, "linux", "x86_64"), None);
        assert_eq!(asset_name(Program::Terminal, "macos", "aarch64"), None);
    }

    #[test]
    fn release_from_github() {
        let json = br###"{"tag_name":"v0.3.1","body":"## v0.3.1\n- fix\n","html_url":"https://github.com/x/y/releases/tag/v0.3.1",
            "assets":[{"name":"ip-scanner.exe","browser_download_url":"https://github.com/d/ip-scanner.exe","size":5},
                      {"name":"broken"}]}"###;
        let r = parse_release(json).unwrap();
        assert_eq!(r.version, "0.3.1");
        assert_eq!(r.notes, "## v0.3.1\n- fix");
        assert_eq!(r.assets.len(), 1);
        assert_eq!(r.asset("ip-scanner.exe").unwrap().size, 5);
        assert!(parse_release(br#"{"tag_name":"latest"}"#).is_err());
        assert!(parse_release(b"<html>").is_err());
    }

    #[test]
    fn sums_file() {
        let a = "a".repeat(64);
        let text = format!("{a}  ip-scanner.exe\n{}  *ipscan.exe\n", "0f".repeat(32));
        assert_eq!(sum_for(&text, "ip-scanner.exe"), Some([0xaa; 32]));
        assert_eq!(sum_for(&text, "ipscan.exe"), Some([0x0f; 32]));
        assert_eq!(sum_for(&text, "ipscan"), None);
        assert_eq!(sum_for("zz  x", "x"), None);
    }

    #[test]
    fn sums_carry_release_version() {
        let sums = format!("# ip-scanner v0.2.9\n{}  ip-scanner.exe\n", "a".repeat(64));
        assert_eq!(sums_version(&sums), Some("0.2.9"));
        // Строка версии не мешает суммам.
        assert_eq!(sum_for(&sums, "ip-scanner.exe"), Some([0xaa; 32]));
        assert!(check_sums_version(&sums, "0.2.9").is_ok());
        // Подписанный список другого выпуска под чужим тегом — отказ.
        assert!(
            check_sums_version(&sums, "0.3.0")
                .unwrap_err()
                .contains("0.2.9")
        );
        // Старый список без версии — отказ.
        let old = format!("{}  ip-scanner.exe\n", "a".repeat(64));
        assert!(check_sums_version(&old, "0.3.0").is_err());
        assert_eq!(sums_version("# ip-scanner vx.y\n"), None);
    }
}
