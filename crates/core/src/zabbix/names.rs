//! Имена для Zabbix: техническое имя узла и устойчивые UUID.

use std::fmt::Write;

/// Техническое имя Zabbix допускает только латиницу, цифры, «.», «-», «_» и
/// пробел: кириллицу пишем латиницей, прочее — «_».
pub fn tech_name(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let Some(t) = translit(lower) else {
            out.push(if c.is_ascii_alphanumeric() || ".-_ ".contains(c) {
                c
            } else {
                '_'
            });
            continue;
        };
        if c.is_uppercase() {
            let mut it = t.chars();
            if let Some(f) = it.next() {
                out.extend(f.to_uppercase());
                out.push_str(it.as_str());
            }
        } else {
            out.push_str(t);
        }
    }
    out.trim().chars().take(128).collect()
}

fn translit(c: char) -> Option<&'static str> {
    Some(match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' | 'ё' | 'э' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "sch",
        'ы' => "y",
        'ю' => "yu",
        'я' => "ya",
        'ъ' | 'ь' => "",
        _ => return None,
    })
}

/// Устойчивый UUID группы по имени: при повторном импорте Zabbix узнаёт свою.
pub fn uuid(s: &str) -> String {
    let mut out = String::new();
    for round in 0u32..4 {
        let mut x: u32 = 0x811c_9dc5 ^ round;
        for b in s.bytes().chain(round.to_le_bytes()) {
            x ^= u32::from(b);
            x = x.wrapping_mul(0x0100_0193);
        }
        let _ = write!(out, "{x:08x}");
    }
    // Zabbix принимает только UUID версии 4 (32 знака без дефисов): 13-й знак — «4»,
    // 17-й — один из 8, 9, a, b. Иначе импорт: «UUIDv4 is expected».
    let mut b: Vec<u8> = out.into_bytes();
    b[12] = b'4';
    b[16] = b"89ab"[(b[16] as usize) % 4];
    String::from_utf8(b).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(tech_name("Запись к мастеру | x"), "Zapis k masteru _ x");
        assert_eq!(tech_name("Щука"), "Schuka");
        assert_eq!(uuid("Сканер/Камеры"), uuid("Сканер/Камеры"));
        assert_ne!(uuid("a"), uuid("b"));
        let u = uuid("a");
        assert_eq!(u.len(), 32);
        assert_eq!(&u[12..13], "4");
        assert!("89ab".contains(&u[16..17]));
        assert!(u.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
