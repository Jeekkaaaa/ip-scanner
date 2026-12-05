//! Виртуальные сетевые карты: у гипервизоров свои блоки MAC-адресов.
//! По ним видно, что устройство — ВМ или контейнер, без доступа к гипервизору.

use crate::mac::Mac;

/// Платформа по началу MAC (три байта, у Docker — два).
const PREFIXES: &[([u8; 3], &str)] = &[
    ([0xBC, 0x24, 0x11], "Proxmox"),
    ([0x00, 0x50, 0x56], "VMware"),
    ([0x00, 0x0C, 0x29], "VMware"),
    ([0x00, 0x05, 0x69], "VMware"),
    ([0x00, 0x1C, 0x14], "VMware"),
    ([0x00, 0x15, 0x5D], "Hyper-V"),
    ([0x08, 0x00, 0x27], "VirtualBox"),
    ([0x0A, 0x00, 0x27], "VirtualBox"),
    ([0x52, 0x54, 0x00], "QEMU/KVM"),
    ([0x00, 0x16, 0x3E], "Xen"),
    ([0x00, 0x1C, 0x42], "Parallels"),
];

pub fn platform(mac: &Mac) -> Option<&'static str> {
    let b = mac.0;
    if b[0] == 0x02 && b[1] == 0x42 {
        return Some("Docker");
    }
    PREFIXES
        .iter()
        .find(|(p, _)| b[..3] == p[..])
        .map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_platforms() {
        assert_eq!(platform(&Mac([0xBC, 0x24, 0x11, 1, 2, 3])), Some("Proxmox"));
        assert_eq!(
            platform(&Mac([0x02, 0x42, 0xAC, 0x11, 0, 2])),
            Some("Docker")
        );
        assert_eq!(platform(&Mac([0x00, 0x11, 0x32, 1, 2, 3])), None);
    }
}
