//! LTE с веб-страницы роутера без пароля и из метрик ядра. Без сети: на
//! входе — тела ответов.
//!
//! - Huawei HiLink: `/api/device/signal` (rsrp, rsrq, sinr, pci, cell_id —
//!   строками с единицами: «-95dBm»), `/api/net/current-plmn` (FullName, Numeric),
//!   `/api/dialup/profiles` (ApnName текущего профиля). IMSI отдаётся только
//!   после входа — его не спрашиваем.
//! - ZTE MF: `/goform/goform_get_cmd_process` с `multi_data=1`, JSON строками.
//! - Open5GS: метрики Prometheus MME — `enb_ue` (абоненты), `enb` (станции).

use super::info::{Info, Origin, num, plmn, text};

/// Поля ZTE, которые спрашиваем (много сразу роутер не любит).
pub const ZTE_FIELDS: &str = "lte_rsrp,lte_rsrq,lte_snr,lte_pci,cell_id,network_type,network_provider,rmcc,rmnc,sim_imsi,wan_apn";

/// Текст тега `<name>…</name>` (первого).
fn tag(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{name}>"))? + start;
    text(&xml[start..end])
}

/// Токен для запросов к API: `<meta name="csrf_token" content="…">` со
/// стартовой страницы, иначе `<token>` или `<TokInfo>` из ответа API.
pub fn huawei_token(body: &str) -> Option<String> {
    if let Some(p) = body.find("name=\"csrf_token\"") {
        let rest = &body[p..];
        let c = rest.find("content=\"")? + "content=\"".len();
        let end = rest[c..].find('"')? + c;
        return text(&rest[c..end]);
    }
    tag(body, "token").or_else(|| tag(body, "TokInfo"))
}

/// Ответ API — это данные, а не `<error>` (нужен вход и т. п.).
fn huawei_ok(xml: &str) -> bool {
    xml.contains("<response>") && !xml.contains("<error>")
}

/// Сигнал Huawei: RSRP, RSRQ, SINR, PCI, сота.
pub fn huawei_signal(xml: &str, l: &mut Info) -> bool {
    if !huawei_ok(xml) {
        return false;
    }
    l.rsrp = tag(xml, "rsrp").and_then(|v| num(&v)).map(|v| v as i32);
    l.rsrq = tag(xml, "rsrq").and_then(|v| num(&v));
    l.sinr = tag(xml, "sinr").and_then(|v| num(&v));
    l.pci = tag(xml, "pci").and_then(|v| v.parse().ok());
    l.cell = tag(xml, "cell_id");
    l.rsrp.is_some() || l.sinr.is_some()
}

/// Сеть Huawei: имя оператора и MCC+MNC.
pub fn huawei_plmn(xml: &str, l: &mut Info) {
    if huawei_ok(xml) {
        l.operator = tag(xml, "FullName");
        l.plmn = tag(xml, "Numeric").and_then(|n| plmn(&n));
    }
}

/// APN текущего профиля Huawei (`CurrentProfile` → `Profile` с таким `Index`).
pub fn huawei_apn(xml: &str, l: &mut Info) {
    if !huawei_ok(xml) {
        return;
    }
    let cur = tag(xml, "CurrentProfile");
    let profiles: Vec<&str> = xml.split("<Profile>").skip(1).collect();
    let pick = profiles
        .iter()
        .find(|p| cur.is_some() && tag(p, "Index") == cur)
        .or(profiles.first());
    l.apn = pick.and_then(|p| tag(p, "ApnName"));
}

/// ZTE: JSON со строками. Сота — шестнадцатеричная, PLMN — rmcc + rmnc.
pub fn zte(json: &str) -> Option<Info> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let f = |k: &str| v.get(k).and_then(|x| x.as_str()).and_then(text);
    let mut l = Info::new(Origin::Web);
    l.rsrp = f("lte_rsrp").and_then(|x| num(&x)).map(|x| x as i32);
    l.rsrq = f("lte_rsrq").and_then(|x| num(&x));
    l.sinr = f("lte_snr").and_then(|x| num(&x));
    l.pci = f("lte_pci").and_then(|x| x.parse().ok());
    l.cell = f("cell_id").map(|c| match u64::from_str_radix(&c, 16) {
        Ok(n) => n.to_string(),
        Err(_) => c,
    });
    l.tech = f("network_type");
    l.operator = f("network_provider");
    l.plmn = match (f("rmcc"), f("rmnc")) {
        (Some(c), Some(n)) => plmn(&format!("{c}{n:0>2}")),
        _ => None,
    };
    l.imsi = f("sim_imsi");
    l.apn = f("wan_apn");
    (!l.is_empty()).then_some(l)
}

/// Метрики Open5GS (MME): абоненты и станции на связи.
pub fn open5gs_metrics(body: &str) -> Option<Info> {
    let value = |name: &str| {
        body.lines()
            .filter(|l| !l.starts_with('#'))
            .find_map(|l| {
                let (k, v) = l.split_once(char::is_whitespace)?;
                let k = k.split('{').next()?;
                (k == name || k.ends_with(&format!("_{name}")))
                    .then(|| v.trim().parse::<f64>().ok())?
            })
            .map(|v| v.max(0.0) as u32)
    };
    let mut l = Info::new(Origin::Core);
    l.ues = value("enb_ue");
    l.enbs = value("enb");
    (!l.is_empty()).then_some(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huawei_signal_plmn_apn() {
        let mut l = Info::new(Origin::Web);
        let sig = "<?xml version=\"1.0\"?><response><pci>12</pci><cell_id>101</cell_id><rsrq>-9.0dB</rsrq><rsrp>-95dBm</rsrp><rssi>-67dBm</rssi><sinr>15dB</sinr></response>";
        assert!(huawei_signal(sig, &mut l));
        assert_eq!(
            (l.rsrp, l.rsrq, l.sinr, l.pci),
            (Some(-95), Some(-9.0), Some(15.0), Some(12))
        );
        assert_eq!(l.cell.as_deref(), Some("101"));
        huawei_plmn(
            "<response><FullName>MegaFon</FullName><Numeric>25002</Numeric></response>",
            &mut l,
        );
        assert_eq!(
            (l.operator.as_deref(), l.plmn.as_deref()),
            (Some("MegaFon"), Some("250-02"))
        );
        huawei_apn(
            "<response><CurrentProfile>2</CurrentProfile><Profiles><Profile><Index>1</Index><ApnName>internet</ApnName></Profile><Profile><Index>2</Index><ApnName>private.lte</ApnName></Profile></Profiles></response>",
            &mut l,
        );
        assert_eq!(l.apn.as_deref(), Some("private.lte"));
        // Нужен вход — ничего не трогаем.
        let mut e = Info::new(Origin::Web);
        assert!(!huawei_signal("<error><code>125002</code></error>", &mut e));
        assert!(e.is_empty());
    }

    #[test]
    fn huawei_tokens() {
        let page = r#"<head><meta name="csrf_token" content="abc123"/></head>"#;
        assert_eq!(huawei_token(page).as_deref(), Some("abc123"));
        let ses = "<response><SesInfo>SessionID=xyz</SesInfo><TokInfo>tok9</TokInfo></response>";
        assert_eq!(huawei_token(ses).as_deref(), Some("tok9"));
    }

    #[test]
    fn zte_json() {
        let j = r#"{"lte_rsrp":"-101","lte_rsrq":"-11","lte_snr":"6.8","lte_pci":"12","cell_id":"1A2B03","network_type":"LTE","network_provider":"Beeline","rmcc":"250","rmnc":"99","sim_imsi":"250990000000001","wan_apn":"internet.beeline.ru"}"#;
        let l = zte(j).unwrap();
        assert_eq!((l.rsrp, l.sinr, l.pci), (Some(-101), Some(6.8), Some(12)));
        assert_eq!(l.cell.as_deref(), Some("1714947"));
        assert_eq!(l.plmn.as_deref(), Some("250-99"));
        assert_eq!(l.apn.as_deref(), Some("internet.beeline.ru"));
        assert!(zte(r#"{"lte_rsrp":""}"#).is_none());
    }

    #[test]
    fn open5gs_counts() {
        let m = "# HELP enb_ue Number of UEs connected to eNodeBs\n# TYPE enb_ue gauge\nenb_ue 3\n# HELP enb eNodeBs\nenb 1\nmme_session 3\n";
        let l = open5gs_metrics(m).unwrap();
        assert_eq!((l.ues, l.enbs), (Some(3), Some(1)));
        assert!(open5gs_metrics("go_goroutines 7\n").is_none());
    }
}
