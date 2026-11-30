#!/usr/bin/env python3
"""校验仓库里的 YAML：GitHub Actions 工作流与 issue 模板。

这些文件只在 GitHub 上跑，本地编译不会碰它们；一行缩进错了要等推上去才发现。
需要 PyYAML（`pip install pyyaml`）；没装时退出码 2，调用方可以当成"跳过"。

用法：
    python tools/check_yaml.py            # 校验默认列表
    python tools/check_yaml.py a.yml ...  # 只校验指定文件
"""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT = [
    ".github/workflows/ci.yml",
    ".github/workflows/release.yml",
    ".github/ISSUE_TEMPLATE/bug_report.yml",
    ".github/ISSUE_TEMPLATE/feature_request.yml",
    ".github/ISSUE_TEMPLATE/config.yml",
]


def main(argv: list[str]) -> int:
    try:
        import yaml
    except ImportError:
        print("check_yaml: skipped (PyYAML not installed: pip install pyyaml)")
        return 2

    files = argv or DEFAULT
    failed = 0
    for name in files:
        path = ROOT / name
        if not path.exists():
            print(f"check_yaml: {name} is missing")
            failed += 1
            continue
        try:
            yaml.safe_load(path.read_text(encoding="utf-8"))
        except yaml.YAMLError as error:
            mark = getattr(error, "problem_mark", None)
            where = f" (line {mark.line + 1}, column {mark.column + 1})" if mark else ""
            print(f"check_yaml: {name}{where}: {error}")
            failed += 1

    if failed:
        return 1
    print(f"check_yaml: {len(files)} file(s) ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
