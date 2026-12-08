//! Запуск системных программ под каждую ОС.

use std::net::Ipv4Addr;
use std::process::{Command, Stdio};

use crate::{ActionError, Result};

/// Своё окно у программы есть, а её вывод нам не нужен: из терминального
/// режима он лёг бы поверх интерфейса.
fn spawn(cmd: &mut Command) -> Result {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| ActionError::Launch(e.to_string()))
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn has(exe: &str) -> bool {
        Command::new("where")
            .arg(exe)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// Windows Terminal, если есть; иначе новое окно консоли.
    pub fn terminal(args: &[&str]) -> Result {
        if has("wt.exe") {
            return spawn(Command::new("wt.exe").args(args));
        }
        spawn(
            Command::new("cmd")
                .arg("/c")
                .arg("start")
                .arg("")
                .args(args)
                .creation_flags(CREATE_NO_WINDOW),
        )
    }

    /// SSH: Windows Terminal, иначе PuTTY (только напрямую), иначе ssh в окне консоли.
    pub fn ssh(args: &[&str], plain: Option<(&str, u16)>) -> Result {
        if !has("wt.exe")
            && let Some((target, port)) = plain
            && has("putty.exe")
        {
            return spawn(Command::new("putty.exe").args([
                "-ssh",
                "-P",
                &port.to_string(),
                target,
            ]));
        }
        terminal(args)
    }

    pub fn rdp(ip: Ipv4Addr) -> Result {
        spawn(Command::new("mstsc").arg(format!("/v:{ip}")))
    }

    pub fn shares(ip: Ipv4Addr) -> Result {
        spawn(Command::new("explorer.exe").arg(format!(r"\\{ip}")))
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;

    pub fn terminal(args: &[&str]) -> Result {
        let script = format!(
            "tell application \"Terminal\" to do script \"{}\"",
            args.join(" ")
        );
        spawn(Command::new("osascript").args(["-e", &script]))
    }

    pub fn rdp(ip: Ipv4Addr) -> Result {
        opener::open(format!("rdp://full%20address=s:{ip}"))
            .map_err(|e| ActionError::Launch(e.to_string()))
    }

    pub fn shares(ip: Ipv4Addr) -> Result {
        opener::open(format!("smb://{ip}")).map_err(|e| ActionError::Launch(e.to_string()))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod os {
    use super::*;

    fn which(exe: &str) -> bool {
        std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(exe).is_file()))
    }

    pub fn terminal(args: &[&str]) -> Result {
        for (term, flag) in [
            ("x-terminal-emulator", "-e"),
            ("gnome-terminal", "--"),
            ("konsole", "-e"),
            ("xterm", "-e"),
        ] {
            if which(term) {
                return spawn(Command::new(term).arg(flag).args(args));
            }
        }
        Err(ActionError::Launch("не найден эмулятор терминала".into()))
    }

    pub fn rdp(ip: Ipv4Addr) -> Result {
        for exe in ["xfreerdp3", "xfreerdp", "remmina"] {
            if which(exe) {
                let arg = if exe == "remmina" {
                    format!("rdp://{ip}")
                } else {
                    format!("/v:{ip}")
                };
                let flag: &[&str] = if exe == "remmina" { &["-c"] } else { &[] };
                return spawn(Command::new(exe).args(flag).arg(arg));
            }
        }
        Err(ActionError::Launch(
            "не найден клиент RDP (xfreerdp или remmina)".into(),
        ))
    }

    pub fn shares(ip: Ipv4Addr) -> Result {
        opener::open(format!("smb://{ip}")).map_err(|e| ActionError::Launch(e.to_string()))
    }
}

/// SSH вне Windows — в эмуляторе терминала.
#[cfg(not(windows))]
pub fn ssh(args: &[&str], _plain: Option<(&str, u16)>) -> Result {
    os::terminal(args)
}

#[cfg(windows)]
pub use os::ssh;
pub use os::{rdp, shares, terminal};

/// VLC: из обычных мест установки или из PATH; без него — системный
/// обработчик ссылок `rtsp://`, если он назначен.
pub fn vlc(url: &str) -> Result {
    let mut places: Vec<std::path::PathBuf> = Vec::new();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(dir) = std::env::var_os(var) {
                places.push(std::path::Path::new(&dir).join("VideoLAN/VLC/vlc.exe"));
            }
        }
    } else if cfg!(target_os = "macos") {
        places.push("/Applications/VLC.app/Contents/MacOS/VLC".into());
    }
    let exe = if cfg!(windows) { "vlc.exe" } else { "vlc" };
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|d| d.join(exe)));
    }
    match places.into_iter().find(|p| p.is_file()) {
        Some(p) => spawn(Command::new(p).arg(url)),
        None => opener::open(url)
            .map_err(|_| ActionError::Launch("не найден VLC: поставьте его с videolan.org".into())),
    }
}
