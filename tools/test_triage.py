#!/usr/bin/env python3
"""triage_log.py 的最小回归：夹具计数 + --strict 退出码。"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TRIAGE = ROOT / "tools" / "triage_log.py"
FIXTURE = ROOT / "tools" / "testdata" / "sample-rustloader.log"


def run(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(TRIAGE), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
    )


def main() -> int:
    result = run("--summary-only", str(FIXTURE))
    expected = (
        "TRIAGE panic=0 selftest=0 error=1 capability=2 abi=0 register=0 warn=0 info=2 "
        "system_signals=0 selftest_passed=0 selftest_failed=0"
    )
    assert result.stdout.strip() == expected, f"夹具计数不符：{result.stdout!r}"

    strict = run("--strict", "--summary-only", str(FIXTURE))
    assert strict.returncode == 1, f"有 error 时 --strict 应返回 1，实际 {strict.returncode}"

    with tempfile.TemporaryDirectory() as temp:
        clean = Path(temp) / "clean-rustloader.log"
        clean.write_text("[INFO] mod initialized: demo\n[INFO] cleanup called\n", encoding="utf-8")
        green = run("--strict", "--summary-only", str(clean))
        assert green.returncode == 0, f"干净日志 --strict 应返回 0，实际 {green.returncode}"

        failing = Path(temp) / "selftest-rustloader.log"
        failing.write_text(
            "[INFO] SELFTEST case=register_item status=PASS\n"
            "[ERROR] SELFTEST case=bind_projectile status=FAIL\n",
            encoding="utf-8",
        )
        red = run("--strict", "--summary-only", str(failing))
        assert red.returncode == 1, f"SELFTEST FAIL 时 --strict 应返回 1，实际 {red.returncode}"
        assert "selftest_passed=1 selftest_failed=1" in red.stdout, red.stdout

    print("test_triage: 4/4 通过")
    return 0


if __name__ == "__main__":
    try:
        sys.stdout.reconfigure(encoding="utf-8")
    except (AttributeError, ValueError):
        pass
    raise SystemExit(main())
