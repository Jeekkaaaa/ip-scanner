//! Файл импорта Zabbix для демо-данных: проверка формата на живом Zabbix.
//!
//! `cargo run -p scanner-core --example zabbix_yaml -- 7.0 > zbx.yaml   # вид по умолчанию — «Солнце»`

use scanner_core::layouts::Style;
use scanner_core::topology::Wiring;
use scanner_core::zabbix::{self, Options, Version};

fn main() {
    let mut args = std::env::args().skip(1);
    let version = args
        .next()
        .and_then(|v| Version::parse(&v))
        .unwrap_or_default();
    let style = args
        .next()
        .map(|s| Style::parse(&s))
        .unwrap_or(Options::default().style);
    let d = scanner_core::demo::generate(30);
    let opts = Options {
        version,
        style,
        ..Options::default()
    };
    let plan = zabbix::plan(&d.nets, &d.hosts, &Wiring::default(), &opts);
    print!("{}", zabbix::yaml(&plan, version));
}
