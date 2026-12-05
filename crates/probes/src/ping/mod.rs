//! Эхо-запрос ICMP.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::Pinger;

#[cfg(not(windows))]
mod unix;
#[cfg(not(windows))]
pub use self::unix::Pinger;

use std::time::Duration;

pub const TIMEOUT: Duration = Duration::from_millis(900);
