#!/usr/bin/env python3
"""Строки интерфейса без перевода.

Собирает все @tr("…") из crates/app/ui и сверяет с переводами
crates/app/lang/<язык>/LC_MESSAGES/ip-scanner.po. С ключом --write дописывает
недостающие msgid с пустым переводом в конец файла.
"""
import glob, re, sys, pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent / "crates" / "app"

def ui_strings():
    out = []
    for f in sorted(glob.glob(str(ROOT / "ui" / "**" / "*.slint"), recursive=True)):
        for m in re.finditer(r'@tr\("((?:[^"\\]|\\.)*)"', open(f, encoding="utf-8").read()):
            if m.group(1) not in out:
                out.append(m.group(1))
    return out

def po_ids(path):
    text = path.read_text(encoding="utf-8")
    ids = {}
    for m in re.finditer(r'msgid "((?:[^"\\]|\\.)*)"\nmsgstr "((?:[^"\\]|\\.)*)"', text):
        ids[m.group(1)] = m.group(2)
    return ids

def main():
    write = "--write" in sys.argv
    bad = 0
    for po in sorted((ROOT / "lang").glob("*/LC_MESSAGES/ip-scanner.po")):
        ids = po_ids(po)
        missing = [s for s in ui_strings() if not ids.get(s)]
        lang = po.parts[-3]
        for s in missing:
            print(f"{lang}: нет перевода: {s}")
        if write and missing:
            with po.open("a", encoding="utf-8") as f:
                for s in missing:
                    if s not in ids:
                        f.write(f'\nmsgid "{s}"\nmsgstr ""\n')
        bad += len(missing)
    sys.exit(1 if bad else 0)

main()
