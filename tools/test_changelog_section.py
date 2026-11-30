#!/usr/bin/env python3
"""changelog_section.py 的自测：不依赖仓库内容，用合成文本验证边界。"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from changelog_section import section  # noqa: E402

TEXT = """# 变更历史

## 0.1.84（第一个测试版，2026-11-30）

- 短剑贴图告警
- check_abi

## 0.1.83

- 消耗改由加载器扣

## 0.1.8

- 不该被 0.1.84 的匹配吃掉
"""

failures: list[str] = []


def check(name: str, cond: bool, detail: str = "") -> None:
    if not cond:
        failures.append(f"{name}: {detail}")


found = section(TEXT, "0.1.84")
check("命中 0.1.84", found is not None and found.startswith("## 0.1.84"))
check("小节含条目", found is not None and "短剑贴图告警" in found)
check("不吞下一节", found is not None and "消耗改由加载器扣" not in found)
check("不含分隔线", found is not None and "## 0.1.83" not in found)

middle = section(TEXT, "0.1.83")
check("命中中间节", middle is not None and "消耗改由加载器扣" in middle)
check("中间节不含前一节", middle is not None and "短剑贴图告警" not in middle)

check("版本前缀不误匹配", section(TEXT, "0.1.8") is not None and "- 不该被 0.1.84 的匹配吃掉" in (section(TEXT, "0.1.8") or ""))
check("缺版本返回 None", section(TEXT, "9.9.9") is None)
check("标题尾随内容被去掉", found is not None and not found.endswith("\n"))

if failures:
    print("失败：")
    for item in failures:
        print(f"  - {item}")
    sys.exit(1)
print("changelog_section: 8/8")
