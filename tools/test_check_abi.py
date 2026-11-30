#!/usr/bin/env python3
"""check_abi 的单元测试：不碰真实仓库，用合成 SDK 文本验证解析与判定。"""

from __future__ import annotations

import json
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_abi  # noqa: E402  (需要先把 tools/ 放进 sys.path)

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


ERRORS = """
impl Feature {
    /// Minimum SDK ABI version that provides this feature.
    pub const fn required_abi(self) -> i32 {
        match self {
            Feature::Item
            | Feature::ItemRecipe => 22,
            Feature::Projectile
            | Feature::AmmoGroup => 24,
            Feature::ProjectileBurst => 25,
        }
    }
}
"""

LIB = """
impl Context<'_> {
    pub fn register_item(&self, spec: ItemSpec) -> ModResult<()> {
        self.require(Feature::Item)?;
        Ok(())
    }

    pub fn register_projectile(&self, name: &CStr) -> ModResult<()> {
        self.require(Feature::Projectile)?;
        Ok(())
    }

    pub fn log(&self, level: Level, message: &str) -> bool {
        true
    }
}
"""


def write_mod(base: Path, name: str, api_version: int, source: str) -> Path:
    mod = base / name
    (mod / "src").mkdir(parents=True)
    (mod / "rustmod.json").write_text(
        json.dumps({"lib_name": name, "version": "0.1.0", "api_version": api_version}),
        encoding="utf-8",
    )
    (mod / "src" / "lib.rs").write_text(source, encoding="utf-8")
    return mod


def main() -> int:
    abis = check_abi.feature_abis(ERRORS)
    gates = check_abi.method_features(LIB)

    check("parse grouped arms", abis == {"Item": 22, "ItemRecipe": 22, "Projectile": 24,
                                         "AmmoGroup": 24, "ProjectileBurst": 25})
    check("map method to gate", gates.get("register_item") == "Item"
          and gates.get("register_projectile") == "Projectile")
    check("ungated method is absent", "log" not in gates)

    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)

        ok = write_mod(base, "ok", 24, 'fn init(c: &Context) { c.register_projectile(c"x")?; }')
        check("declared ABI covers calls", check_abi.check_mod(ok, abis, gates) == [])

        low = write_mod(base, "low", 4, 'fn init(c: &Context) { c.register_projectile(c"x")?; }')
        problems = check_abi.check_mod(low, abis, gates)
        check("too-low manifest is reported", len(problems) == 1 and "too low" in problems[0])
        check("report names the call", "register_projectile" in problems[0])

        # 没被崩能力门挡住了：声明 4 也只用到 22 的能力，仍然要报。
        item = write_mod(base, "item", 4, 'fn init(c: &Context) { c.register_item(s)?; }')
        problems = check_abi.check_mod(item, abis, gates)
        check("item-only mod at 4 is reported", len(problems) == 1 and "22" in problems[0])

        guarded = write_mod(
            base,
            "guarded",
            24,
            'fn init(c: &Context) { if c.supports(Feature::ProjectileBurst) {'
            ' c.set_projectile_burst(n, 3, 16.0, 24.0)?; } }',
        )
        check("supports() guard drops the feature", check_abi.check_mod(guarded, abis, gates) == [])

        # 只用不门控的方法（日志/ID）不需要高 ABI。
        plain = write_mod(base, "plain", 4, 'fn init(c: &Context) { c.log(l, "x"); }')
        check("ungated calls need no ABI", check_abi.check_mod(plain, abis, gates) == [])

        missing = base / "missing"
        missing.mkdir()
        check("missing manifest is reported", "no rustmod.json" in check_abi.check_mod(missing, abis, gates)[0])

    print(f"check_abi tests: {passed}/{passed + failed} passed")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
