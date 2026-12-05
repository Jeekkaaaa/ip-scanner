//! Проверка TCP-портов обычным подключением (без сырых пакетов и прав).

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::task::JoinSet;

pub const CONNECT_TIMEOUT: Duration = Duration::from_millis(800);

pub async fn connect(ip: Ipv4Addr, port: u16, timeout: Duration) -> Option<TcpStream> {
    tokio::time::timeout(timeout, TcpStream::connect(SocketAddrV4::new(ip, port)))
        .await
        .ok()?
        .ok()
}

/// Подключения начинаются через `gap` одно за другим (ноль — все разом).
/// Следующее не ждёт таймаута предыдущего, поэтому закрытые файрволом порты
/// не растягивают проверку: она длится примерно `gap × число портов`.
pub async fn open_ports(ip: Ipv4Addr, ports: &[u16], gap: Duration) -> Vec<u16> {
    let mut set = JoinSet::new();
    for (i, &port) in ports.iter().enumerate() {
        if i > 0 && !gap.is_zero() {
            tokio::time::sleep(gap).await;
        }
        set.spawn(async move { connect(ip, port, CONNECT_TIMEOUT).await.map(|_| port) });
    }
    let mut open = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok(Some(port)) = res {
            open.push(port);
        }
    }
    open.sort_unstable();
    open
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[tokio::test]
    async fn quiet_mode_spreads_connections() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().port();
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let ip = Ipv4Addr::LOCALHOST;
        let gap = Duration::from_millis(40);

        let t = Instant::now();
        let found = open_ports(ip, &[closed, open, closed], gap).await;
        assert_eq!(found, vec![open]);
        assert!(t.elapsed() >= gap * 2, "подключения пошли без паузы");

        let t = Instant::now();
        assert_eq!(
            open_ports(ip, &[open, closed], Duration::ZERO).await,
            vec![open]
        );
        assert!(t.elapsed() < gap);
    }
}
