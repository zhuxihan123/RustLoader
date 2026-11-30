#!/usr/bin/env python3
"""modc 错误用例回归：断言退出码与关键错误文本。"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

TOOL = Path(__file__).resolve().parent / "modc.py"
PYTHON = sys.executable

BASE = """[mod]
schema = 1
id = "demo"
name = "Demo"

[[item]]
id = "demo/a"
name = "A"
sprite = "a.png"
{extra}

[[recipe]]
result = "demo/a"
count = 1

[[recipe.ingredient]]
item = "demo/a"
count = 1
"""

MAGIC_CLASS = """[mod]
schema = 1
id = "demo"
name = "Demo"

[[item]]
id = "demo/a"
name = "A"
sprite = "a.png"

[item.weapon]
class = "magic"
damage = 5
"""

CASES = [
    (
        "magic-class-deferred",
        MAGIC_CLASS,
        "第二批才开放",
        1,
    ),
    (
        "unknown-field",
        BASE.format(extra='color = "red"'),
        "未知字段 color",
        1,
    ),
    (
        "missing-ref",
        BASE.format(extra="").replace("result = \"demo/a\"", "result = \"demo/missing\""),
        "找不到本包物品",
        1,
    ),
    (
        "missing-capability",
        BASE.format(extra="bait_power = 5"),
        "缺内核能力",
        2,
    ),
]


def main() -> int:
    failed = 0
    for name, text, needle, code in CASES:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "mod.toml").write_text(text, encoding="utf-8")
            result = subprocess.run(
                [PYTHON, str(TOOL), "build", str(root), "--check"],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
        ok = result.returncode == code and needle in (result.stdout + result.stderr)
        print(f"{'PASS' if ok else 'FAIL'} {name}: exit={result.returncode} (want {code})")
        if not ok:
            failed += 1
            print(result.stdout)
            print(result.stderr)
    print(f"modc tests: {len(CASES) - failed}/{len(CASES)} passed")
    return 1 if failed else 0


if __name__ == "__main__":
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8")
        except (AttributeError, ValueError):
            pass
    sys.exit(main())
