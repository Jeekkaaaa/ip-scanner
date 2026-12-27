#!/usr/bin/env bash
# Иконка программы из crates/app/assets/icon.svg и icon-small.svg: icon-window.png (окно) и icon.ico (exe).
# Нужны rsvg-convert (librsvg2-bin) и convert (imagemagick). Запускать после правки рисунка.
set -euo pipefail
cd "$(dirname "$0")/../crates/app/assets"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
files=()
for s in 16 20 24 32 40 48 64 256; do
	src=icon.svg
	((s <= 32)) && src=icon-small.svg
	rsvg-convert -w "$s" -h "$s" "$src" -o "$T/$s.png"
	files+=("$T/$s.png")
done
# Окно показывает её мелко (панель задач, Alt+Tab), поэтому рисунок упрощённый.
rsvg-convert -w 64 -h 64 icon-small.svg -o icon-window.png
convert "${files[@]}" icon.ico
