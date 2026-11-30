#!/usr/bin/env python3
"""RustLoader 自查报告。

用法（在仓库根目录）：
    python tools/status.py          # 快速检查，几秒钟
    python tools/status.py --full   # 额外跑 cargo check，确认能编译

报告分五段：版本文件 / 文档对应 / 示例 / 发布包 / 离正式版还差什么。
最后给出“能不能发正式版”的结论。
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

DONE = "【完成】"
TODO = "【未开始】"
DOING = "【进行中】"
BLOCKED = "【卡住】"
LATER = "【后置】"
MISS = "【缺失】"
WARN = "【注意】"

STATUS_LABEL = {
    "done": DONE,
    "doing": DOING,
    "todo": TODO,
    "blocked": BLOCKED,
    "later": LATER,
}

problems: list[str] = []


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace")


def section(title: str) -> None:
    print()
    print(title)
    print("-" * 62)


def line(mark: str, text: str) -> None:
    print(f"  {mark} {text}")


def cargo_version() -> str | None:
    text = read(ROOT / "Cargo.toml")
    match = re.search(r'(?ms)^\[package\].*?^version\s*=\s*"([^"]+)"', text)
    return match.group(1) if match else None


def main() -> int:
    full = "--full" in sys.argv
    print("=" * 62)
    print(f" RustLoader 自查报告   {datetime.now():%Y-%m-%d %H:%M}")
    print("=" * 62)

    # ---------------------------------------------------------------- 1
    section("一、版本与基本文件")
    cargo = cargo_version()
    info = {}
    try:
        info = json.loads(read(ROOT / "Info.json"))
    except (OSError, json.JSONDecodeError) as error:
        line(MISS, f"Info.json 读不出来：{error}")
        problems.append("Info.json")

    versions = {"Cargo.toml": cargo, "Info.json": info.get("version")}
    readme = ROOT / "README.md"
    if readme.exists():
        match = re.search(r"Loader 版本\s*\|\s*([0-9][^|\s]*)", read(readme))
        if match:
            versions["README.md"] = match.group(1).strip()
    unique = {v for v in versions.values() if v}
    if len(unique) == 1:
        line(DONE, f"版本号一致：{unique.pop()}")
    else:
        line(MISS, "版本号对不上：" + "，".join(f"{k}={v}" for k, v in versions.items()))
        problems.append("版本号")

    license_file = ROOT / "LICENSE"
    if license_file.exists() and "MIT" in read(license_file)[:200]:
        line(DONE, "许可证：MIT")
    else:
        line(MISS, "LICENSE 不存在或不是 MIT")
        problems.append("LICENSE")

    for name in ("README.md", "ROADMAP.md", "CONTRIBUTING.md", "SECURITY.md", "CODE_OF_CONDUCT.md"):
        if (ROOT / name).exists():
            line(DONE, f"{name} 存在")
        else:
            line(MISS, f"{name} 不存在")
            problems.append(name)

    # ---------------------------------------------------------------- 2
    section("二、文档能不能对上代码")
    docs = [
        "docs/README.md",
        "docs/quickstart.md",
        "docs/ai-authoring.md",
        "docs/errors.md",
        "docs/migration-0.1.67.md",
        "docs/architecture.md",
        "docs/contributing.md",
        "docs/device-testing.md",
        "docs/capabilities.md",
        "docs/capabilities.json",
    ]
    missing = [d for d in docs if not (ROOT / d).exists()]
    if missing:
        line(MISS, "缺少文档：" + "、".join(missing))
        problems.append("文档")
    else:
        line(DONE, f"{len(docs)} 份核心文档都在")

    broken: list[str] = []
    for md in [ROOT / "README.md", ROOT / "ROADMAP.md", ROOT / "CONTRIBUTING.md", ROOT / "SECURITY.md", ROOT / "CODE_OF_CONDUCT.md", *sorted((ROOT / "docs").glob("*.md"))]:
        if not md.exists():
            continue
        for target in re.findall(r"\]\(([^)\s]+?)\)", read(md)):
            if target.startswith(("http", "mailto:", "#")):
                continue
            target = target.split("#", 1)[0]
            if target and not (md.parent / target).exists():
                broken.append(f"{md.relative_to(ROOT)} -> {target}")
    if broken:
        line(WARN, f"{len(broken)} 个链接指向不存在的文件")
        for item in broken[:5]:
            print(f"         {item}")
        problems.append("链接")
    else:
        line(DONE, "文档里的相对链接都能打开")

    generator = ROOT / "tools" / "gen_capabilities.py"
    if generator.exists():
        result = subprocess.run(
            [sys.executable, str(generator), "--check"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=120,
        )
        if result.returncode == 0:
            line(DONE, "能力表是最新的（文档没有落后于代码）")
        else:
            line(MISS, "能力表过期：先运行 `python tools/gen_capabilities.py`")
            problems.append("能力表")
    else:
        line(MISS, "tools/gen_capabilities.py 不存在")
        problems.append("生成器")

    # ---------------------------------------------------------------- 3
    section("三、示例")
    examples = [p for p in sorted((ROOT / "examples").iterdir()) if (p / "Cargo.toml").exists()]
    incomplete = []
    for example in examples:
        needed = ["Info.json", "rustmod.json", "src/lib.rs"]
        lacking = [n for n in needed if not (example / n).exists()]
        if lacking:
            incomplete.append(f"{example.name}（缺 {', '.join(lacking)}）")
    if incomplete:
        line(MISS, f"{len(incomplete)} 个示例不完整")
        for item in incomplete:
            print(f"         {item}")
        problems.append("示例")
    else:
        line(DONE, f"{len(examples)} 个示例结构完整")

    # ---------------------------------------------------------------- 4
    section("四、发布包")
    dist = ROOT / "dist"
    zips = sorted(dist.glob("*.zip")) if dist.exists() else []
    if not zips:
        line(WARN, "dist 里没有发布包，发布前要跑 build-android.ps1")
    else:
        newest = max(zips, key=lambda p: p.stat().st_mtime)
        stamp = datetime.fromtimestamp(newest.stat().st_mtime)
        line(WARN, f"dist 里有 {len(zips)} 个包，最新是 {newest.name}（{stamp:%Y-%m-%d}）")
        print("         这些包是旧代码打的；发正式版前重新打包并核对版本号。")

    # ---------------------------------------------------------------- 5
    section("五、离正式版还有多远")
    status_file = ROOT / "docs" / "status.json"
    if not status_file.exists():
        line(MISS, "docs/status.json 不存在")
        problems.append("status.json")
    else:
        data = json.loads(read(status_file))
        items = data.get("items", [])
        counts: dict[str, int] = {}
        for item in items:
            counts[item.get("status", "todo")] = counts.get(item.get("status", "todo"), 0) + 1
        total = len(items)
        done = counts.get("done", 0)
        required = data.get("required_for_release", [])
        by_id = {item.get("id"): item for item in items}
        required_items = [by_id[i] for i in required if i in by_id]
        required_done = sum(1 for item in required_items if item.get("status") == "done")
        percent = required_done * 100 // max(len(required_items), 1)
        print(f"  发布必做项：{required_done} / {len(required_items)} 完成（{percent}%）")
        print(f"  全部条目：{done} / {total} 已完成")
        print()
        for item in items:
            mark = STATUS_LABEL.get(item.get("status", "todo"), TODO)
            line(mark, item.get("title", item.get("id", "?")))
            note = item.get("note")
            if note:
                print(f"         {note}")
        remaining = [
            by_id[i].get("title", i)
            for i in required
            if i in by_id and by_id[i].get("status") != "done"
        ]
        print()
        if remaining:
            print("  结论：还不能发正式版。")
            print("  发布必做项还差：")
            for title in remaining:
                print(f"    · {title}")
            print()
            print("  建议顺序：先真机复测现有功能 → 再做自测电池 → 再做离线模拟器。")
        else:
            print("  结论：发布必做项都完成了，可以准备正式版。")

    if full:
        section("六、能不能编译（--full）")
        result = subprocess.run(
            ["cargo", "check", "--workspace", "--all-targets"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=900,
        )
        if result.returncode == 0:
            line(DONE, "cargo check 通过")
        else:
            line(MISS, "cargo check 失败，最后几行：")
            tail = (result.stderr or result.stdout).strip().splitlines()[-15:]
            for row in tail:
                print(f"         {row}")
            problems.append("编译")

    print()
    print("=" * 62)
    print(" 怎么看这份报告：")
    print(" 【完成】= 已经能用；【注意】= 不阻塞，发布前处理；")
    print(" 【缺失】= 现在就有问题；【进行中/未开始/卡住/后置】= 进度。")
    print(" 加 --full 会真正编译一次；不加只看文件与状态，几秒钟。")
    print("=" * 62)
    return 1 if problems else 0


if __name__ == "__main__":
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main())
