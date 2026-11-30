#!/usr/bin/env python3
"""newmod 的最小测试：不编译，只验证文件与错误路径。"""

from __future__ import annotations

import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
NEWMOD = ROOT / "newmod.py"

passed = 0
failed = 0


def check(name: str, cond: bool) -> None:
    global passed, failed
    if cond:
        passed += 1
        print(f"PASS {name}")
    else:
        failed += 1
        print(f"FAIL {name}")


def run(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(NEWMOD), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )


def main() -> int:
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)

        typed = base / "my-mod"
        result = run(str(typed), "--id", "example.my_mod", "--name", "My Mod")
        check("typed: exit 0", result.returncode == 0)
        for rel in ("Cargo.toml", "src/lib.rs", "Info.json", "rustmod.json", "Manifest.json"):
            check(f"typed: {rel}", (typed / rel).is_file())
        cargo = (typed / "Cargo.toml").read_text(encoding="utf-8")
        check("typed: sdk path", "rustloader-sdk" in cargo)
        check("typed: pkg id", "example.my_mod" in (typed / "Info.json").read_text(encoding="utf-8"))
        # lib_name 必须等于 crate 名，否则 .so 文件名对不上（真机 could not open）。
        import json as _json
        lib_name = _json.loads((typed / "rustmod.json").read_text(encoding="utf-8"))["lib_name"]
        check("typed: lib_name == crate", lib_name == "my_mod")

        decl = base / "decl"
        result = run(str(decl), "--id", "example.decl_demo", "--declarative")
        check("decl: exit 0", result.returncode == 0)
        for rel in ("mod.toml", "src/generated.rs", "assets/sword.png"):
            check(f"decl: {rel}", (decl / rel).is_file())

        bad = base / "bad"
        result = run(str(bad), "--id", "Bad-ID")
        check("bad id: exit 1", result.returncode == 1)
        check("bad id: not created", not bad.exists())

        again = run(str(typed), "--id", "example.my_mod")
        check("non-empty: exit 1", again.returncode == 1)

    print(f"newmod tests: {passed}/{passed + failed} passed")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
