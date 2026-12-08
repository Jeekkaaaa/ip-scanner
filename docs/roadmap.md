# Roadmap

[Русский](roadmap.ru.md) · **English**

Tasks with checklists live in [GitLab issues](https://gitlab.jeekkaaaa.com/root/ip-scanner/-/issues). This page is the overall picture: what is already there and where we are heading.

## Done

- Scan of the computer's networks, table, vendor and type, names via mDNS and private DNS servers, custom names and types, history, CSV.
- Port scan modes: fast, quiet, no ports and "No traces".
- Map: switches and access points, VMs under the hypervisor by MAC, manual "Connected to" wiring, "Tree", "Sideways", "Groups", "Sun" and "by VLAN" views, zoom no smaller than 75%, moving to the selected device, group and search filter with the chain to what was found, line legend, SVG and PNG.
- SNMP v2c: MAC table by port, port names, LLDP neighbours, VLANs, trunks, PoE, port panel.
- Connections: Proxmox (VM and container names), Portainer (Docker networks and containers), Zabbix 6.0–8.0 by file and via API with a map and a dashboard.
- Sidebar as a tree: networks, VLANs, gateway, ranges, Docker; "Found" by type filtering the table and the map.
- `ipscan` in the terminal: `--cli`, `--json`, full-screen mode with a tree map, framed scheme.
- English UI, update on a button with signature check, public release on GitLab and GitHub.

## Test on real hardware

- Windows: exe, antivirus software, exe replacement on update — #1.
- SNMP on a real switch and router — #2.

## Move from the demo into the program

Demo: `docs/demo/ip-scanner-demo.html`.

- Table: own network first — #5.
- "How to reach": path, jump host, SSH and web — #6.
- Subnets found on routers — #7.
- Cameras — #8.
- Private LTE — #9.
- `ipscan`: nested switches as frames — #10.

## Finish what is started

- Zabbix: map overwrite warning, links coloured by triggers, proxy, Docker containers — #11.
- "No traces": passive listening — #12.
- Keys in the OS password store, Portainer in `ipscan` — #13.

## Later, no issues yet

- traceroute to an external address: the chain of routers above the gateway.
- Who hands out addresses and names (DHCP, DNS).
- SNMP v3; Wi-Fi clients by access point.
- MikroTik and UniFi API: VLANs, DHCP.
- `ipscan` in English.
- "About" window mentioning Slint, exe icon and version information.

Network scans are started only by a person: there will be no timers, background or periodic scans.
