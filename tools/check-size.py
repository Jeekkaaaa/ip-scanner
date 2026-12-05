#!/usr/bin/env python3
"""Файлы, которые разрослись.

Считает строки кода в crates/**/*.rs (без блока `#[cfg(test)]` в конце файла)
и в crates/**/*.slint. Больше LIMIT — пора делить модуль по заботам: папка
с mod.rs и файлами по разделам, как crates/app/src/controller/.
Выход с кодом 1, если такие есть.
"""
import pathlib, sys

LIMIT = 450
ROOT = pathlib.Path(__file__).resolve().parent.parent / "crates"


def code_lines(path):
    lines = path.read_text(encoding="utf-8").split("\n")
    if path.suffix == ".rs":
        for i, l in enumerate(lines):
            if l.startswith("#[cfg(test)]"):
                return i
    return len(lines)


def main():
    big = []
    for f in sorted(ROOT.rglob("*")):
        if f.suffix not in (".rs", ".slint") or "target" in f.parts:
            continue
        n = code_lines(f)
        if n > LIMIT:
            big.append((n, f.relative_to(ROOT.parent)))
    for n, f in sorted(big, reverse=True):
        print(f"{n:5}  {f}")
    if big:
        print(f"\nБольше {LIMIT} строк кода: разделите по заботам.")
        sys.exit(1)
    print(f"Все файлы не длиннее {LIMIT} строк кода.")


if __name__ == "__main__":
    main()
