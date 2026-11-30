#!/usr/bin/env python3
"""newmod: 一条命令新建一个能编译的 RustLoader mod。

用法:
    python tools/newmod.py <目录> --id <pkgId> [--name 显示名] [--declarative]

默认生成"类型化"模板（自己写 Rust）；--declarative 生成 mod.toml 数据模板，
随后自动调用 modc.py 生成 src/generated.rs。

生成后:
    cd <目录> && cargo check
    python tools/build-android.ps1 -Ndk <NDK>   # -Ndk 可省略，脚本会自动找
"""

from __future__ import annotations

import argparse
import os
import re
import struct
import subprocess
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent
SDK = REPO / "sdk"
AUTHOR = "zhuxihan123"
API_VERSION = 24

PKG_RE = re.compile(r"^[a-z0-9_]+(\.[a-z0-9_]+)+$")
MOD_ID_RE = re.compile(r"^[a-z0-9_]+$")


def sdk_path_for(target: Path) -> str:
    try:
        rel = os.path.relpath(SDK, target)
    except ValueError:  # 跨盘符
        return SDK.as_posix()
    return Path(rel).as_posix()


def png_16(rgba: tuple[int, int, int, int]) -> bytes:
    width = height = 16
    raw = b"".join(b"\x00" + bytes(rgba) * width for _ in range(height))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def typed_files(target: Path, crate: str, lib_name: str, pkg_id: str, name: str) -> None:
    write(
        target / "Cargo.toml",
        f"""[package]
name = "{crate}"
version = "0.1.0"
edition = "2021"
authors = ["{AUTHOR}"]
license = "MIT"

[lib]
crate-type = ["cdylib"]

[dependencies]
rustloader-sdk = {{ path = "{sdk_path_for(target)}" }}
""",
    )
    write(
        target / "src/lib.rs",
        f"""//! {name}
//!
//! 先看 docs/quickstart.md 和 docs/ai-authoring.md，再改这里。

use rustloader_sdk::{{export_mod, Context, InitResult, Level}};

fn init(context: &Context<'_>) -> InitResult {{
    // 老内核可能缺能力；需要哪项就 require/supports 哪项。
    context.require(rustloader_sdk::Feature::Item)?;
    context.log_capabilities();

    if !context.log(Level::Info, &format!("{{}} loaded", context.mod_id())) {{
        return Err("could not write the init log".into());
    }}
    // 在这里注册内容：register_item / register_projectile / add_item_recipe ...

    Ok(())
}}

fn cleanup(context: &Context<'_>) {{
    let _ = context.log(Level::Info, "unloaded");
}}

export_mod!(init, cleanup);
""",
    )
    common_files(target, lib_name, pkg_id, name)


def declarative_files(target: Path, crate: str, lib_name: str, pkg_id: str, name: str) -> None:
    mod_id = pkg_id.split(".")[-1].replace("-", "_")
    (target / "assets").mkdir(parents=True, exist_ok=True)
    (target / "assets/sword.png").write_bytes(png_16((90, 160, 220, 255)))
    write(
        target / "Cargo.toml",
        f"""[package]
name = "{crate}"
version = "0.1.0"
edition = "2021"
authors = ["{AUTHOR}"]
license = "MIT"

[lib]
crate-type = ["cdylib"]

[dependencies]
rustloader-sdk = {{ path = "{sdk_path_for(target)}" }}
""",
    )
    write(
        target / "mod.toml",
        f"""[mod]
schema = 1
id = "{mod_id}"
name = "{name}"

[[item]]
id = "{mod_id}/starter_sword"
name = "Starter Sword"
sprite = "assets/sword.png"
stack = 1
value_copper = 0

[item.weapon]
class = "melee"
damage = 10
use_ticks = 20
knockback = 4.0
""",
    )
    write(
        target / "src/lib.rs",
        """//! 内容全部来自 mod.toml；改完运行:
//!     python tools/modc.py build <这个目录>

mod generated;

use rustloader_sdk::{export_mod, Context, InitResult};

fn init(context: &Context<'_>) -> InitResult {
    generated::register(context)?;
    context.log_capabilities();
    Ok(())
}

fn cleanup(_context: &Context<'_>) {}

export_mod!(init, cleanup);
""",
    )
    common_files(target, lib_name, pkg_id, name)


def common_files(target: Path, lib_name: str, pkg_id: str, name: str) -> None:
    write(
        target / "Info.json",
        f"""{{
  "pkgId": "{pkg_id}",
  "name": "{name}",
  "author": "{AUTHOR}",
  "description": "{name}",
  "version": "0.1.0",
  "versionCode": 1,
  "dependence": [],
  "support": {{ "android": {{ "arm64": true }} }}
}}
""",
    )
    write(
        target / "rustmod.json",
        f"""{{
  "lib_name": "{lib_name}",
  "version": "0.1.0",
  "version_code": 1,
  "api_version": {API_VERSION},
  "multiplayer_safe": false
}}
""",
    )
    write(
        target / "Manifest.json",
        """{
  "type": "Mod",
  "file": "rustmod.json",
  "parentLoader": "zhuxihan123.rustloader",
  "resources": "Resources",
  "modloader": { "type": "null" },
  "plugins": { "type": "null" },
  "tefkernel": { "minVersion": "1.4.5" }
}
""",
    )


def add_workspace_member(target: Path) -> str | None:
    """目标在仓库内且不在 members 里时，追加到根 Cargo.toml。"""
    try:
        rel = target.relative_to(REPO)
    except ValueError:
        return None
    rel_posix = rel.as_posix()
    if rel_posix.startswith(("target/", ".git/", "sdk")) or rel_posix == ".":
        return None
    manifest = REPO / "Cargo.toml"
    text = manifest.read_text(encoding="utf-8")
    if f'"{rel_posix}"' in text:
        return rel_posix
    marker = "members = ["
    if marker not in text:
        return None
    start = text.index(marker) + len(marker)
    end = text.index("]", start)
    text = text[:end] + f'    "{rel_posix}",\n' + text[end:]
    manifest.write_text(text, encoding="utf-8", newline="\n")
    return rel_posix


def main(argv: list[str]) -> int:
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8")
        except Exception:
            pass
    parser = argparse.ArgumentParser(prog="newmod")
    parser.add_argument("dir", help="目标目录，例如 examples/my-mod")
    parser.add_argument("--id", required=True, help="包 ID，例如 example.my_mod")
    parser.add_argument("--name", help="游戏里显示的名字，默认取目录名")
    parser.add_argument("--declarative", action="store_true", help="生成 mod.toml 数据模板")
    parser.add_argument("--force", action="store_true", help="目录非空也写入（会覆盖同名文件）")
    args = parser.parse_args(argv)

    target = Path(args.dir).resolve()
    if not PKG_RE.match(args.id):
        print(f"包 ID 不合规: {args.id}（只要小写字母、数字、下划线、点）", file=sys.stderr)
        return 1
    mod_seg = args.id.split(".")[-1]
    if not MOD_ID_RE.match(mod_seg):
        print(f"包 ID 最后一段不合规: {mod_seg}", file=sys.stderr)
        return 1
    if target.exists() and any(target.iterdir()) and not args.force:
        print(f"目录非空，拒绝覆盖: {target}（确认要写就加 --force）", file=sys.stderr)
        return 1

    crate = re.sub(r"[^a-z0-9_]", "_", target.name.lower())
    # lib_name 必须等于 crate（= lib target 名）：cargo 产出的 .so 是
    # `lib<crate>.so`，而 rustmod.json 的 lib_name 决定加载器去找
    # `lib<lib_name>.android.arm64.so`。二者不一致会导致真机 "could not open"。
    lib_name = crate
    name = args.name or target.name

    if args.declarative:
        declarative_files(target, crate, lib_name, args.id, name)
        result = subprocess.run(
            [sys.executable, str(ROOT / "modc.py"), "build", str(target)],
            text=True,
        )
        if result.returncode != 0:
            print("modc 生成失败；先修 mod.toml 再继续", file=sys.stderr)
            return result.returncode
    else:
        typed_files(target, crate, lib_name, args.id, name)

    member = add_workspace_member(target)
    print(f"已生成: {target}")
    if member:
        print(f"已加入工作区 members: {member}")
    print("下一步:")
    print(f"  cd {target}")
    print("  cargo check")
    print("  python tools/build-android.ps1            # 自动找 NDK")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
