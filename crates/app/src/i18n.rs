//! Язык окна. Строки в .slint переводит сам Slint (`lang/en/…/ip-scanner.po`),
//! здесь — то, что собирает Rust: пункты списков, подписи в CSV и схеме, ошибки.
//! Исходный язык — русский; английский — для всех, у кого система не на русском
//! или казахском, либо по переключателю RU/EN.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// `setting`: "ru", "en" или пусто — по языку системы.
pub fn choose(setting: &str) -> &'static str {
    match setting {
        "ru" => "ru",
        "en" => "en",
        _ => {
            let sys = sys_locale::get_locale().unwrap_or_default().to_lowercase();
            if ["ru", "kk", "be", "uk"].iter().any(|l| sys.starts_with(l)) {
                "ru"
            } else {
                "en"
            }
        }
    }
}

/// Переключает и Slint, и строки Rust. Вызывать после создания окна.
pub fn apply(lang: &str) {
    let en = lang == "en";
    ENGLISH.store(en, Ordering::Relaxed);
    // У Slint «en» и пустая строка — исходный язык, если в сборке нет папки en;
    // папка есть, поэтому «en» — перевод, а русский — пустая строка.
    let _ = slint::select_bundled_translation(if en { "en" } else { "" });
}

pub fn is_en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Перевод фиксированной строки; неизвестная остаётся как есть.
pub fn t(ru: &'static str) -> &'static str {
    t_in(ru, is_en())
}

fn t_in(ru: &'static str, en: bool) -> &'static str {
    if !en {
        return ru;
    }
    match ru {
        "Файл программы новой версии" => "Program file of the new version",
        "Определять автоматически" => "Detect automatically",
        "Напрямую к подсети" => "Directly to the subnet",
        "Напрямую" => "Directly",
        "Новый коммутатор" => "New switch",
        "Новая точка доступа" => "New access point",
        "Коммутатор" => "Switch",
        "Точка доступа" => "Access point",
        "Гипервизор" => "Hypervisor",
        "Маршрутизатор" => "Router",
        "Этот компьютер" => "This computer",
        "Сервер" => "Server",
        "Хранилище" => "Storage",
        "Компьютер" => "Computer",
        "Телефон" => "Phone",
        "Принтер" => "Printer",
        "Камера" => "Camera",
        "Регистратор" => "Recorder",
        "Ядро LTE" => "LTE core",
        "Станция LTE" => "LTE station",
        "LTE-абонент" => "LTE subscriber",
        "ТВ и медиа" => "TV and media",
        "Умный дом" => "Smart home",
        "Интернет" => "Internet",
        "Неизвестно" => "Unknown",
        "добавлен вручную" => "added manually",
        "не в сети" => "offline",
        "Ещё" => "More:",
        "пустая схема" => "the map is empty",
        "схема слишком большая" => "the map is too large",
        "карта пустая" => "the map is empty",
        "таблица пустая" => "the table is empty",
        "не нашлась папка для сохранения" => "no folder to save to",
        "демо-режим: скан выключен" => "demo mode: scanning is off",
        "буфер обмена недоступен" => "clipboard is not available",
        "community длиннее 64 знаков" => "community is longer than 64 characters",
        _ => ru,
    }
}

/// Заголовок CSV на текущем языке.
pub fn csv_header() -> [&'static str; 11] {
    if is_en() {
        [
            "IP",
            "Name",
            "MAC",
            "Vendor",
            "Type",
            "Ports",
            "Latency, ms",
            "Network",
            "Virtual machine",
            "Switch port",
            "VLAN",
        ]
    } else {
        scanner_core::csv::HEADER
    }
}

/// Ошибки из ядра и действий приходят по-русски, часто с подставленным значением:
/// переводим по началу строки.
pub fn error(msg: &str) -> String {
    error_in(msg, is_en())
}

fn error_in(msg: &str, en: bool) -> String {
    if !en {
        return msg.to_string();
    }
    const PREFIXES: &[(&str, &str)] = &[
        ("не порт: ", "not a port: "),
        ("уже есть: ", "already added: "),
        ("своих портов не больше ", "custom ports, at most "),
        ("не число после «/»: ", "not a number after «/»: "),
        ("не адрес: ", "not an address: "),
        ("префикс больше 32: ", "prefix above 32: "),
        (
            "слишком большой диапазон, нужно /",
            "range too large, use /",
        ),
        (
            "имя пользователя: латиница, цифры, точка, дефис",
            "user name: Latin letters, digits, dot, dash",
        ),
        ("не найден эмулятор терминала", "no terminal emulator found"),
        ("не найден клиент RDP", "no RDP client found"),
        (
            "хранилище ключей не ответило: ",
            "the key store did not respond: ",
        ),
        (
            "регистратор не дал ссылку на поток",
            "the recorder gave no stream link",
        ),
        (
            "не найден VLC: поставьте его с videolan.org",
            "VLC not found: install it from videolan.org",
        ),
        (
            "ссылка на видео должна начинаться с rtsp://",
            "a video link must start with rtsp://",
        ),
        (
            "задайте адрес и токен Zabbix в настройках → Подключения",
            "set the Zabbix address and token in Settings → Connections",
        ),
        (
            "пока нечего отправлять: запустите скан",
            "nothing to send yet: run a scan",
        ),
        (
            "GitHub временно ограничил запросы, проверьте позже",
            "GitHub is limiting requests for now, check later",
        ),
        ("GitHub ответил ", "GitHub replied "),
        (
            "подпись списка сумм не сходится — файл не от проекта, ставить не буду",
            "the checksum list signature does not match — not from the project, not installing",
        ),
        (
            "скачанный файл не сходится с суммой выпуска — ставить не буду",
            "the downloaded file does not match the release checksum — not installing",
        ),
        (
            "не получилось записать рядом с программой ",
            "could not write next to the program ",
        ),
        (
            "новая версия на месте, но не запустилась: ",
            "the new version is in place but did not start: ",
        ),
        (
            "рядом с выбранным файлом нет ",
            "next to the chosen file there is no ",
        ),
        (
            "выбранный файл не сходится с суммой выпуска — ставить не буду",
            "the chosen file does not match the release checksum — not installing",
        ),
        (
            "выбранный файл не читается: ",
            "cannot read the chosen file: ",
        ),
        (
            "выбранный файл слишком большой",
            "the chosen file is too large",
        ),
        ("в файле версия ", "the file has version "),
        ("слишком много перенаправлений", "too many redirects"),
        ("в списке сумм нет ", "the checksum list has no "),
        ("в выпуске ", "release "),
        ("не разобрался файл ", "could not read the file "),
        ("не прочитался файл ", "could not open the file "),
        (
            "список сумм от версии ",
            "the checksum list is from version ",
        ),
        ("ответ GitHub: ", "GitHub reply: "),
        ("ответ Portainer: ", "Portainer reply: "),
        ("ответ Proxmox: ", "Proxmox reply: "),
        ("ответ Zabbix: ", "Zabbix reply: "),
        ("Portainer: нет прав на ", "Portainer: no rights to "),
        ("Proxmox: нет прав на ", "Proxmox: no rights to "),
        ("Zabbix: нет карты ", "Zabbix: no map "),
        ("не MAC-адрес: ", "not a MAC address: "),
        ("непонятная версия выпуска: ", "unclear release version: "),
        ("не HTTPS: ", "not HTTPS: "),
        ("имя сервера: ", "server name: "),
        ("порт: ", "port: "),
        ("адрес: ", "address: "),
        (
            "отпечаток сертификата сменился: сейчас ",
            "the certificate fingerprint changed: now ",
        ),
        (
            "сертификат не подтверждён цепочкой (самоподписанный?); его отпечаток SHA-256 ",
            "the certificate is not confirmed by a chain (self-signed?); its SHA-256 fingerprint ",
        ),
    ];
    for (ru, en) in PREFIXES {
        if let Some(rest) = msg.strip_prefix(ru) {
            let rest = rest
                .replace(" и меньше", " or smaller")
                .replace(
                    ". Скачайте новую версию вручную: ",
                    ". Download the new version by hand: ",
                )
                .replace(" нет файла ", " has no file ")
                .replace("(xfreerdp или remmina)", "(xfreerdp or remmina)")
                .replace(
                    " — сверьте и задайте явно",
                    " — check it and set it explicitly",
                )
                .replace(
                    " — скачайте его со страницы выпуска в ту же папку",
                    " — download it from the release page into the same folder",
                )
                .replace(", а установлена ", ", and the installed one is ")
                .replace(", а выпуск ", ", but the release is ")
                .replace(
                    " (нужна роль PVEAuditor на /)",
                    " (needs the PVEAuditor role on /)",
                )
                .replace("версии выпуска", "release version")
                .replace(" — ставить не буду", " — not installing")
                .replace(": копия в ", ": a copy is in ")
                .replace(
                    ", остальное — по умолчанию",
                    ", the rest is back to defaults",
                )
                .replace(", копию сделать не вышло: ", ", could not make a copy: ");
            return format!("{en}{rest}");
        }
    }
    // «узел:443 не ответил за 18 с», «узел: ответ 502».
    if let Some((host, rest)) = msg.split_once(" не ответил за ")
        && let Some(secs) = rest.strip_suffix(" с")
    {
        return format!("{host} did not answer in {secs} s");
    }
    if let Some((host, code)) = msg.split_once(": ответ ") {
        return format!("{host}: replied {code}");
    }
    // «Proxmox: /api2/json/… — ответ 500», «Zabbix 5.4: нужен 6.0 или новее».
    if let Some((what, code)) = msg.split_once(" — ответ ") {
        return format!("{what} — replied {code}");
    }
    if let Some(what) = msg.strip_suffix(": нужен 6.0 или новее") {
        return format!("{what}: needs 6.0 or newer");
    }
    let exact = match msg {
        "пакет не отправлен" => "the packet was not sent",
        "адрес должен начинаться с https://" => {
            "the address must start with https://"
        }
        "адрес вида https://узел или http://10.0.0.5" => {
            "an address like https://host or http://10.0.0.5"
        }
        "по HTTP — только адрес в своей сети; снаружи нужен https://" => {
            "HTTP is only for an address in your own network; outside it needs https://"
        }
        "отпечаток SHA-256 — 64 шестнадцатеричных знака" => {
            "a SHA-256 fingerprint is 64 hex digits"
        }
        "ответ слишком большой" => "the reply is too large",
        "ответ без заголовков" => "a reply without headers",
        "нет кода ответа" => "no reply code",
        "в ответе GitHub нет tag_name" => "the GitHub reply has no tag_name",
        "у файла нет папки" => "the file has no folder",
        "адрес должен начинаться с http:// или https://" => {
            "the address must start with http:// or https://"
        }
        "ключ Portainer: одна строка без пробелов (ptr_…)" => {
            "Portainer key: one line without spaces (ptr_…)"
        }
        "Portainer: ключ не подходит" => "Portainer: the key is not accepted",
        "токен Proxmox: пользователь@realm!имя=секрет" => {
            "Proxmox token: user@realm!name=secret"
        }
        "Proxmox: токен не подходит" => "Proxmox: the token is not accepted",
        "токен Zabbix: одна строка (Users → API tokens)" => {
            "Zabbix token: one line (Users → API tokens)"
        }
        "обрезанный ответ" | "размер куска" => "a cut-off reply",
        _ => return t_dyn(msg, en),
    };
    exact.into()
}

fn t_dyn(msg: &str, en: bool) -> String {
    // Строки из `t` пришли сюда как String: сверяем по значению.
    for ru in [
        "пустая схема",
        "схема слишком большая",
        "карта пустая",
        "таблица пустая",
        "не нашлась папка для сохранения",
        "демо-режим: скан выключен",
        "буфер обмена недоступен",
        "community длиннее 64 знаков",
    ] {
        if msg == ru {
            return t_in(ru, en).to_string();
        }
    }
    msg.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_with_values() {
        assert_eq!(error_in("не порт: http", true), "not a port: http");
        assert_eq!(
            error_in("слишком большой диапазон, нужно /16 и меньше", true),
            "range too large, use /16 or smaller"
        );
        assert_eq!(t_in("Новый коммутатор", true), "New switch");
        assert_eq!(error_in("карта пустая", true), "the map is empty");
        assert_eq!(error_in("не порт: http", false), "не порт: http");
        assert_eq!(
            error_in("api.github.com:443 не ответил за 18 с", true),
            "api.github.com:443 did not answer in 18 s"
        );
        assert_eq!(
            error_in("objects.githubusercontent.com: ответ 502", true),
            "objects.githubusercontent.com: replied 502"
        );
        assert_eq!(error_in("обрезанный ответ", true), "a cut-off reply");
        assert_eq!(
            error_in("Proxmox: /api2/json/cluster/resources — ответ 500", true),
            "Proxmox: /api2/json/cluster/resources — replied 500"
        );
        assert_eq!(
            error_in(
                "Proxmox: нет прав на /nodes (нужна роль PVEAuditor на /)",
                true
            ),
            "Proxmox: no rights to /nodes (needs the PVEAuditor role on /)"
        );
        assert_eq!(
            error_in("Zabbix 5.4: нужен 6.0 или новее", true),
            "Zabbix 5.4: needs 6.0 or newer"
        );
        assert_eq!(
            error_in(
                "список сумм от версии 0.2.8, а выпуск 0.3.0 — ставить не буду",
                true
            ),
            "the checksum list is from version 0.2.8, but the release is 0.3.0 — not installing"
        );
        assert_eq!(
            error_in("в списке сумм нет версии выпуска — ставить не буду", true),
            "the checksum list has no release version — not installing"
        );
        assert_eq!(
            error_in(
                "не разобрался файл ip-scanner.json: копия в ip-scanner.json.bak, остальное — по умолчанию",
                true
            ),
            "could not read the file ip-scanner.json: a copy is in ip-scanner.json.bak, the rest is back to defaults"
        );
    }
}
