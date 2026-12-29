# IP Scanner — network overview

[Русский](README.ru.md) · **English**

A portable network scanner for Windows (it also builds for Linux and macOS). It finds the devices on every network the computer is connected to, identifies their vendor and type, checks ports and draws a map of the network. One click opens SSH, the web interface, RDP or the device's file shares.

One exe, no installation, no administrator rights. It goes to the internet only to check for updates (once a day, can be turned off) and scans the network only when you press the button. Details are in [docs/security.md](docs/security.md).

> The window is in Russian and English: the language follows the system and can be switched in Settings → Appearance. `ipscan` is in Russian. The detailed documents in `docs/` are in English, with Russian versions next to them (`*.ru.md`).

## Screenshots

![Devices table with the card of a camera](docs/screenshots/01-table.png)

![Network map, tree layout](docs/screenshots/02-map.png)

![Cameras tab: a wall of snapshots, recorder channels as their own tiles](docs/screenshots/03-cameras.png)

![Journal: what appeared, went missing or changed its address, by day](docs/screenshots/05-journal.png)

![Settings](docs/screenshots/04-settings.png)

The screenshots were taken in demo mode (`--demo 40`); all devices, addresses and frames in them are made up.

## What it does

- Computer's networks: every interface with IPv4, gateway, DNS; networks can be switched off. Ranges behind a router or VPN can be added by hand and are scanned in full.
- Sidebar tree: networks → VLANs from switch MAC tables → gateway → ranges behind it. "Found" groups devices by type; a click on a group filters the table and the map.
- Device discovery: ping (IcmpSendEcho) and ARP (ResolveIpNetEntry2), so devices that ignore ping are found too.
- MAC, vendor from the built-in IEEE registry, randomized MAC detection.
- Names: local DNS (PTR), NetBIOS, mDNS, web page title; SSH banner.
- 24 ports that reveal the device type and how to connect. By default they are probed quietly so that Defender and antivirus software on the devices do not mistake the scan for an attack; there are also "fast", "no ports" and "no traces" modes.
- Device types: router, switch, access point, hypervisor, server, storage, computer, phone, printer, camera, recorder, LTE core, LTE station, LTE subscriber, media, smart home.
- Private LTE: the core suggests its subscriber pool as a range; the map shows a "core → station → subscribers" branch. A subscriber shows signal bars, APN, network, cell and an IMSI with the middle hidden (Teltonika and MikroTik SNMP, Huawei and ZTE web, the computer's modem on Linux and Windows).
- Cameras and recorders: brand and model over ONVIF and RTSP; the "Cameras" tab shows a wall of snapshots (Hikvision ISAPI, Dahua, ONVIF), a large frame on click and "Open video in VLC". A recorder's channels get their own tiles, and a camera found by the scan sits under its recorder on the map. The camera password stays in memory or in the system key store.
- Searchable, sortable table (virtual, thousands of rows), device card, actions. "How to reach" in the card shows the path from this computer; with a jump host SSH goes through it and "Start the tunnel" forwards the web interface.
- A repeated scan keeps the table: previous devices stay pale until the scan confirms them.
- Map: internet → gateway → subnet → equipment → devices, in four layouts. VMs and containers are recognised by MAC and placed under their hypervisor; Proxmox and Portainer can name them through their APIs. Managed switches answer over SNMP and place devices on their ports; routers tell which other subnets they know, and those show up grey in the left column with a scan button. Export to SVG, PNG, CSV and Zabbix (import file or straight through the API after a preview).
- Scan history: new and gone devices since the last scan. The "Journal" keeps 90 days of changes: what appeared, went missing, came back or changed its address.
- Settings and history are written atomically; a damaged file is kept as `.bak` and the window says so.
- Light and dark themes, full keyboard navigation.

## Keyboard

| Keys | Action |
|---|---|
| F5, Ctrl+R | Scan |
| Ctrl+K, Ctrl+F | Search |
| Ctrl+B | Collapse the left column to icons |
| Esc | Close the card or clear the filter |
| Ctrl+, | Settings |
| Ctrl+0, Ctrl++, Ctrl+− | Map: fit, zoom in, zoom out |

## Download

Ready-made programs are in the GitHub releases: https://github.com/Jeekkaaaa/ip-scanner/releases/latest

- `ip-scanner.exe` — the window for Windows 10/11 x64;
- `ipscan.exe` — the terminal version for Windows;
- `ipscan-linux-x86_64` — the terminal version for any x86-64 Linux, statically linked;
- `THIRD-PARTY-LICENSES.txt` — licenses of the libraries, fonts and icons built into the programs;
- `SHA256SUMS` and `SHA256SUMS.sig` — file checksums and their signature with the project key. The first line of the list is the release version; `sha256sum -c SHA256SUMS` will say it is improperly formatted, which is expected.

The exe files are signed with the project's own certificate rather than a purchased one, so SmartScreen warns on first launch: "More info → Run anyway". To stop the warning, trust the certificate once: put `ip-scanner-codesign.cer` and `trust-cert.ps1` from the release next to each other and run `powershell -ExecutionPolicy Bypass -File .\trust-cert.ps1` (the script checks the thumbprint `AC4AAA25…EE64`; `-Machine` trusts it for all users and needs administrator rights).

## Updates

At startup, at most once a day, the window asks GitHub whether there is a newer release. If there is, "Update to vX" appears in the title bar, and Settings → Updates shows what is new and an "Update and restart" button. Nothing is installed until you press it: the file is verified against the project signature, replaces the exe, and the window reopens. The startup check can be turned off on the same page.

`ipscan` never checks on its own; run `ipscan --update` to update it.

If the program sits in a folder it cannot write to (Program Files), it cannot update itself and offers the release page instead.

## In the terminal: `ipscan`

A separate program without a window or graphics libraries: on Linux it depends only on libc, so it runs on a server or in a container over SSH. On Windows it is `ipscan.exe`.

```bash
ipscan                      # full-screen mode: table, tree map, device card
ipscan --cli                # scan and print a table
ipscan --json               # scan and print JSON for scripts
ipscan --cli -n 10.10.0.0/24  # a range behind a router or VPN
ipscan --csv -p 3000,9000 > devices.csv  # CSV with extra ports
ipscan --scheme             # a boxed diagram of the network
IPSCAN_PORTAINER_KEY=ptr_… ipscan --cli --portainer https://10.0.0.5:9443  # plus Docker containers
ipscan --demo 300           # made-up devices, no scan
ipscan --update             # check GitHub and install a newer release
```

`ipscan --help` lists every option (in Russian).

## Repositories

Development, issues and the wiki live in GitLab: https://gitlab.jeekkaaaa.com/root/ip-scanner. GitHub holds a mirror and the releases: https://github.com/Jeekkaaaa/ip-scanner.

Code layout: [docs/architecture.md](docs/architecture.md); rules and the release procedure: [CONTRIBUTING.md](CONTRIBUTING.md).

## Third-party data

- Inter, Literata and Geist Mono fonts — SIL OFL 1.1 (`crates/app/ui/fonts/OFL-*.txt`).
- Lucide icons — ISC; some of them come from Feather under MIT (`crates/app/ui/icons/LICENSE-Lucide.txt`).
- Vendor database — the public IEEE registry (MA-L/MA-M/MA-S), `data/oui.tsv`.
- The interface is built with Slint under its royalty-free license.
- Rust libraries — MIT, Apache-2.0 and other permissive licenses; the full list with texts is `THIRD-PARTY-LICENSES.txt` in each release.

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg)](https://slint.dev)

## Support

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/jeekkaaaa)

## License

In short: use the ready-made programs from the releases free of charge for personal purposes, on your own networks and on those you are permitted to scan. The code is open so that you can see how it works. Use in a company, paid services and sale, as well as using the code in your own project, modifying it or publishing it elsewhere, need permission: [write to the author](https://github.com/Jeekkaaaa/ip-scanner/issues). Full text: [LICENSE](LICENSE).
