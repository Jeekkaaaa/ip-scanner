//! LTE-модем в самом компьютере: Linux — ModemManager, Windows — Mobile
//! Broadband. Только чтение. Разбор ответов — в `scanner_core::lte`.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::local;
#[cfg(windows)]
pub use windows::local;

/// На macOS модем не спрашиваем.
#[cfg(not(any(target_os = "linux", windows)))]
pub async fn local() -> Option<scanner_core::lte::Info> {
    None
}
