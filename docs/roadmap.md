# Roadmap

[Русский](roadmap.ru.md) · **English**

Tasks with checklists live in [GitLab issues](https://gitlab.jeekkaaaa.com/root/ip-scanner/-/issues). This page is the overall picture: what is already there and where we are heading.

## Done

- Scan of the computer's networks, table, vendor and type, names via mDNS and private DNS servers, custom names and types, history, CSV.
- Port scan modes: fast, quiet, no ports and "No traces".
- Map: switches and access points, VMs under the hypervisor by MAC, manual "Connected to" wiring, "Tree", "Sideways", "Groups", "Sun" and "by VLAN" views, zoom no smaller than 75%, moving to the selected device, group and search filter with the chain to what was found, line legend, SVG and PNG.
- SNMP v2c: MAC table by port, port names, LLDP neighbours, VLANs, trunks, PoE, port panel.
- Connections: Proxmox (VM and container names), Portainer (Docker networks and containers), Zabbix 6.0–8.0 by file and via API with a map and a dashboard.
- "How to reach": path to a device, jump host, `ssh -J` commands and tunnels.
- Sidebar as a tree: networks, VLANs, gateway, ranges, Docker; "Found" by type filtering the table and the map.
- `ipscan` in the terminal: `--cli`, `--json`, full-screen mode with a tree map, framed scheme.
- English UI, update on a button with signature check, public release on GitLab and GitHub.
- Cameras and recorders: ONVIF and RTSP, a wall of snapshots, recorder channels, a large frame, video in VLC; the password gets one attempt per address, Basic over HTTP only with consent.
- Private LTE: core, stations, subscribers, a map branch; sources — Teltonika and MikroTik SNMP, Huawei and ZTE web, Open5GS, the computer's modem on Linux and Windows.
- Router subnets over SNMP (routes, interfaces, ARP), shown grey in the sidebar with a scan button.
- Zabbix: map overwrite warning, links coloured by triggers, proxy, Docker containers. "No traces" with passive listening. Keys in the OS store, Portainer in `ipscan`.
- Reliability (Dec 8–9): a repeated scan keeps the table, a manual range is scanned in full, settings are written atomically with a `.bak` copy, the release version is in the signed checksum list, stale ARP entries do not count as live, hotkeys, the software renderer.

## Test on real hardware

The code is there; it needs a check on real equipment, together with a person.

- Windows: exe, antivirus software, exe replacement on update — #1.
- SNMP on a real switch and router — #2.
- Router subnets on MikroTik or pfSense — #7.
- Private LTE on a real core and stations — #9.
- LTE modem in the computer on Windows: a laptop or USB modem that works through Mobile Broadband, with a SIM — #9.

## Postponed

- Advanced mode in a "hacker" style — #21.

## Later, no issues yet

- traceroute to an external address: the chain of routers above the gateway.
- Who hands out addresses and names (DHCP, DNS).
- SNMP v3; Wi-Fi clients by access point.
- MikroTik and UniFi API: VLANs, DHCP.
- `ipscan` in English.
- exe icon and version information.

Network scans are started only by a person: there will be no timers, background or periodic scans.
