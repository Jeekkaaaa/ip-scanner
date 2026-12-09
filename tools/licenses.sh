#!/usr/bin/env bash
# Сторонние лицензии одним файлом для выпуска: tools/licenses.sh ФАЙЛ
#
# Библиотеки Rust — cargo-about (about.toml, tools/about.hbs) по тем целям,
# что собираются в выпуск. Slint берётся по royalty-free лицензии: её текст
# лежит в крейте slint в LICENSES/, cargo-about его там не ищет, поэтому
# дописываем сами. Шрифты и иконки — из репозитория.
#
# Нужен cargo-about: cargo install --locked cargo-about --features cli
set -euo pipefail
OUT=${1:?куда записать, например dist/THIRD-PARTY-LICENSES.txt}
cd "$(dirname "$0")/.."
command -v cargo-about >/dev/null || { echo "нет cargo-about: cargo install --locked cargo-about --features cli" >&2; exit 1; }
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rust=$(mktemp)
trap 'rm -f "$rust"' EXIT
cargo about generate -c about.toml tools/about.hbs -o "$rust" 2> >(grep -v "Slint-Royalty-free-2.0 has no license file" >&2)

# Каталог крейта slint и крейты Slint, что входят в окно под Windows.
slint_dir=$(cargo metadata -q --format-version 1 | python3 -c '
import json, os, sys
d = json.load(sys.stdin)
print(os.path.dirname(next(p["manifest_path"] for p in d["packages"] if p["name"] == "slint")))')
slint_crates=$(cargo tree -q -p ip-scanner --target x86_64-pc-windows-gnu -e normal --prefix none -f '{p}' |
	grep -E '^(i-)?slint' | sed 's/ v/ /; s/ (.*//' | sort -u | paste -sd, - | sed 's/,/, /g')
slint_text="$slint_dir/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md"
[[ -f $slint_text ]] || { echo "нет текста лицензии Slint: $slint_text" >&2; exit 1; }

rule='================================================================================'
{
	cat <<HEAD
IP Scanner $V — third-party components and their licenses
Сторонние компоненты IP Scanner $V и их лицензии

The program itself: all rights reserved, see LICENSE in the repository.
Source code of every Rust crate below is published on https://crates.io
under its name and version (this also covers MPL-2.0: option-ext is used
unmodified, its source is there).

Fonts / Шрифты: Inter, Literata, Geist Mono — SIL Open Font License 1.1.
Icons / Иконки: Lucide — ISC; some icons from Feather — MIT.
Interface / Интерфейс: Slint — Slint Royalty-free License 2.0.
Vendor database / База производителей: IEEE registry (MA-L, MA-M, MA-S), public listing.

Rust crates by license:
HEAD
	cat "$rust"
	echo "$rule"
	echo "Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0 (LicenseRef-Slint-Royalty-free-2.0)"
	echo "Used by: $slint_crates"
	printf -- '--------------------------------------------------------------------------------\n\n'
	cat "$slint_text"
	for f in crates/app/ui/icons/LICENSE-Lucide.txt crates/app/ui/fonts/OFL-*.txt; do
		printf '\n%s\n%s\n\n' "$rule" "$f"
		cat "$f"
	done
} > "$OUT"
echo "лицензии: $OUT ($(wc -l < "$OUT") строк)"
