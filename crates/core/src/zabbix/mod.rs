//! Выгрузка в Zabbix: что завести и как. Исходим из голого Zabbix — группы
//! создаём сами, шаблоны берём только из стандартной поставки и только когда
//! они будут работать. Секреты в план не попадают: макросы доступа пустые,
//! значения передаёт API-клиент отдельно и только с разрешения человека.
//!
//! Здесь только решения и файл импорта; сеть — в `scanner-probes`.
//!
//! - `version` — какие версии Zabbix понимаем и чем они отличаются;
//! - `templates` — шаблоны стандартной поставки и иконки карты;
//! - `names` — техническое имя узла и устойчивые UUID;
//! - `plan` — какие узлы, группы, теги и инвентарь заводить;
//! - `map` — карта по выбранной раскладке;
//! - `yaml` — файл импорта под выбранную версию;
//! - `docker` — группа «Контейнеры Docker» из Portainer;
//! - `reach` — до каких сетей сервер Zabbix, похоже, не достаёт;
//! - `links` — окраска связей карты по триггерам портов коммутатора.

pub mod docker;
pub mod links;
mod map;
mod names;
mod plan;
pub mod reach;
pub mod sync;
mod templates;
pub mod version;
mod yaml;

use std::collections::HashSet;
use std::net::Ipv4Addr;

use crate::category::{self, Category};
use crate::layouts::Style;

pub use names::{tech_name, uuid};
pub use plan::plan;
pub use templates::{ICMP, TemplateUse, templates};
pub use version::{Auth, Version};
pub use yaml::yaml;

#[derive(Clone, Debug)]
pub struct Options {
    pub version: Version,
    pub categories: HashSet<Category>,
    pub map: bool,
    pub map_name: String,
    pub style: Style,
    /// Окружения Portainer для группы «Контейнеры Docker»; пусто — группы нет.
    pub docker: Vec<crate::docker::Env>,
    /// Сети (id), которые не выгружаем: сервер Zabbix до них не достаёт.
    pub skip_nets: HashSet<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            version: Version::default(),
            categories: category::ALL
                .into_iter()
                .filter(|c| c.monitored_by_default())
                .collect(),
            map: true,
            map_name: "Сеть — ip-scanner".into(),
            // Zabbix проводит связи прямыми — «Солнце» под это и сделано. Окно
            // передаёт вид, выбранный на карте.
            style: Style::Sun,
            docker: Vec::new(),
            skip_nets: HashSet::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Interface {
    Snmp,
    Agent,
}

#[derive(Clone, Debug)]
pub struct HostPlan {
    /// Техническое имя Zabbix: латиница, цифры, «.», «-», «_», пробел.
    pub host: String,
    /// Видимое имя: как в программе.
    pub name: String,
    pub ip: Ipv4Addr,
    pub key: String,
    pub category: Category,
    pub groups: Vec<String>,
    pub templates: Vec<TemplateUse>,
    /// Интерфейсы узла: SNMP — если есть SNMP-шаблон, агент — если есть шаблон агента
    /// или больше ничего нет (ICMP Ping и HTTP-шаблонам нужен хоть какой-то интерфейс).
    pub interfaces: Vec<Interface>,
    pub tags: Vec<(String, String)>,
    pub inventory: Vec<(&'static str, String)>,
    /// Контейнер Docker: узел учёта без интерфейса, не на карте; `ip` — его хост.
    pub container: bool,
}

#[derive(Clone, Debug)]
pub struct MapElement {
    pub host: String,
    pub x: i32,
    pub y: i32,
    pub icon: &'static str,
    /// Есть своё имя: подпись «имя, ниже IP»; без имени — только IP.
    pub named: bool,
    /// Не узел, а картинка с подписью (подсеть): `host` пустой.
    pub image: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MapLink {
    pub a: usize,
    pub b: usize,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct MapPlan {
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub elements: Vec<MapElement>,
    pub links: Vec<MapLink>,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub groups: Vec<String>,
    pub hosts: Vec<HostPlan>,
    pub map: Option<MapPlan>,
}

impl Plan {
    /// Сколько узлов ждут пароля или токена.
    pub fn waiting_secrets(&self) -> usize {
        self.hosts
            .iter()
            .filter(|h| h.templates.iter().any(|t| t.needs_secret))
            .count()
    }
}
