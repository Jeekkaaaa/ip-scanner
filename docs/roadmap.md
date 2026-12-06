# Roadmap

[Русский](roadmap.ru.md) · **English**

## Stage 1 — done

Scan of the computer's networks, table, vendor and type, actions on click, basic map.

## Stage 2 — a real map

Done: switches and access points as a separate level, VMs under the hypervisor by MAC, manual "Connected to" wiring and switches without an IP, three kinds of links.

- traceroute to an external address: the chain of routers above the gateway;
- DNS and DHCP dependencies (who hands out addresses and names to whom);
- map zoom, dragging, layout fitted to the window width;
- mDNS names and service types (printers, AirPlay, Chromecast);
- "About" window mentioning Slint;
- exe icon and version information.

## Stage 3 — SNMP

Done: MAC table by port, port names, LLDP neighbours, placing devices on switches. Also done: VLAN of the device and of ports, trunks, PoE, port panel, "by VLAN" view. Left: SNMP v3, Wi-Fi clients by access point (needs SNMP on the access points).


LLDP/CDP neighbours, the MAC address table of switch ports, VLANs by port. From this data managed switches place themselves in the tree, on top of the same wiring. The SNMP password is kept in the Windows Credential Manager.

## Stage 4 — own systems and history

- Proxmox API: containers and VMs, bridges, VLAN tags;
- MikroTik/UniFi API: VLANs, DHCP;
- history in a local SQLite: appeared, disappeared, MAC changed;
- notification about a new device.

## Before public release

Code signing, en/kk translations, testing on a clean Windows 10/11.
