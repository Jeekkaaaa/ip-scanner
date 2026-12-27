# Changelog

[Русский](CHANGELOG.ru.md) · **English**

## v0.2.17 — 27.12.2026

### Added

- `ipscan.exe` has the same icon as the window.

## v0.2.16 — 27.12.2026

### Added

- The program has its own icon: a radar screen with the devices found. It is shown in Explorer, the taskbar, Alt+Tab and the title bar.

## v0.2.15 — 27.12.2026

### Changed

- The window has its own title bar instead of the system one, as in Switch Dash: where you are ("Devices › gw-office"), search in the middle, and on the right how many devices are online, new and gone, scan progress, this computer and the version. Clicking a counter filters the table, clicking the version opens "Updates".
- "Devices", "Map" and "Cameras" moved to the left column. Drag its edge to resize it; Ctrl+B or the title bar button collapses it to icons with the scan button and the groups found.

### Added

- Ctrl+K puts the cursor in the search, in any keyboard layout.
- "Journal" in the left column: which devices appeared, went missing, came back or changed their address, by day, for the last 90 days. It is filled by your scans, starting from the second scan of a network. Filter by event, the search in the title bar works here too, a click opens the device card. "Forget history" in the settings erases it as well.
- The window opens where you left it, with the same size, maximized or not. If that monitor is gone, it returns to the main one.
- "Install from file…" in "Settings → Updates" (Windows): a new version without internet on this computer. Put `ip-scanner.exe`, `SHA256SUMS` and `SHA256SUMS.sig` from the release page into one folder; the signature and checksum are verified as with an online update, and an older version is not installed.

## v0.2.14 — 24.12.2026

### Added

- The LTE modem in this computer on Windows: the "This computer" card shows the operator, PLMN, technology, IMSI (middle hidden) and APN via Windows Mobile Broadband, plus the cell and RSRP if Windows allows reading them. Read only, no administrator rights. USB modems that Windows sees as a network card are not covered: they are read through their web page. Not yet tested on a real modem: if something looks wrong, please open an issue.

## v0.2.13 — 21.12.2026

### Fixed

- Korenix JetNet switches (MAC 00:12:77…, listed as Beijer Electronics in the vendor database) are detected as switches rather than servers and are polled over SNMP, so the map shows what sits behind each of their ports. Their open SSH used to make them look like servers.

## v0.2.12 — 12.12.2026

### Fixed

- The window no longer freezes at the end of a scan. Since v0.2.8 the program kept handling the same "done" event forever and stopped responding at "Refining names and ports".

## v0.2.11 — 09.12.2026

### Added

- Every release has a `THIRD-PARTY-LICENSES.txt` file: the licenses of all libraries, fonts and icons built into the programs. It is part of the signed checksum list.

## v0.2.10 — 09.12.2026

### Fixed

- Cameras tab: the password hint wraps to a second line instead of running off the window edge.

## v0.2.9 — 09.12.2026

### Changed

- Hotkeys: F5 and Ctrl+R scan, Ctrl+F search, Esc closes the card or clears the filter, Ctrl+, opens settings.
- Icon buttons show their tooltips on hover.
- Under the Proxmox, Portainer and Zabbix cards: a status line — "saved, will check after the scan", "asking", "answered", or the error.
- A message about a saved file (table, diagram, Zabbix file) stays until closed and has "Show in folder" and "Copy path" buttons. With a filter on, the table export says only the filtered rows were saved.
- "Add a range" field: on an error the text stays and the reason is shown under the field, a repeat says "already added", a hint with formats appears while typing.
- Removing a range asks for confirmation like clearing history: the first press arms, the second removes.

### Fixed

- English interface: Proxmox, Portainer and Zabbix errors, "N min ago" in the card and the "on …" labels on map frames are now in English.
- Texts about secret storage match what happens: the camera password and SNMP community are not "in memory only" but in the system key store if it is on; they are never written to the settings file.
- Updates: the release version is written into the signed checksum list, and the program compares it with the tag. A signed old release can no longer be passed off as a new one. Lists without a version (before v0.2.9) are not accepted; v0.2.8 and older update to new releases as before.
- Settings and scan history are written atomically: a crash or power-off mid-write no longer leaves a cut-off `ip-scanner.json`.
- If `ip-scanner.json` or the history cannot be parsed, a copy stays in `.bak` and the window says so at startup. Before, the program silently started from scratch, and the first save wiped manual links, names, fingerprints and ranges.
- The scan no longer takes a stale ARP entry for a live device: an address that left the network but still sits in the system neighbor table no longer shows up in results. The neighbor table is read once per tick and does not hold worker threads.
- Proxmox: guest configs are fetched four at a time, and the TLS session to the node is resumed, so a large cluster loads noticeably faster.
- ONVIF camera discovery caps the number of replies, so a noisy network no longer fills memory. NetBIOS accepts a reply only from the host it asked and with the same request id.
- Camera snapshots: replies over 3 MB are not read, and a tile frame over 4096 pixels per side is not decoded, so a wall of many cameras does not eat memory.
- A snapshot URL with "@" in the path (`/snap?u=a@b`) no longer sends the request to another host: the host name is taken only before the path.
- `ipscan -n` with a typo in one of several network names reports an error instead of silently scanning only the others.

## v0.2.8 — 09.12.2026

### Fixed

- Letters no longer "swim": the window is drawn by the software renderer instead of OpenGL. On some Windows video cards OpenGL mixed up glyphs ("Ligh:" instead of "Light") and drew the settings window white with faint text. `SLINT_BACKEND=winit-femtovg` brings OpenGL back.
- English interface: network and update errors are no longer in Russian ("api.github.com:443 did not answer in 18 s" and others).
- A range added by hand is scanned in full: before, anything larger than /20 (for example 10.20.0.0/16) was silently cut to 4094 addresses. An own network larger than /20 is still cut around its own address.
- "Stop" in stealth mode works at once: before, the scan waited for the pause between addresses and the end of listening.
- A rescan no longer wipes the table: previous devices stay faded until the scan confirms them, and the selected device and its card stay in place. If the scan is stopped, everything stays as it was, and the caption says the history and connections (SNMP, Proxmox, Portainer) were not updated.
- If the scan task crashed, the window no longer gets stuck in "Scanning": the scan counts as stopped.
- A wrong camera password costs one failed login per address. Before, a snapshot went through the brand's paths and ONVIF with the password on each; a recorder also got one attempt per channel, which could lock the account. A refusal is now remembered per address, and an address that has not yet given a frame gets one request at a time.
- The password over Basic on plain HTTP (in clear text) goes only to cameras found over ONVIF or RTSP. Others show "The camera asks for the password in plain text" and a "Send anyway" button.
- Digest: the cnonce is random, not the same for the whole run of the program.

## v0.2.7 — 08.12.2026

### Fixed

- Devices table: removed a width binding loop (Slint warned that newer versions may crash the window on it).
- "Connections" in English: the "Where to get", "Format" and "Example" labels wrap instead of being cut off.

## v0.2.6 — 08.12.2026

### Changed

- The large frame in the "Cameras" tab refreshes once a second instead of every 2 s; the snapshot wall stays as before.

## v0.2.5 — 08.12.2026

### Added

- Private LTE: the types "LTE core", "LTE station" and "LTE subscriber" with their own icons and an "LTE" group in "Found". A core is told by its web page and name (Open5GS, Magma, Attocore, Baicells OMC, "epc", "mme"); a station by Baicells and Airspan or by the words eNodeB, AirScale, small cell on Nokia, Huawei, Ericsson; a subscriber is a Teltonika, Sierra, Quectel, Huawei or ZTE modem or LTE router (unless it is the network's gateway).
- The core suggests its subscriber pool in the left column, like a router's subnet: over SNMP (the core is now polled together with routers), and for Open5GS without SNMP its default pool 10.45.0.0/24. The button next to it adds the pool as a range and scans it.
- An LTE branch on the map: the station under the core, subscribers and the subscriber range under the station (under the core if there are several stations). The branch is built only when there is one core.
- LTE subscriber card: RSRP and SINR signal as bars (excellent to weak), RSRQ, APN, network (operator, PLMN, technology), cell and PCI, IMSI with the middle hidden. Sources:
  - Teltonika and MikroTik SNMP, together with the usual SNMP poll (subscribers are now polled too);
  - the Huawei HiLink and ZTE web page without a password, when the subscriber's card is open (Huawei does not give the IMSI without logging in);
  - the modem in this computer on Linux via ModemManager (`mmcli`, read only), in the "This computer" card.
- Open5GS core card: how many subscribers and stations are online, from the MME metrics on port 9090 if they are reachable.

## v0.2.4 — 08.12.2026

### Added

- Router subnets: when polled over SNMP, routers and the gateway report their interface addresses, routes and ARP. Subnets the program does not know yet appear grey in the left column under their router, with the reason ("in the routes of gw-office") and a scan button. `ipscan --snmp` lists them with a ready `-n`.
- Zabbix: the preview warns that the map «Сеть — ip-scanner» already exists and manual edits on it will be lost, and can leave the map and dashboard alone. Networks the Zabbix server is not in are listed with checkboxes and a hint about Zabbix proxy.
- Zabbix: map links turn red by the switch port's "Link down" trigger, from the next send after the SNMP template discovers the ports.
- Zabbix: the group «Контейнеры Docker» from Portainer, off by default: containers become inventory hosts with image, stack and ports in tags.
- The Zabbix map (file and API) uses the view chosen on the map in the window, not only "Sun".

## v0.2.3 — 08.12.2026

### Added

- Recorder channels in the "Cameras" tab: a Hikvision, Dahua or ONVIF recorder names its channels, and each gets its own tile with a frame and "Open video in VLC", including cameras not visible on the network (behind the recorder's PoE ports). A camera found by the scan sits under its recorder on the map.
- "Stealth" listens before it asks: 3 s of mDNS and SSDP announcements, then one mDNS query and one SSDP M-SEARCH per own network and 3 s more. Devices heard this way are found even if they ignore ARP, with their mDNS name and UPnP server in the card. No administrator rights needed.
- Keys and passwords are remembered in the system key store (Windows Credential Manager, Secret Service on Linux, macOS Keychain): Proxmox and Zabbix tokens, the Portainer key, the SNMP community and the camera password no longer have to be typed after every start. They are still never written to `ip-scanner.json`. "Settings → Connections → Key storage" turns it off and can forget the saved keys.
- `ipscan --portainer URL` with the key in `IPSCAN_PORTAINER_KEY`: Docker containers after the scan, as a table in `--cli`, a `docker` field in `--json` and a summary in the full-screen mode; `--portainer-fingerprint` for a self-signed certificate.
- Port 9443 (Portainer) is among the scanned ports; when it is open and no Portainer address is set, "Connections" suggests it with a "Use it" button.
- Cameras and recorders: one ONVIF search at the start of a scan and RTSP `OPTIONS` on port 554 give the brand, the model and the role. A recorder (NVR/DVR) is now its own type with its own icon; the model is used as the name when the device has no other one, and the card shows the model, the ONVIF address and the RTSP server.
- Brands recognised by ONVIF, RTSP, the web page and the MAC vendor: Hikvision, HiWatch, Ezviz, Dahua, Imou, Uniview, Axis, Reolink, Tapo, Trassir, Beward, Polyvision, Novicam, TVT, Milesight, Hanwha, Vivotek.
- The "Cameras" tab, shown when cameras or recorders are found: a wall of snapshots refreshed every 2 s while the tab is open, a large frame on click (Esc closes it) and "Open video in VLC". Snapshots come from Hikvision ISAPI, Dahua `snapshot.cgi`, Axis, Uniview or ONVIF `GetSnapshotUri`, with HTTP Digest or Basic. One password for all cameras, kept in memory only; a camera that rejected it is not asked again until a new password is entered.

## v0.2.2 — 08.12.2026

### Added

- Sidebar as a tree: the computer's networks → VLANs from switch MAC tables → gateway → ranges behind it; Docker networks from Portainer as a separate branch.
- "Found" by type in the sidebar: routers, switches, access points, Wi-Fi devices, cameras, servers, computers, printers, smart home, unknown, new and offline. A group shows up only when it has devices, expands into a list, and a click on a device opens its card.
- A click on a group narrows the table and the map to it; the chip next to the tabs clears the filter.
- The sidebar hides with the button left of the tabs, and the choice is remembered.
- "How to reach" in the device card: the path from this computer (network, switches with ports, gateway for ranges), a jump host to pick from suggestions (open SSH, addresses in two networks first) and ready commands to copy: `ssh -J`, and `ssh -N -L` tunnels for web and RDP. While it is open, the map shows only that path, and the "Path to…" chip next to the tabs hides it.
- With a jump host, the SSH button connects through it, and "Start the tunnel" opens `ssh -N -L` in a terminal for the web interface on localhost.
- `ipscan`: in the framed scheme, a switch on another switch gets its own frame marked "на sw-core Gi0/24" and holds only its devices, instead of being listed inside the upper frame.
- On Windows without Windows Terminal, SSH opens in PuTTY if it is installed (direct connections only).
- With a search or a group, the map shows only what matches and the chain to it (gateway, network, switches), and fits itself to them.
- A device picked in the table or in the sidebar is brought into view on the map.
- The "?" button next to the zoom explains the kinds of lines on the map.
- The exported SVG and PNG keep the "Groups" frames, the slanted "Sun" lines and pale tiles.

### Changed

- "Fit" never goes below 75%: smaller labels are unreadable, so a large map scrolls instead. After fitting, "Tree" starts at the top, "Sideways" at the left.
- Sorting by IP puts the computer's own network first, then its other networks, then added ranges; the order inside a network stays by IP in either direction.
- While a device card is open, the table hides the "Vendor" and "Ports" columns: both are in the card.
- In "Sideways", more than eight devices under one node are laid out in up to four columns instead of one tall column.
- The "Scan" button and the scan summary are at the top of the sidebar; network and group names wrap instead of being cut off.

- The documents in `docs/` are translated into English; the Russian versions sit next to them as `*.ru.md`, and each document starts with a language switch.
- `CHANGELOG.md` and `CONTRIBUTING.md` are translated into English; the Russian versions sit next to them as `CHANGELOG.ru.md` and `CONTRIBUTING.ru.md`.

## v0.2.1 — 06.12.2026

### Added

- "Settings → Updates" has a "Support the project" section with a button that opens the project page on Ko-fi in the browser. The program itself contacts nothing.

## v0.2.0 — 05.12.2026

First public release: the source is open to read, ready-made programs are in the GitHub releases.

### Added

- Updates. At startup, no more than once a day, the window checks the GitHub releases. If there is a newer one, a note "Available: vX" appears at the bottom of the sidebar, and "Settings → Updates" shows what is new and an "Update and restart" button. The startup check can be turned off. A new version is installed only on the button and only if it matches the project signature.
- `ipscan --update` checks for and installs a new version; `ipscan --version`. `ipscan` itself does not go to the internet.

### Fixed

- Keyboard: Tab reaches all buttons, checkboxes, tabs, network cards, menu items, column headers, table rows, ports and map nodes, and each shows an outline. Space presses, Enter on a row or node opens it, Delete on a custom node asks to delete it.
- Esc closes the settings and Zabbix windows.
- "Forget history" and deleting your own map node ask for a second press within three seconds.
- The status in the table differs by the shape of the icon (ring, square, circle), not only by color; the PoE mark is square.
- Errors in the toast line stay for 8 seconds, wrap and close with a cross.
- The password field has a "Show" button; a custom device name is also saved when you leave the field.
- Light theme: secondary text has more contrast (at least 4.5:1), the focus outline is opaque.

## Before v0.2.0

### Changed

- Error pages ("502 Bad Gateway") no longer become a device name either.

- Placeholders instead of a page title ("Loading...", "Opening...", "Welcome to nginx!") no longer become a device name.

- Zabbix map: the name goes under the node, the IP below it (`{HOST.NAME}` and `{HOST.IP}`); a node without a name shows only the IP.

- Zabbix: the SNMP template is applied only to devices that answered over SNMP during the scan; the others get "ICMP Ping" (a router without SNMP no longer has a red mark).

- Quiet mode probes up to 64 addresses at a time instead of the whole subnet at once.

- Large modules are split by concern: the window glue (`app/src/controller/`), Zabbix, SNMP, map views, the "Connected to" list, the scheme canvas. The longest file is 432 lines instead of 1088.

- The "Sun" map layout places things by available room: rings by the number of devices, nested switches go in all directions to the nearest free place, lines do not cross each other or run over cards. It is also the default layout for the Zabbix map.

### Fixed

- Zabbix export: the file did not import. The map now has all required fields (and the 7.4+ entry), icons come from the standard set and sit in the `images` section, group UUIDs are version 4, repeated visible names get the IP, "ICMP Ping" no longer appears next to SNMP templates, a node with both agent and SNMP gets both interfaces. Checked by importing into Zabbix 6.0, 7.0 and 8.0.

### Added

- The "Connections" section explains every field: format, example and where to get the token or key (Proxmox, Portainer, Zabbix). The Zabbix address can be pasted as a whole link from the browser; only the root of the web interface is kept.
- Settings are pinned at the bottom of the sidebar, next to the version (as in Windows 11); the gear in the top bar is removed.
- "Export" is one button instead of "To Zabbix", the CSV icon and the button on the map: table to CSV, scheme (SVG and PNG, also from the table), Zabbix through the API and import files by version.

- Zabbix through the API in the window: a card in settings ("Connections" — address, token kept in memory only, a warning for HTTP, fingerprint of a self-signed certificate) and a "Via API…" item in the "To Zabbix" menu. Before sending there is a window "will add, will update my own, will not touch" with the list of foreign hosts and missing templates; the "Send" button creates hosts, the map and the dashboard. Checked on Zabbix 7.0.22: 51 devices, 43 own ones updated, 3 foreign ones not touched, no duplicates.
- The message at the bottom of the window is as wide as its text, not full width.

- Sending to Zabbix through the API: `ipscan --zabbix-api ADDRESS` (token in `ZABBIX_TOKEN`) shows "will add, will update, will not touch", and with `--yes` sends and creates a dashboard with the map. Hosts that a person created in Zabbix by hand (same IP or name without the `source: ip-scanner` tag) are not touched and appear on the map under their own name; templates missing in this Zabbix are skipped. HTTP only for addresses in your own network, with a warning. Checked on Zabbix 7.0.22: 42 hosts, repeated sending without duplicates.
- Zabbix map: subnets as pictures with a caption, subnet hosts as rays from it (before, lines ran to the gateway across the whole map).

- Portainer in the settings window ("Connections"): address, API key, fingerprint of a self-signed certificate. After a manual network scan, Docker networks and containers appear on the map under their host (a container in macvlan found by the scan goes under its Docker network); stopped ones are dimmed. The key is kept in memory only.
- Proxmox tells containers and VMs apart: the map has a "LXC" or "VM" badge, the card says "Proxmox: LXC CT 115 · node" or "VM 104 · node".

- Settings window (the gear at the top and "Settings" at the bottom of the sidebar): sections "Scan" (port mode, custom ports), "Access" (SNMP, SSH user), "Connections" (Proxmox), "Appearance" (theme, language, map layout), "Data" (history). The sidebar holds only networks, the scan and scan progress.

- Window: a "To Zabbix" button — an import file for version 6.0–8.0 in "Documents"; the "Proxmox address" and "Proxmox token" fields in the sidebar — after a manual scan, VM and container names are taken from Proxmox. Self-signed certificate: fingerprint and a "Trust this certificate" button (the fingerprint is remembered in settings, the token in memory only).
- ipscan, full-screen mode: names from Proxmox after the scan (`--proxmox`), the `Z` key — a Zabbix 7.0 import file in the current folder, the "Stealth" mode in the port switch (`p`).

- Names of VMs and containers from Proxmox: after a scan, `ipscan --proxmox https://node:8006` (token in `IPSCAN_PVE_TOKEN`, the PVEAuditor role is enough) sets names, IDs and node on devices, matched by MAC from the guest configuration. A self-signed certificate is accepted only by fingerprint (`--proxmox-fingerprint`); the first attempt shows it. In Zabbix: tags `pve-node` and `vmid`. The window got it together with settings (#14).

- `ipscan --zabbix VERSION`: scan and Zabbix import file to stdout (`ipscan --zabbix 7.0 > zabbix.yaml`), and how many hosts and groups to stderr. Checked on a real network: 14 hosts, the map, import into Zabbix 7.0.

- The "Stealth" scan mode: does not alarm antivirus or IDS — no ports, addresses shuffled one at a time with a 100–300 ms pause, ARP only in your own network, names only through the network's DNS server; a /24 takes about a minute. In the window it is the fourth mode button; in `ipscan` it is `--stealth` and a switch in full-screen mode.

- Stage 1: scan of the computer's networks (ping, ARP without administrator rights), vendor by MAC, device type, ports, names (DNS, NetBIOS, web), SSH banner.
- A devices table with search and sorting, a device card, actions: SSH, web interface, RDP, file shares, Wake-on-LAN, copy IP.
- A network map by levels: internet, gateway, subnet, devices by type.
- Styling from Nailhood (scales, fonts, radii) with the "Night shift" palette and color by device type.
- Portability: settings in `ip-scanner.json` next to the exe.
- Signing the exe with your own certificate: `tools/sign.sh`, trust on your own PCs — `trust-cert.ps1`.
- Demo mode `--demo N` to check the speed of the table and the map.
- `ipscan` — a scanner in the terminal without graphics: `--cli` (table), `--json`, a full-screen mode with a table, a network map as a tree, a card and SSH in the same terminal.
- Map: switches and access points as a separate level, VMs and containers with a "VM" badge and under their hypervisor. The device card has "Connected to": to a switch, an access point, a hypervisor or directly; a switch without an IP is added there and removed with the cross on the map. Links: from the scan — solid, by hand — dashes, VMs — dots.
- Device types "switch" and "access point".
- On the map, a device without a name shows the IP in large type, with the type under it.
- Names over mDNS: if the router's DNS has no record, the device is asked directly (port 5353) — this finds the names of Linux with avahi, printers, Apple devices.
- A custom name and type of a device in the card; remembered by MAC and survive an address change.
- Map layouts: "Tree", "Sideways" (the tree lying on its side), "Groups" (a switch, access point or hypervisor in a frame with its devices), "Sun" (devices as rays around their switch, switches linked by trunks). A switch on the map panel, the choice is remembered.
- The map works like maps do: the wheel zooms to the cursor (the point under the mouse stays in place), the left button with dragging moves the map; the buttons and Ctrl +/− zoom to the center of the visible area.
- Port and VLAN over SNMP: "Port" and "VLAN" columns in the table (and in `ipscan --cli`, CSV, JSON), in the card — the port with description, speed and PoE, the VLAN with its name; search "vlan 20", sorting by port and VLAN. A switch card has a port panel like on the chassis: color by VLAN, trunks, the port to the gateway, PoE, free ports, "many MACs" on a port; a click on a port opens the device. The map has a colored VLAN strip and a "by VLAN" layout. `--demo` has two switches with ports and VLANs.
- SNMP v2c and LLDP: if you set a community (a field in the sidebar; in `ipscan` — `--snmp` or `IPSCAN_SNMP_COMMUNITY`), after the scan switches and routers are queried read-only. From MAC tables and LLDP neighbors, devices take their place on the map under their switch, and the card shows "Switch port". VMs on a hypervisor port and wireless clients on an access point port go under them. A manual binding wins. The community is not written to disk.
- English window interface: chosen by the system language (Russian is used for Russian, Kazakh, Belarusian and Ukrainian), an RU/EN switch at the bottom of the sidebar. The translation is `crates/app/lang/en/LC_MESSAGES/ip-scanner.po`, the check is `tools/check-i18n.py`.
- `ipscan`: the network scheme in frames — the "3 scheme" tab in full-screen mode and `ipscan --scheme` as text.
- Export to Zabbix (core): a plan of hosts, groups, templates, tags and inventory from the last manual scan, and an import file with the map for the chosen layout. Zabbix versions 6.0, 6.2, 6.4, 7.0, 7.2, 7.4 and 8.0: the file format and the way to pass the API key for each; the server version is detected by `apiinfo.version`.
- `tools/check-size.py`: files longer than 450 lines of code.
- Windows build: `ip-scanner.exe` and `ipscan.exe`, signed.
- Your own ports on top of the standard 23: a field in the window sidebar, in `ipscan` — `-p 3000,9000` (up to 32 ports).
- The table to CSV for Excel (separator ";", UTF-8): a button next to search in the window, in `ipscan` — `--csv`. Values that look like a formula are escaped.
- History between scans: a "new" mark, missing devices as pale "offline" rows, "new N · offline M" in the summary, and in the card — when the device was first and last online. Stored only on this computer (`ip-scanner-history.json`), with a "Forget history" button.
- Map: zoom (buttons, Ctrl + wheel, Ctrl +/−), "fit to window" (Ctrl 0, by default the map fits itself), collapsing branches with a button on the tile edge, highlighting of search results, saving the scheme as SVG and PNG (to "Images", otherwise to the home folder).
- Ranges behind a router or VPN: the "+ range" field in the window sidebar, in `ipscan` — `-n 10.10.0.0/24`. Such a range is checked with ping and ports without ARP and hangs under the default gateway on the map.
- Addresses with a shared MAC (a floating cluster address, a second IP) are one tile with a "+1" mark on the map, and a list of addresses in the card.

### Changed

- Ports are probed quietly by default: one at a time with a 150 ms pause, 8 devices at once. Defender on network devices no longer treats the scan as an attack. The "Fast" and "No ports" modes are in the window sidebar; in `ipscan` they are the flags `--fast`, `--no-ports` and the `p` key.

### Fixed

- An SSH user name that starts with a hyphen is no longer accepted.
- MAC in JSON is a string `AA:BB:CC:DD:EE:FF`, not an array of bytes.
