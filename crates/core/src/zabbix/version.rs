//! Версии Zabbix, которые понимаем. Поддерживаем 6.0 LTS и новее: 5.x уже без
//! поддержки у самого Zabbix, а шаблоны там называются иначе
//! («Template Module ICMP Ping»).
//!
//! Чем версии отличаются для нас:
//! - 6.0 — группы в файле импорта лежат под `groups`, с 6.2 — под `host_groups`
//!   (группы шаблонов отделили);
//! - API: 6.0–6.2 принимают ключ только полем `auth` в теле запроса,
//!   6.4–7.0 — и полем, и заголовком `Authorization: Bearer`, с 7.2 — только
//!   заголовком;
//! - карта: с 7.4 у элемента карты обязательно поле `zindex` (до 7.4 его нет вовсе),
//!   а связь пишется по-новому — тип линии именем (`SINGLE_LINE`), без `linktriggers`;
//! - 8.0 — на новой установке доступ к API у ролей выключен, роли владельца
//!   токена нужен явный список методов.

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum Version {
    #[serde(rename = "6.0")]
    V60,
    #[serde(rename = "6.2")]
    V62,
    #[serde(rename = "6.4")]
    V64,
    #[default]
    #[serde(rename = "7.0")]
    V70,
    #[serde(rename = "7.2")]
    V72,
    #[serde(rename = "7.4")]
    V74,
    #[serde(rename = "8.0")]
    V80,
}

pub const ALL: [Version; 7] = [
    Version::V60,
    Version::V62,
    Version::V64,
    Version::V70,
    Version::V72,
    Version::V74,
    Version::V80,
];

/// Как передавать ключ API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth {
    /// Поле `auth` в теле запроса.
    Field,
    /// Заголовок `Authorization: Bearer`.
    Bearer,
}

impl Version {
    /// Строка версии в файле импорта.
    pub fn key(self) -> &'static str {
        match self {
            Self::V60 => "6.0",
            Self::V62 => "6.2",
            Self::V64 => "6.4",
            Self::V70 => "7.0",
            Self::V72 => "7.2",
            Self::V74 => "7.4",
            Self::V80 => "8.0",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        ALL.into_iter().find(|v| v.key() == s)
    }

    /// Версия по ответу `apiinfo.version` («7.0.5», «8.0.0rc1»). Промежуточные
    /// и будущие выпуски сводим к ближайшей известной снизу: формат файла
    /// новые версии читают старый. Ниже 6.0 — `None`.
    pub fn from_api(s: &str) -> Option<Self> {
        let mut it = s.trim().split('.');
        let major: u32 = it.next()?.parse().ok()?;
        let minor: u32 = it
            .next()
            .map(|m| {
                m.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
            })
            .and_then(|m| m.parse().ok())
            .unwrap_or(0);
        ALL.into_iter().rev().find(|v| v.number() <= (major, minor))
    }

    fn number(self) -> (u32, u32) {
        let (a, b) = self.key().split_once('.').unwrap_or(("0", "0"));
        (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
    }

    /// Ключ раздела групп узлов в файле импорта.
    pub fn groups_key(self) -> &'static str {
        if self == Self::V60 {
            "groups"
        } else {
            "host_groups"
        }
    }

    /// Как отправлять ключ API. Заголовок умеют все с 6.4, поле убрали в 7.2.
    pub fn auth(self) -> Auth {
        if self >= Self::V64 {
            Auth::Bearer
        } else {
            Auth::Field
        }
    }

    /// У элемента карты есть поле `zindex` (обязательное с 7.4, раньше — лишнее).
    pub fn map_zindex(self) -> bool {
        self >= Self::V74
    }

    /// Связь карты в записи 7.4+: тип линии именем, `linktriggers` только для связей по триггеру.
    pub fn map_links_named(self) -> bool {
        self >= Self::V74
    }

    /// Долгосрочная поддержка у самого Zabbix.
    pub fn lts(self) -> bool {
        matches!(self, Self::V60 | Self::V70 | Self::V80)
    }

    /// Подсказка человеку перед подключением: что проверить в Zabbix.
    pub fn api_note(self) -> Option<&'static str> {
        (self >= Self::V80).then_some(
            "В Zabbix 8.0 доступ к API у новых ролей выключен: включите его у роли \
             владельца токена и разрешите методы, которые вызывает сканер.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_from_api_and_format() {
        assert_eq!(Version::from_api("7.0.5"), Some(Version::V70));
        assert_eq!(Version::from_api("7.3.1"), Some(Version::V72));
        assert_eq!(Version::from_api("8.0.0rc1"), Some(Version::V80));
        assert_eq!(Version::from_api("8.2.0"), Some(Version::V80));
        assert_eq!(Version::from_api("5.4.12"), None);
        assert_eq!(Version::from_api("мусор"), None);
        assert_eq!(Version::V60.groups_key(), "groups");
        assert_eq!(Version::V62.groups_key(), "host_groups");
        assert_eq!(Version::V62.auth(), Auth::Field);
        assert_eq!(Version::V64.auth(), Auth::Bearer);
        assert_eq!(Version::parse("7.4"), Some(Version::V74));
        assert!(ALL.iter().all(|v| Version::parse(v.key()) == Some(*v)));
        assert!(Version::V80.lts() && !Version::V74.lts());
        assert!(Version::V74.map_zindex() && !Version::V72.map_zindex());
    }
}
