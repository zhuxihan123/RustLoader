#!/usr/bin/env python3
"""检查 Markdown 里的相对链接都指向仓库里真实存在的文件。

文档多了以后最常见的腐烂不是写错字，而是"链接指向一个被改名/删掉的文件"。
这条检查在 CI 里跑，改了文件名忘了改链接会直接失败。

用法：
    python tools/check_links.py            # 检查仓库里所有被 git 跟踪的 .md
    python tools/check_links.py docs       # 只检查某个目录
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LINK = re.compile(r"(?<!!)\[[^\]]*\]\(([^)]+)\)")
SKIP_SCHEMES = ("http://", "https://", "mailto:", "tel:", "data:")


def tracked_markdown() -> list[Path]:
    try:
        out = subprocess.run(
            ["git", "ls-files", "*.md"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError):
        return sorted(ROOT.rglob("*.md"))
    files = [ROOT / line.strip() for line in out.splitlines() if line.strip()]
    return [path for path in files if path.is_file()]


def links(text: str) -> list[str]:
    found: list[str] = []
    for match in LINK.finditer(text):
        target = match.group(1).strip()
        if target.startswith("<") and target.endswith(">"):
            target = target[1:-1].strip()
        # 标题 `[x](path "title")`
        if " " in target and not target.startswith("("):
            target = target.split(" ", 1)[0]
        found.append(target)
    return found


def is_external(target: str) -> bool:
    return target.startswith(SKIP_SCHEMES) or target.startswith("#")


def resolve(source: Path, target: str) -> Path | None:
    clean = target.split("#", 1)[0].split("?", 1)[0]
    if not clean:
        return None
    # 站内绝对路径：/blob/main/... 这类是 GitHub 运行时链接，跳过
    if clean.startswith("/"):
        return None
    candidate = (source.parent / clean).resolve()
    return candidate


def label(path: Path) -> str:
    try:
        return str(path.relative_to(ROOT))
    except ValueError:
        return path.name


def check(files: list[Path], root: Path | None = None) -> list[str]:
    problems: list[str] = []
    root = (root or ROOT).resolve()
    for source in files:
        try:
            text = source.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            problems.append(f"{label(source)}: 读不了（{error}）")
            continue
        for target in links(text):
            if is_external(target):
                continue
            resolved = resolve(source, target)
            if resolved is None:
                continue
            # 跳出仓库的相对链接（如 GitHub 的 ../../actions/...）无法在本地核对，跳过
            try:
                resolved.relative_to(root)
            except ValueError:
                continue
            if not resolved.exists():
                problems.append(f"{label(source)}: 链接指向不存在的路径 -> {target}")
    return problems


def main(argv: list[str]) -> int:
    if argv:
        roots = [ROOT / arg for arg in argv]
        files = [path for root in roots for path in sorted(root.rglob("*.md")) if path.is_file()]
    else:
        files = tracked_markdown()
    problems = check(files)
    if problems:
        print("链接检查失败：")
        for item in problems:
            print(f"  - {item}")
        return 1
    print(f"links: {len(files)} 个 Markdown 文件，相对链接全部存在")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
