//! Действия с устройством под курсором. В терминале может не быть графики
//! (сервер по SSH): тогда вместо браузера адрес копируется в буфер обмена
//! того компьютера, за которым сидит человек.

use std::io::Write;
use std::net::Ipv4Addr;

use super::app::{App, Tone};
use super::keys::Effect;

#[derive(Clone, Copy)]
pub enum Action {
    Ssh,
    Web,
    Rdp,
    Shares,
    Wake,
    CopyIp,
    CopyMac,
}

pub fn run(app: &mut App, action: Action) -> Effect {
    let Some(h) = app.current().cloned() else {
        app.say("Сначала выберите устройство", Tone::Info);
        return Effect::None;
    };
    let ip = h.ip;
    let result: Result<String, String> = match action {
        Action::Ssh => {
            return match scanner_actions::ssh_args(ip, &app.user, 22) {
                Ok(args) => Effect::Run(args.to_vec()),
                Err(e) => {
                    app.say(e.to_string(), Tone::Error);
                    Effect::None
                }
            };
        }
        Action::Web => match h.web_url() {
            None => Err("у устройства нет веб-интерфейса".into()),
            Some(url) if !has_display() => {
                copy(&url);
                Ok(format!("Графики нет — адрес скопирован: {url}"))
            }
            Some(url) => scanner_actions::web(&url)
                .map(|_| format!("Открываю {url}"))
                .map_err(|e| e.to_string()),
        },
        Action::Rdp => graphical(|| scanner_actions::rdp(ip), format!("Запускаю RDP к {ip}")),
        Action::Shares => graphical(
            || scanner_actions::shares(ip),
            format!("Открываю общие папки {ip}"),
        ),
        Action::Wake => match h.mac {
            None => Err("MAC неизвестен".into()),
            Some(mac) => {
                let bcast = app
                    .network_of(&h)
                    .map(broadcast)
                    .unwrap_or(Ipv4Addr::BROADCAST);
                scanner_actions::wake(&mac, bcast)
                    .map(|_| format!("Пакет пробуждения отправлен на {mac}"))
                    .map_err(|e| e.to_string())
            }
        },
        Action::CopyIp => {
            copy(&ip.to_string());
            Ok(format!("Скопировано: {ip}"))
        }
        Action::CopyMac => match h.mac {
            None => Err("MAC неизвестен".into()),
            Some(mac) => {
                copy(&mac.to_string());
                Ok(format!("Скопировано: {mac}"))
            }
        },
    };
    match result {
        Ok(t) => app.say(t, Tone::Ok),
        Err(e) => app.say(format!("Не получилось: {e}"), Tone::Error),
    }
    Effect::None
}

fn graphical(f: impl FnOnce() -> scanner_actions::Result, ok: String) -> Result<String, String> {
    if !has_display() {
        return Err("здесь нет графики, запустите это на своём компьютере".into());
    }
    f().map(|_| ok).map_err(|e| e.to_string())
}

fn broadcast(n: &scanner_core::NetworkInfo) -> Ipv4Addr {
    let host_bits = if n.prefix >= 32 {
        0
    } else {
        u32::MAX >> n.prefix
    };
    Ipv4Addr::from(u32::from(n.network()) | host_bits)
}

/// На Linux без X11 и Wayland открыть окно некуда (типичный сервер по SSH).
fn has_display() -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        return true;
    }
    ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()))
}

/// Буфер обмена через OSC 52: терминал сам кладёт текст в буфер своего
/// компьютера, в том числе через SSH. Текст — наши IP, MAC и URL, без
/// управляющих символов.
fn copy(text: &str) {
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
    let _ = out.flush();
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_reference() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"10.0.0.5"), "MTAuMC4wLjU=");
    }

    #[test]
    fn broadcast_of_subnet() {
        let n = scanner_core::NetworkInfo {
            id: "x".into(),
            name: "x".into(),
            addr: Ipv4Addr::new(192, 168, 1, 77),
            prefix: 24,
            mac: None,
            gateway: None,
            gateway_mac: None,
            dns: vec![],
            is_default: true,
            if_index: 1,
        };
        assert_eq!(broadcast(&n), Ipv4Addr::new(192, 168, 1, 255));
    }
}
