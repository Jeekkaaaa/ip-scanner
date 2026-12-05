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
    let args = ssh_args(ip, user, port)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    launch::terminal(&args)
}

pub fn web(url: &str) -> Result {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(ActionError::BadInput(
            "адрес должен начинаться с http:// или https://",
        ));
    }
    opener::open(url).map_err(|e| ActionError::Launch(e.to_string()))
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
    fn ssh_args_check_user() {
        let ip = Ipv4Addr::new(10, 0, 0, 5);
        assert_eq!(ssh_args(ip, "root", 22).unwrap()[3], "root@10.0.0.5");
        assert!(ssh_args(ip, "-oProxyCommand=x", 22).is_err());
    }
}
