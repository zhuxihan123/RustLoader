# mod.toml 作者指南

把 `mod.toml` 放在模组根目录，贴图放在同目录的 `assets/` 下。下面每段 TOML 都是一份独立文件。
复制后准备好对应的 PNG，再从 RustLoader 仓库执行：

```powershell
python tools/modc.py build <模组目录> --check   # 只校验，CI 用
python tools/modc.py build <模组目录>           # 校验 + 生成 src/generated.rs 与贴图数据
```

自定义 ID 写成 `mod.id/内部名`。内部名用于引用，显示名称可以写中文。原版引用目前只收录
`terraria/wood`（木材）和 `terraria/work_bench`（工作台）；缺的原版 ID 补在 `tools/vanilla.json`。

内部名有硬限制：**只能是字母、数字、下划线，最长 64 个字符，不能带 `/`**。`modc` 生成代码时会
自动去掉 `mod.id/` 前缀，传给内核的是裸名；你只需要保证 TOML 里所有引用用的是同一个完整 ID。
写错的典型症状是运行时日志里出现 `invalid or duplicate item name`。

贴图路径以模组根目录为起点，写成 `assets/token.png` 这类相对路径。

## 三条硬限制

- `sprite` 必须是 **8 位、非隔行** 的 PNG（16 位或隔行会解码失败）。
- `mod.id` 只能用小写字母、数字和下划线；所有自定义 ID 必须用同一个前缀。
- `class = "melee"` 目前只验证了生成与编译，挥砍手感待真机确认；`magic` / `summon` 第二批才开放。

## 字段表

表中的「—」表示没有默认值。`[[item]]`、`[[projectile]]`、`[[recipe]]` 区块可以整体省略；
区块出现时，填该区块的必填字段。

| 字段 | 类型 | 必填情况 | 默认值 | 用途 | 最小例子 |
| --- | --- | --- | --- | --- | --- |
| mod.schema | 整数 | 必填 | — | 文档格式版本，目前填 1。 | `schema = 1` |
| mod.id | 字符串 | 必填 | — | 本包自定义 ID 的前缀。 | `id = "tide"` |
| mod.name | 字符串 | 必填 | — | 模组名称。 | `name = "潮纹器物"` |
| item[].id | 字符串 | 必填 | — | 配方等字段用它引用这件物品。 | `id = "tide/token"` |
| item[].name | 字符串 | 必填 | — | 游戏内物品名。 | `name = "潮纹徽记"` |
| item[].sprite | 字符串 | 必填 | — | 物品 PNG 的包内相对路径。 | `sprite = "assets/token.png"` |
| item[].description | 字符串 | 可选 | 无说明 | 物品悬停说明。 | `description = "刻着潮纹的徽记。"` |
| item[].stack | 整数 | 可选 | 1 | 单格可堆叠的件数，1..9999。 | `stack = 99` |
| item[].value_copper | 整数 | 可选 | 0 | 物品基础价值，以铜币计。 | `value_copper = 150` |
| item[].weapon.class | 字符串 | 武器表必填 | — | 伤害类别，当前接受 ranged 和 melee。 | `class = "ranged"` |
| item[].weapon.damage | 整数 | 武器表必填 | — | 基础伤害，不能为负。 | `damage = 12` |
| item[].weapon.use_ticks | 整数 | 可选 | 20 | 武器使用间隔，以游戏 tick 计。 | `use_ticks = 24` |
| item[].weapon.knockback | 数字 | 可选 | 0.0 | 武器的击退强度。 | `knockback = 1.5` |
| item[].weapon.projectile | 字符串 | 与 speed 同填 | 无弹幕 | 指向本包弹幕的 ID。 | `projectile = "tide/foam_shot"` |
| item[].weapon.speed | 数字 | 与 projectile 同填 | — | 弹幕初速，必须大于 0。 | `speed = 8.0` |
| projectile[].id | 字符串 | 必填 | — | 武器用于引用此弹幕的 ID。 | `id = "tide/foam_shot"` |
| projectile[].sprite | 字符串 | 必填 | — | 弹幕 PNG 的包内相对路径。 | `sprite = "assets/foam.png"` |
| projectile[].behavior | 字符串 | 可选 | straight | 弹幕行为，当前只接受 straight。 | `behavior = "straight"` |
| projectile[].lifetime_ticks | 整数 | 可选 | 240 | 弹幕最多存活多少 tick。 | `lifetime_ticks = 120` |
| recipe[].result | 字符串 | 必填 | — | 这条配方产出的本包物品。 | `result = "tide/token"` |
| recipe[].count | 整数 | 可选 | 1 | 单次制作的产量。 | `count = 2` |
| recipe[].station | 字符串 | 可选 | 无工作站 | 制作时需要靠近的工作站。 | `station = "terraria/work_bench"` |
| recipe[].ingredient | 表数组 | 必填 | — | 材料列表，至少一项。 | `ingredient = [{ item = "terraria/wood", count = 2 }]` |
| recipe[].ingredient[].item | 字符串 | 每项必填 | — | 原版或本包材料的 ID。 | `item = "terraria/wood"` |
| recipe[].ingredient[].count | 整数 | 每项必填 | — | 每次制作消耗的材料件数。 | `count = 2` |

## 示例 1｜只有一个物品

准备 `assets/token.png`。这份定义注册物品；需要配方时参照后两个示例。

```toml
[mod]
schema = 1
id = "tide"
name = "潮纹徽记"

[[item]]
id = "tide/token"
name = "潮纹徽记"
sprite = "assets/token.png"
description = "刻着一道潮痕的纪念品。"
stack = 99
```

## 示例 2｜泡沫发射器

准备 `assets/launcher.png` 和 `assets/foam.png`。在工作台消耗 5 个木材制作发射器。

```toml
[mod]
schema = 1
id = "tide"
name = "泡沫发射器"

[[item]]
id = "tide/foam_launcher"
name = "泡沫发射器"
sprite = "assets/launcher.png"

[item.weapon]
class = "ranged"
damage = 12
use_ticks = 24
knockback = 1.5
projectile = "tide/foam_shot"
speed = 8.0

[[projectile]]
id = "tide/foam_shot"
sprite = "assets/foam.png"
behavior = "straight"
lifetime_ticks = 120

[[recipe]]
result = "tide/foam_launcher"
station = "terraria/work_bench"
ingredient = [{ item = "terraria/wood", count = 5 }]
```

## 示例 3｜木屑和压制木片

准备 `assets/shavings.png` 和 `assets/pressed_chip.png`。先用木材做木屑，再把两份木屑压成一片；
压制木片可以拆回两份木屑。两件物品都能作为材料和产物，来回转换的数量守恒。

```toml
[mod]
schema = 1
id = "woodcraft"
name = "木作材料"

[[item]]
id = "woodcraft/shavings"
name = "木屑"
sprite = "assets/shavings.png"
stack = 99

[[item]]
id = "woodcraft/pressed_chip"
name = "压制木片"
sprite = "assets/pressed_chip.png"
stack = 99

[[recipe]]
result = "woodcraft/shavings"
count = 2
ingredient = [{ item = "terraria/wood", count = 1 }]

[[recipe]]
result = "woodcraft/pressed_chip"
ingredient = [{ item = "woodcraft/shavings", count = 2 }]

[[recipe]]
result = "woodcraft/shavings"
count = 2
ingredient = [{ item = "woodcraft/pressed_chip", count = 1 }]
```

同一个产物写多条配方（示例 3 的最后两条）目前只验证了生成与编译，游戏里是否都可用待真机确认。

## AI 最容易填错的 5 个地方

| 错的样子 | 对的样子 |
| --- | --- |
| 在材料处填数字 ID `{ item = 9, count = 1 }`。 | 写名称 `{ item = "terraria/wood", count = 1 }`。 |
| `mod.id` 为 `tide`，物品却写成 `id = "other/token"`。 | 用同一个前缀 `id = "tide/token"`，所有引用也同时更新。 |
| `sprite = "../shared/token.png"`。 | 把 PNG 放进模组目录，写 `sprite = "assets/token.png"`。 |
| 只填 `projectile = "tide/foam_shot"`。 | 同时填 `speed = 8.0`，并在 `[[projectile]]` 定义该 ID。 |
| 配方写成 `ingredients = ["terraria/wood"]`。 | 用 `ingredient = [{ item = "terraria/wood", count = 1 }]`，逐项写用量。 |

字段改名（`ingredient` → `ingredients`、`speed` → `projectile_speed`）留到 0.2 之后一起做，
避免文档、示例和已生成代码三方漂移。
