#!/usr/bin/env python3
"""check_versions: 版本号一致性与 ABI 声明检查。

- 根 Cargo.toml / Info.json / README 的 Loader 版本一致
- 每个示例的 Cargo.toml / Info.json 版本一致，rustmod.json 的 version_code 与 Info.json 一致
- 每个 rustmod.json 的 api_version 不超过 SDK 的 ABI_VERSION

用法: python tools/check_versions.py
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
problems: list[str] = []


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def cargo_version(path: Path) -> str | None:
    match = re.search(r'^version\s*=\s*"([^"]+)"', read(path), re.MULTILINE)
    return match.group(1) if match else None


def abi_version() -> int | None:
    match = re.search(r"ABI_VERSION:\s*c_int\s*=\s*(\d+)", read(ROOT / "sdk/src/lib.rs"))
    return int(match.group(1)) if match else None


def loader_info() -> tuple[int | None, str | None]:
    """内核 loader_info 返回的版本：TEF 和第三方工具看到的是这两个值。"""
    text = read(ROOT / "src/lib.rs")
    code = re.search(r"version_code:\s*(\d+),", text)
    version = re.search(r'version:\s*(?:b"([^"\\]+)\\0"|c"([^"]+)")', text)
    return (
        int(code.group(1)) if code else None,
        (version.group(1) or version.group(2)) if version else None,
    )


def check_pair(label: str, left: str | None, right: str | None) -> None:
    if left != right:
        problems.append(f"{label}: {left} != {right}")


def main() -> int:
    abi = abi_version()
    if abi is None:
        problems.append("sdk/src/lib.rs: 找不到 ABI_VERSION")

    info = json.loads(read(ROOT / "Info.json"))
    check_pair("loader version (Cargo.toml vs Info.json)", cargo_version(ROOT / "Cargo.toml"), info.get("version"))

    native_code, native_version = loader_info()
    if native_version is None:
        problems.append("src/lib.rs: 找不到 loader_info 的 version 字面量")
    else:
        check_pair("loader_info version vs Cargo.toml", native_version, cargo_version(ROOT / "Cargo.toml"))
    if native_code is None:
        problems.append("src/lib.rs: 找不到 loader_info 的 version_code")
    else:
        check_pair(
            "loader_info version_code vs Info.json versionCode",
            native_code,
            info.get("versionCode"),
        )

    readme = read(ROOT / "README.md")
    match = re.search(r"\|\s*Loader 版本\s*\|\s*\**([0-9][0-9.]*)", readme)
    if match:
        check_pair("loader version (README vs Cargo.toml)", match.group(1), cargo_version(ROOT / "Cargo.toml"))
    else:
        problems.append("README.md: 找不到 'Loader 版本' 表格行")

    for crate in sorted((ROOT / "examples").iterdir()):
        if not crate.is_dir() or not (crate / "Cargo.toml").is_file():
            continue
        if not (crate / "Info.json").is_file():
            continue
        example_info = json.loads(read(crate / "Info.json"))
        check_pair(f"{crate.name}: Cargo.toml vs Info.json version", cargo_version(crate / "Cargo.toml"), example_info.get("version"))

        rustmod = crate / "rustmod.json"
        if rustmod.is_file():
            meta = json.loads(read(rustmod))
            if meta.get("version_code") != example_info.get("versionCode"):
                problems.append(
                    f"{crate.name}: rustmod.json version_code {meta.get('version_code')} != Info.json versionCode {example_info.get('versionCode')}"
                )
            declared = meta.get("api_version")
            if abi is not None and isinstance(declared, int) and declared > abi:
                problems.append(f"{crate.name}: api_version {declared} > SDK ABI {abi}")

    if problems:
        print("版本检查失败:")
        for problem in problems:
            print(f"  - {problem}")
        return 1
    print(f"版本检查通过（Loader {cargo_version(ROOT / 'Cargo.toml')}，SDK ABI {abi}）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
