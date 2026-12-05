#!/usr/bin/env bash
# Сборка exe под Windows и подпись своим сертификатом.
#
#   tools/sign.sh            → dist/ip-scanner.exe и dist/ipscan.exe (подписаны)
#
# Ключ: PFX вне репозитория, по умолчанию ~/ip-scanner-keys/codesign.pfx
# (IP_SCANNER_SIGN_PFX). Пароль: IP_SCANNER_SIGN_PASS из окружения или строкой
# IP_SCANNER_SIGN_PASS=… из файла IP_SCANNER_SECRETS. Метка времени по умолчанию не ставится, чтобы
# сборка не ходила в интернет; сертификат действует до 2036 года.
# Поставить метку: IP_SCANNER_SIGN_TSA=http://timestamp.digicert.com tools/sign.sh
set -euo pipefail
cd "$(dirname "$0")/.."

PFX="${IP_SCANNER_SIGN_PFX:-$HOME/ip-scanner-keys/codesign.pfx}"
if [[ -z "${IP_SCANNER_SIGN_PASS:-}" && -n "${IP_SCANNER_SECRETS:-}" && -f "$IP_SCANNER_SECRETS" ]]; then
  IP_SCANNER_SIGN_PASS="$(grep -E '^IP_SCANNER_SIGN_PASS=' "$IP_SCANNER_SECRETS" | cut -d= -f2-)"
fi
[[ -f "$PFX" ]] || { echo "нет ключа: $PFX" >&2; exit 1; }
[[ -n "${IP_SCANNER_SIGN_PASS:-}" ]] || { echo "нет пароля IP_SCANNER_SIGN_PASS" >&2; exit 1; }

TARGET=x86_64-pc-windows-gnu
cargo build --release --target "$TARGET" -p ip-scanner -p scanner-term
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"

mkdir -p dist
TSA_ARGS=()
[[ -n "${IP_SCANNER_SIGN_TSA:-}" ]] && TSA_ARGS=(-ts "$IP_SCANNER_SIGN_TSA")

# Пароль передаём через файл с правами 600, а не в командной строке.
PASSFILE="$(mktemp)"
trap 'rm -f "$PASSFILE"' EXIT
printf '%s' "$IP_SCANNER_SIGN_PASS" > "$PASSFILE"

for exe in ip-scanner ipscan; do
  rm -f "dist/$exe.exe"
  osslsigncode sign \
    -pkcs12 "$PFX" -readpass "$PASSFILE" \
    -h sha256 \
    -n "IP Scanner $VERSION" \
    "${TSA_ARGS[@]}" \
    -in "target/$TARGET/release/$exe.exe" \
    -out "dist/$exe.exe"
done

PEM="$(mktemp)"
trap 'rm -f "$PASSFILE" "$PEM"' EXIT
openssl x509 -inform der -in dist/ip-scanner-codesign.cer -out "$PEM"
for exe in ip-scanner ipscan; do
  osslsigncode verify -CAfile "$PEM" -in "dist/$exe.exe" 2>&1 | grep -E 'Signature verification' | head -1
done
cp tools/trust-cert.ps1 dist/
sha256sum dist/ip-scanner.exe dist/ipscan.exe
