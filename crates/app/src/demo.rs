//! Демо-данные для проверки скорости таблицы и карты без настоящей сети:
//! `ip-scanner --demo 5000`. Скан в демо-режиме выключен.

pub use scanner_core::demo::{Demo, generate};

use scanner_core::Host;
use scanner_core::journal::{Event, Journal, What};

/// Несколько дней журнала из демо-устройств: в демо сканов нет, а раздел показать надо.
pub fn journal(hosts: &[Host], now: i64) -> Journal {
    // Какое по счёту устройство, что с ним, сколько минут назад.
    const LOG: &[(usize, What, i64)] = &[
        (7, What::New, 6 * 1440 + 200),
        (12, What::Gone, 6 * 1440 + 200),
        (12, What::Back, 5 * 1440 + 35),
        (21, What::Moved, 3 * 1440 + 310),
        (16, What::New, 3 * 1440 + 310),
        (30, What::Gone, 1440 + 90),
        (10, What::Gone, 1440 + 90),
        (25, What::Moved, 1440 + 15),
        (10, What::Back, 14),
        (34, What::New, 14),
        (18, What::New, 14),
    ];
    let event = |&(i, what, ago): &(usize, What, i64)| {
        let h = hosts.get(i)?;
        let [a, b, c, d] = h.ip.octets();
        Some(Event {
            at: now - ago * 60,
            what,
            key: h.key(),
            ip: h.ip,
            was: (what == What::Moved).then(|| [a, b, c, d ^ 0x40].into()),
            name: h.display_name().map(str::to_owned),
            vendor: h.vendor.clone(),
            kind: h.kind,
        })
    };
    Journal {
        events: LOG.iter().filter_map(event).collect(),
    }
}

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

/// Кадр демо-камеры: небо, земля и «машина», которая едет со временем —
/// видно, что кадры обновляются. Оттенок — от адреса камеры.
pub(crate) fn camera_frame(ip: std::net::Ipv4Addr, now: i64) -> crate::controller::cams::Frame {
    const W: usize = 640;
    const H: usize = 360;
    let seed = ip.octets()[3] as usize;
    let horizon = H * (45 + seed % 20) / 100;
    let car_x = ((now as usize * 37 + seed * 53) % (W + 120)) as isize - 120;
    let mut rgb = Vec::with_capacity(W * H * 3);
    for y in 0..H {
        for x in 0..W {
            let in_car = (x as isize) >= car_x
                && (x as isize) < car_x + 110
                && y > horizon + 40
                && y < horizon + 85;
            let px: [u8; 3] = if in_car {
                [200, 60 + (seed * 7 % 120) as u8, 50]
            } else if y < horizon {
                let t = (y * 90 / horizon) as u8;
                [40 + t / 2, 70 + t / 2, 110 + t]
            } else {
                let n = ((x * 7 + y * 13 + seed) % 17) as u8;
                [52 + n, 60 + n, 48 + n]
            };
            rgb.extend_from_slice(&px);
        }
    }
    crate::controller::cams::frame(W, H, rgb)
}
