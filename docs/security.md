# Security and privacy

[Русский](security.ru.md) · **English**

## Where the program connects

Scans are started only by a person: with the "Scan" button or the `ipscan` command. There are no automatic scans on a schedule or in the background. This is a project decision; do not add them.

Only to devices on the networks the computer is connected to, and only when "Scan" is pressed:

- ping and ARP to the addresses of the selected networks; for ranges added by hand (behind a router, VPN) only ping;
- TCP connections to 24 ports on the devices found (not in the "No ports" mode);
- `GET /` over plain HTTP on ports 80, 8080, 5000 (header `User-Agent: ip-scanner`, nothing else);
- reading the SSH banner (no login, no data sent);
- NetBIOS status query on UDP 137;
- camera search: one ONVIF WS-Discovery query (two `Probe` messages, cameras and ONVIF devices) to the multicast group 239.255.255.250:3702 from each of the computer's own networks, TTL 1, so it does not cross a router; replies are collected for 2.5 s. Not sent in "Stealth";
- `OPTIONS` over RTSP (TCP 554) to devices with port 554 open: one request without a password, the reply is limited to 2 KB and 1.5 s;
- only while the "Cameras" tab is open: snapshot requests over plain HTTP to the cameras and recorders found, at most one every 2 s per camera, once a second for the camera open as a large frame (4 at a time). First the brand's own path (Hikvision ISAPI, Dahua `snapshot.cgi`, Axis, Uniview), then ONVIF `GetProfiles` → `GetSnapshotUri`. A recorder is also asked once for its channel list (Hikvision ISAPI, Dahua `configManager`, or ONVIF `GetProfiles`), and each channel's snapshot is taken from the recorder, not from the camera behind it. A password is sent only when the camera asks for it (HTTP Digest, WS-Security UsernameToken digest for ONVIF). Basic over plain HTTP sends the password in clear text, so only cameras found over ONVIF or RTSP get it; others get it only after "Send anyway" on the tile, until the program restarts. The password is entered in the tab, is one for all cameras and is never written to `ip-scanner.json` (a copy goes to the system keystore, see below). A wrong password costs one failed login per address: after the first refusal no other paths or channels are tried, and an address that has not yet given a frame gets one request at a time. An address that rejected the password is not asked again until the password is entered again: recorders lock the account after a few failed attempts. An address the camera returns (ONVIF snapshot or stream) is used only if it points to the camera itself. A reply is limited to 4 MB and 4 s, a frame to 8192×8192;
- only when a person opened the card and nothing is known about the device's LTE yet: for an LTE subscriber with port 80, a GET without a password to the Huawei HiLink web page (`/`, `/api/device/signal`, `/api/net/current-plmn`, `/api/dialup/profiles`, with the cookie and token the router itself handed out) or ZTE (`/goform/goform_get_cmd_process`, read only); for an LTE core with port 9090, GET `/metrics`; in the "This computer" card on Linux, `mmcli -J` (ModemManager, read only: we do not turn on the modem's signal polling), on Windows the system Mobile Broadband interface (read only, nothing is sent to the network). No answer means we ask again the next time the card opens;
- "Open video in VLC" passes VLC an `rtsp://user@camera/…` link without the password: VLC asks for it itself, so the password does not appear in the process list;
- only if a Proxmox address is set: HTTPS GET to its API (version, nodes, list of VMs and containers, their configuration, for the MAC). The token goes in the `Authorization` header, over HTTPS only; the certificate is checked against the roots or a pinned fingerprint, and the check is never turned off. In `ipscan` the token is passed only through `IPSCAN_PVE_TOKEN`, not on the command line; the PVEAuditor role (read-only) is enough;
- only if a Portainer address is set: HTTPS GET to its API (environments, networks, containers). The key goes in the `X-API-Key` header; nothing is written to Portainer. In `ipscan` (`--portainer`) the key is passed only through `IPSCAN_PORTAINER_KEY`, not on the command line. Port 9443 is among the scanned ports: when it is open and no Portainer address is set, the window suggests that address, and nothing is sent to it until a key is entered;
- only through "Export → Send via API…" (window) or `ipscan --zabbix-api` (with `--yes`): JSON-RPC to Zabbix. First reading (`apiinfo.version`, `host.get`, `template.get`, `map.get`; the server's name is resolved through DNS to compare with the networks); writing (`configuration.import`, port triggers on map links via `trigger.get` and `map.update`, dashboard) only after a preview and confirmation by a person. Hosts without the tag `source: ip-scanner` are not changed. The token is kept only in the window's memory or in `ZABBIX_TOKEN`;
- secrets (tokens, keys) are sent only over HTTPS; HTTP is allowed only for private addresses, with a warning in the window and in the `ipscan` output. A self-signed certificate is accepted only by a pinned SHA-256 fingerprint;
- only if a community is set: SNMP v2c GetBulk (UDP 161) to the network's switches, access points and routers. It reads sysName, port names, the MAC table (BRIDGE-MIB, Q-BRIDGE-MIB) and LLDP neighbours; from routers and the gateway also interface addresses (ipAddrTable), the routing table (ipCidrRouteTable, else inetCidrRouteTable, else ipRouteTable) and ARP (ipNetToMediaTable). A subnet found there is only offered: it is scanned when a person presses its button. Nothing is written. A community is a password, so it is never written to `ip-scanner.json` (a copy goes to the system key store, see below); in `ipscan` it is better passed through `IPSCAN_SNMP_COMMUNITY` than on the command line. Replies are parsed by the program's own codec with length checks; a table is limited to 20,000 rows;
- PTR query for a name sent to the device itself over mDNS (UDP 5353, only its answer is accepted);
- "Stealth" only: listening on the mDNS (UDP 5353) and SSDP (UDP 1900) groups, plus one mDNS query and one SSDP M-SEARCH per own network, TTL 1;
- PTR queries for names go **only to DNS servers with private addresses** (router, local DNS). Public DNS servers from the system settings (8.8.8.8, 1.1.1.1 and so on) are not used, so the list of internal addresses does not leave the network.

Apart from the update check (below), the program does not go to the internet: no telemetry, no database downloads, no error reports. The vendor database is built into the exe.

## Updates

The only request to the internet goes to GitHub, where the releases are:

- the window asks `api.github.com/repos/Jeekkaaaa/ip-scanner/releases/latest` at startup, at most once a day; it can be turned off in "Settings → Updates" (then only with the "Check now" button). Demo mode does not check;
- `ipscan` never checks on its own, only on the command `ipscan --update`;
- the request carries only `User-Agent: ip-scanner`: no addresses, names or scan results. GitHub sees the computer's IP, as when opening any page;
- HTTPS only, the certificate is checked against the roots (webpki-roots), redirects only to HTTPS (GitHub serves release files from its own storage);
- a new version is installed only with the "Update and restart" button (window) or the command `ipscan --update`. The order: `SHA256SUMS` and its signature `SHA256SUMS.sig` → Ed25519 signature check with the public key built into the program (`crates/probes/src/update.rs`) → the version in the list's first line (`# ip-scanner vX.Y.Z`, it is under the signature) is compared with the release tag → file download → SHA-256 comparison with the list. If anything does not match, nothing is changed. So a foreign file cannot get in, even if the release on GitHub is replaced without the project key, and a signed old release cannot be passed off as a new one. A list without the version line (releases before v0.2.9) is not accepted;
- "Install from file…" (window, Windows) makes no network requests: `SHA256SUMS` and `SHA256SUMS.sig` must lie next to the chosen file. The signature, the version from the signed list (only newer than the installed one) and SHA-256 are checked;
- replacement: the new file is written next to the old one (`.ip-scanner.exe.new`); on Windows the old one is renamed to `ip-scanner.old.exe` (a running exe cannot be overwritten, but can be renamed) and deleted at the next start. If there are no rights to the folder (Program Files), the result is an error with a link to the release page, and the program stays as it was;
- the private release signing key is kept outside the repository by whoever makes the release (`tools/release.sh`).

## Port scanning and protection on devices

Defender, antivirus software and IDS treat it as a port scan when a single computer gets connections to a dozen different ports within a fraction of a second. The program used to do exactly that: 23 connections at once, to 48 devices at the same time. On the network's Windows machines this raised alarms.

Now the port mode is chosen in the window (sidebar, "Ports") or with an `ipscan` flag:

| Mode | How | /24 with 14 devices |
|---|---|---|
| Quiet (default) | connections to one device's ports 150 ms apart, 8 devices at a time | ~7 s |
| Fast, `--fast` | all ports at once, 48 devices | ~1.5 s |
| No ports, `--no-ports` | only ping, ARP, DNS, NetBIOS | ~2 s |
| Stealth, `--stealth` | first 3 s of listening to mDNS and SSDP, then one mDNS query and one SSDP M-SEARCH per own network and 3 s more; no ports; addresses in random order, one at a time with a 100–300 ms pause; on the local network only ARP (devices already known from the neighbour table are not touched), behind a router only ping; a name only from the network's DNS server | ~1 min per /24 |

Protection on a device sees only connections to itself, so what matters is the pause between ports, not the number of devices. Quiet mode is not a guarantee: strict rules or a network IDS can notice a slow sweep too; it also probes up to 64 addresses at once. To avoid alerts, use "Stealth": no port connections, no bursts of ICMP, no NetBIOS or mDNS queries to devices. It is slower and finds less (NetBIOS names, ports and web page titles are not visible). Before the address sweep it listens: what devices announce on their own over mDNS (224.0.0.251:5353) and SSDP (239.255.255.250:1900) is heard without administrator rights, through ordinary multicast sockets that share the ports with system services (avahi, the Windows SSDP Discovery service). After 3 s of silence it sends one mDNS query (`_services._dns-sd._udp.local`) and one SSDP `M-SEARCH ssdp:all` per own network, TTL 1, and listens 3 s more: two multicast packets instead of a query to every address. A device heard this way counts as found even if it did not answer ARP; its mDNS name and UPnP `SERVER` go into the card. Listening to ARP needs administrator rights (Npcap, raw sockets), so it is not done: the neighbour table stands in for it. On Linux without privileges, ARP is triggered by an empty UDP datagram to port 9, one per address.

All modes start only by a button or a command. There are no background or periodic scans.

## What is stored

`ip-scanner.json`: theme, language, view and map layout, whether the sidebar is hidden, the SSH and camera user names, disabled networks, ranges behind a router, port mode and extra ports, the manual map wiring, the Proxmox, Portainer and Zabbix addresses with their certificate fingerprints, whether update checks are on and when the last one was, and whether keys are kept in the system key store. The wiring holds the MAC addresses of devices that the user connected to a switch or access point by hand, the MAC of their network's gateway, and the names and types the user gave to devices (by MAC), and the jump hosts picked in "How to reach" (device MAC → jump host MAC). Nothing else about the network is written to the file. Scan results live only in memory while the window is open. `ipscan` saves nothing.

Keys and passwords (Proxmox and Zabbix tokens, the Portainer key, the SNMP community, the camera password) are never written to `ip-scanner.json`. By default the window keeps a copy in the system key store: Windows Credential Manager, the Secret Service on Linux (GNOME Keyring, KWallet), the Keychain on macOS. The entries are named `ip-scanner` / `proxmox-token`, `portainer-key`, `zabbix-token`, `snmp-community`, `camera-password`; they belong to the current user of this computer and do not move with a portable copy of the program. "Settings → Connections → Key storage" turns this off (the saved entries are deleted then) and has "Forget saved keys". If the store does not respond, keys stay in memory only and the card says so. Store access runs in its own thread. The camera user name is not a secret and is kept in `ip-scanner.json`.

## History

The window keeps the scan history in `ip-scanner-history.json` next to the settings: for each device the MAC, last IP, name, vendor, type, and when it was first and last on the network. The file is never sent anywhere, holds at most 5000 devices, and the "Forget history" button in "Settings → Data" deletes it together with the journal. `ipscan` keeps no history.

The journal, `ip-scanner-journal.json` in the same place, lists the changes the scans noticed: time, what happened, MAC, address and previous address, name, vendor, type. It holds 90 days, at most 5000 events, and is never sent anywhere either. `ip-scanner-window.json` holds only the position and size of the window.

## Data from devices

Names, page titles, banners, NetBIOS names and ONVIF and RTSP replies (brand, model, service address) come from foreign devices and are treated as untrusted: they are only shown as text and never put into commands. Only the IP (parsed as an address), the port and the SSH user name go into commands, and the user name is checked: Latin letters, digits, `.`, `_`, `-`. The web interface is opened only by `http://` or `https://` to the device's own address. An HTTP response is limited to 32 KB and 1.8 s.

An SSH user name cannot start with a hyphen, otherwise `ssh` would take it for one of its own flags.

"How to reach" opens nothing by itself: a tunnel (`ssh -N -L`) starts only on a button press, in a terminal where the person logs in to the jump host, and closes with that window. Only addresses from the scan, the port and the checked user name go into the command.

In the terminal (`ipscan`), strings from devices are stripped of control characters before output. Otherwise a device could send an escape sequence and reconfigure the terminal (change the title, replace text on the screen). JSON escapes them itself. Copying through OSC 52 sends the terminal only our own IPs, MACs and URLs.

`unsafe` appears only in Windows API calls (ping and ARP); the buffers for them are sized according to the documentation.

## Dependencies

`cargo audit` (RustSec), 17.11.2026: no vulnerabilities. There are 7 "library is unmaintained" warnings in Slint's nested dependencies (bincode, chrono, ttf-parser, zbus for Linux); they do not affect operation or security now, and we watch them when updating Slint.

## Things to keep in mind

- A scan is noticeable: intrusion detection systems on a corporate network may raise an alarm. Scan only your own networks or with the owner's permission.
- The exe is signed with its own certificate "Jeekkaaaa (IP Scanner)". It is trusted only on computers where `trust-cert.ps1` has been run. A public release needs a certificate from a certificate authority (OV) or Azure Artifact Signing; SmartScreen reputation still builds up over time.
- The private signing key never goes into the repository: the password-protected PFX is on the build machine, and `dist/` holds only the public `ip-scanner-codesign.cer`.
