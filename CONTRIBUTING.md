# How to contribute

[Русский](CONTRIBUTING.ru.md) · **English**

## Layers

```
crates/core     core: model, classification, scan orchestrator, map tree. No system calls.
crates/probes   everything that depends on the OS: interfaces, ping, ARP, DNS, NetBIOS, ports, banners.
crates/actions  launching external programs: SSH, browser, RDP, file manager, Wake-on-LAN.
crates/app      the Slint window: ui/*.slint and the glue to the core (src/).
crates/term     ipscan: table and JSON (print/), full-screen mode on ratatui (tui/).
```

Dependencies go only downward: `app, term → actions, probes → core`. The window and the terminal do not depend on each other; what they share lives in the core (search and sorting `core::query`, the map tree `core::topology`, demo data `core::demo`). The core knows nothing about the OS or the window; it is tested with fake probes (`scan.rs`, the test `finds_hosts_and_classifies`).

Keep files small: one concern, one module. A new kind of device data is a new method in the `Probes` trait and a module in `probes`, not a branch in an existing one.

## File size

A file is at most 450 lines of code (tests at the end of a file do not count). The check is `tools/check-size.py`. If a file grows, split it by concern: a folder with `mod.rs` (types, common assembly, a description of the sections in `//!`) and files per section. These are already built that way:

| Module | Sections |
|---|---|
| `app/src/controller/` | `scan`, `view`, `actions`, `prefs`, `snmp`, `map`, `edit`, `update`, `chrome` (own title bar, window without a system frame) — by window buttons |
| `core/src/zabbix/` | `version`, `templates`, `names`, `plan`, `map`, `yaml` |
| `core/src/snmp/` | `read` — which tables to read, `infer` — who sits behind which port |
| `core/src/layouts/` | `left_right`, `groups`, `sun` — by map layout |
| `app/src/map_view/` | `choices` — the "Connected to" list |
| `term/src/scheme/` | `canvas` — the pseudo-graphics canvas |

`impl Ctl` methods in section files are `pub(super)`: they are called by `mod.rs` and neighboring sections. What the sections share (fields, `toast`, helper functions) stays in `mod.rs`.

## Interface

- All labels are in `.slint` through `@tr(...)`. Rust passes only data and keys (`Kinds.fact`, `Kinds.message`), so that en/kk can be added without code changes.
- Colors are only `Theme` tokens (`ui/theme.slint`). The color of a device type is `Kinds.tint(kind)`.
- IP, MAC, ports and response time use the `Theme.mono` font.

## Terminal

- Everything that comes from a device (names, titles, banners) is printed through `labels::clean`, without control characters.
- The screens of the full-screen mode are checked by the test `tui::draw::tests` on `TestBackend`: `cargo test -p scanner-term table_card -- --nocapture` prints them as text.

## Security

Before changing the network part, read [docs/security.md](docs/security.md). In short: the only thing that goes to the internet is the update check on GitHub (`probes/src/update.rs`); do not add other outgoing requests. Data from devices is only shown and never substituted into commands.

## Checks before a commit

```bash
cargo fmt --all
cargo clippy --workspace
cargo clippy --workspace --target x86_64-pc-windows-gnu
cargo test --workspace
python3 tools/check-size.py
```

## Release

1. The version in `Cargo.toml` (`[workspace.package]`) is the release number.
2. Rename the "Unreleased" section in `CHANGELOG.md` and «Не выкачено» in `CHANGELOG.ru.md` to `## vX.Y.Z — DD.MM.YYYY`: the text from the English `CHANGELOG.md` becomes the release notes on GitHub and is shown in the "Updates" window.
3. Commit to main and run `tools/release.sh vX.Y.Z` (what the release machine needs is at the top of the script). The script builds and signs the exe, builds `ipscan` for Linux, builds `THIRD-PARTY-LICENSES.txt` (`tools/licenses.sh`, needs cargo-about), signs `SHA256SUMS` with an Ed25519 key and publishes the release on GitLab and GitHub. The programs see the release on GitHub.

A new dependency under a license that is not in `about.toml` stops the release: check the license and, if it is permissive, add it to the list.

Do not lose the release signing key: its public part is built into all released programs, and they cannot update with a new key.

## Commits

In Russian, with a prefix: `feat(...)`, `fix(...)`, `refactor(...)`, `docs(...)`, `chore(...)`. A notable change gets a line in both `CHANGELOG.md` and `CHANGELOG.ru.md`. `CONTRIBUTING.md` and `CONTRIBUTING.ru.md` are also edited together.

## Translations

Window strings are written in Russian in `@tr("…")`. The English translation is `crates/app/lang/en/LC_MESSAGES/ip-scanner.po` (no component context: one string is translated the same everywhere). After editing texts in .slint, run `tools/check-i18n.py`: it shows strings without a translation, and with `--write` appends them to the end of the file. Strings assembled by Rust (list items, CSV, the scheme, errors) are translated by `crates/app/src/i18n.rs`. `ipscan` is only in Russian for now.

The program icon is drawn in `crates/app/assets/icon.svg` and, for small sizes, `icon-small.svg`. After editing them run `tools/icon.sh` (needs librsvg2-bin and imagemagick): it rebuilds `icon-window.png` and `icon.ico`. `build.rs` in `crates/app` and `crates/term` puts the icon into both exe files with windres from mingw-w64.

## Demo, tasks, wiki

A new feature is first shown on the demo page `docs/demo/ip-scanner-demo.html` (a single file, no build) and moved into the program after edits. Each one gets a task in GitLab with a checklist and a label ("окно" (window), "ipscan", "ядро" (core), "демо" (demo), "проверка" (check — if real hardware is needed)). The wiki is kept together with the code: for a new feature or flag, update "Возможности" (Features), "Терминал ipscan" (The ipscan terminal) or "Карта и SNMP" (Map and SNMP); the details stay in `docs/`, and the wiki links to them. A document in `docs/` is edited in two files at once: the English one and the Russian `*.ru.md` next to it.

## No automatic scans

The network is scanned only by a person's action: the "Scan" button or running `ipscan`. Do not add timers, background or periodic scans — not to the window, not to `ipscan`, not for exports (Zabbix and the like take the result of the last manual scan).
