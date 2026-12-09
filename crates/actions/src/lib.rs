//! Действия с устройством по клику: SSH, веб-интерфейс, RDP, общие папки,
//! Wake-on-LAN. Запускаем то, что уже есть в системе, ничего не встраиваем.

mod launch;
mod wol;

use std::net::Ipv4Addr;

pub use wol::wake;

#[derive(Debug)]
pub enum ActionError {
    BadInput(&'static str),
    Launch(String),
}

impl std::fmt::Display for ActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadInput(what) => write!(f, "{what}"),
            Self::Launch(e) => write!(f, "{e}"),
        }
    }
}

pub type Result<T = ()> = std::result::Result<T, ActionError>;

/// Имя пользователя для SSH: только безопасные символы, оно уходит в командную строку.
/// С дефиса начинаться не может — `ssh` принял бы его за свой флаг.
pub fn valid_user(user: &str) -> bool {
    !user.is_empty()
        && !user.starts_with('-')
        && user.len() <= 64
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Аргументы `ssh` после проверки имени: программа и её аргументы.
/// Окно открывает их в новом терминале, TUI — в своём.
pub fn ssh_args(ip: Ipv4Addr, user: &str, port: u16) -> Result<[String; 4]> {
    if !valid_user(user) {
        return Err(ActionError::BadInput(
            "имя пользователя: латиница, цифры, точка, дефис",
        ));
    }
    Ok([
        "ssh".into(),
        "-p".into(),
        port.to_string(),
        format!("{user}@{ip}"),
    ])
}

pub fn ssh(ip: Ipv4Addr, user: &str, port: u16) -> Result {
    ssh_via(ip, user, port, None)
}

/// SSH в новом терминале; с `jump` — через промежуточный узел (`ssh -J`) тем же пользователем.
pub fn ssh_via(ip: Ipv4Addr, user: &str, port: u16, jump: Option<Ipv4Addr>) -> Result {
    let mut args: Vec<String> = ssh_args(ip, user, port)?.into();
    if let Some(j) = jump {
        args.insert(1, "-J".into());
        args.insert(2, format!("{user}@{j}"));
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // PuTTY не умеет -J: ему только прямое подключение.
    let plain = jump.is_none().then(|| (format!("{user}@{ip}"), port));
    launch::ssh(&args, plain.as_ref().map(|(t, p)| (t.as_str(), *p)))
}

/// Туннель через промежуточный узел в новом терминале: человек вводит там пароль,
/// пока окно открыто — `localhost:local` ведёт на `ip:remote`.
pub fn tunnel(ip: Ipv4Addr, remote: u16, local: u16, user: &str, jump: Ipv4Addr) -> Result {
    if !valid_user(user) {
        return Err(ActionError::BadInput(
            "имя пользователя: латиница, цифры, точка, дефис",
        ));
    }
    let fwd = format!("{local}:{ip}:{remote}");
    let to = format!("{user}@{jump}");
    launch::terminal(&["ssh", "-N", "-L", &fwd, &to])
}

pub fn web(url: &str) -> Result {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(ActionError::BadInput(
            "адрес должен начинаться с http:// или https://",
        ));
    }
    opener::open(url).map_err(|e| ActionError::Launch(e.to_string()))
}

/// Видео камеры в VLC. Только `rtsp://` без пробелов и кавычек: ссылка уходит
/// в командную строку. Пароля в ссылке нет — VLC спросит его сам.
pub fn video(url: &str) -> Result {
    let ok = url.starts_with("rtsp://")
        && url.len() < 512
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "\"'`".contains(c));
    if !ok {
        return Err(ActionError::BadInput(
            "ссылка на видео должна начинаться с rtsp://",
        ));
    }
    launch::vlc(url)
}

/// Папка, где лежит файл, в проводнике системы.
pub fn folder(file: &std::path::Path) -> Result {
    let dir = file
        .parent()
        .ok_or(ActionError::BadInput("у файла нет папки"))?;
    opener::open(dir).map_err(|e| ActionError::Launch(e.to_string()))
}

pub fn rdp(ip: Ipv4Addr) -> Result {
    launch::rdp(ip)
}

pub fn shares(ip: Ipv4Addr) -> Result {
    launch::shares(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_is_checked() {
        assert!(valid_user("root"));
        assert!(valid_user("jeek.ka-1"));
        assert!(!valid_user("root & calc"));
        assert!(!valid_user(""));
        assert!(!valid_user("-oProxyCommand"));
    }

    #[test]
    fn tunnel_checks_user_before_launch() {
        let ip = Ipv4Addr::new(10, 0, 0, 5);
        assert!(tunnel(ip, 443, 8443, "-oProxyCommand=x", ip).is_err());
    }

    #[test]
    fn ssh_args_check_user() {
        let ip = Ipv4Addr::new(10, 0, 0, 5);
        assert_eq!(ssh_args(ip, "root", 22).unwrap()[3], "root@10.0.0.5");
        assert!(ssh_args(ip, "-oProxyCommand=x", 22).is_err());
    }
}
