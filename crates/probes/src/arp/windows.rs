//! ResolveIpNetEntry2 и GetIpNetTable2 — системный ARP Windows.
//! Microsoft рекомендует их вместо старого SendARP; прав администратора не нужно.

use std::net::Ipv4Addr;

use scanner_core::{Mac, Neighbor};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIpNetTable2, MIB_IPNET_ROW2, MIB_IPNET_TABLE2, ResolveIpNetEntry2,
};
use windows::Win32::Networking::WinSock::{
    AF_INET, IN_ADDR, IN_ADDR_0, NL_NEIGHBOR_STATE, NlnsDelay, NlnsPermanent, NlnsProbe,
    NlnsReachable, NlnsStale, SOCKADDR_IN, SOCKADDR_INET,
};

fn usable(state: NL_NEIGHBOR_STATE) -> bool {
    [
        NlnsReachable,
        NlnsStale,
        NlnsDelay,
        NlnsProbe,
        NlnsPermanent,
    ]
    .contains(&state)
}

fn row_mac(row: &MIB_IPNET_ROW2) -> Option<Mac> {
    if row.PhysicalAddressLength < 6 {
        return None;
    }
    Mac::from_slice(&row.PhysicalAddress[..6])
}

/// Подтверждена недавно: без запросов это признак, что устройство в сети.
fn fresh(state: NL_NEIGHBOR_STATE) -> bool {
    state == NlnsReachable || state == NlnsPermanent
}

/// ResolveIpNetEntry2 сам сбрасывает прежнюю запись и спрашивает заново,
/// поэтому его ответ — свежий; здесь свежесть нужна только для таблицы.
pub async fn neighbors() -> Vec<Neighbor> {
    tokio::task::spawn_blocking(|| unsafe {
        let mut table: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
        if GetIpNetTable2(AF_INET, &mut table) != ERROR_SUCCESS || table.is_null() {
            return vec![];
        }
        let count = (*table).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), count);
        let out = rows
            .iter()
            .filter(|r| usable(r.State))
            .filter_map(|r| {
                let ip = Ipv4Addr::from(r.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
                Some(Neighbor {
                    ip,
                    mac: row_mac(r)?,
                    fresh: fresh(r.State),
                })
            })
            .collect();
        FreeMibTable(table as *const _);
        out
    })
    .await
    .unwrap_or_default()
}

pub async fn resolve(ip: Ipv4Addr, if_index: u32) -> Option<Mac> {
    tokio::task::spawn_blocking(move || unsafe {
        let mut row = MIB_IPNET_ROW2 {
            Address: SOCKADDR_INET {
                Ipv4: SOCKADDR_IN {
                    sin_family: AF_INET,
                    sin_addr: IN_ADDR {
                        S_un: IN_ADDR_0 {
                            S_addr: u32::from_ne_bytes(ip.octets()),
                        },
                    },
                    ..Default::default()
                },
            },
            InterfaceIndex: if_index,
            ..Default::default()
        };
        if ResolveIpNetEntry2(&mut row, None) != ERROR_SUCCESS {
            return None;
        }
        row_mac(&row)
    })
    .await
    .ok()
    .flatten()
}
