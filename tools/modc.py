#!/usr/bin/env python3
"""modc: 把声明式 mod.toml 编译成 Rust 注册代码。

用法:
    python tools/modc.py build <moddir>          # 校验 + 生成
    python tools/modc.py build <moddir> --check  # 只校验（CI）

第一批支持: 物品、武器、自定义弹幕、配方。
其余字段报"缺内核能力"，退出码 2。校验错误退出码 1。
错误格式: mod.toml:<行>: [<路径>] <消息>
"""

from __future__ import annotations

import argparse
import struct
import sys
import tomllib
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent
VANILLA_PATH = ROOT / "vanilla.json"

CLASS_NAMES = {
    "melee": "Melee",
    "ranged": "Ranged",
    "magic": "Magic",
    "summon": "Summon",
}
# 第一批只开放能验证语义的类别；magic/summon 依赖法力/召唤物行为，等真机用例齐了再开。
SUPPORTED_CLASSES = {"melee", "ranged"}
BEHAVIOR_NAMES = {
    "straight": "Custom",
    "flail": "Flail",
    "boomerang": "Boomerang",
    "minion": "Minion",
    "beam": "Beam",
}
UNSUPPORTED_SECTIONS = {
    "npc": "自定义 NPC（register_npc 需要 RGBA 帧、掉落和阶段数据，第一批未接入）",
    "shop": "商店（只支持本包城镇 NPC；原版渔夫商店需要新增内核能力）",
    "drop": "掉落表（0.1.67 只有单物品固定数量，原版 NPC 掉落无入口）",
    "event": "事件（npc_defeated 触发缺失；random 触发在第二批）",
    "sound": "音效（WAV 需要先解码成 PCM；按物品绑定使用音效的入口缺失）",
}
REASONS = {
    "bait_power": "诱饵力（内核未导出 bait 字段）",
    "use_sound": "按物品绑定使用音效（0.1.67 无此入口）",
    "npc_defeated": "击杀 NPC 触发事件（EventOptions 只有 manual/random）",
    "vanilla_shop": "原版商店扩展（set_town_shop 只作用于本包城镇 NPC）",
    "vanilla_drop": "原版 NPC 掉落（NpcOptions.loot_item 只作用于本包 NPC）",
}


class Report:
    def __init__(self, text: str):
        self.text = text
        self.errors: list[tuple[int, str, str]] = []  # (code, path, message)
        self.notes: list[str] = []

    def add(self, code: int, path: str, message: str) -> None:
        self.errors.append((code, path, message))

    def line(self, header: str, index: int, key: str | None = None) -> int | None:
        """尽力定位 TOML 行号: 第 index 个 [[header]] 块内 key= 的行。"""
        lines = self.text.splitlines()
        starts = [
            i
            for i, raw in enumerate(lines)
            if raw.strip() == f"[[{header}]]" or raw.strip().startswith(f"[[{header}.")
        ]
        if not starts:
            if header == "mod":
                starts = [i for i, raw in enumerate(lines) if raw.strip() == "[mod]"]
            if not starts:
                return None
        if index >= len(starts):
            return None
        start = starts[index]
        end = len(lines)
        for i in range(start + 1, len(lines)):
            stripped = lines[i].strip()
            if stripped.startswith("[[") or stripped.startswith("["):
                end = i
                break
        if key:
            for i in range(start, end):
                if lines[i].strip().startswith(f"{key} ="):
                    return i + 1
            return start + 1
        return start + 1

    def render(self) -> str:
        def key(item):
            code, path, message = item
            return (1 if code == 2 else 0, path)

        out = []
        for code, path, message in sorted(self.errors, key=key):
            where = f"[{path}] " if path else ""
            out.append(f"modc: {where}{message}")
        return "\n".join(out)

    def exit_code(self) -> int:
        if any(code == 2 for code, _, _ in self.errors):
            return 2
        return 1 if self.errors else 0


def load_vanilla() -> dict[str, dict[str, int]]:
    import json

    with VANILLA_PATH.open(encoding="utf-8") as handle:
        return json.load(handle)


def decode_png(path: Path) -> tuple[int, int, bytes]:
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("不是 PNG 文件")
    pos = 8
    width = height = None
    depth = color_type = interlace = None
    palette: list[bytes] | None = None
    alpha: bytes | None = None
    idat: list[bytes] = []
    while pos + 8 <= len(data):
        (length,) = struct.unpack(">I", data[pos : pos + 4])
        kind = data[pos + 4 : pos + 8]
        body = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            width, height = struct.unpack(">II", body[:8])
            depth, color_type, _comp, _filt, interlace = struct.unpack(">BBBBB", body[8:13])
        elif kind == b"PLTE":
            palette = [body[i : i + 3] for i in range(0, len(body) - 2, 3)]
        elif kind == b"tRNS":
            alpha = body
        elif kind == b"IDAT":
            idat.append(body)
        elif kind == b"IEND":
            break
    if width is None or height is None:
        raise ValueError("缺少 IHDR")
    if depth != 8:
        raise ValueError(f"只支持 8 位 PNG，实际 {depth} 位")
    if interlace:
        raise ValueError("不支持隔行扫描 PNG")
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(color_type)
    if channels is None:
        raise ValueError(f"不支持的颜色类型 {color_type}")
    raw = zlib.decompress(b"".join(idat))
    stride = width * channels
    rows: list[bytearray] = []
    prev = bytearray(stride)
    offset = 0
    for _ in range(height):
        filter_type = raw[offset]
        offset += 1
        line = bytearray(raw[offset : offset + stride])
        offset += stride
        _unfilter(filter_type, line, prev, channels)
        rows.append(line)
        prev = line

    out = bytearray()
    for line in rows:
        if color_type == 6:
            out += line
        elif color_type == 2:
            for i in range(0, len(line), 3):
                out += line[i : i + 3] + b"\xff"
        elif color_type == 0:
            for value in line:
                out += bytes((value, value, value, 255))
        elif color_type == 4:
            for i in range(0, len(line), 2):
                gray = line[i]
                out += bytes((gray, gray, gray, line[i + 1]))
        else:  # color_type == 3, palette
            if palette is None:
                raise ValueError("索引色 PNG 缺少 PLTE")
            for index in line:
                if index >= len(palette):
                    raise ValueError("调色板索引越界")
                pixel = palette[index]
                a = alpha[index] if alpha and index < len(alpha) else 255
                out += pixel + bytes((a,))
    return width, height, bytes(out)


def _unfilter(filter_type: int, line: bytearray, prev: bytearray, bpp: int) -> None:
    if filter_type == 0:
        return
    if filter_type == 1:
        for i in range(bpp, len(line)):
            line[i] = (line[i] + line[i - bpp]) & 0xFF
        return
    if filter_type == 2:
        for i in range(len(line)):
            line[i] = (line[i] + prev[i]) & 0xFF
        return
    if filter_type == 3:
        for i in range(len(line)):
            left = line[i - bpp] if i >= bpp else 0
            line[i] = (line[i] + ((left + prev[i]) >> 1)) & 0xFF
        return
    if filter_type == 4:
        for i in range(len(line)):
            left = line[i - bpp] if i >= bpp else 0
            up = prev[i]
            upleft = prev[i - bpp] if i >= bpp else 0
            p = left + up - upleft
            pa, pb, pc = abs(p - left), abs(p - up), abs(p - upleft)
            pred = left if pa <= pb and pa <= pc else (up if pb <= pc else upleft)
            line[i] = (line[i] + pred) & 0xFF
        return
    raise ValueError(f"未知的行过滤类型 {filter_type}")


def c_literal(value: str) -> str:
    out = ['c"']
    for ch in value:
        if ch == '"':
            out.append('\\"')
        elif ch == "\\":
            out.append("\\\\")
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\t":
            out.append("\\t")
        elif ch == "\0":
            raise ValueError("字符串不能包含 NUL")
        else:
            out.append(ch)
    out.append('"')
    return "".join(out)


def slug(value: str) -> str:
    out = []
    for ch in value:
        if ch.isalnum() or ch in "._-":
            out.append(ch)
        else:
            out.append("_")
    return "".join(out)


def as_int(value, path, report, key):
    if isinstance(value, bool) or not isinstance(value, int):
        report.add(1, path, f"{key} 必须是整数")
        return 0
    return value


def as_float(value, path, report, key):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        report.add(1, path, f"{key} 必须是数字")
        return 0.0
    return float(value)


class Builder:
    def __init__(self, root: Path, check_only: bool = False):
        self.root = root
        self.check_only = check_only
        self.mod_toml = root / "mod.toml"
        self.text = self.mod_toml.read_text(encoding="utf-8")
        self.data = tomllib.loads(self.text)
        self.report = Report(self.text)
        self.vanilla = load_vanilla()
        self.mod_id = ""
        self.mod_name = ""
        self.items: dict[str, dict] = {}
        self.projectiles: dict[str, dict] = {}
        self.recipes: list[dict] = []
        self.assets: dict[str, tuple[Path, bytes]] = {}
        self.asset_labels: dict[str, str] = {}

    # ---------- 校验 ----------

    def run(self) -> None:
        data = self.data
        allowed_top = {"mod", "item", "projectile", "recipe"} | set(UNSUPPORTED_SECTIONS)
        for key in data:
            if key not in allowed_top:
                self.report.add(
                    1,
                    key,
                    f"未知的顶层段 [{key}]；允许 {sorted(allowed_top)}",
                )
        for section, reason in UNSUPPORTED_SECTIONS.items():
            if data.get(section):
                self.report.add(2, section, f"缺内核能力：{reason}")

        self._check_mod()
        self._check_items()
        self._check_projectiles()
        self._check_recipes()
        self._resolve()

    def _table(self, value, path: str, allowed: set[str]) -> dict:
        if not isinstance(value, dict):
            self.report.add(1, path, "必须是表（[table] 或 [[table]]）")
            return {}
        for key in value:
            if key not in allowed:
                self.report.add(
                    1,
                    f"{path}.{key}",
                    f"未知字段 {key}；允许 {sorted(allowed)}",
                )
        return value

    def _check_mod(self) -> None:
        mod = self._table(self.data.get("mod", {}), "mod", {"schema", "id", "name"})
        if not mod:
            self.report.add(1, "mod", "缺少 [mod] 段")
            return
        schema = mod.get("schema")
        if schema != 1:
            self.report.add(1, "mod.schema", f"schema 必须是 1，实际 {schema!r}")
        for key in ("id", "name"):
            value = mod.get(key)
            if not isinstance(value, str) or not value:
                self.report.add(1, f"mod.{key}", f"{key} 必填且必须是非空字符串")
        self.mod_id = mod.get("id") if isinstance(mod.get("id"), str) else ""
        self.mod_name = mod.get("name") if isinstance(mod.get("name"), str) else ""
        if self.mod_id and not all(ch.islower() or ch.isdigit() or ch == "_" for ch in self.mod_id):
            self.report.add(1, "mod.id", "只允许小写字母、数字和下划线")

    def _check_items(self) -> None:
        items = self.data.get("item", [])
        if not isinstance(items, list):
            self.report.add(1, "item", "item 必须是 [[item]] 数组")
            return
        allowed = {
            "id",
            "name",
            "sprite",
            "description",
            "stack",
            "value_copper",
            "bait_power",
            "weapon",
        }
        for index, raw in enumerate(items):
            path = f"item[{index}]"
            item = self._table(raw, path, allowed)
            if not item:
                continue
            item_id = item.get("id")
            if not isinstance(item_id, str) or not item_id:
                self.report.add(1, f"{path}.id", "id 必填")
                continue
            if "/" not in item_id:
                self.report.add(1, f"{path}.id", "id 必须写成 命名空间/名称")
            if item_id in self.items:
                self.report.add(1, f"{path}.id", f"id {item_id} 重复")
            for key in ("name", "sprite"):
                if not isinstance(item.get(key), str) or not item.get(key):
                    self.report.add(1, f"{path}.{key}", f"{key} 必填")
            if item.get("bait_power") is not None:
                self.report.add(2, f"{path}.bait_power", f"缺内核能力：{REASONS['bait_power']}")
            stack = item.get("stack", 1)
            if stack is not None:
                stack = as_int(stack, f"{path}.stack", self.report, "stack")
                if not (1 <= stack <= 9999):
                    self.report.add(1, f"{path}.stack", "stack 必须在 1..9999")
            value = item.get("value_copper", 0)
            if value is not None:
                value = as_int(value, f"{path}.value_copper", self.report, "value_copper")
                if value < 0:
                    self.report.add(1, f"{path}.value_copper", "value_copper 不能为负")
            weapon = item.get("weapon")
            if weapon is not None:
                self._check_weapon(weapon, f"{path}.weapon", item_id)
                item["_weapon"] = weapon
            self.items[item_id] = item

    def _check_weapon(self, raw, path: str, item_id: str) -> None:
        allowed = {"class", "damage", "knockback", "use_ticks", "projectile", "speed", "use_sound"}
        weapon = self._table(raw, path, allowed)
        if not weapon:
            return
        cls = weapon.get("class")
        if cls not in SUPPORTED_CLASSES:
            if cls in CLASS_NAMES:
                self.report.add(
                    1, f"{path}.class", f"class {cls!r} 第二批才开放；第一批只支持 melee、ranged"
                )
            else:
                self.report.add(1, f"{path}.class", f"class 必须是 {sorted(CLASS_NAMES)} 之一")
        damage = weapon.get("damage")
        if damage is None:
            self.report.add(1, f"{path}.damage", "damage 必填")
        else:
            damage = as_int(damage, f"{path}.damage", self.report, "damage")
            if damage < 0:
                self.report.add(1, f"{path}.damage", "damage 不能为负")
        knockback = weapon.get("knockback", 0.0)
        if knockback is not None:
            as_float(knockback, f"{path}.knockback", self.report, "knockback")
        use_ticks = weapon.get("use_ticks", 20)
        if use_ticks is not None:
            use_ticks = as_int(use_ticks, f"{path}.use_ticks", self.report, "use_ticks")
            if use_ticks <= 0:
                self.report.add(1, f"{path}.use_ticks", "use_ticks 必须大于 0")
        if weapon.get("use_sound") is not None:
            self.report.add(2, f"{path}.use_sound", f"缺内核能力：{REASONS['use_sound']}")
        projectile = weapon.get("projectile")
        speed = weapon.get("speed")
        if projectile is not None and speed is None:
            self.report.add(1, f"{path}.speed", "设置 projectile 时必须同时给 speed")
        if speed is not None and projectile is None:
            self.report.add(1, f"{path}.projectile", "给 speed 时必须同时给 projectile")
        if speed is not None:
            speed = as_float(speed, f"{path}.speed", self.report, "speed")
            if speed <= 0:
                self.report.add(1, f"{path}.speed", "speed 必须大于 0")

    def _check_projectiles(self) -> None:
        projectiles = self.data.get("projectile", [])
        if not isinstance(projectiles, list):
            self.report.add(1, "projectile", "projectile 必须是 [[projectile]] 数组")
            return
        allowed = {"id", "sprite", "behavior", "lifetime_ticks"}
        for index, raw in enumerate(projectiles):
            path = f"projectile[{index}]"
            entry = self._table(raw, path, allowed)
            if not entry:
                continue
            projectile_id = entry.get("id")
            if not isinstance(projectile_id, str) or not projectile_id:
                self.report.add(1, f"{path}.id", "id 必填")
                continue
            if "/" not in projectile_id:
                self.report.add(1, f"{path}.id", "id 必须写成 命名空间/名称")
            if projectile_id in self.projectiles:
                self.report.add(1, f"{path}.id", f"id {projectile_id} 重复")
            if not isinstance(entry.get("sprite"), str) or not entry.get("sprite"):
                self.report.add(1, f"{path}.sprite", "sprite 必填")
            behavior = entry.get("behavior", "straight")
            if behavior not in BEHAVIOR_NAMES:
                self.report.add(1, f"{path}.behavior", f"behavior 必须是 {sorted(BEHAVIOR_NAMES)} 之一")
            lifetime = entry.get("lifetime_ticks", 240)
            if lifetime is not None:
                lifetime = as_int(lifetime, f"{path}.lifetime_ticks", self.report, "lifetime_ticks")
                if lifetime <= 0:
                    self.report.add(1, f"{path}.lifetime_ticks", "lifetime_ticks 必须大于 0")
            self.projectiles[projectile_id] = entry

    def _check_recipes(self) -> None:
        recipes = self.data.get("recipe", [])
        if not isinstance(recipes, list):
            self.report.add(1, "recipe", "recipe 必须是 [[recipe]] 数组")
            return
        allowed = {"result", "count", "station", "ingredient"}
        for index, raw in enumerate(recipes):
            path = f"recipe[{index}]"
            entry = self._table(raw, path, allowed)
            if not entry:
                continue
            result = entry.get("result")
            if not isinstance(result, str) or not result:
                self.report.add(1, f"{path}.result", "result 必填")
            count = entry.get("count", 1)
            if count is not None:
                count = as_int(count, f"{path}.count", self.report, "count")
                if count <= 0:
                    self.report.add(1, f"{path}.count", "count 必须大于 0")
            ingredients = entry.get("ingredient", [])
            if not isinstance(ingredients, list):
                self.report.add(1, f"{path}.ingredient", "ingredient 必须是 [[recipe.ingredient]] 数组")
                ingredients = []
            if not ingredients:
                self.report.add(1, f"{path}.ingredient", "每条配方至少要有一条材料")
            for index2, raw2 in enumerate(ingredients):
                path2 = f"{path}.ingredient[{index2}]"
                ingredient = self._table(raw2, path2, {"item", "count"})
                if not ingredient:
                    continue
                if not isinstance(ingredient.get("item"), str) or not ingredient.get("item"):
                    self.report.add(1, f"{path2}.item", "item 必填")
                count2 = as_int(ingredient.get("count", 0), f"{path2}.count", self.report, "count")
                if count2 <= 0:
                    self.report.add(1, f"{path2}.count", "count 必须大于 0")
            self.recipes.append(entry)

    # ---------- 引用解析 ----------

    def _vanilla(self, name: str, kind: str, path: str) -> int | None:
        prefix, _, short = name.partition("/")
        if prefix != "terraria" or not short:
            self.report.add(1, path, f"未知命名空间 {prefix!r}；原版引用写成 terraria/<名字>")
            return None
        table = self.vanilla.get(kind, {})
        if short not in table:
            self.report.add(
                1,
                path,
                f"原版 {kind} {short!r} 未收录；请在 tools/vanilla.json 补充"
                f"（已收录示例: {sorted(table)[:5]}）",
            )
            return None
        return int(table[short])

    def _resolve(self) -> None:
        namespace = f"{self.mod_id}/" if self.mod_id else ""
        for item_id in list(self.items):
            if namespace and not item_id.startswith(namespace):
                self.report.add(1, f"item[{item_id}]", f"id 必须以 {namespace!r} 开头")
        for projectile_id in list(self.projectiles):
            if namespace and not projectile_id.startswith(namespace):
                self.report.add(1, f"projectile[{projectile_id}]", f"id 必须以 {namespace!r} 开头")

        for item_id, item in self.items.items():
            sprite = item.get("sprite")
            if isinstance(sprite, str) and sprite:
                self._asset(item_id, sprite, f"item[{item_id}].sprite", "item", item)
            weapon = item.get("_weapon")
            if not weapon:
                continue
            projectile = weapon.get("projectile")
            if isinstance(projectile, str):
                if projectile.startswith("terraria/"):
                    self.report.add(
                        2,
                        f"item[{item_id}].weapon.projectile",
                        "原版弹幕不在第一批；请用本包 [[projectile]] 自定义弹幕",
                    )
                elif projectile not in self.projectiles:
                    self.report.add(
                        1,
                        f"item[{item_id}].weapon.projectile",
                        f"找不到弹幕 {projectile!r}；本包可用 {sorted(self.projectiles)}",
                    )

        for projectile_id, projectile in self.projectiles.items():
            sprite = projectile.get("sprite")
            if isinstance(sprite, str) and sprite:
                self._asset(
                    projectile_id, sprite, f"projectile[{projectile_id}].sprite", "projectile", projectile
                )

        for index, recipe in enumerate(self.recipes):
            path = f"recipe[{index}]"
            result = recipe.get("result")
            if isinstance(result, str):
                if result.startswith("terraria/"):
                    self.report.add(
                        2,
                        f"{path}.result",
                        "原版物品作为配方结果不在第一批（add_item_recipe 只收本包物品名）",
                    )
                elif result not in self.items:
                    self.report.add(1, f"{path}.result", f"找不到本包物品 {result!r}")
            station = recipe.get("station")
            if isinstance(station, str):
                recipe["_station"] = self._vanilla(station, "tile", f"{path}.station")
            for index2, ingredient in enumerate(recipe.get("ingredient", []) or []):
                name = ingredient.get("item")
                if not isinstance(name, str):
                    continue
                if name.startswith("terraria/"):
                    ingredient["_id"] = self._vanilla(name, "item", f"{path}.ingredient[{index2}].item")
                elif name not in self.items:
                    self.report.add(1, f"{path}.ingredient[{index2}].item", f"找不到本包物品 {name!r}")

    def _asset(self, owner: str, relative: str, path: str, kind: str, record: dict) -> None:
        sprite = Path(relative)
        if sprite.is_absolute() or ".." in sprite.parts:
            self.report.add(1, path, "路径必须是包内相对路径，且不能包含 ..")
            return
        full = self.root / sprite
        if not full.is_file():
            self.report.add(1, path, f"文件不存在: {relative}")
            return
        try:
            width, height, rgba = decode_png(full)
        except Exception as error:  # noqa: BLE001 - 统一转成字段错误
            self.report.add(1, path, f"PNG 解码失败: {error}")
            return
        if width <= 0 or height <= 0 or len(rgba) != width * height * 4:
            self.report.add(1, path, "PNG 尺寸与像素数据不一致")
            return
        # 物品和弹幕可以合法地同名，所以产物路径必须带内容类别：
        # 只按 slug(owner) 命名会让后写入的贴图悄悄覆盖前一个。
        target = f"assets/generated/{kind}/{slug(owner)}.rgba"
        if target in self.assets:
            other = self.asset_labels.get(target, "?")
            self.report.add(
                1,
                path,
                f"生成路径冲突: {kind} {owner!r} 与 {other} 都落到 {target}；请改其中一个 ID",
            )
            return
        self.assets[target] = (sprite, rgba)
        self.asset_labels[target] = f"{kind} {owner!r}"
        record["_rgba"] = target
        record["_width"] = width
        record["_height"] = height

    # ---------- 生成 ----------

    def short(self, ident: str) -> str:
        """内核只接受不含 '/' 的裸名；mod.toml 里的完整 ID 在这里脱前缀。"""
        prefix = str(self.mod_id) + "/"
        return ident[len(prefix):] if ident.startswith(prefix) else ident

    def emit(self) -> str:
        lines: list[str] = []
        add = lines.append
        add("// @generated by tools/modc.py from mod.toml; do not edit.")
        add("// 修改 mod.toml 后重新运行: python tools/modc.py build .")
        add("")
        add("use rustloader_sdk::{Context, ModResult};")
        add("")
        add("pub fn register(ctx: &Context<'_>) -> ModResult<()> {")
        for item_id, item in self.items.items():
            weapon = item.get("_weapon")
            rgba = item.get("_rgba")
            if not rgba:
                continue
            add(f"    // item {item_id}")
            options = ["max_stack: " + str(int(item.get("stack", 1) or 1))]
            if int(item.get("value_copper", 0) or 0):
                options.append("value: " + str(int(item["value_copper"])))
            if weapon and int(weapon.get("use_ticks", 20) or 20) != 20:
                options.append("use_ticks: " + str(int(weapon["use_ticks"])))
            tooltip = item.get("description")
            add("    ctx.register_item(rustloader_sdk::ItemSpec {")
            add(f"        name: {c_literal(self.short(item_id))},")
            add(f"        display: {c_literal(item['name'])},")
            if isinstance(tooltip, str) and tooltip:
                add(f"        tooltip: Some({c_literal(tooltip)}),")
            else:
                add("        tooltip: None,")
            add(f"        width: {int(item['_width'])},")
            add(f"        height: {int(item['_height'])},")
            add(f'        rgba: include_bytes!("../{rgba}"),')
            add(f"        options: rustloader_sdk::ItemOptions {{ {', '.join(options)}, ..Default::default() }},")
            add("        on_use: None,")
            add("    })?;")
        for projectile_id, projectile in self.projectiles.items():
            rgba = projectile.get("_rgba")
            if not rgba:
                continue
            behavior = BEHAVIOR_NAMES.get(projectile.get("behavior", "straight"))
            lifetime = int(projectile.get("lifetime_ticks", 240) or 240)
            add(f"    // projectile {projectile_id}")
            add("    ctx.register_projectile(")
            add(f"        {c_literal(self.short(projectile_id))},")
            add(f"        {int(projectile['_width'])}, {int(projectile['_height'])},")
            add(f'        include_bytes!("../{rgba}"),')
            add("        rustloader_sdk::ProjectileOptions {")
            add(f"            behavior: rustloader_sdk::ProjectileBehavior::{behavior},")
            add(f"            lifetime: {lifetime},")
            add("            ..Default::default()")
            add("        },")
            add("    )?;")
        for item_id, item in self.items.items():
            weapon = item.get("_weapon")
            if not weapon or not item.get("_rgba"):
                continue
            class_name = CLASS_NAMES[weapon.get("class", "melee")]
            add(f"    // weapon {item_id}")
            add("    ctx.set_item_attack(")
            add(f"        {c_literal(self.short(item_id))},")
            add("        rustloader_sdk::ItemAttack {")
            add(f"            class: rustloader_sdk::AttackClass::{class_name},")
            add(f"            damage: {int(weapon.get('damage', 0) or 0)},")
            add(f"            knockback: {float(weapon.get('knockback', 0.0) or 0.0)},")
            projectile = weapon.get("projectile")
            if isinstance(projectile, str) and not projectile.startswith("terraria/"):
                add("            projectile: 0,")
                add(f"            shoot_speed: {float(weapon.get('speed', 0.0) or 0.0)},")
            add("            ..Default::default()")
            add("        },")
            add("    )?;")
            if isinstance(projectile, str) and not projectile.startswith("terraria/"):
                add("    ctx.bind_item_projectile(")
                add(f"        {c_literal(self.short(item_id))},")
                add(f"        {c_literal(self.short(projectile))},")
                add("        rustloader_sdk::ProjectileTrigger::NormalUse,")
                add("    )?;")
        for index, recipe in enumerate(self.recipes):
            result = recipe.get("result")
            if not isinstance(result, str) or result not in self.items:
                continue
            add(f"    // recipe[{index}] -> {result}")
            ingredients = ["["]
            for ingredient in recipe.get("ingredient", []) or []:
                name = ingredient.get("item")
                count = int(ingredient.get("count", 1) or 1)
                if name in self.items:
                    ingredients.append(
                        f"        rustloader_sdk::ItemIngredient::Custom {{ name: {c_literal(self.short(name))}, count: {count} }},"
                    )
                elif "_id" in ingredient:
                    ingredients.append(
                        f"        rustloader_sdk::ItemIngredient::Vanilla {{ item: {int(ingredient['_id'])}, count: {count} }},"
                    )
            ingredients.append("    ]")
            station = recipe.get("_station")
            station_rust = f"Some({int(station)})" if station is not None else "None"
            add("    ctx.add_item_recipe(")
            add(f"        {c_literal(self.short(result))},")
            add(f"        {int(recipe.get('count', 1) or 1)},")
            add("        &[")
            lines.extend(ingredients[1:-1])
            add("        ],")
            add(f"        {station_rust},")
            add("    )?;")
        add("    Ok(())")
        add("}")
        add("")
        return "\n".join(lines)

    def write(self) -> None:
        src = self.root / "src" / "generated.rs"
        src.parent.mkdir(parents=True, exist_ok=True)
        src.write_text(self.emit(), encoding="utf-8")
        for target, (_source, rgba) in self.assets.items():
            path = self.root / target
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(rgba)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="modc")
    parser.add_argument("command", choices=["build"])
    parser.add_argument("moddir", nargs="?", default=".")
    parser.add_argument("--check", action="store_true", help="只校验，不写文件")
    args = parser.parse_args(argv)

    root = Path(args.moddir).resolve()
    if not (root / "mod.toml").is_file():
        print(f"modc: 找不到 {root / 'mod.toml'}", file=sys.stderr)
        return 1
    try:
        builder = Builder(root, check_only=args.check)
    except tomllib.TOMLDecodeError as error:
        print(f"modc: mod.toml 解析失败: {error}", file=sys.stderr)
        return 1

    builder.run()
    if builder.report.errors:
        for code, path, message in sorted(builder.report.errors, key=lambda row: (row[1], row[2])):
            where = f"[{path}] " if path else ""
            print(f"modc: {where}{message}", file=sys.stderr)
        print(f"modc: 校验失败，共 {len(builder.report.errors)} 个问题", file=sys.stderr)
        return builder.report.exit_code()

    if not args.check:
        builder.write()
        print(
            f"modc: {len(builder.items)} 物品, {len(builder.projectiles)} 弹幕, "
            f"{len(builder.recipes)} 配方; 已生成 src/generated.rs 与 {len(builder.assets)} 个资源"
        )
    return 0


if __name__ == "__main__":
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8")
        except (AttributeError, ValueError):
            pass
    sys.exit(main(sys.argv[1:]))
