//! Таблица соседей и ARP-запросы в своём сегменте.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::{neighbors, resolve};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use self::linux::{neighbors, resolve};

#[cfg(not(any(windows, target_os = "linux")))]
mod other {
    use scanner_core::Mac;
    use std::net::Ipv4Addr;

    pub async fn neighbors() -> Vec<scanner_core::Neighbor> {
        vec![]
    }

    pub async fn resolve(_ip: Ipv4Addr, _if_index: u32) -> Option<Mac> {
        None
    }
}
#[cfg(not(any(windows, target_os = "linux")))]
pub use other::{neighbors, resolve};
