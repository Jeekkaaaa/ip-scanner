//! Wake-on-LAN: «волшебный пакет» на широковещательный адрес, UDP 9.

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

use scanner_core::Mac;

use crate::{ActionError, Result};

pub fn magic_packet(mac: &Mac) -> [u8; 102] {
    let mut p = [0xffu8; 102];
    for i in 0..16 {
        p[6 + i * 6..12 + i * 6].copy_from_slice(&mac.0);
    }
    p
}

/// `broadcast` — широковещательный адрес подсети устройства; отправляем и на общий.
pub fn wake(mac: &Mac, broadcast: Ipv4Addr) -> Result {
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| ActionError::Launch(e.to_string()))?;
    sock.set_broadcast(true)
        .map_err(|e| ActionError::Launch(e.to_string()))?;
    let packet = magic_packet(mac);
    let mut sent = false;
    for addr in [broadcast, Ipv4Addr::BROADCAST] {
        sent |= sock.send_to(&packet, SocketAddrV4::new(addr, 9)).is_ok();
    }
    if sent {
        Ok(())
    } else {
        Err(ActionError::Launch("пакет не отправлен".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_layout() {
        let mac = Mac([1, 2, 3, 4, 5, 6]);
        let p = magic_packet(&mac);
        assert_eq!(&p[..6], &[0xff; 6]);
        assert_eq!(&p[6..12], &mac.0);
        assert_eq!(&p[96..102], &mac.0);
    }
}
