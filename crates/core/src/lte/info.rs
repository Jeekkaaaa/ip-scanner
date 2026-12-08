//! Что известно о LTE у устройства: у абонента — сеть, сигнал, сота, SIM;
//! у ядра — сколько абонентов и станций на связи.

/// Откуда данные: от этого зависит, насколько им верить и что подсказать.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    /// SNMP самого роутера (Teltonika, MikroTik).
    Snmp,
    /// Веб-страница роутера без пароля (Huawei HiLink, ZTE).
    Web,
    /// Модем в этом компьютере (ModemManager, Windows Mobile Broadband).
    Modem,
    /// Метрики ядра (Open5GS).
    Core,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Info {
    pub from: Origin,
    /// IMSI целиком; показывается со скрытой серединой ([`mask_imsi`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imsi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apn: Option<String>,
    /// MCC и MNC: «001-01».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plmn: Option<String>,
    /// Имя сети оператора: «Open5GS», «MegaFon».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operator: Option<String>,
    /// Технология: «LTE», «LTE-A», «5G NSA».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tech: Option<String>,
    /// RSRP, дБм.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rsrp: Option<i32>,
    /// RSRQ, дБ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rsrq: Option<f32>,
    /// SINR, дБ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sinr: Option<f32>,
    /// Номер соты (Cell ID), как отдало устройство.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<String>,
    /// Физический номер соты (PCI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pci: Option<u32>,
    /// У ядра: абонентов на связи.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ues: Option<u32>,
    /// У ядра: станций на связи.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enbs: Option<u32>,
}

impl Info {
    pub fn new(from: Origin) -> Self {
        Self {
            from,
            imsi: None,
            apn: None,
            plmn: None,
            operator: None,
            tech: None,
            rsrp: None,
            rsrq: None,
            sinr: None,
            cell: None,
            pci: None,
            ues: None,
            enbs: None,
        }
    }

    /// Хоть что-то узнали.
    pub fn is_empty(&self) -> bool {
        *self == Self::new(self.from)
    }

    /// «Сеть»: «Open5GS · PLMN 001-01 · LTE».
    pub fn network_text(&self) -> Option<String> {
        let parts: Vec<String> = [
            self.operator.clone(),
            self.plmn.as_ref().map(|p| format!("PLMN {p}")),
            self.tech.clone(),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// IMSI со скрытой серединой: PLMN и последние 4 цифры видны, абонент — нет.
/// «001010000012345» → «00101•••••2345».
pub fn mask_imsi(imsi: &str) -> String {
    let d: Vec<char> = imsi.chars().filter(char::is_ascii_digit).collect();
    if d.len() < 10 {
        return "•".repeat(d.len().max(1));
    }
    let head: String = d[..5].iter().collect();
    let tail: String = d[d.len() - 4..].iter().collect();
    format!("{head}•••••{tail}")
}

/// Полоски сигнала по RSRP, 1–4: от −90 дБм и выше — отлично, ниже −110 — слабо.
pub fn rsrp_bars(rsrp: i32) -> u8 {
    match rsrp {
        r if r >= -90 => 4,
        r if r >= -100 => 3,
        r if r >= -110 => 2,
        _ => 1,
    }
}

/// Полоски по SINR, 1–4: от 20 дБ — отлично, ниже 0 — слабо.
pub fn sinr_bars(sinr: f32) -> u8 {
    match sinr {
        s if s >= 20.0 => 4,
        s if s >= 13.0 => 3,
        s if s >= 0.0 => 2,
        _ => 1,
    }
}

/// PLMN из слитных цифр: «25001» → «250-01», «310410» → «310-410».
pub fn plmn(numeric: &str) -> Option<String> {
    let d = numeric.trim().replace(['-', ' '], "");
    if !(5..=6).contains(&d.len()) || !d.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!("{}-{}", &d[..3], &d[3..]))
}

/// Число из строки устройства: «-95dBm», «12.5 dB», «>=-44dBm» → −95, 12.5, −44.
pub fn num(s: &str) -> Option<f32> {
    let t: String = s
        .trim()
        .trim_start_matches(['>', '<', '='])
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | '+'))
        .collect();
    t.parse().ok()
}

/// Непустой текст.
pub fn text(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty() && t != "--" && t != "N/A").then(|| t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imsi_hides_the_subscriber() {
        assert_eq!(mask_imsi("001010000012345"), "00101•••••2345");
        assert_eq!(mask_imsi("123"), "•••");
    }

    #[test]
    fn bars_and_numbers() {
        assert_eq!(
            (rsrp_bars(-88), rsrp_bars(-101), rsrp_bars(-112)),
            (4, 2, 1)
        );
        assert_eq!((sinr_bars(17.0), sinr_bars(-2.0)), (3, 1));
        assert_eq!(num("-95dBm"), Some(-95.0));
        assert_eq!(num(">=-44dBm"), Some(-44.0));
        assert_eq!(num("12.5 dB"), Some(12.5));
        assert_eq!(num("--"), None);
        assert_eq!(plmn("25001").as_deref(), Some("250-01"));
        assert_eq!(plmn("310410").as_deref(), Some("310-410"));
        assert_eq!(plmn("abc"), None);
    }

    #[test]
    fn texts() {
        let mut i = Info::new(Origin::Snmp);
        assert!(i.is_empty());
        i.pci = Some(12);
        i.cell = Some("1234".into());
        i.plmn = Some("001-01".into());
        assert_eq!(i.network_text().as_deref(), Some("PLMN 001-01"));
    }
}
