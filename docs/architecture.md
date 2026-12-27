# How the program works

[Русский](architecture.ru.md) · **English**

## Scan

`scanner_core::scan` receives a list of networks and an implementation of the `Probes` trait, and sends events into a channel:

1. The system's neighbour table (ARP cache): what is known without any queries.
2. For every address of the network, ping and an ARP request in parallel (up to 256 at once). If at least one answers, the device is alive and a `Host` event is sent at once.
3. Details: reverse DNS, NetBIOS, ports. `PortMode` sets how many devices are probed at once and the pause between ports (quiet: 8 devices and 150 ms; fast: 48 and all at once; no ports: ports are skipped). Then the HTTP title on open ports 80/8080/5000 and the SSH banner on 22.
4. Classification with `classify` and a repeated `Host` event with `complete = true`.

The "Stealth" mode (`PortMode::Stealth`, `core/src/pace.rs`): no ports; addresses are shuffled; requests go through a queue one at a time with a 100–300 ms pause with random jitter, while replies are awaited in parallel, so a /24 takes about a minute. On the local network only ARP is used (what is already in the neighbour table is taken first, and nothing is sent to those devices); behind a router only ping. The name comes only from the network's DNS server (`Probes::dns_name`), with no NetBIOS or mDNS to the device. Before the sweep it listens (`Probes::listen`, `probes/src/listen.rs`, parsing in `core/src/listen.rs`): multicast sockets on 5353 and 1900 with `SO_REUSEADDR`/`SO_REUSEPORT` hear announcements for `listen::QUIET` (3 s), then one mDNS query and one SSDP M-SEARCH go out from each own address with TTL 1, and listening goes on for `listen::AFTER_ASK` (3 s). Every sender in the targets counts as alive; the mDNS A-record name (UUID-like names are dropped) becomes the hostname, the SSDP `SERVER` header goes to `Host::upnp` and into classification. On Linux without privileges, ARP is triggered by an empty UDP datagram to port 9, one datagram per address. The quiet mode also no longer pings the whole subnet at once: 64 addresses at a time instead of 256.

An own network larger than /20 is cut down to a /20 around its own address (`NetworkInfo::scan_targets`); a range added by hand is scanned in full, since the user chose its size. Stop (`CancelToken`) is checked before each probe and also interrupts the stealth-mode pause and listening, so a stopped scan ends within a fraction of a second. On a rescan the window keeps the previous rows faded until the new scan confirms them; a scan run to the end removes the unconfirmed ones, a stopped one leaves them as they were.

A range behind a router (`NetworkInfo::range`, from /16 to a single address) is a network with `if_index = 0`: ARP and "this computer" are skipped for it, and devices are found only by ping. In the tree it hangs under the gateway of the default network.

The window is drawn by Slint's software renderer (`main.rs::pick_renderer`): FemtoVG (OpenGL) mixed up glyphs in its cache on some Windows video cards. `SLINT_BACKEND=winit-femtovg` brings OpenGL back. The window takes events with a timer every 100 ms and updates the Slint models in a batch: new devices rebuild the list, updates change rows in place.

## Probes by OS

| | Windows | Linux |
|---|---|---|
| ping | IcmpSendEcho in a pool of blocking threads | ICMP socket (surge-ping) |
| ARP | ResolveIpNetEntry2, GetIpNetTable2 | UDP datagram to port 9 and reading /proc/net/arp |
| names | own PTR query to the local DNS, NetBIOS UDP 137 | same |
| ports | TCP connect, 800 ms | same |

No administrator rights and no Npcap needed.

## Map

`scanner_core::topology::build(nets, hosts, wiring)` builds the tree: internet → gateway → subnet → equipment → devices. The scan sees the network by IP and knows only "a device in this subnet"; the tree goes deeper using three sources:

- network equipment (`DeviceKind::Switch`, `AccessPoint`, a second `Router`) is guessed by `classify` from the name, the web page title and the vendor;
- VMs and containers are recognised by the hypervisor's MAC block (`core/src/virt.rs`: Proxmox, VMware, Hyper-V, VirtualBox, QEMU/KVM, Xen, Docker). If there is one hypervisor in the subnet, its VMs go under it. The hypervisor's own bridge may have a MAC from the same block, so the hypervisor itself is not counted as virtual;
- manual wiring `Wiring` from the settings: what is connected to what, and switches without an IP. A device in it is identified by MAC (survives an address change), a network by the MAC of its gateway or by the subnet (`NetworkInfo::wiring_key`). A reference to a missing node or to another subnet is dropped, and loops are broken.

Addresses with a shared MAC in one subnet (`topology::shared_mac`, at most three, otherwise it is the router's proxy ARP) are merged into one node, and the other addresses go to `extra_ips`.

The window applies custom names and types (`core/src/notes.rs`, key is `Host::key`, that is, the MAC) to every device that arrives; a manual type that was cleared is guessed again.

Every link has a kind (`Link`): from the scan, solid; manual, dashes; VM, dots.

`core/src/layout.rs` lays out the tree: subnets side by side, under each node a trunk on the left, leaves in a grid of 5 per row, below them branches with their own children. At most 300 leaves are drawn per node, and the rest is shown as an "N more" tile. `app/src/map_view.rs` turns the layout into Slint models and builds the "Connected to" list for the card (`map_view/choices.rs`): the equipment and hypervisors of the same subnet, except the device itself and what hangs under it.

Layouts live in the core: `core/src/layout.rs` is "Tree", `core/src/layouts/` holds "Sideways" (`left_right.rs`), "Groups" (`groups.rs`, `Frame` boxes) and "Sun" (`sun/`, slanted `Line` lines, trunks between switches are thicker; layout by place: the ring of devices grows until it fits cleanly, nested centres look for the nearest place without line crossings, `place.rs`, geometry in `geom.rs`). The window draws the slanted lines as one `Path` contour per colour. The same layout goes into the Zabbix map.

On top of the layout, `map_view::render` collapses branches (descendants of a collapsed node are removed before layout, and the node shows how many are hidden) and dims what does not match the search. The interface computes zoom itself: coordinates, sizes, margins and fonts are multiplied by `zoom`, so clicks hit the tiles at any zoom. `app/src/map_export.rs` builds an SVG from the same layout and draws a PNG through resvg with built-in fonts.

## SNMP

`probes/src/snmp.rs` is a small SNMP v2c client of our own: GetBulk encoding and reply parsing (BER) with bounds checks, walking a subtree in chunks. `core/src/snmp/` knows (`read.rs`) which tables to read (sysName, ifName/ifDescr, dot1dBasePortIfIndex, dot1qTpFdbPort with a fallback to dot1dTpFdbPort, lldpRemChassisId) and places devices (`infer.rs`): a device is seen by all switches on its path, and the nearest one is the switch where it sits on a port that does not face the gateway and where the ports below have no other candidates. If there is a hypervisor on the same port, VMs go under it; if it is an access point, phones and other wireless devices. The device's VLAN is taken from the Q-BRIDGE key (fdbId almost always equals the VLAN number); with the old BRIDGE-MIB it is the port's default VLAN (dot1qPvid). A port is supplemented with ifAlias, ifHighSpeed, ifOperStatus and PoE (pethPsePortDetectionStatus); a trunk is a port with tags in some VLAN or in several VLANs (the bit masks dot1qVlanCurrentEgressPorts/UntaggedPorts). The port panel (`PortInfo`) goes into the switch's `Host::panel`: how many MACs are on the port and which of them were found. The "by VLAN" map view (`map_view::regroup_by_vlan`) rebuilds the tree: under a subnet there is a node per VLAN. The result is `Host::uplink`; in the tree the order is: manual wiring → SNMP → VMs under the single hypervisor.

Router subnets: `core/src/snmp/routes.rs` reads, from routers and the gateway that answered, interface addresses (ipAddrTable, a subnet right behind the router), routes (ipCidrRouteTable; inetCidrRouteTable and the old ipRouteTable only when the newer table is missing) and ARP (how many addresses of the subnet are alive). `Report::subnets` keeps everything; `routes::unknown` drops the default route, /31–/32, wider than /16, service addresses and anything that overlaps a known network or another offer. The window shows the rest under its router's gateway (`side.rs`, row kind `suggest`) with a radar button: it adds the subnet as a range and starts a scan (`scan_subnet`). `ipscan --snmp` prints them after the SNMP line with a ready `-n`.

`core/src/camera/mod.rs` has no network code: it parses ONVIF WS-Discovery replies (`ProbeMatch`: service address, types, scopes `name`/`hardware`), RTSP `OPTIONS` replies (`Server`), knows the camera brands and tells a recorder by its type or model (NVR/DVR/XVR, Hikvision DS-7/8/9). `probes/src/onvif.rs` sends the search to 239.255.255.250:3702 from each own address (socket2 for `IP_MULTICAST_IF`, TTL 1) and makes the RTSP request. In the scan (`scan/mod.rs`) the search starts together with the address checks; the details of each device wait for its result (`OnceCell`), then RTSP if 554 is open. The result is `Host::camera`; `classify` trusts it before any guess.

Snapshots and video: `core/src/camera/media.rs` knows each brand's snapshot and RTSP paths, builds the ONVIF requests (`GetProfiles`, `GetSnapshotUri`, `GetStreamUri`) and parses the replies, and checks that an address returned by a camera points to the camera itself (`own_url`). `probes/src/http_auth.rs` is a small HTTP client with Digest (random cnonce) and Basic (only with `Creds::basic`, otherwise `SnapError::Plain`); `probes/src/camsnap.rs` tries the place that worked last time, then the brand's paths, then ONVIF, and signs ONVIF requests with a WS-Security digest (SHA-1 from `ring`). The window: `app/src/controller/cams/` and `ui/views/cameras.slint` (global `Cams`). Frames are asked from `on_tick` only while the tab is open, decoded by `zune-jpeg` off the UI thread and shrunk to 960 px for the wall. Video opens in VLC (`actions::video`).

Private LTE: `core/src/lte.rs` has no network code. `kind` tells a core, a station and a subscriber by vendor, web page title and name words (whole words, trailing digits dropped: "epc-01" → "epc"); `classify` asks it before the router rules, since Teltonika answers with a LuCI page. `with_pools` marks the core's SNMP subnets as a subscriber pool (`Source::Pool`) and gives an Open5GS core without them its default pool 10.45.0.0/24 (`Source::PoolDefault`); then the same `routes::unknown` filters them as router subnets. `Branch` knows the single core and the single station: `topology::build` puts the station under the core and a subscriber under the station (after the recorder, before SNMP: a subscriber talks over radio, the MAC on the port is the core's), and hangs the subscriber range under the station instead of the gateway.

LTE data is `lte::Info` in `Host::lte` (with its origin: SNMP, web, modem, core). Parsing has no network code: `lte/snmp.rs` (the Teltonika modem table `48690.2.2.1` and MikroTik `mtxrLTEModemTable`), `lte/web.rs` (Huawei HiLink XML, ZTE JSON, Open5GS metrics `enb_ue`/`enb`), `lte/modem.rs` (`mmcli -J`), `lte/mbn.rs` (Windows Mobile Broadband values). `snmp::poll` reads the SNMP tables of Teltonika/MikroTik routers and LTE subscribers (`Report::lte`). The rest is asked by the window when a card is open (`controller/lte.rs` → `probes/src/lte.rs`, and `probes/src/modem/` for the modem in this computer: ModemManager on Linux; on Windows COM `IMbnInterface`, topped up with the cell and RSRP from WinRT `MobileBroadbandModem` for the same SIM); `get_with` in `http_auth.rs` sends a GET with custom headers (`Referer`, `Cookie`, the Huawei token). Card: `lte-*` lines, `InfoLine::level` gives the signal bars.

Recorder channels: `core/src/camera/recorder.rs` parses the channel list (Hikvision ISAPI `InputProxy/channels` and `inputs/channels`, Dahua `configManager` `ChannelTitle` and `RemoteDevice`, otherwise one ONVIF profile per video source) and knows each brand's channel snapshot and stream paths; `probes/src/recorder.rs` makes the requests with the camera password. The window asks a recorder for its channels once, when the tab opens (`controller/cams/chans.rs`); a tile is keyed by `ip` or `ip/channel`. A channel whose camera address is a found camera gets no tile of its own: the camera gets `CamInfo::via`, and `topology::build` puts it under the recorder (after manual wiring, before SNMP).

Keys: `app/src/secrets.rs` wraps the `keyring` crate (Windows Credential Manager, Secret Service over zbus on Linux without libdbus, macOS Keychain); every call runs in its own thread and answers through a channel. `app/src/controller/keys.rs` reads the saved keys at startup and puts them through the same setters a person uses (`set_pve_token`, `set_pt_key`, `set_zbx_token`, `set_snmp`, the camera login), saves a copy when a key is entered, and turns the store on or off (`Settings::secrets_off`). The card is `ui/views/keys.slint` (global `Keys`), which also holds the "looks like Portainer" hint: port 9443 (`ports::PORTAINER`) found while no Portainer address is set. In `ipscan`, `--portainer` reads `IPSCAN_PORTAINER_KEY` (`term/src/source.rs`); `--cli` adds a container table (`print/docker.rs`), `--json` a `docker` field, the full-screen mode a summary line.

## Zabbix

`core/src/zabbix/` decides what to create in Zabbix from the last manual scan and writes the import file. We assume a bare Zabbix: the groups "Сканер/<category>" and "Сеть <subnet>" are created (the program names them in Russian); templates come only from the standard distribution and only when they will work (Proxmox if 8006 is open, agent if 10050 is open). There are no secrets in the plan: the access macros are empty, with type `SECRET_TEXT`.

The versions are in `version.rs`: 6.0, 6.2, 6.4, 7.0, 7.2, 7.4, 8.0. How they differ for us:

| | 6.0 | 6.2 | 6.4–7.0 | 7.2–7.4 | 8.0 |
|---|---|---|---|---|---|
| groups in the import file | `groups` | `host_groups` | `host_groups` | `host_groups` | `host_groups` |
| API key | `auth` field | `auth` field | `Bearer` header (the field is still accepted) | header only | header only |
| API access in the role | present | present | present | present | off for new roles, a list of methods is needed |

`Version::from_api` reduces the `apiinfo.version` reply to the nearest known version from below: intermediate (7.3) and future (8.2) releases read the format of the previous one. Below 6.0 is not supported: Zabbix itself no longer supports 5.x, and the templates are named differently there.

The import file was checked on live Zabbix 6.0.49, 7.0.32 and 8.0.0 (`configuration.import`, then again, with no duplicates): 26 hosts of demo data with templates and a map. What had to be taken into account:

- the map in 6.0–7.2 requires all fields of the map, element and link, even empty ones; in 7.4+ the element requires `zindex`, and the link is written with the line type by name (`SINGLE_LINE`) and without `linktriggers`;
- the map looks for icons only among the pictures of the `images` section of the same file: we list the standard ones by name without content; when importing through the interface, do not tick "Images";
- the pictures come only from the standard distribution (`Router_(64)`, `Switch_(64)`, `Server_(64)`, `Disk_array_2D_(64)`, `Workstation_(64)`, `Printer_(64)`, `Phone_(64)`, `Network_(64)`); there is no camera in the set;
- group UUIDs are version 4, otherwise "UUIDv4 is expected";
- the visible host name is unique, like the technical one: a repeat gets the IP in brackets;
- SNMP templates already contain `icmpping`, so "ICMP Ping" is not added to them;
- a Zabbix map has a 64 icon and two lines of label, so the window's layout cell is stretched to ~190×150, the map is shifted to the exported hosts, and under a host there is the number of problems, not their text (`expandproblem: 0`); Zabbix draws straight lines, so the "Sun" view suits it best; the Zabbix map screen has no zoom, and the "Map" widget on a dashboard shows it whole, so for Zabbix "Sun" is laid out for 16:9 (`layouts::arrange_wide`: nested centres to the right and left, a penalty for extra height);
- the agent template needs an agent interface and the SNMP template needs SNMP: with both, the host has two interfaces.

Check: `cargo run -p scanner-core --example zabbix_yaml -- 7.0 sun > zbx.yaml` and import through the API. Checked on Zabbix 7.0.

Sending through the API: `zabbix/sync.rs` compares the plan with what already exists (`host.get` with tags): our own host (tag `source: ip-scanner`) is updated under its technical name, a foreign one with the same IP or name is not touched and is referred to from the map, the rest are added; templates that do not exist in this Zabbix are removed from the file. The network part is `probes/src/zabbix.rs` (JSON-RPC over `probes/src/https.rs`). In the window it is `app/src/controller/zabbix.rs` and `ui/views/zabbix.slint` (global `Zbx`: the settings card and the preview window), in `ipscan` it is `--zabbix-api` and `--yes`.

The preview also tells what sending would break and lets you choose. `state` asks whether the map already exists (`map.get` by name): then it warns that manual edits on it will be lost and offers to leave the map and dashboard alone (`Options::map = false`). `zabbix/reach.rs` compares the server address (from the web address, a name through DNS) with the scanned networks: the ones it is not in are listed with a checkbox and a hint about Zabbix proxy (`Options::skip_nets`); whether the server really reaches them cannot be checked from here. `zabbix/docker.rs` adds the group «Контейнеры Docker» from Portainer, off by default (`Options::docker`): a running container becomes an inventory host with no interface or templates (image, stack, host and ports in tags), is not on the map and is matched with Zabbix by name only; a container with its own address on the network (macvlan) is the scanned host, which gets the group and tags. The map is built in the view chosen on the map in the window (`Settings::map_style`), in `ipscan` it stays "Sun". After the import `zabbix/links.rs` ties map links to the switch port triggers: `map.get` with elements and links, `trigger.get` "Link down" on the hosts at both ends, the trigger whose name starts with `Interface <port>(` goes on the link with the port label, then `map.update` with all links (on Zabbix 7.2+ also `indicator_type`, if `map.get` returned it). Port triggers appear only after the SNMP template discovers the interfaces, so links are colored from the next send on.

The other parts: `templates.rs` holds templates and map icons, `names.rs` the technical name in Latin letters and stable group UUIDs, `plan.rs` hosts, tags and inventory, `map.rs` the map for the chosen view, `yaml.rs` the import file.

## Proxmox

`core/src/pve.rs` parses the API replies, `probes/src/pve.rs` requests them (GET only, the PVEAuditor role is enough): version, nodes, `cluster/resources?type=vm` and the configuration of each guest, from which the MACs are taken (`net0`, `net1`…). A device with such a MAC gets `Host::pve` (name, number, node); the name from Proxmox takes priority over DNS. The node that answers at the API address gets the node name if it is the only one in the cluster.

HTTPS is `probes/src/https.rs`: rustls, the certificate checked against the webpki-roots roots or a pinned SHA-256 fingerprint (Proxmox's is self-signed). The check is never turned off; if it fails, the error carries the fingerprint so the person can verify and set it.

## How to reach

`core/src/access.rs`: the path from this computer to a device over the same tree as the map (network → switches → device, ports from SNMP); for a network behind a router, through the gateway. A scan finds only what answered this computer, so the program cannot tell when a jump host is needed: the person picks one in the card, and the suggestions are devices with open SSH, those with addresses in two networks first (the same MAC in another network). The choice is kept in `ip-scanner.json` by MAC (`jumps`). The ready commands live there too: `ssh -J`, and `ssh -N -L` tunnels for web and RDP. The window side is `app/src/controller/reach.rs` and `ui/views/reach.slint` (global `Reach`); while "How to reach" is open, the map shows only that path.

SSH and tunnels run in the system terminal (`actions`): on Windows, Windows Terminal, otherwise PuTTY (direct only, it cannot do `-J`), otherwise `ssh` in a console window; on Linux, a terminal emulator. There is no built-in terminal in the window: the system one already handles keys, the agent and known hosts, and a custom one would have to redo all of that.

## History

`core/src/history.rs`: after a finished (not interrupted) scan, the window compares what it found with the history. A device is new if it was not on a network that already has history (the first scan of a network marks nothing as new). A gone device was on a scanned network and did not answer; it is added as a pale row if nobody has taken its last address.

The same comparison yields events for the journal (`core/src/journal.rs`): appeared, gone, back, new address. An event is a change since the previous scan of that network, so a device that stays offline is written once (`Seen::away`). A MAC with several addresses has not moved while its previous address still answers. If none of several known devices of a network answered, the link to the network is down and nothing is written. The journal keeps 90 days and at most 5000 events; the window shows it in `controller/journal.rs` and `ui/views/journal.slint`, with days in the computer's local time.

## Updates

`core/src/update.rs` has no network code: which version is newer, which release file this program needs on this system (`ip-scanner.exe`, `ipscan.exe`, `ipscan-linux-x86_64`; there are no window builds for Linux and macOS in the releases), and parsing of the GitHub reply and of the `SHA256SUMS` lines. `probes/src/update.rs` makes the `releases/latest` request, downloads with redirects (`https::get_file`, up to 96 MB), checks the Ed25519 signature (`ring`) and SHA-256, replaces the running file (`replace_self`) and cleans up `*.old` at startup. The window is `app/src/controller/update.rs` and `ui/views/updates.slint` (global `Upd`: the settings section and the version mark in the title bar); after the replacement the window starts the new copy and closes. The terminal is `term/src/update.rs`, `ipscan --update`. "Install from file…" (`from_file`) reads the chosen exe and the two files next to it and runs the same checks without the network; the file dialog is `app/src/win_open.rs`, in its own thread. A release is built and signed by `tools/release.sh`. What goes over the network: [security.md](security.md#updates).

## Terminal

`ipscan` (`crates/term`) uses the same scan as the window. In the `--cli` and `--json` modes it waits for the scan to finish (progress goes to stderr) and prints the result in one piece. The full-screen mode takes events every 100 ms, like the window.

The map in the terminal is the same tree without manual wiring (`ipscan` stores nothing): internet → gateway → subnet, under the subnet the equipment and hypervisors with their VMs, this computer and groups by device type. Branches collapse; search hides empty groups.

The boxed scheme (`term/src/scheme/`) is drawn on a canvas of characters (`canvas.rs`): lines merge by direction bits (up, down, left, right), so joints and corners come out right on their own. It is also printed by `ipscan --scheme`. Every switch, access point and hypervisor gets its own frame with only its devices; nested equipment follows in a frame of its own marked "на sw-core Gi0/24" ("on" the parent, with the port from SNMP).

SSH runs in the same terminal: the interface hands over the screen to `ssh` and comes back after it exits. External programs (browser, RDP, file manager) are started with input and output disabled, so their messages do not land on top of the interface. On Linux without `DISPLAY` and `WAYLAND_DISPLAY` they are not started at all: the web address is copied through OSC 52.

## Window place

`app/src/window_place.rs` stores position, size and "maximized" in `ip-scanner-window.json` 400 ms after the window stops moving, and on exit. The place is restored before the window is shown; on the first window event it is checked against the monitors, and a window whose title bar cannot be grabbed goes to the main one.

## Settings

`ip-scanner.json` next to the exe (portable). If it cannot be written there, the user's settings folder is used (`%APPDATA%\IP Scanner\config`). It stores the theme, language, view and map layout, the SSH and camera users, disabled networks, ranges behind a router, port mode and extra ports, manual map wiring, custom device names and types, the Proxmox, Portainer and Zabbix addresses with certificate fingerprints, and the update and key-storage settings (full list in `docs/security.md`). Scan results are not saved. Settings and history are written atomically (`settings.rs::write_atomic`: a `.tmp` file next to it, synced to disk, renamed over), so a crash mid-write leaves no half file. A file that cannot be parsed is copied to `ip-scanner.json.bak` (or `ip-scanner-history.json.bak`); the window takes the defaults and says so at startup.
