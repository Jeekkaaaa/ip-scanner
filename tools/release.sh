#!/usr/bin/env bash
# Выпуск: сборка программ, подписанный список сумм, тег и выпуск в GitLab и на GitHub.
#
#   tools/release.sh v0.2.0            собрать и выложить
#   tools/release.sh v0.2.0 --local    только собрать в dist/
#
# Перед выпуском: версия в Cargo.toml = номеру выпуска, в CHANGELOG.md раздел
# «## v0.2.0 — дата» (его текст станет заметками выпуска и покажется в окне).
#
# Что нужно на машине выпуска (в репозитории этого нет):
#   - ключ подписи exe и пароль к нему — см. tools/sign.sh;
#   - ключ Ed25519 для SHA256SUMS: IP_SCANNER_UPDATE_KEY, по умолчанию
#     ~/ip-scanner-keys/update-ed25519.pem. Его открытая часть зашита в программу
#     (crates/probes/src/update.rs): без этого ключа выпущенные программы не
#     смогут обновиться, его нельзя терять и нельзя заменить;
#   - токен GitLab с правом api: GITLAB_TOKEN или ~/.gitlab-api-token;
#   - токен GitHub с правом Contents на запись: GITHUB_TOKEN или ~/.github-token;
#   - cargo-about для THIRD-PARTY-LICENSES.txt — см. tools/licenses.sh.
# Тег на GitHub приносит push-зеркало GitLab (Settings → Repository → Mirroring).
set -euo pipefail
V=${1:?версия, например v0.2.0}
[[ $V =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "версия вида v1.2.3" >&2; exit 1; }
LOCAL=${2:-}
GITLAB=${GITLAB_URL:-https://gitlab.jeekkaaaa.com}
PROJECT=${GITLAB_PROJECT:-root%2Fip-scanner}
GITHUB_REPO=${GITHUB_REPO:-Jeekkaaaa/ip-scanner}
KEY=${IP_SCANNER_UPDATE_KEY:-$HOME/ip-scanner-keys/update-ed25519.pem}
ASSETS=(ip-scanner.exe ipscan.exe ipscan-linux-x86_64 ip-scanner-codesign.cer trust-cert.ps1 THIRD-PARTY-LICENSES.txt SHA256SUMS SHA256SUMS.sig)
cd "$(dirname "$0")/.."

[[ "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" == "${V#v}" ]] ||
	{ echo "в Cargo.toml другая версия, нужна ${V#v}" >&2; exit 1; }
[[ -f $KEY ]] || { echo "нет ключа подписи выпусков: $KEY" >&2; exit 1; }
notes=$(awk -v v="$V" '$0 ~ "^## " v "( |$)" {f=1; next} /^## / && f {exit} f' CHANGELOG.md)
if [[ $LOCAL != --local ]]; then
	[[ -n $notes ]] || { echo "в CHANGELOG.md нет раздела «## $V — дата»" >&2; exit 1; }
	[[ -z "$(git status --porcelain)" ]] || { echo "есть незакоммиченные изменения" >&2; exit 1; }
	[[ "$(git branch --show-current)" == main ]] || { echo "выпуск — только с main" >&2; exit 1; }
fi

# Windows: окно и ipscan, подписанные (tools/sign.sh кладёт их и trust-cert.ps1 в dist/).
tools/sign.sh
# Linux: статический ipscan без системных библиотек.
cargo build --release -p scanner-term --target x86_64-unknown-linux-musl
cp target/x86_64-unknown-linux-musl/release/ipscan dist/ipscan-linux-x86_64
# Лицензии библиотек, шрифтов и иконок, что вошли в программы.
tools/licenses.sh dist/THIRD-PARTY-LICENSES.txt

cd dist
# Первая строка — версия выпуска: она под подписью, и программа сверяет её с
# тегом, чтобы подписанный старый выпуск нельзя было выдать за новый.
# Программы до v0.2.8 эту строку пропускают (не похожа на сумму).
{ echo "# ip-scanner $V"; sha256sum "${ASSETS[@]:0:6}"; } > SHA256SUMS
openssl pkeyutl -sign -inkey "$KEY" -rawin -in SHA256SUMS -out SHA256SUMS.sig
openssl pkey -in "$KEY" -pubout > .pub.pem
openssl pkeyutl -verify -pubin -inkey .pub.pem -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig >/dev/null
rm -f .pub.pem
cat SHA256SUMS
cd ..
echo "собрано в dist/: ${ASSETS[*]}"
[[ $LOCAL == --local ]] && exit 0

TOKEN=${GITLAB_TOKEN:-$(cat ~/.gitlab-api-token)}
API="$GITLAB/api/v4/projects/$PROJECT"
git tag -a "$V" -m "Выпуск $V"
git push -q origin "$V"
for f in "${ASSETS[@]}"; do
	curl -fsS -H "PRIVATE-TOKEN: $TOKEN" --upload-file "dist/$f" "$API/packages/generic/ip-scanner/$V/$f" >/dev/null
done
curl -fsS -H "PRIVATE-TOKEN: $TOKEN" -H "Content-Type: application/json" -X POST "$API/releases" -d "$(
	V="$V" NOTES="$notes" BASE="$API/packages/generic/ip-scanner/$V" FILES="${ASSETS[*]}" python3 -c '
import json, os
base = os.environ["BASE"]
links = [{"name": f, "url": f"{base}/{f}", "direct_asset_path": "/" + f, "link_type": "package" if f.endswith((".exe", "x86_64")) else "other"}
         for f in os.environ["FILES"].split()]
print(json.dumps({"tag_name": os.environ["V"], "name": os.environ["V"], "description": os.environ["NOTES"], "assets": {"links": links}}))')" >/dev/null
echo "выпуск $V в GitLab: $GITLAB/root/ip-scanner/-/releases/$V"

GH_TOKEN=${GITHUB_TOKEN:-$(cat ~/.github-token 2>/dev/null || true)}
[[ -n $GH_TOKEN ]] || { echo "токена GitHub нет: выпуск только в GitLab, программы его не увидят" >&2; exit 1; }
gh() { curl -fsS -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json" "$@"; }
# Зеркало отправляет тег на GitHub; не ждём его расписания.
for id in $(curl -fsS -H "PRIVATE-TOKEN: $TOKEN" "$API/remote_mirrors" | python3 -c 'import sys,json;print(" ".join(str(m["id"]) for m in json.load(sys.stdin) if "github.com" in m["url"]))'); do
	curl -fsS -H "PRIVATE-TOKEN: $TOKEN" -X POST "$API/remote_mirrors/$id/sync" >/dev/null || true
done
for _ in $(seq 1 60); do
	gh -o /dev/null "https://api.github.com/repos/$GITHUB_REPO/git/ref/tags/$V" 2>/dev/null && break
	sleep 5
done
gh -o /dev/null "https://api.github.com/repos/$GITHUB_REPO/git/ref/tags/$V" ||
	{ echo "тег $V не дошёл до GitHub за 5 минут: проверьте зеркало" >&2; exit 1; }
# Сначала черновик с файлами, потом публикация: программы не увидят выпуск без файлов.
rid=$(gh -X POST "https://api.github.com/repos/$GITHUB_REPO/releases" -d "$(
	V="$V" NOTES="$notes" python3 -c 'import json,os;print(json.dumps({"tag_name":os.environ["V"],"name":os.environ["V"],"body":os.environ["NOTES"],"draft":True}))')" |
	python3 -c 'import sys,json;print(json.load(sys.stdin)["id"])')
for f in "${ASSETS[@]}"; do
	gh -H "Content-Type: application/octet-stream" --data-binary "@dist/$f" \
		"https://uploads.github.com/repos/$GITHUB_REPO/releases/$rid/assets?name=$f" >/dev/null
done
gh -X PATCH "https://api.github.com/repos/$GITHUB_REPO/releases/$rid" -d '{"draft":false,"make_latest":"true"}' >/dev/null
echo "выпуск $V на GitHub: https://github.com/$GITHUB_REPO/releases/tag/$V"
