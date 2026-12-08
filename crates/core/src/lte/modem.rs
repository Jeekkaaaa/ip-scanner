//! LTE-модем в самом компьютере на Linux: ответы ModemManager (`mmcli -J`).
//! Без запуска команд: на входе — их JSON.
//!
//! - `mmcli -m any -J`: оператор, технология, путь SIM и активного канала.
//! - `mmcli -m any --signal-get -J`: RSRP, RSRQ, SNR (если модему включили
//!   опрос сигнала: `--signal-setup`; сами не включаем).
//! - `mmcli -i <SIM> -J`: IMSI; `mmcli -b <канал> -J`: APN.

use serde_json::Value;

use super::info::{Info, Origin, num, plmn, text};

/// Значение по пути «modem.3gpp.operator-code»; «--» — пусто.
fn at(v: &Value, path: &str) -> Option<String> {
    let mut cur = v;
    for k in path.split('.') {
        cur = cur.get(k)?;
    }
    match cur {
        Value::String(s) => text(s),
        Value::Number(n) => Some(n.to_string()),
        Value::Array(a) => a.first().and_then(Value::as_str).and_then(text),
        _ => None,
    }
}

/// Что дальше спросить у ModemManager.
#[derive(Debug, Default, PartialEq)]
pub struct Next {
    pub sim: Option<String>,
    pub bearer: Option<String>,
}

/// Модем: оператор, MCC+MNC, технология. `None` — модема нет.
pub fn modem(json: &str) -> Option<(Info, Next)> {
    let v: Value = serde_json::from_str(json).ok()?;
    v.get("modem")?;
    let mut l = Info::new(Origin::Modem);
    l.operator = at(&v, "modem.3gpp.operator-name");
    l.plmn = at(&v, "modem.3gpp.operator-code").and_then(|p| plmn(&p));
    l.tech = at(&v, "modem.generic.access-technologies").map(|t| t.to_uppercase());
    let next = Next {
        sim: at(&v, "modem.generic.sim").filter(|p| p != "/"),
        bearer: at(&v, "modem.generic.bearers"),
    };
    Some((l, next))
}

/// Сигнал LTE из `--signal-get`.
pub fn signal(json: &str, l: &mut Info) {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return;
    };
    let f = |k: &str| at(&v, &format!("modem.signal.lte.{k}")).and_then(|s| num(&s));
    l.rsrp = f("rsrp").map(|x| x.round() as i32).or(l.rsrp);
    l.rsrq = f("rsrq").or(l.rsrq);
    l.sinr = f("snr").or(l.sinr);
}

/// IMSI из SIM.
pub fn sim(json: &str, l: &mut Info) {
    if let Ok(v) = serde_json::from_str::<Value>(json) {
        l.imsi = at(&v, "sim.properties.imsi").or(l.imsi.take());
    }
}

/// APN активного канала.
pub fn bearer(json: &str, l: &mut Info) {
    if let Ok(v) = serde_json::from_str::<Value>(json) {
        l.apn = at(&v, "bearer.properties.apn").or(l.apn.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mmcli_answers() {
        let m = r#"{"modem":{"3gpp":{"operator-code":"25001","operator-name":"MTS RUS","registration-state":"home"},"generic":{"access-technologies":["lte"],"sim":"/org/freedesktop/ModemManager1/SIM/0","bearers":["/org/freedesktop/ModemManager1/Bearer/1"],"signal-quality":{"value":"67","recent":"yes"}}}}"#;
        let (mut l, next) = modem(m).unwrap();
        assert_eq!(
            (l.operator.as_deref(), l.plmn.as_deref(), l.tech.as_deref()),
            (Some("MTS RUS"), Some("250-01"), Some("LTE"))
        );
        assert_eq!(
            next.sim.as_deref(),
            Some("/org/freedesktop/ModemManager1/SIM/0")
        );
        assert_eq!(
            next.bearer.as_deref(),
            Some("/org/freedesktop/ModemManager1/Bearer/1")
        );
        signal(
            r#"{"modem":{"signal":{"lte":{"rsrp":"-95.00","rsrq":"-11.00","snr":"7.20","rssi":"--"}}}}"#,
            &mut l,
        );
        assert_eq!(
            (l.rsrp, l.rsrq, l.sinr),
            (Some(-95), Some(-11.0), Some(7.2))
        );
        sim(
            r#"{"sim":{"properties":{"imsi":"250010000000001"}}}"#,
            &mut l,
        );
        bearer(
            r#"{"bearer":{"properties":{"apn":"internet.mts.ru"}}}"#,
            &mut l,
        );
        assert_eq!(l.imsi.as_deref(), Some("250010000000001"));
        assert_eq!(l.apn.as_deref(), Some("internet.mts.ru"));
        // Сигнал не настроен — «--», прежнее не стираем.
        signal(r#"{"modem":{"signal":{"lte":{"rsrp":"--"}}}}"#, &mut l);
        assert_eq!(l.rsrp, Some(-95));
        assert!(modem("{}").is_none());
    }
}
