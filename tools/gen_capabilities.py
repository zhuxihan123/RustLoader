#!/usr/bin/env python3
"""Generate docs/capabilities.{json,md} from the Rust sources.

Single source of truth:
  * ``sdk/src/error.rs`` -- Feature variants, display names, minimum ABI.
  * ``sdk/src/lib.rs``   -- ABI_VERSION and the ``self.require(Feature::X)``
                           gate at the top of each ``Context`` method.

Usage:
    python tools/gen_capabilities.py           # rewrite docs/
    python tools/gen_capabilities.py --check   # exit 1 when docs are stale

The ``--check`` mode is meant for CI: a new gated method or a new Feature that
is not reflected in the committed docs fails the build instead of silently
drifting.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ERROR_RS = ROOT / "sdk" / "src" / "error.rs"
LIB_RS = ROOT / "sdk" / "src" / "lib.rs"
OUT_JSON = ROOT / "docs" / "capabilities.json"
OUT_MD = ROOT / "docs" / "capabilities.md"

CORE_ABI = 4  # RawContext itself: the only ABI every loader guarantees.


def snake_case(name: str) -> str:
    """TownDialogue -> town_dialogue, NpcAttack -> npc_attack."""
    out = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name)
    out = re.sub(r"(?<=[A-Z])(?=[A-Z][a-z])", "_", out)
    return out.lower()


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def enum_variants(source: str) -> list[str]:
    body = re.search(r"pub enum Feature \{(.*?)\n\}", source, re.S)
    if not body:
        raise SystemExit("cannot find `pub enum Feature` in sdk/src/error.rs")
    variants = re.findall(r"^\s{4}([A-Z][A-Za-z0-9]*),", body.group(1), re.M)
    if not variants:
        raise SystemExit("no Feature variants parsed")
    return variants


def arm_map(source: str, signature: str) -> dict[str, list[str]]:
    """Parse a match block of the form `Feature::A | Feature::B => <rhs>`."""
    start = source.find(signature)
    if start < 0:
        raise SystemExit(f"cannot find signature: {signature}")
    body_start = source.find("{", source.find(")", start))
    body = source[body_start:]
    # Stop at the first line that closes the function at the same indent.
    end = body.find("\n    }\n")
    body = body[:end] if end >= 0 else body
    out: dict[str, list[str]] = {}
    pending = ""
    for line in body.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        pending += " " + stripped
        if not stripped.endswith(","):
            continue
        arm, pending = pending, ""
        if "=>" not in arm:
            continue
        left, right = arm.split("=>", 1)
        names = re.findall(r"Feature::([A-Za-z0-9_]+)", left)
        values = re.findall(r'"([^"]*)"', right) or re.findall(r"\b(\d+)\b", right)
        if not names or not values:
            continue
        for name in names:
            out[name] = values
    return out


def fn_body(text: str, signature_start: int) -> str:
    """Return the body of the function whose `(` follows `signature_start`."""
    paren_start = text.find("(", signature_start)
    depth = 0
    i = paren_start
    while i < len(text):
        ch = text[i]
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                break
        i += 1
    brace_start = text.find("{", i)
    if brace_start < 0:
        return ""
    depth = 0
    i = brace_start
    in_str = False
    while i < len(text):
        ch = text[i]
        if in_str:
            if ch == "\\":
                i += 1
            elif ch == '"':
                in_str = False
        elif ch == '"':
            in_str = True
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[brace_start : i + 1]
        i += 1
    return text[brace_start:]


def method_gates(lib: str) -> tuple[dict[str, str], list[str]]:
    """Map Context method -> Feature gate; return ungated methods too."""
    ctx_start = lib.find("impl<'a> Context<'a> {")
    if ctx_start < 0:
        raise SystemExit("cannot find `impl<'a> Context<'a>`")
    ctx_end = lib.find("\n}\n", ctx_start)
    ctx = lib[ctx_start:ctx_end]
    gated: dict[str, str] = {}
    ungated: list[str] = []
    for match in re.finditer(r"\n    pub fn ([a-z0-9_]+)\(", ctx):
        name = match.group(1)
        body = fn_body(ctx, match.start())
        gate = re.search(r"self\.require\(Feature::([A-Za-z0-9_]+)\)", body)
        if gate:
            gated[name] = gate.group(1)
        else:
            ungated.append(name)
    return gated, ungated


def build() -> dict:
    error_src = read(ERROR_RS)
    lib_src = read(LIB_RS)

    variants = enum_variants(error_src)
    names = arm_map(error_src, "pub const fn name(self) -> &'static str")
    abis = arm_map(error_src, "pub const fn required_abi(self) -> i32")
    gated, ungated = method_gates(lib_src)

    abi_version = re.search(r"pub const ABI_VERSION: c_int = (\d+);", lib_src)
    if not abi_version:
        raise SystemExit("cannot find ABI_VERSION")
    abi_version = int(abi_version.group(1))

    by_feature: dict[str, list[str]] = {v: [] for v in variants}
    for method, feature in gated.items():
        if feature not in by_feature:
            raise SystemExit(f"method {method} gates unknown feature {feature}")
        by_feature[feature].append(method)

    features = []
    for variant in variants:
        if variant not in names or variant not in abis:
            raise SystemExit(f"feature {variant} missing name() or required_abi()")
        feature_name = names[variant][0]
        required = int(abis[variant][0])
        features.append(
            {
                "id": snake_case(variant),
                "variant": variant,
                "name": feature_name,
                "required_abi": required,
                "methods": sorted(by_feature[variant]),
            }
        )

    return {
        "abi_version": abi_version,
        "core": {
            "required_abi": CORE_ABI,
            "methods": sorted(ungated),
        },
        "features": sorted(features, key=lambda f: (f["required_abi"], f["id"])),
    }


def render_json(data: dict) -> str:
    return json.dumps(data, indent=2, ensure_ascii=False) + "\n"


def render_md(data: dict) -> str:
    lines = [
        "# Capability matrix",
        "",
        f"Generated by `tools/gen_capabilities.py` from `sdk/src/error.rs` and",
        f"`sdk/src/lib.rs`. Do not edit by hand; run the generator instead.",
        "",
        f"Current SDK ABI: **{data['abi_version']}**.",
        "",
        "Loaders compiled against an older ABI still work: gated methods return",
        "`ModError::Unsupported { required_abi, current_abi }` instead of calling",
        "a function pointer the host does not provide. Gate with",
        "`ctx.supports(Feature::..)` when a fallback exists, or `ctx.require` when",
        "the feature is mandatory.",
        "",
        "| ABI | Feature id | Capability | Context methods |",
        "| --- | --- | --- | --- |",
    ]
    for f in data["features"]:
        methods = ", ".join(f"`{m}`" for m in f["methods"]) or "—"
        lines.append(
            f"| {f['required_abi']} | `{f['id']}` | {f['name']} | {methods} |"
        )
    core = ", ".join(f"`{m}`" for m in data["core"]["methods"])
    lines += [
        "",
        f"## Core (ABI {data['core']['required_abi']}, always available)",
        "",
        core,
        "",
        "## How to use this table from a mod",
        "",
        "```rust",
        "use rustloader_sdk::{Context, Feature, Level};",
        "",
        "fn init(ctx: &Context<'_>) -> rustloader_sdk::InitResult {",
        "    ctx.log_capabilities();",
        "    if ctx.supports(Feature::Item) {",
        "        // register modern items",
        "    } else {",
        "        ctx.log(Level::Warn, \"host is older than ABI 22; using legacy path\");",
        "    }",
        "    Ok(())",
        "}",
        "```",
        "",
    ]
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    data = build()
    json_text = render_json(data)
    md_text = render_md(data)
    if "--check" in argv:
        stale = []
        for path, expected in ((OUT_JSON, json_text), (OUT_MD, md_text)):
            actual = path.read_text(encoding="utf-8") if path.exists() else ""
            if actual != expected:
                stale.append(str(path.relative_to(ROOT)))
        if stale:
            print("stale generated docs: " + ", ".join(stale))
            print("run: python tools/gen_capabilities.py")
            return 1
        print("capability docs are up to date")
        return 0
    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(json_text, encoding="utf-8", newline="\n")
    OUT_MD.write_text(md_text, encoding="utf-8", newline="\n")
    print(f"wrote {OUT_JSON.relative_to(ROOT)} and {OUT_MD.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
