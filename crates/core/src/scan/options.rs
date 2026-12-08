//! Настройки скана, его события и отмена.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::listen;
use crate::model::Host;
use crate::pace::Pace;
use crate::ports;

/// Как проверять порты. Защита на устройствах (Defender, антивирусы, IDS)
/// считает сканом портов пачку подключений к разным портам за долю секунды.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PortMode {
    /// По одному порту с паузой, у восьми устройств сразу. Защита на устройстве
    /// видит только подключения к себе, поэтому важна пауза, а не число устройств.
    #[default]
    Quiet,
    /// Все порты разом у многих устройств: быстро, но защита может заметить.
    Fast,
    /// Без портов: только адреса, MAC, имена. Для чужих сетей.
    Off,
    /// «Без следов»: без портов, адреса вперемешку по одному с паузой 100–300 мс,
    /// в своей сети — только ARP (и сначала то, что уже есть в таблице соседей),
    /// имена — только через DNS-сервер сети. Дольше (/24 — около минуты), находит меньше.
    Stealth,
}

impl PortMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "quiet" => Some(Self::Quiet),
            "fast" => Some(Self::Fast),
            "off" => Some(Self::Off),
            "stealth" => Some(Self::Stealth),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub ports: Vec<u16>,
    pub alive_concurrency: usize,
    pub detail_concurrency: usize,
    /// Пауза между подключениями к портам одного устройства; ноль — все разом.
    pub port_gap: Duration,
    /// Режим «Без следов»: расписание запросов и тихие имена.
    pub pace: Option<Pace>,
}

/// Пауза тихого режима: 24 порта растягиваются примерно на 3,6 с.
pub const QUIET_PORT_GAP: Duration = Duration::from_millis(150);

impl ScanOptions {
    /// Добавить свои порты к стандартному списку (в режиме «без портов» — нет).
    pub fn with_extra_ports(mut self, extra: &[u16]) -> Self {
        if !self.ports.is_empty() {
            for p in extra {
                if !self.ports.contains(p) {
                    self.ports.push(*p);
                }
            }
        }
        self
    }

    pub fn new(mode: PortMode) -> Self {
        // alive_concurrency — сколько адресов ждут ответа одновременно. В тихом
        // режиме не вся подсеть разом: пачка ICMP на /24 — правило «ICMP sweep» у IDS.
        let (ports, alive_concurrency, detail_concurrency, port_gap, pace) = match mode {
            PortMode::Quiet => (ports::default_ports(), 64, 8, QUIET_PORT_GAP, None),
            PortMode::Fast => (ports::default_ports(), 256, 48, Duration::ZERO, None),
            PortMode::Off => (vec![], 256, 16, Duration::ZERO, None),
            PortMode::Stealth => (vec![], 32, 4, Duration::ZERO, Some(Pace::STEALTH)),
        };
        Self {
            ports,
            alive_concurrency,
            detail_concurrency,
            port_gap,
            pace,
        }
    }

    /// Сколько примерно займёт скан `targets` адресов; `None` — быстро, не о чем говорить.
    pub fn estimate(&self, targets: usize) -> Option<Duration> {
        self.pace
            .map(|p| p.estimate(targets) + listen::QUIET + listen::AFTER_ASK)
    }
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self::new(PortMode::default())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScanEvent {
    Started {
        total: usize,
    },
    /// Проверено адресов на «жив ли».
    Progress {
        done: usize,
        total: usize,
    },
    /// Новое устройство или новые сведения о нём (заменяет прежнюю запись по IP).
    Host(Box<Host>),
    Finished {
        found: usize,
        elapsed_ms: u64,
        cancelled: bool,
    },
}

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Ждёт отмены (проверка раз в 50 мс): для `select!` с долгим ожиданием.
    pub async fn cancelled(&self) {
        while !self.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}
