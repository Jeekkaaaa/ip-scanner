# Design

[Русский](design.ru.md) · **English**

The base is a 4 px spacing scale, radii of 8/10/12/16 px, Literata for headings, Inter for the interface. Blocks differ by background tone, not by borders. One accent per screen.

The colours fit a network tool: the "Night shift" palette (chosen on 17.11.2026 from three options: graphite and teal, night shift, signal):

- dark theme: background #0a101c, cards #121b2e, text #e2e9f6, accent #5b93ff;
- light theme: background #f1f4f9, cards #fbfcfe, text #0f1830, accent #2456d6;
- each device type has its own icon and backing colour (`Theme.kind-*`, `Kinds.tint`): router is blue, server teal, hypervisor violet, storage amber, camera red, phone pink, smart home green.

Technical values (IP, MAC, ports, latency, subnets) use Geist Mono.

All values are in `crates/app/ui/theme.slint`.
