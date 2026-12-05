//! Темп скана «Без следов»: адреса вперемешку, запросы по одному с паузой со
//! случайным разбросом. Ответы ждутся параллельно — защита видит редкие одиночные
//! запросы, а /24 укладывается примерно в минуту.
//!
//! Криптостойкость не нужна — только чтобы порядок и паузы не были ровными.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    /// Пауза между запросами: случайная в этих пределах.
    pub gap_min: Duration,
    pub gap_max: Duration,
    /// 0 — от времени; иначе — повторяемо (для тестов).
    pub seed: u64,
}

impl Pace {
    pub const STEALTH: Pace = Pace {
        gap_min: Duration::from_millis(100),
        gap_max: Duration::from_millis(300),
        seed: 0,
    };

    /// Когда отправить каждый из `n` запросов, от начала скана.
    pub fn schedule(&self, n: usize, rng: &mut Rng) -> Vec<Duration> {
        let span = self.gap_max.saturating_sub(self.gap_min).as_millis() as u64;
        let mut at = Duration::ZERO;
        (0..n)
            .map(|i| {
                if i > 0 {
                    at += self.gap_min + Duration::from_millis(rng.below(span + 1));
                }
                at
            })
            .collect()
    }

    /// Сколько примерно займёт `n` запросов (плюс ожидание последнего ответа).
    pub fn estimate(&self, n: usize) -> Duration {
        let avg = (self.gap_min + self.gap_max) / 2;
        avg * n.saturating_sub(1) as u32 + Duration::from_millis(1500)
    }
}

/// xorshift64*.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let s = if seed == 0 {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9e37_79b9_7f4a_7c15)
        } else {
            seed
        };
        Self(s | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// Число от 0 до `n - 1` (0 при `n == 0`).
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next_u64() % n }
    }

    /// Перемешать (Фишер — Йетс).
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            v.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_is_spaced_and_random() {
        let p = Pace::STEALTH;
        let mut rng = Rng::new(42);
        let s = p.schedule(254, &mut rng);
        assert_eq!(s[0], Duration::ZERO);
        let gaps: Vec<Duration> = s.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().all(|g| *g >= p.gap_min && *g <= p.gap_max));
        assert!(gaps.iter().any(|g| *g != gaps[0]), "паузы не одинаковые");
        // /24 — около минуты.
        let e = p.estimate(254);
        assert!(
            e > Duration::from_secs(40) && e < Duration::from_secs(80),
            "{e:?}"
        );
    }

    #[test]
    fn shuffle_keeps_items() {
        let mut v: Vec<u32> = (0..100).collect();
        Rng::new(7).shuffle(&mut v);
        assert_ne!(v, (0..100).collect::<Vec<_>>());
        let mut s = v.clone();
        s.sort();
        assert_eq!(s, (0..100).collect::<Vec<_>>());
    }
}
