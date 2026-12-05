//! Демо-данные для проверки скорости таблицы и карты без настоящей сети:
//! `ip-scanner --demo 5000`. Скан в демо-режиме выключен.

pub use scanner_core::demo::{Demo, generate};

pub fn from_args() -> Option<Demo> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--demo" {
            let n = args.next().and_then(|v| v.parse().ok()).unwrap_or(500);
            return Some(generate(n));
        }
    }
    None
}
