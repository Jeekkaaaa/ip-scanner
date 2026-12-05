//! MAC-адрес и его свойства.

use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Mac(pub [u8; 6]);

impl Mac {
    /// Адрес из первых шести байт; `None`, если байт меньше или адрес нулевой/широковещательный.
    pub fn from_slice(bytes: &[u8]) -> Option<Self> {
        let arr: [u8; 6] = bytes.get(..6)?.try_into().ok()?;
        let mac = Mac(arr);
        (!mac.is_zero() && !mac.is_broadcast()).then_some(mac)
    }

    pub fn is_zero(&self) -> bool {
        self.0 == [0; 6]
    }

    pub fn is_broadcast(&self) -> bool {
        self.0 == [0xff; 6]
    }

    /// Локально назначенный адрес (второй бит первого байта).
    /// Так выглядят случайные MAC телефонов и ноутбуков: производителя по ним не узнать.
    pub fn is_locally_administered(&self) -> bool {
        self.0[0] & 0b10 != 0
    }

    /// Первые `bits` бит адреса как число — ключ для поиска в базе OUI.
    pub fn prefix(&self, bits: u8) -> u64 {
        let full = self
            .0
            .iter()
            .fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
        full >> (48 - u32::from(bits))
    }
}

impl fmt::Display for Mac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = self.0;
        write!(
            f,
            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            b[0], b[1], b[2], b[3], b[4], b[5]
        )
    }
}

impl FromStr for Mac {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if hex.len() != 12
            || s.chars()
                .any(|c| !(c.is_ascii_hexdigit() || matches!(c, ':' | '-' | '.')))
        {
            return Err(());
        }
        let mut out = [0u8; 6];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| ())?;
        }
        Ok(Mac(out))
    }
}

/// В JSON — строкой `AA:BB:CC:DD:EE:FF`, как её видит человек.
impl serde::Serialize for Mac {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Mac {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse()
            .map_err(|_| serde::de::Error::custom(format!("не MAC-адрес: {s}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prints() {
        let m: Mac = "bc-24-11-be-ce-1f".parse().unwrap();
        assert_eq!(m.to_string(), "BC:24:11:BE:CE:1F");
        assert!("zz:24:11:be:ce:1f".parse::<Mac>().is_err());
    }

    #[test]
    fn prefix_and_local_bit() {
        let m = Mac([0x00, 0x1B, 0xC5, 0x01, 0x23, 0x45]);
        assert_eq!(m.prefix(24), 0x001BC5);
        assert_eq!(m.prefix(36), 0x001BC5012);
        assert!(!m.is_locally_administered());
        assert!(Mac([0xDA, 0, 0, 0, 0, 1]).is_locally_administered());
        assert!(Mac::from_slice(&[0; 6]).is_none());
    }
}
