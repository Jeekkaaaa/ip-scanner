//! JSON-RPC к Zabbix: версия, что уже есть, импорт файла и дашборд с картой.
//! Решения (что добавить, что не трогать) — в `scanner_core::zabbix::sync`.

use std::collections::HashSet;
use std::time::Duration;

use std::net::Ipv4Addr;

use scanner_core::zabbix::links;
use scanner_core::zabbix::sync::{self, Existing};
use scanner_core::zabbix::{Auth, Version};
use serde_json::{Value, json};

use crate::https::{self, Endpoint};

/// Адрес Zabbix (`https://zbx` или `http://10.0.0.50/zabbix`) и токен API.
#[derive(Clone)]
pub struct Access {
    pub endpoint: Endpoint,
    /// Путь до веб-интерфейса: `/zabbix` или пусто.
    pub path: String,
    pub token: String,
}

impl Access {
    pub fn new(url: &str, token: &str, pin: Option<[u8; 32]>) -> Result<Self, String> {
        let token = token.trim().to_string();
        if token.is_empty() || token.contains(char::is_whitespace) {
            return Err("токен Zabbix: одна строка (Users → API tokens)".into());
        }
        let (endpoint, path) = Endpoint::parse_api(&web_root(url), pin)?;
        Ok(Self {
            endpoint,
            path,
            token,
        })
    }

    /// Токен пойдёт открытым текстом (HTTP в своей сети).
    pub fn plain(&self) -> bool {
        !self.endpoint.tls
    }
}

/// Корень веб-интерфейса из того, что вставили: ссылку из браузера
/// (`…/zabbix/zabbix.php?action=dashboard.view`) сводим к `…/zabbix`.
pub fn web_root(url: &str) -> String {
    let url = url.trim();
    let url = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .trim_end_matches('/');
    match url.rsplit_once('/') {
        Some((head, last)) if last.ends_with(".php") && head.contains("://") => head.to_string(),
        _ => url.to_string(),
    }
}

/// Что известно о Zabbix перед отправкой.
#[derive(Clone, Debug)]
pub struct State {
    pub version: String,
    pub format: Version,
    pub existing: Vec<Existing>,
    pub templates: HashSet<String>,
    /// Карта с таким именем уже есть: выгрузка её перезапишет.
    pub map_exists: bool,
    /// Адрес сервера Zabbix (по адресу веб-интерфейса), если удалось узнать.
    pub server: Option<Ipv4Addr>,
}

async fn call(
    a: &Access,
    auth: Option<Auth>,
    method: &str,
    params: Value,
    long: bool,
) -> Result<Value, String> {
    let mut body = json!({"jsonrpc": "2.0", "method": method, "params": params, "id": 1});
    let bearer = format!("Bearer {}", a.token);
    let mut headers = vec![("Content-Type", "application/json-rpc")];
    match auth {
        Some(Auth::Bearer) => headers.push(("Authorization", bearer.as_str())),
        Some(Auth::Field) => body["auth"] = json!(a.token),
        None => {}
    }
    let bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
    let timeout = Duration::from_secs(if long { 120 } else { 15 });
    let path = format!("{}/api_jsonrpc.php", a.path);
    let (code, resp) =
        https::request(&a.endpoint, "POST", &path, &headers, Some(&bytes), timeout).await?;
    if code != 200 {
        return Err(format!("Zabbix: {path} — ответ {code}"));
    }
    let v: Value = serde_json::from_slice(&resp).map_err(|e| format!("ответ Zabbix: {e}"))?;
    if let Some(e) = v.get("error") {
        let data = e.get("data").and_then(Value::as_str).unwrap_or("");
        let msg = e.get("message").and_then(Value::as_str).unwrap_or("");
        return Err(format!("Zabbix: {msg} {data}").trim().to_string());
    }
    Ok(v["result"].clone())
}

/// Версия (без токена), узлы, шаблоны и есть ли карта `map_name`.
pub async fn state(a: &Access, map_name: &str) -> Result<State, String> {
    let version = call(a, None, "apiinfo.version", json!({}), false)
        .await?
        .as_str()
        .unwrap_or("")
        .to_string();
    let format =
        Version::from_api(&version).ok_or(format!("Zabbix {version}: нужен 6.0 или новее"))?;
    let auth = Some(format.auth());
    let hosts = call(
        a,
        auth,
        "host.get",
        json!({"output": ["hostid", "host", "name"], "selectInterfaces": ["ip"], "selectTags": "extend"}),
        false,
    )
    .await?;
    let templates = call(a, auth, "template.get", json!({"output": ["name"]}), false)
        .await?
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|t| t.get("name")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let maps = call(
        a,
        auth,
        "map.get",
        json!({"output": ["sysmapid"], "filter": {"name": map_name}}),
        false,
    )
    .await?;
    Ok(State {
        version,
        format,
        existing: sync::parse_hosts(&hosts),
        templates,
        map_exists: maps.as_array().is_some_and(|l| !l.is_empty()),
        server: server_ip(&a.endpoint).await,
    })
}

/// Адрес сервера: из адреса веб-интерфейса, имя — через DNS (2 с).
async fn server_ip(e: &Endpoint) -> Option<Ipv4Addr> {
    if let Ok(ip) = e.host.parse() {
        return Some(ip);
    }
    let lookup = tokio::net::lookup_host((e.host.as_str(), e.port));
    let addrs = tokio::time::timeout(Duration::from_secs(2), lookup)
        .await
        .ok()?
        .ok()?;
    addrs.into_iter().find_map(|a| match a.ip() {
        std::net::IpAddr::V4(v4) => Some(v4),
        _ => None,
    })
}

/// Окрасить связи карты по триггерам «Link down» портов коммутатора: сколько
/// связей получили триггер. Триггеров ещё нет (Zabbix не нашёл порты) — ноль.
pub async fn color_links(a: &Access, format: Version, map_name: &str) -> Result<usize, String> {
    let auth = Some(format.auth());
    let maps = call(
        a,
        auth,
        "map.get",
        json!({"output": ["sysmapid"], "filter": {"name": map_name},
            "selectSelements": ["selementid", "elementtype", "elements"],
            "selectLinks": "extend"}),
        false,
    )
    .await?;
    let Some(map) = maps.get(0) else {
        return Ok(0);
    };
    let hosts = links::link_hosts(map);
    if hosts.is_empty() {
        return Ok(0);
    }
    let found = call(
        a,
        auth,
        "trigger.get",
        json!({"output": ["triggerid", "description"], "hostids": hosts,
            "selectHosts": ["hostid"], "search": {"description": "Link down"},
            "expandDescription": true}),
        false,
    )
    .await?;
    let triggers = links::parse_triggers(&found);
    let Some((links, n)) = links::colored(map, &triggers) else {
        return Ok(0);
    };
    let id = map.get("sysmapid").cloned().unwrap_or_default();
    call(
        a,
        auth,
        "map.update",
        json!({"sysmapid": id, "links": links}),
        false,
    )
    .await?;
    Ok(n)
}

/// Импорт файла: группы, узлы (новые и свои), карта.
pub async fn import(a: &Access, format: Version, yaml: &str) -> Result<(), String> {
    let groups = format.groups_key();
    let rules = json!({
        groups: {"createMissing": true, "updateExisting": true},
        "hosts": {"createMissing": true, "updateExisting": true},
        "templateLinkage": {"createMissing": true},
        "maps": {"createMissing": true, "updateExisting": true}
    });
    call(
        a,
        Some(format.auth()),
        "configuration.import",
        json!({"format": "yaml", "rules": rules, "source": yaml}),
        true,
    )
    .await
    .map(|_| ())
}

/// Дашборд с картой во всю ширину: у экрана карты масштаба нет, а виджет
/// вписывает её целиком. Есть — обновляем, нет — создаём.
pub async fn dashboard(a: &Access, format: Version, map_name: &str) -> Result<(), String> {
    let auth = Some(format.auth());
    let maps = call(
        a,
        auth,
        "map.get",
        json!({"output": ["sysmapid"], "filter": {"name": map_name}}),
        false,
    )
    .await?;
    let Some(mapid) = maps.pointer("/0/sysmapid").and_then(Value::as_str) else {
        return Err(format!("Zabbix: нет карты «{map_name}»"));
    };
    let pages = json!([{"widgets": [{
        "type": "map", "name": map_name, "x": 0, "y": 0, "width": 72, "height": 14,
        "fields": [{"type": 8, "name": "sysmapid.0", "value": mapid}]
    }]}]);
    let found = call(
        a,
        auth,
        "dashboard.get",
        json!({"output": ["dashboardid"], "filter": {"name": map_name}}),
        false,
    )
    .await?;
    match found.pointer("/0/dashboardid").and_then(Value::as_str) {
        Some(id) => {
            call(
                a,
                auth,
                "dashboard.update",
                json!({"dashboardid": id, "pages": pages}),
                false,
            )
            .await
        }
        None => {
            call(
                a,
                auth,
                "dashboard.create",
                json!({"name": map_name, "display_period": 30, "auto_start": 0, "pages": pages}),
                false,
            )
            .await
        }
    }
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::web_root;

    #[test]
    fn browser_link_to_root() {
        assert_eq!(
            web_root("http://10.0.0.50/zabbix/zabbix.php?action=dashboard.view&dashboardid=1"),
            "http://10.0.0.50/zabbix"
        );
        assert_eq!(web_root("https://zbx.lan/index.php"), "https://zbx.lan");
        assert_eq!(
            web_root("https://zbx.lan/api_jsonrpc.php"),
            "https://zbx.lan"
        );
        assert_eq!(
            web_root(" http://10.0.0.50/zabbix/ "),
            "http://10.0.0.50/zabbix"
        );
        assert_eq!(web_root("https://zbx.lan"), "https://zbx.lan");
    }
}
