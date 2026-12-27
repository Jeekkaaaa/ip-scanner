//! Обновление с GitHub: узнать последний выпуск, скачать файл этой программы,
//! сверить его с подписанным списком сумм и поставить на место текущего.
//!
//! Ходит только к github.com и к его хранилищу файлов (куда перенаправляет
//! ссылка на файл выпуска), только по HTTPS с проверкой сертификата по корням.
//! Про сеть и устройства ничего не отправляет: запрос несёт лишь
//! `User-Agent: ip-scanner`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ring::signature::{ED25519, UnparsedPublicKey};
use scanner_core::update::{self as up, Program, Release};

use crate::https::{self, Endpoint};

/// Открытый ключ Ed25519, которым подписан `SHA256SUMS` каждого выпуска.
/// Закрытый — у того, кто выпускает (`tools/release.sh`), в репозитории его нет.
const PUBLIC_KEY: [u8; 32] = [
    0xf1, 0x54, 0x6f, 0xb5, 0x5e, 0x15, 0xab, 0xc3, 0x45, 0xfa, 0x7f, 0x06, 0x94, 0x8f, 0xd9, 0xc8,
    0x4a, 0xfc, 0x7b, 0xf8, 0xa3, 0xcc, 0xc3, 0xa2, 0xb0, 0xef, 0x85, 0x77, 0xaa, 0x6e, 0x9f, 0x8d,
];
/// Больше программа не весит; ответ сверх этого — не наш файл.
const MAX_FILE: usize = 96 * 1024 * 1024;
const MAX_HOPS: usize = 5;

/// Последний выпуск. Выпусков ещё нет — `Ok(None)`.
pub async fn latest() -> Result<Option<Release>, String> {
    let ep = Endpoint::parse("https://api.github.com", None)?;
    let path = format!("/repos/{}/releases/latest", up::REPO);
    let (code, body) = https::get(&ep, &path, &[("X-GitHub-Api-Version", "2022-11-28")]).await?;
    match code {
        200 => up::parse_release(&body).map(Some),
        404 => Ok(None),
        403 | 429 => Err("GitHub временно ограничил запросы, проверьте позже".into()),
        c => Err(format!("GitHub ответил {c}")),
    }
}

/// Скачать файл по ссылке выпуска, следуя перенаправлениям (только HTTPS).
async fn download(url: &str, timeout: Duration) -> Result<Vec<u8>, String> {
    let mut url = url.to_string();
    for _ in 0..=MAX_HOPS {
        let (ep, path) = split_url(&url)?;
        let r = https::get_file(&ep, &path, &[], MAX_FILE, timeout).await?;
        match (r.code, r.location) {
            (200, _) => return Ok(r.body),
            (301 | 302 | 303 | 307 | 308, Some(next)) => url = next,
            (c, _) => return Err(format!("{}: ответ {c}", ep.host)),
        }
    }
    Err("слишком много перенаправлений".into())
}

/// `https://host/path?q` → узел и путь.
fn split_url(url: &str) -> Result<(Endpoint, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("не HTTPS: {url}"))?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    Ok((
        Endpoint::parse(&format!("https://{host}"), None)?,
        path.to_string(),
    ))
}

/// Подпись списка сумм ключом проекта.
fn verify_sums(sums: &[u8], sig: &[u8]) -> Result<(), String> {
    UnparsedPublicKey::new(&ED25519, PUBLIC_KEY)
        .verify(sums, sig)
        .map_err(|_| "подпись списка сумм не сходится — файл не от проекта, ставить не буду".into())
}

/// Скачать файл программы из выпуска и проверить: подпись списка сумм,
/// затем SHA-256 самого файла.
pub async fn fetch_verified(release: &Release, name: &str) -> Result<Vec<u8>, String> {
    let link = |n: &str| {
        release
            .asset(n)
            .map(|a| a.url.clone())
            .ok_or_else(|| format!("в выпуске {} нет файла {n}", release.version))
    };
    let short = Duration::from_secs(30);
    let sums = download(&link(up::SUMS)?, short).await?;
    let sig = download(&link(up::SUMS_SIG)?, short).await?;
    verify_sums(&sums, &sig)?;
    let sums = String::from_utf8_lossy(&sums);
    up::check_sums_version(&sums, &release.version)?;
    let want = up::sum_for(&sums, name).ok_or_else(|| format!("в списке сумм нет {name}"))?;
    let bytes = download(&link(name)?, Duration::from_secs(600)).await?;
    if !sum_matches(&bytes, want) {
        return Err("скачанный файл не сходится с суммой выпуска — ставить не буду".into());
    }
    Ok(bytes)
}

fn sum_matches(bytes: &[u8], want: [u8; 32]) -> bool {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref() == want
}

/// Программа из скачанного файла, без интернета: рядом с ним должны лежать
/// `SHA256SUMS` и `SHA256SUMS.sig` того же выпуска. Проверки те же, что при
/// скачивании; версия — из подписанного списка, ставится только новее `current`.
/// `asset` — имя файла в выпуске: сам файл браузер мог назвать иначе.
pub fn from_file(file: &Path, asset: &str, current: &str) -> Result<Vec<u8>, String> {
    let near = |name: &str| {
        std::fs::read(file.with_file_name(name)).map_err(|_| {
            format!("рядом с выбранным файлом нет {name} — скачайте его со страницы выпуска в ту же папку")
        })
    };
    let (sums, sig) = (near(up::SUMS)?, near(up::SUMS_SIG)?);
    verify_sums(&sums, &sig)?;
    let sums = String::from_utf8_lossy(&sums);
    let version =
        up::sums_version(&sums).ok_or("в списке сумм нет версии выпуска — ставить не буду")?;
    if !up::is_newer(version, current) {
        return Err(format!("в файле версия {version}, а установлена {current}"));
    }
    let want = up::sum_for(&sums, asset).ok_or_else(|| format!("в списке сумм нет {asset}"))?;
    let unreadable = |e: std::io::Error| format!("выбранный файл не читается: {e}");
    if std::fs::metadata(file).map_err(unreadable)?.len() > MAX_FILE as u64 {
        return Err("выбранный файл слишком большой".into());
    }
    let bytes = std::fs::read(file).map_err(unreadable)?;
    if !sum_matches(&bytes, want) {
        return Err("выбранный файл не сходится с суммой выпуска — ставить не буду".into());
    }
    Ok(bytes)
}

/// Файл выпуска для этой программы на этой системе.
pub fn asset_for(program: Program) -> Option<&'static str> {
    up::asset_name(program, std::env::consts::OS, std::env::consts::ARCH)
}

/// Старая копия рядом с программой: на Windows запущенный exe нельзя
/// перезаписать, но можно переименовать.
fn old_path(exe: &Path) -> PathBuf {
    let stem = exe
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("program");
    let ext = exe
        .extension()
        .and_then(|s| s.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    exe.with_file_name(format!("{stem}.old{ext}"))
}

/// Поставить новый файл на место запущенной программы. Возвращает путь к ней
/// (запустить заново). Нет прав на папку — ошибка с советом скачать вручную.
pub fn replace_self(bytes: &[u8]) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let name = exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("program")
        .to_string();
    let new = exe.with_file_name(format!(".{name}.new"));
    let denied = |e: std::io::Error| {
        format!(
            "не получилось записать рядом с программой ({e}). Скачайте новую версию вручную: {}",
            up::RELEASES_PAGE
        )
    };
    std::fs::write(&new, bytes).map_err(denied)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&exe)
            .map(|m| m.permissions().mode())
            .unwrap_or(0o755);
        let _ = std::fs::set_permissions(&new, std::fs::Permissions::from_mode(mode | 0o111));
    }
    if cfg!(windows) {
        let old = old_path(&exe);
        let _ = std::fs::remove_file(&old);
        if let Err(e) = std::fs::rename(&exe, &old) {
            let _ = std::fs::remove_file(&new);
            return Err(denied(e));
        }
        if let Err(e) = std::fs::rename(&new, &exe) {
            // Вернуть как было, чтобы программа осталась на месте.
            let _ = std::fs::rename(&old, &exe);
            let _ = std::fs::remove_file(&new);
            return Err(denied(e));
        }
    } else if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::remove_file(&new);
        return Err(denied(e));
    }
    Ok(exe)
}

/// Убрать копию, оставшуюся от прошлого обновления (при запуске).
pub fn remove_leftovers() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_old_copy() {
        let (ep, path) = split_url("https://objects.example.com/a/b?x=1&y=2").unwrap();
        assert_eq!(
            (ep.host.as_str(), ep.port, path.as_str()),
            ("objects.example.com", 443, "/a/b?x=1&y=2")
        );
        assert!(split_url("http://github.com/x").is_err());
        assert_eq!(
            old_path(Path::new("/opt/ip-scanner.exe")),
            Path::new("/opt/ip-scanner.old.exe")
        );
        assert_eq!(
            old_path(Path::new("/usr/local/bin/ipscan")),
            Path::new("/usr/local/bin/ipscan.old")
        );
    }

    #[test]
    fn foreign_signature_rejected() {
        assert!(verify_sums(b"x  y\n", &[0u8; 64]).is_err());
        assert!(verify_sums(b"x  y\n", b"short").is_err());
    }

    #[test]
    fn file_needs_signed_sums_nearby() {
        let d = std::env::temp_dir().join(format!("ipscan-upd-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("ip-scanner (1).exe");
        std::fs::write(&exe, b"new").unwrap();
        let err = || from_file(&exe, "ip-scanner.exe", "0.1.0").unwrap_err();
        assert!(err().contains("SHA256SUMS "));
        std::fs::write(d.join(up::SUMS), "# ip-scanner v9.0.0\n").unwrap();
        assert!(err().contains("SHA256SUMS.sig"));
        std::fs::write(d.join(up::SUMS_SIG), [0u8; 64]).unwrap();
        assert!(err().contains("подпись"));
        let _ = std::fs::remove_dir_all(d);
    }

    /// Подпись, сделанная закрытым ключом проекта: открытый ключ в коде — его пара.
    #[test]
    fn project_signature_accepted() {
        let sig = [
            0x4a, 0xc8, 0x16, 0x9a, 0x42, 0x67, 0x6b, 0x88, 0xaa, 0x7a, 0x8b, 0x67, 0xd0, 0x04,
            0x08, 0xab, 0x2b, 0x8d, 0xd6, 0x49, 0x66, 0x1f, 0x16, 0x11, 0x8e, 0x08, 0x91, 0x20,
            0x4d, 0xba, 0x3b, 0x46, 0xe7, 0x72, 0x4a, 0x4d, 0x53, 0x43, 0x3d, 0x56, 0x4d, 0x17,
            0xfe, 0x24, 0x39, 0x73, 0x5f, 0xc3, 0x0f, 0xf8, 0xd3, 0x09, 0xde, 0xcf, 0x53, 0xdb,
            0x54, 0xa2, 0xcd, 0x6e, 0x57, 0x05, 0xda, 0x07,
        ];
        assert!(verify_sums(b"x  y\n", &sig).is_ok());
        assert!(verify_sums(b"x  z\n", &sig).is_err());
    }
}
