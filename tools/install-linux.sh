#!/usr/bin/env bash
# Раскатать ipscan по SSH на хосты: tools/install-linux.sh root@192.168.1.40 root@10.0.0.5 …
# Кладёт в /usr/local/bin/ipscan и разрешает ICMP-сокеты (ping без root),
# настройка переживает перезагрузку через /etc/sysctl.d.
set -euo pipefail
cd "$(dirname "$0")/.."

BIN=dist/ipscan-linux-x86_64
[[ $# -gt 0 ]] || { echo "использование: $0 user@host …" >&2; exit 2; }
if [[ ! -x $BIN ]]; then
  cargo build --release -p scanner-term --target x86_64-unknown-linux-musl
  mkdir -p dist && cp target/x86_64-unknown-linux-musl/release/ipscan "$BIN"
fi

for host in "$@"; do
  echo "== $host"
  scp -q "$BIN" "$host:/tmp/ipscan.new"
  ssh "$host" 'install -m 755 /tmp/ipscan.new /usr/local/bin/ipscan && rm -f /tmp/ipscan.new &&
    echo "net.ipv4.ping_group_range = 0 2147483647" > /etc/sysctl.d/60-ipscan-ping.conf &&
    (sysctl -q -p /etc/sysctl.d/60-ipscan-ping.conf || echo "ping_group_range не применился, будет только ARP") &&
    ipscan --help | head -1'
done
