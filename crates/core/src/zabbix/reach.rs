//! До каких сетей сервер Zabbix, похоже, не достаёт. Проверить это отсюда
//! нельзя: известен только адрес сервера. Сеть, в которой он сам стоит,
//! достижима; остальные — под вопросом: туда нужен маршрут или Zabbix proxy.

use std::net::Ipv4Addr;

use crate::model::NetworkInfo;

/// Сети под вопросом (id). Адрес сервера неизвестен — вопросов нет.
pub fn far_nets(nets: &[NetworkInfo], server: Option<Ipv4Addr>) -> Vec<String> {
    let Some(server) = server else {
        return Vec::new();
    };
    if server.is_loopback() {
        // Zabbix на этом же компьютере: достаёт туда же, куда и сканер.
        return Vec::new();
    }
    nets.iter()
        .filter(|n| !n.contains(server))
        .map(|n| n.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_network_is_near() {
        let a = NetworkInfo::range("10.0.0.0/24").unwrap();
        let b = NetworkInfo::range("10.10.0.0/24").unwrap();
        let nets = [a.clone(), b.clone()];
        assert_eq!(
            far_nets(&nets, Some(Ipv4Addr::new(10, 0, 0, 50))),
            vec![b.id]
        );
        assert!(far_nets(&nets, None).is_empty());
        assert!(far_nets(&nets, Some(Ipv4Addr::LOCALHOST)).is_empty());
        assert_eq!(
            far_nets(&nets, Some(Ipv4Addr::new(192, 168, 1, 5))).len(),
            2
        );
    }
}
