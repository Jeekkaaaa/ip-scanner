#!/usr/bin/env python3
"""Обновляет data/oui.tsv — базу производителей по MAC.

Источник — реестр IEEE (MA-L, MA-M, MA-S) в выгрузке Wireshark `manuf`:
берём только третью колонку, полное название из реестра IEEE. Короткие
имена Wireshark не используем.

Запуск: python3 -I tools/update-oui.py [путь к manuf]
Без аргумента файл скачивается. Wireshark просит не качать чаще раза в неделю.
"""

import re
import sys
import urllib.request
from pathlib import Path

URL = "https://www.wireshark.org/download/automated/data/manuf"
OUT = Path(__file__).resolve().parent.parent / "data" / "oui.tsv"

# Хвосты юридических форм — в таблице они только занимают место.
SUFFIX = re.compile(
    r"[\s,.]*(co\.?,?\s*ltd\.?|company\s+limited|co\.?,?\s*limited|corporation|corp\.?|"
    r"incorporated|inc\.?|l\.?l\.?c\.?|ltd\.?|limited|gmbh(\s*&\s*co\.?\s*kg)?|ag|s\.?a\.?s?|"
    r"s\.?r\.?l\.?|b\.?v\.?|oy|ab|a/s|pte|pvt|plc|co\.?|kg|sp\.?\s*z\s*o\.?\s*o\.?|s\.?p\.?a\.?)\.?$",
    re.IGNORECASE,
)


def clean(name: str) -> str:
    name = " ".join(name.replace("\t", " ").split())
    prev = None
    while prev != name:
        prev = name
        name = SUFFIX.sub("", name).strip(" ,.-")
    return name


def main() -> None:
    if len(sys.argv) > 1:
        text = Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace")
    else:
        with urllib.request.urlopen(URL, timeout=60) as resp:
            text = resp.read().decode("utf-8", errors="replace")

    rows = []
    for line in text.splitlines():
        if not line or line.startswith("#"):
            continue
        parts = line.split("\t")
        if len(parts) < 3:
            continue
        block, full = parts[0].strip(), parts[2].strip()
        if "/" in block:
            addr, bits = block.split("/")
            bits = int(bits)
        else:
            addr, bits = block, 24
        hexaddr = addr.replace(":", "").replace("-", "").upper()
        digits = bits // 4
        name = clean(full)
        if not name or len(hexaddr) < digits:
            continue
        rows.append((hexaddr[:digits], bits, name))

    rows.sort()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    with OUT.open("w", encoding="utf-8", newline="\n") as f:
        f.write("# Производители по MAC: префикс (hex), длина в битах, название из реестра IEEE.\n")
        f.write("# Обновление: python3 -I tools/update-oui.py\n")
        for prefix, bits, name in rows:
            f.write(f"{prefix}\t{bits}\t{name}\n")
    print(f"{len(rows)} записей -> {OUT}")


if __name__ == "__main__":
    main()
