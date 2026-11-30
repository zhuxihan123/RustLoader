#!/usr/bin/env python3
"""打印 CHANGELOG.md 里某个版本的小节，供发布说明直接复用。

CHANGELOG 的结构是 `## <版本>（<说明>）` 分隔，每节到下一个 `## ` 为止。
用法：
    python tools/changelog_section.py 0.1.84
    python tools/changelog_section.py 0.1.84 --out dist/notes.md
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CHANGELOG = ROOT / "CHANGELOG.md"


def section(text: str, version: str) -> str | None:
    """返回匹配该版本的整节（含标题行，不含末尾空行）。"""
    heading = re.compile(r"^##\s+" + re.escape(version) + r"(?![\d.])", re.M)
    match = heading.search(text)
    if match is None:
        return None
    start = match.start()
    following = re.compile(r"^##\s+", re.M)
    next_match = following.search(text, match.end())
    end = next_match.start() if next_match else len(text)
    return text[start:end].rstrip()


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="打印 CHANGELOG 的某个版本小节")
    parser.add_argument("version", help="例如 0.1.84")
    parser.add_argument("--out", help="写到文件而不是标准输出")
    args = parser.parse_args(argv)

    if not CHANGELOG.is_file():
        print(f"找不到 {CHANGELOG}", file=sys.stderr)
        return 1
    text = CHANGELOG.read_text(encoding="utf-8")
    found = section(text, args.version)
    if found is None:
        print(f"CHANGELOG.md 里没有版本 {args.version} 的小节", file=sys.stderr)
        return 1

    if args.out:
        out = Path(args.out)
        if not out.is_absolute():
            out = ROOT / out
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(found + "\n", encoding="utf-8")
        print(f"写到 {out}")
    else:
        print(found)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
