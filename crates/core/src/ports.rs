//! Порты, которые проверяем у каждого найденного устройства.

pub struct Service {
    pub port: u16,
    pub name: &'static str,
}

/// Короткий список: по нему видно, что это за устройство и как к нему подключиться.
pub const DEFAULT: &[Service] = &[
    Service {
        port: 21,
        name: "FTP",
    },
    Service {
        port: 22,
        name: "SSH",
    },
    Service {
        port: 23,
        name: "Telnet",
    },
    Service {
        port: 53,
        name: "DNS",
    },
    Service {
        port: 80,
        name: "HTTP",
    },
    Service {
        port: 135,
        name: "RPC",
    },
    Service {
        port: 139,
        name: "NetBIOS",
    },
    Service {
        port: 443,
        name: "HTTPS",
    },
    Service {
        port: 445,
        name: "SMB",
    },
    Service {
        port: 515,
        name: "LPD",
    },
    Service {
        port: 554,
        name: "RTSP",
    },
    Service {
        port: 631,
        name: "IPP",
    },
    Service {
        port: 1883,
        name: "MQTT",
    },
    Service {
        port: 3389,
        name: "RDP",
    },
    Service {
        port: 5000,
        name: "HTTP 5000",
    },
    Service {
        port: 5001,
        name: "HTTPS 5001",
    },
    Service {
        port: 5900,
        name: "VNC",
    },
    Service {
        port: 8006,
        name: "Proxmox",
    },
    Service {
        port: 8080,
        name: "HTTP 8080",
    },
    Service {
        port: 8291,
        name: "Winbox",
    },
    Service {
        port: 8443,
        name: "HTTPS 8443",
    },
    Service {
        port: 9100,
        name: "JetDirect",
    },
    Service {
        port: PORTAINER,
        name: "Portainer",
    },
    Service {
        port: 62078,
        name: "iPhone sync",
    },
];

/// Portainer по HTTPS: по нему окно подсказывает адрес в «Подключениях».
pub const PORTAINER: u16 = 9443;

pub fn default_ports() -> Vec<u16> {
    DEFAULT.iter().map(|s| s.port).collect()
}

pub fn name(port: u16) -> Option<&'static str> {
    DEFAULT.iter().find(|s| s.port == port).map(|s| s.name)
}

/// Список своих портов: «3000, 9000 8443». Ошибка — первый кусок, который не порт.
pub fn parse_list(text: &str) -> Result<Vec<u16>, String> {
    let mut out = Vec::new();
    for part in text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| !p.is_empty())
    {
        let p: u16 = part
            .parse()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| format!("не порт: {part}"))?;
        if !out.contains(&p) {
            out.push(p);
        }
    }
    if out.len() > MAX_EXTRA {
        return Err(format!("своих портов не больше {MAX_EXTRA}"));
    }
    Ok(out)
}

/// Больше своих портов не берём: это уже скан портов, а не проверка сервисов.
pub const MAX_EXTRA: usize = 32;

/// Порты, на которых может отвечать обычный HTTP без TLS.
pub const PLAIN_HTTP: &[u16] = &[80, 8080, 5000];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_of_ports() {
        assert_eq!(parse_list("3000, 9000 3000").unwrap(), vec![3000, 9000]);
        assert_eq!(parse_list("").unwrap(), Vec::<u16>::new());
        assert!(parse_list("80, http").is_err());
        assert!(parse_list("0").is_err());
    }
}
