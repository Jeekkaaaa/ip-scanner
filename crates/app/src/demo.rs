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
