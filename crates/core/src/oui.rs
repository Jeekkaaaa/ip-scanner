//! Производитель по MAC. База встроена в программу (data/oui.tsv, реестр IEEE).

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::mac::Mac;

static RAW: &str = include_str!("../../../data/oui.tsv");

struct Db {
    /// Ключ — (длина префикса в битах, префикс).
    map: HashMap<(u8, u64), &'static str>,
}

fn db() -> &'static Db {
    static DB: OnceLock<Db> = OnceLock::new();
    DB.get_or_init(|| {
        let mut map = HashMap::with_capacity(60_000);
        for line in RAW.lines().filter(|l| !l.starts_with('#')) {
            let mut it = line.splitn(3, '\t');
            let (Some(prefix), Some(bits), Some(name)) = (it.next(), it.next(), it.next()) else {
                continue;
            };
            let (Ok(prefix), Ok(bits)) = (u64::from_str_radix(prefix, 16), bits.parse::<u8>())
            else {
                continue;
            };
            map.insert((bits, prefix), name);
        }
        Db { map }
    })
}

/// Сначала самые узкие блоки (MA-S /36, MA-M /28), потом обычный /24.
pub fn vendor(mac: &Mac) -> Option<&'static str> {
    if mac.is_locally_administered() {
        return None;
    }
    let db = db();
    [36u8, 28, 24]
        .iter()
        .find_map(|bits| db.map.get(&(*bits, mac.prefix(*bits))).copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_known_vendor() {
        // 00:11:32 — Synology
        let m = Mac([0x00, 0x11, 0x32, 0xAA, 0xBB, 0xCC]);
        assert_eq!(vendor(&m), Some("Synology"));
    }

    #[test]
    fn hides_random_mac() {
        assert_eq!(vendor(&Mac([0x02, 0x11, 0x32, 0, 0, 1])), None);
    }
}
