//! Системная часть сканера. Всё, что зависит от ОС, живёт здесь за
//! трейтом [`scanner_core::Probes`]; ядро о платформе не знает.
//!
//! Windows: ping через IcmpSendEcho и ARP через ResolveIpNetEntry2 —
//! оба работают без прав администратора и без Npcap.
//! Linux: ping через ICMP-сокет, MAC — из таблицы соседей ядра.

mod arp;
mod banner;
pub mod camsnap;
pub mod http_auth;
pub mod https;
mod interfaces;
mod listen;
pub mod lte;
pub mod modem;
mod names;
mod netbios;
mod onvif;
mod ping;
pub mod portainer;
mod ports;
pub mod pve;
pub mod recorder;
mod snmp;
mod system;
pub mod update;
pub mod zabbix;

pub use interfaces::list_networks;
pub use system::SystemProbes;
