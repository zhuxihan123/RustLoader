#!/usr/bin/env python3
"""check_links.py 的自测：链接语法、外部链接、锚点、缺失文件。"""

from __future__ import annotations

import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from check_links import check, links  # noqa: E402

failures: list[str] = []


def ok(name: str, cond: bool, detail: str = "") -> None:
    if not cond:
        failures.append(f"{name}: {detail}")


sample = """
[好的](存在.md)
[坏的](缺失.md)
[外部](https://example.com/x.md)
[锚点](#小节)
[带锚点的相对链接](存在.md#小节)
[图片](图片.png)
![图片不该算链接](图.png)
[尖括号](<存在.md>)
"""
found = links(sample)
ok("解析出 7 条", len(found) == 7, str(found))
ok("图片不算", "图.png" not in found)

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "存在.md").write_text("# 你好\n", encoding="utf-8")
    (root / "图片.png").write_bytes(b"")
    (root / "文档.md").write_text(sample, encoding="utf-8")
    problems = check([root / "文档.md"], root=root)
    ok("只报缺失的那一条", len(problems) == 1, str(problems))
    ok("报的是缺失.md", problems and "缺失.md" in problems[0], str(problems))

    (root / "缺失.md").write_text("x", encoding="utf-8")
    ok("补齐后通过", check([root / "文档.md"], root=root) == [])

if failures:
    print("失败：")
    for item in failures:
        print(f"  - {item}")
    sys.exit(1)
print("check_links: 6/6")
