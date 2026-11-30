#!/usr/bin/env python3
"""modc 错误用例回归：断言退出码与关键错误文本；成功用例检查生成结果。"""

from __future__ import annotations

import struct
import subprocess
import sys
import tempfile
import zlib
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
        BASE.format(extra="").replace('result = "demo/a"', 'result = "demo/missing"'),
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

# 物品和弹幕同名：两个类别各自合法，必须都生成注册调用，贴图产物分开。
SAME_NAME = """[mod]
schema = 1
id = "demo"
name = "Demo"

[[item]]
id = "demo/crystal_bow"
name = "Crystal Bow"
sprite = "item.png"

[item.weapon]
class = "ranged"
damage = 12
projectile = "demo/crystal_bow"
speed = 12.0

[[projectile]]
id = "demo/crystal_bow"
sprite = "projectile.png"
behavior = "straight"
lifetime_ticks = 120
"""

# 同一类别里两个 ID 经 slug 落到同一个文件名。
SLUG_COLLISION = """[mod]
schema = 1
id = "demo"
name = "Demo"

[[projectile]]
id = "demo/shock wave"
sprite = "a.png"
behavior = "straight"

[[projectile]]
id = "demo/shock_wave"
sprite = "b.png"
behavior = "straight"
"""


def png_bytes(width: int, height: int, rgb: tuple[int, int, int]) -> bytes:
    raw = b"".join(b"\x00" + bytes(rgb) * width for _ in range(height))

    def chunk(tag: bytes, body: bytes) -> bytes:
        data = tag + body
        return struct.pack(">I", len(body)) + data + struct.pack(">I", zlib.crc32(data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


def run(text: str, files: dict[str, bytes] | None = None, check: bool = True):
    tmp = tempfile.TemporaryDirectory()
    root = Path(tmp.name)
    (root / "mod.toml").write_text(text, encoding="utf-8")
    for name, data in (files or {}).items():
        (root / name).write_bytes(data)
    argv = [PYTHON, str(TOOL), "build", str(root)]
    if check:
        argv.append("--check")
    result = subprocess.run(
        argv,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return tmp, root, result


def main() -> int:
    failed = 0
    for name, text, needle, code in CASES:
        tmp, _root, result = run(text, {"a.png": png_bytes(2, 2, (255, 0, 0))})
        with tmp:
            ok = result.returncode == code and needle in (result.stdout + result.stderr)
            print(f"{'PASS' if ok else 'FAIL'} {name}: exit={result.returncode} (want {code})")
            if not ok:
                failed += 1
                print(result.stdout)
                print(result.stderr)

    # 成功用例 1：物品与弹幕同名
    tmp, root, result = run(
        SAME_NAME,
        {
            "item.png": png_bytes(4, 4, (10, 20, 30)),
            "projectile.png": png_bytes(2, 2, (200, 100, 50)),
        },
        check=False,
    )
    with tmp:
        generated = root / "src" / "generated.rs"
        text = generated.read_text(encoding="utf-8") if generated.is_file() else ""
        item_rgba = root / "assets" / "generated" / "item" / "demo_crystal_bow.rgba"
        proj_rgba = root / "assets" / "generated" / "projectile" / "demo_crystal_bow.rgba"
        problems = []
        if result.returncode != 0:
            problems.append(f"exit={result.returncode}")
        for needle in ("ctx.register_item(", "ctx.register_projectile(", "ctx.bind_item_projectile("):
            if needle not in text:
                problems.append(f"生成代码缺少 {needle}")
        if not item_rgba.is_file():
            problems.append("缺少 item/demo_crystal_bow.rgba")
        elif len(item_rgba.read_bytes()) != 4 * 4 * 4:
            problems.append(f"物品贴图长度 {len(item_rgba.read_bytes())} != 64")
        if not proj_rgba.is_file():
            problems.append("缺少 projectile/demo_crystal_bow.rgba")
        elif len(proj_rgba.read_bytes()) != 2 * 2 * 4:
            problems.append(f"弹幕贴图长度 {len(proj_rgba.read_bytes())} != 16")
        if "width: 4," not in text:
            problems.append("物品宽度不是 4")
        if "2, 2," not in text:
            problems.append("弹幕宽度不是 2")
        ok = not problems
        print(f"{'PASS' if ok else 'FAIL'} same-name-item-projectile")
        if not ok:
            failed += 1
            print("\n".join(problems))
            print(result.stdout)
            print(result.stderr)

    # 成功用例 2（负向）：同类别 slug 冲突必须报错，不能静默覆盖
    tmp, _root, result = run(
        SLUG_COLLISION,
        {"a.png": png_bytes(2, 2, (1, 2, 3)), "b.png": png_bytes(2, 2, (4, 5, 6))},
    )
    with tmp:
        output = result.stdout + result.stderr
        ok = (
            result.returncode == 1
            and "生成路径冲突" in output
            and "demo/shock wave" in output
            and "demo/shock_wave" in output
        )
        print(f"{'PASS' if ok else 'FAIL'} slug-collision: exit={result.returncode} (want 1)")
        if not ok:
            failed += 1
            print(output)

    total = len(CASES) + 2
    print(f"modc tests: {total - failed}/{total} passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
