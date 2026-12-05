//! IcmpSendEcho: системный ping Windows, прав администратора не нужно.
//! Вызов блокирующий, поэтому уходит в пул блокирующих потоков tokio.

use std::ffi::c_void;
use std::net::Ipv4Addr;

use scanner_core::PingReply;
use windows::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
};

use super::TIMEOUT;

const IP_SUCCESS: u32 = 0;

#[derive(Default)]
pub struct Pinger;

impl Pinger {
    pub fn new() -> Self {
        Self
    }

    pub async fn ping(&self, ip: Ipv4Addr) -> Option<PingReply> {
        tokio::task::spawn_blocking(move || ping_blocking(ip))
            .await
            .ok()
            .flatten()
    }
}

fn ping_blocking(ip: Ipv4Addr) -> Option<PingReply> {
    let payload = *b"ip-scanner-ping!";
    // Ответ + данные + запас под ICMP-ошибку, как требует документация.
    let mut reply = vec![0u8; size_of::<ICMP_ECHO_REPLY>() + payload.len() + 8 + 64];
    unsafe {
        let handle = IcmpCreateFile().ok()?;
        let n = IcmpSendEcho(
            handle,
            u32::from_ne_bytes(ip.octets()),
            payload.as_ptr() as *const c_void,
            payload.len() as u16,
            None,
            reply.as_mut_ptr() as *mut c_void,
            reply.len() as u32,
            TIMEOUT.as_millis() as u32,
        );
        let _ = IcmpCloseHandle(handle);
        if n == 0 {
            return None;
        }
        let r = std::ptr::read_unaligned(reply.as_ptr() as *const ICMP_ECHO_REPLY);
        if r.Status != IP_SUCCESS || r.Address != u32::from_ne_bytes(ip.octets()) {
            return None;
        }
        Some(PingReply {
            rtt_ms: r.RoundTripTime as f32,
            ttl: Some(r.Options.Ttl),
        })
    }
}
