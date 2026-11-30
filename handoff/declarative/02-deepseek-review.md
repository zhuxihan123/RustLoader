# 声明式 mod 设计评审与实现契约

日期 2026-11-30。评审对象：[01-gpt-design.md](01-gpt-design.md)（GPT 首份交付）。
基线 RustLoader 0.1.67、SDK ABI 24、提交 `49217e6`。

## 结论

方向可用，字段设计和命名空间规则保留。但文档里有 **9 处字段在 0.1.67 上没有对应能力**，
按"先做通一条最小链路、缺能力的字段明确报错"推进：

1. 第一批只做**物品 + 武器 + 自定义弹幕 + 配方**（对应 GPT 示例 2 的核心）。
2. 示例 1（原版渔夫商店、诱饵力）和示例 3（血量阶段、击杀触发事件、随机掉落）
   降级为**需求单**：工具遇到这些字段直接报"缺内核能力"，不假装支持。
3. 实现方式改为**构建期代码生成**，不做运行时 TOML 解析。理由：
   - 不改 `RawContextV*`、不加 ABI、不碰加载时序，0.1.67 原样能用；
   - 不在 SDK 里加 `toml`/`serde` 依赖，减小体积和工具链负担；
   - 错误发生在 `modc build` 和 `cargo check`，比"装到手机上 init 失败"早两跳；
   - 生成的 Rust 可直接被编译器检查，缺参数/类型错是编译错误，不是运行期日志。

## 能力核对（以代码为准）

| TOML 字段 | 0.1.67 实际 | 判定 |
| --- | --- | --- |
| `item[].id/name/description/stack/value_copper` | `ItemSpec`（`sdk/src/lib.rs:577`）+ `ItemOptions.max_stack/value`（`sdk/src/lib.rs:535`） | 可做 |
| `item[].sprite` | `ItemSpec.rgba: &[u8]`，**不接文件路径** | 可做，工具需把 PNG 解码成 RGBA |
| `item[].bait_power` | `ItemOptions` 无诱饵字段，内核未导出 | **缺能力** |
| `item[].weapon.class/damage/knockback` | `ItemAttack`（`sdk/src/lib.rs:434`）、`AttackClass::{Melee,Ranged,Magic,Summon}` | 可做 |
| `item[].weapon.use_ticks` | 不在 `ItemAttack`，在 `ItemOptions.use_ticks`（`sdk/src/lib.rs:545`） | 可做，映射到物品层 |
| `item[].weapon.projectile/speed`（自定义弹幕） | 自定义弹幕要 `register_projectile`（`:1582`）+ `bind_item_projectile`（`:1607`）；`ItemAttack.projectile` 只收原版 ID | 可做，生成两段代码 |
| `item[].weapon.use_sound` | 0.1.67 没有"按物品绑定使用音效"的入口 | **缺能力** |
| `projectile[].sprite/behavior/lifetime_ticks` | `ProjectileBehavior::{Custom,Flail,Minion,Beam,Boomerang}`（`:320`）、`ProjectileOptions.lifetime`（`:365`） | 可做；`straight` = `Custom` |
| `projectile[].frames`（隐含多帧） | `register_projectile` 只收单张 RGBA | 首版限单帧 |
| `npc[].kind/health/damage/defense/sprite_frames` | `register_npc` + `NpcOptions`（`:956`）、`NpcAnimation` 垂直帧（`:832`） | 部分可做；首版不做 |
| `npc[].phase[]` | 只有 `set_boss_dash`/`set_boss_laser`/`set_npc_action` 等动作，没有"按血量切阶段"的数据驱动 | **缺能力** |
| `drop[]`（含原版 NPC） | `NpcOptions.loot_item/loot_count`：仅本包 NPC、单物品、固定数量 | **缺能力**（原版目标、随机数量、多条目都不行） |
| `shop[]`（`npc = "terraria/angler"`） | `set_town_shop`（`:1144`）只作用于本包注册的城镇 NPC | **缺能力**（原版商店扩展） |
| `recipe[].result/count/ingredient/station` | `add_item_recipe`（`:1446`）支持自定义结果 + 自定义/原版材料；`station` 是**原版 tile ID** | 可做，需原版名字→ID 映射 |
| `event[].start.kind = npc_defeated` | `EventOptions`（`:653`）只有 manual/random + `can_start` 回调 | **缺能力** |
| `event[].start.kind = random` | `random_chance_per_10k`、`random_interval_ticks`、`random_night_only` | 可做（不在第一批） |
| `sound[].file` | `set_sound(cue, pcm, channels)` 收 PCM，不收 WAV | 可做，需 WAV 解码；`use_sound` 绑定仍缺 |
| `hud/music/ends` | `set_event_end`/`set_event_visuals` 等已有 | 不在第一批 |

## 对 schema 的修正

1. `use_ticks` 从 `item[].weapon.use_ticks` 移到物品语义（映射 `ItemOptions.use_ticks`），
   文档写明"物品使用间隔"。
2. `sprite` / `file` 一律是**相对包根的路径**，工具负责解码成 RGBA/PCM；不允许绝对路径和 `..`。
3. 自定义 ID 必须等于 `mod.id + "/" + name`；工具强校验前缀，防止跨包撞名。
4. 原版引用写 `terraria/<名字>`，按字段定种类：`recipe.station` 查 tile，`ingredient.item`/`result` 查 item，
   `npc` 查 NPC。映射表 `tools/vanilla.json` 从 `_extract/1.4.6源码/PE/dump.cs` 提取
   （已确认：`ItemID.Wood = 9`、`TileID.WorkBenches = 18`、`NPCID.BlueSlime = 1`、`NPCID.Angler = 369`）。
5. `[[shop]]` 只允许一条（SDK 是整表替换），且 `npc` 必须是本包 `[[npc]]`；卖多件用 `offer` 数组。
6. `drop[].chance` 保留 0..1；`min/max` 首版不做，等内核掉落能力。
7. `event[].end = "dawn"` 等值目前只有 `EventEndMode` 已封装，字段先保留、第一批不实现。
8. 未知字段、未知枚举、重复键、缺必填 → 一律报错，不静默忽略。
9. 每个条目允许 `name` 与 `id` 不同（显示名 vs 标识），但 `id` 必填。
10. 数值字段带单位后缀（`_ticks`、`_copper`），概率 0..1，`0.05` 不要写 `5`。

## 第一批实现契约（`tools/modc.py`）

CLI：

```
python tools/modc.py build <moddir>          # 校验 + 解码资源 + 生成 src/generated.rs
python tools/modc.py build <moddir> --check  # 只校验，不写文件；CI 用
```

输入：`<moddir>/mod.toml`、`assets/`。
输出：

- `<moddir>/src/generated.rs`：`pub fn register(ctx: &Context<'_>) -> ModResult<()>`，
  按 物品 → 弹幕 → 武器绑定 → 配方 的顺序生成（依赖顺序固定）。
- `<moddir>/assets/generated/<id>.rgba`：PNG 解码后的 RGBA8，生成代码用 `include_bytes!` 引入。
- 退出码：0 成功；1 校验失败；2 缺能力/资源错误。错误格式
  `mod.toml:<行>: [<路径>] <消息>`，路径如 `item[0].weapon.projectile`。

生成器支持的最小 schema（其余字段报"缺能力"）：

```toml
[mod]
schema = 1
id = "prism"
name = "碎晶弓"

[[item]]
id = "prism/shard_bow"
name = "碎晶弓"
sprite = "assets/shard_bow.png"
description = "射出细小的棱晶。"
stack = 1
value_copper = 350

[item.weapon]
class = "ranged"          # melee|ranged|magic|summon
damage = 14
knockback = 2.0
use_ticks = 16
projectile = "prism/shard_bolt"
speed = 8.0

[[projectile]]
id = "prism/shard_bolt"
sprite = "assets/shard_bolt.png"
behavior = "straight"     # straight|flail|boomerang|minion|beam
lifetime_ticks = 120

[[recipe]]
result = "prism/shard_bow"
count = 1
station = "terraria/work_bench"

[[recipe.ingredient]]
item = "terraria/wood"
count = 5
```

生成规则（与 SDK 对齐）：

1. `register_item(ItemSpec{...})`，`Tooltip` 用 `Option<&CStr>`。
2. `register_projectile(name, w, h, rgba, ProjectileOptions{behavior, lifetime, ..})`。
3. `set_item_attack(item, ItemAttack{class, damage, knockback, projectile: 0, shoot_speed, ..})`。
4. `bind_item_projectile(item, projectile, ProjectileTrigger::NormalUse)`。
5. `add_item_recipe(result_name, count, &[ItemIngredient::Custom{..}/Vanilla{..}], Some(station_tile))`。
6. 失败直接 `?` 返回，内核按 `mod_id` 回滚。

## 验收

- `python tools/modc.py build examples/declarative-weapon` 成功，`cargo check -p declarative-weapon` 通过。
- 错误用例（放在 `tools/modc_test.py`，用临时目录构造）：
  - 未知字段 → 退出 1，报行号与路径；
  - 未知 `terraria/` 名字 → 退出 1，提示"未收录，可在 tools/vanilla.json 补充"；
  - `bait_power` / `shop` / `drop` / `event.start.kind="npc_defeated"` → 退出 2，报"缺内核能力"；
  - 绝对路径 / `..` 越界 → 退出 1。
- 真机验收放最后：装包 → 物品能出现 → 能制作 → 弹幕能发射 → 卸载后无残留。

## 下一步（给 GPT）

按本契约实现 `tools/modc_assets.py`（PNG/WAV 解码，纯函数 + 单测）和
`tools/modc_emit.py`（输入已校验的结构，输出 Rust 字符串，纯函数 + 单测）。
签名与示例由本文件定；我负责 schema 校验、引用解析、CLI 和端到端。
