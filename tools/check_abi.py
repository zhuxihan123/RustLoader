#!/usr/bin/env python3
"""Check that a mod's `rustmod.json` api_version covers the SDK calls it makes.

A mod that calls `context.register_projectile` needs manifest ABI 24. If the
manifest still says 4 (easy to inherit from an older template), the loader
refuses at load time with a message that reads like a kernel problem:

    kernel rejected register_projectile (code -2)
    init failed for <id>: manifest_api=4 negotiated=4 host_max=25 code=-1

This tool answers "what does my code actually need?" before packaging, by
reading the SDK source rather than a hand-maintained table:

  * `sdk/src/error.rs` -> `Feature::<name> => <minimum ABI>`
  * `sdk/src/lib.rs`   -> `pub fn <method>` whose first `self.require(Feature::X)`
                          is that method's gate

Usage:
    python tools/check_abi.py                 # every examples/* with rustmod.json
    python tools/check_abi.py examples/api-throw
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK_LIB = ROOT / "sdk" / "src" / "lib.rs"
SDK_ERRORS = ROOT / "sdk" / "src" / "error.rs"

FUNCTION = re.compile(r"\bpub fn (\w+)\s*[(<]")
REQUIRE = re.compile(r"self\.require\(Feature::(\w+)\)")
REQUIRED_ABI_BODY = re.compile(
    r"pub const fn required_abi\(self\) -> i32 \{(.*?)\n    \}", re.S
)
ABI_ARM = re.compile(r"((?:Feature::\w+\s*\|?\s*)+)=>\s*(\d+)")
CALL = re.compile(r"\b\w+\s*\.\s*(\w+)\s*\(")
FEATURE_LITERAL = re.compile(r"Feature::(\w+)")
# `context.supports(Feature::X)` means the mod degrades gracefully without X.
SUPPORTS = re.compile(r"supports\(\s*Feature::(\w+)\s*\)")


def feature_abis(errors_source: str) -> dict[str, int]:
    """`Feature::Name` -> minimum ABI, from `Feature::required_abi`."""
    body = REQUIRED_ABI_BODY.search(errors_source)
    if body is None:
        raise SystemExit("check_abi: cannot find Feature::required_abi in sdk/src/error.rs")
    abis: dict[str, int] = {}
    for names, abi in ABI_ARM.findall(body.group(1)):
        for name in re.findall(r"Feature::(\w+)", names):
            abis[name] = int(abi)
    if not abis:
        raise SystemExit("check_abi: parsed no feature arms in sdk/src/error.rs")
    return abis


def method_features(lib_source: str) -> dict[str, str]:
    """`Context` method name -> the feature its first `require` gates."""
    gates: dict[str, str] = {}
    current: str | None = None
    for line in lib_source.splitlines():
        found = FUNCTION.search(line)
        if found:
            current = found.group(1)
            continue
        required = REQUIRE.search(line)
        if required and current and current not in gates:
            gates[current] = required.group(1)
    return gates


def scan_source(text: str, gates: dict[str, str]) -> dict[str, str]:
    """Feature name -> why it is needed, for one mod source file."""
    optional = set(SUPPORTS.findall(text))
    needed: dict[str, str] = {}
    for method in CALL.findall(text):
        feature = gates.get(method)
        if feature and feature not in optional:
            needed.setdefault(feature, f".{method}()")
    for feature in FEATURE_LITERAL.findall(text):
        if feature not in optional:
            needed.setdefault(feature, f"Feature::{feature}")
    return needed


def check_mod(mod_dir: Path, abis: dict[str, int], gates: dict[str, str]) -> list[str]:
    """Return human-readable problems for one mod directory."""
    problems: list[str] = []
    manifest = mod_dir / "rustmod.json"
    if not manifest.is_file():
        return [f"{mod_dir.name}: no rustmod.json"]
    declared = json.loads(manifest.read_text(encoding="utf-8")).get("api_version")
    if not isinstance(declared, int):
        return [f"{mod_dir.name}: rustmod.json has no integer api_version"]

    needed: dict[str, str] = {}
    for source in sorted((mod_dir / "src").rglob("*.rs")):
        for feature, why in scan_source(source.read_text(encoding="utf-8"), gates).items():
            needed.setdefault(feature, why)

    required = 0
    for feature, abi in ((name, abis.get(name)) for name in needed):
        if abi is None:
            problems.append(f"{mod_dir.name}: unknown feature {feature} (SDK table out of sync)")
            continue
        required = max(required, abi)
    if required > declared:
        detail = ", ".join(
            sorted(f"{needed[name]} needs ABI {abis[name]}" for name in needed if abis.get(name) == required)
        )
        problems.append(
            f"{mod_dir.name}: rustmod.json api_version={declared} is too low; "
            f"the code needs ABI {required} ({detail})"
        )
    return problems


def main(argv: list[str]) -> int:
    abis = feature_abis(SDK_ERRORS.read_text(encoding="utf-8"))
    gates = method_features(SDK_LIB.read_text(encoding="utf-8"))
    if not gates:
        raise SystemExit("check_abi: parsed no Context methods in sdk/src/lib.rs")

    if argv:
        targets = [Path(arg) for arg in argv]
    else:
        targets = sorted(p.parent for p in (ROOT / "examples").glob("*/rustmod.json"))

    problems: list[str] = []
    for target in targets:
        problems.extend(check_mod(target, abis, gates))

    if problems:
        print("ABI 检查失败:")
        for problem in problems:
            print(f"  - {problem}")
        return 1
    print(f"ABI 检查通过（{len(targets)} 个 mod）")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
