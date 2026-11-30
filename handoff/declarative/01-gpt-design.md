# 声明式模组设计与协作交接

状态：设计稿，待 DeepSeek 审阅。基线为 RustLoader 0.1.67、SDK ABI 24。当前游戏包仍以两份已推到手机的 0.1.67 和 api-combat 0.1.2 为准。

## 分工与本轮交付

| 负责方 | 本轮职责 | 交接 |
| --- | --- | --- |
| Codex | 设计 TOML、完整示例和校验规则。随后按定稿的文件、类型和签名实现独立解析与校验模块，并在共享工作区运行检查。 | 本文件是首份交付。收到模块契约后认领具体文件。 |
| DeepSeek V4.1 Flash | 审阅设计，明确原版渔夫商店、掉落、事件注册等运行时缺口，定下模块契约。接入 Loader 时负责 ABI、注册顺序和失败回滚。 | 在独立文档留下审阅结果、要改的文件和验收用例。 |
| 用户与两边 | 用户在手机验证真实行为。负责当轮改动的一方抓日志、修复、编译并交付下一包。 | 交接注明包名、复现步骤、日志时间和已验证结果。 |

两个模型以共享文件交接。接手时用 `git status --short` 确认正在修改的文件。一个文件由当轮认领的一方写，另一方在独立文档或明确的评审意见中提出修正。战斗真机复测可与声明式设计并行。GUI 和公开发布仍按用户先前确定的顺序处理。

## 文档结构与标识

一个 `mod.toml` 描述一个包。第一段是 `[mod]`，内容用 `[[item]]`、`[[npc]]` 等嵌套或数组表。数值用于伤害、时间或概率，涉及资源和游戏对象的 ID 一律用字符串 `命名空间/名称`。例如 `fisher/pearl_bait` 是自定义物品，`terraria/wood` 是原版物品。字段本身确定引用的种类，木材出现在材料字段，渔夫出现在 NPC 字段。每个包在同一内容类别内的 ID 唯一。名称只用小写字母、数字和下划线。原版名称由显式的 1.4.6 PE 映射表解析。

每个示例都是可解析的完整 TOML。PNG 与 WAV 路径是相对于该示例包根目录的资源合同。下表的「—」表示字段省略时无对应能力。时间字段明确用 `_ticks`，概率 `chance` 用 0 到 1 的闭区间。

| 字段路径 | 类型 | 必填 | 默认 | 含义 | 示例 |
| --- | --- | --- | --- | --- | --- |
| mod.schema | 整数 | 是 | — | 文档格式版本。 | `1` |
| mod.id | 字符串 | 是 | — | 此包自定义 ID 的命名空间。 | `"fisher"` |
| mod.name | 字符串 | 是 | — | 包的显示名称。 | `"珠光钓饵"` |
| item[].id | 字符串 | 是 | — | 自定义物品 ID。 | `"fisher/pearl_bait"` |
| item[].name | 字符串 | 是 | — | 背包和商店里显示的名称。 | `"珠光钓饵"` |
| item[].sprite | 字符串 | 是 | — | 物品贴图 PNG 的包内相对路径。 | `"assets/bait.png"` |
| item[].description | 字符串 | 否 | 空 | 物品说明。 | `"深水鱼喜欢它。"` |
| item[].stack | 整数 | 否 | 1 | 单格背包最多可放的数量。 | `999` |
| item[].value_copper | 整数 | 否 | 0 | 物品基础价值，以铜币计。 | `150` |
| item[].bait_power | 整数 | 否 | 0 | 作为渔饵时的诱饵力百分数。 | `25` |
| item[].weapon.class | 字符串 | 武器必填 | — | 伤害类别，允许 melee、ranged、magic、summon。 | `"ranged"` |
| item[].weapon.damage | 整数 | 武器必填 | — | 武器基础伤害。 | `14` |
| item[].weapon.use_ticks | 整数 | 否 | 20 | 两次基础使用之间的间隔。 | `16` |
| item[].weapon.knockback | 浮点 | 否 | 0 | 武器的击退强度。 | `2.0` |
| item[].weapon.projectile | 字符串 | 远程等需发射时必填 | — | 武器发射的原版或自定义弹幕。 | `"prism/shard_bolt"` |
| item[].weapon.speed | 浮点 | 使用弹幕时必填 | — | 发射速度，以每 tick 像素数计。 | `8.0` |
| item[].weapon.use_sound | 字符串 | 否 | — | 该武器在使用时播放的音效。 | `"prism/shot"` |
| projectile[].id | 字符串 | 是 | — | 自定义弹幕 ID。 | `"prism/shard_bolt"` |
| projectile[].sprite | 字符串 | 是 | — | 弹幕贴图 PNG 的包内相对路径。 | `"assets/bolt.png"` |
| projectile[].behavior | 字符串 | 否 | straight | 弹幕行为预设，允许 straight、flail、boomerang、minion、beam。 | `"straight"` |
| projectile[].lifetime_ticks | 整数 | 否 | 240 | 普通弹幕的存活上限。 | `120` |
| npc[].id | 字符串 | 是 | — | 自定义 NPC ID。 | `"dawn/moon_guard"` |
| npc[].name | 字符串 | 是 | — | NPC 的游戏内名称。 | `"月卫"` |
| npc[].sprite | 字符串 | 是 | — | NPC 贴图 PNG 的包内相对路径。 | `"assets/moon_guard.png"` |
| npc[].kind | 字符串 | 是 | — | NPC 类别，允许 enemy、town、boss。 | `"boss"` |
| npc[].health | 整数 | 是 | — | NPC 满血时的生命值。 | `500` |
| npc[].damage | 整数 | 否 | 0 | NPC 的基础接触伤害。 | `18` |
| npc[].defense | 整数 | 否 | 0 | NPC 的基础防御。 | `4` |
| npc[].sprite_frames | 整数 | 否 | 1 | NPC 贴图上竖向排列的帧数。 | `3` |
| npc[].hurt_sound | 字符串 | 否 | — | NPC 受击声音。 | `"dawn/guard_hurt"` |
| npc[].phase[].at_or_below_health | 浮点 | 每个阶段必填 | — | 生命比例首次降到这个值时进入该阶段。 | `0.5` |
| npc[].phase[].attack | 字符串 | 每个阶段必填 | — | 阶段攻击预设，首轮候选为 dash 或 sweep_beam。 | `"dash"` |
| npc[].phase[].cooldown_ticks | 整数 | 否 | 120 | 此阶段攻击之间的最短间隔。 | `90` |
| npc[].phase[].damage | 整数 | 否 | NPC 基础伤害 | 该阶段攻击的伤害。 | `22` |
| recipe[].result | 字符串 | 是 | — | 制作成功时生成的物品。 | `"prism/shard_bow"` |
| recipe[].count | 整数 | 否 | 1 | 单次制作生成的数量。 | `1` |
| recipe[].station | 字符串 | 否 | — | 制作要求的原版工作站。省略时在背包中制作。 | `"terraria/work_bench"` |
| recipe[].ingredient[].item | 字符串 | 是 | — | 配方要求的材料。 | `"terraria/wood"` |
| recipe[].ingredient[].count | 整数 | 是 | — | 该材料单次需要的数量。 | `5` |
| shop[].npc | 字符串 | 是 | — | 出售道具的城镇 NPC。 | `"terraria/angler"` |
| shop[].offer[].item | 字符串 | 是 | — | 商店出售的物品。 | `"fisher/pearl_bait"` |
| shop[].offer[].price_copper | 整数 | 是 | — | 商店的单件购买价格，以铜币计。 | `150` |
| sound[].id | 字符串 | 是 | — | 自定义音频 ID。 | `"prism/shot"` |
| sound[].file | 字符串 | 是 | — | 包内 WAV 路径，使用 48 kHz、16 位 PCM、单或双声道。 | `"assets/shot.wav"` |
| drop[].npc | 字符串 | 是 | — | 必须由实际击杀触发掉落的 NPC。 | `"terraria/blue_slime"` |
| drop[].item | 字符串 | 是 | — | 命中掉落概率时生成的物品。 | `"prism/shard_bow"` |
| drop[].chance | 浮点 | 是 | — | 该掉落条目的单次触发概率。 | `0.05` |
| drop[].min_count | 整数 | 否 | 1 | 触发时至少掉落的数量。 | `1` |
| drop[].max_count | 整数 | 否 | 同 min_count | 触发时最多掉落的数量。 | `2` |
| event[].id | 字符串 | 是 | — | 自定义事件 ID。 | `"dawn/moon_watch"` |
| event[].name | 字符串 | 是 | — | 聊天或事件面板显示的名称。 | `"月夜警戒"` |
| event[].start.kind | 字符串 | 是 | — | 触发方式，允许 manual、random、npc_defeated。 | `"npc_defeated"` |
| event[].start.npc | 字符串 | npc_defeated 必填 | — | 被击败后尝试开启事件的 NPC。 | `"dawn/moon_guard"` |
| event[].start.chance | 浮点 | random 必填 | — | 每次满足条件时的自然触发概率。 | `0.25` |
| event[].start.interval_ticks | 整数 | random 必填 | — | 两次自然触发检查之间的间隔。 | `1800` |
| event[].start.time | 字符串 | 否 | any | 允许触发的时段，允许 any、day、night。 | `"night"` |
| event[].end | 字符串 | 是 | — | 结束方式，允许 clear_waves、dawn、dusk。 | `"dawn"` |
| event[].hud | 字符串 | 否 | waves | 事件界面，允许 waves、hidden、final_score。 | `"hidden"` |
| event[].message | 字符串 | 否 | — | 开始时向玩家显示的中文提示。 | `"月卫倒下了，夜色开始异动。"` |
| event[].enemy | 字符串 | 是 | — | 此事件补刷的敌对普通 NPC。 | `"dawn/moon_wisp"` |
| event[].enemies_per_batch | 整数 | 否 | 2 | 每次生成的敌人数量。 | `2` |
| event[].waves | 整数 | 使用波次或计分时必填 | — | 普通波总数或最终计分波编号。 | `3` |
| event[].music | 字符串 | 否 | — | 事件专用循环音效资源 ID。 | `"dawn/moon_theme"` |

### 联合校验

- 解析阶段拒绝未知字段、重复键、未加命名空间和无效枚举。加载前解析贴图和音频路径，拒绝绝对路径、越过包根的路径和尺寸超限的资源。
- 注册前一次解析完引用，允许同一文件内向前引用。区分「名称不存在」「存在但类型错」「PE 1.4.6 没有映射」和「缺少运行时能力」。便于定位的示例错误为 `recipe[0].ingredient[0].item: terraria/wod 未找到，是否为 terraria/wood`。
- 武器的 projectile 和 speed 成对，speed 必须大于 0。每条配方至少一条材料。掉落的 max_count 不能低于 min_count。Boss 阶段从高到低严格排序，阈值在 0 到 1 之间，进入阶段只执行一次。
- random 只能配 chance 和 interval_ticks，npc_defeated 只能配 npc，manual 不接受这些字段。hud 为 waves 或 final_score 时必须给 waves。final_score 要有独立结束条件，不能配 clear_waves。hud 为 hidden 可配 dawn 或 dusk，并持续补刷批次。
- 游戏注册阶段按依赖排序。先准备素材和所有定义，再注册物品、弹幕和 NPC，最后绑定配方、商店和事件。任一必需步骤失败时回滚本包；已实现能力不能清理的路径标明具体生命周期限制。

## 三个可解析示例

### 1. 渔夫出售新鱼饵

需确认 PE 中原版渔夫没有常规商店时，怎样接入原版商店 UI 和入口。该能力目前不在已核实的 SDK 覆盖范围内。

```toml
[mod]
schema = 1
id = "fisher"
name = "珠光钓饵"

[[item]]
id = "fisher/pearl_bait"
name = "珠光钓饵"
sprite = "assets/pearl_bait.png"
description = "用珍珠制成的鱼饵。"
stack = 999
value_copper = 100
bait_power = 25

[[shop]]
npc = "terraria/angler"

[[shop.offer]]
item = "fisher/pearl_bait"
price_copper = 150
```

### 2. 发射自定义弹幕的新武器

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
value_copper = 350

[item.weapon]
class = "ranged"
damage = 14
use_ticks = 16
knockback = 2.0
projectile = "prism/shard_bolt"
speed = 8.0
use_sound = "prism/shot"

[[projectile]]
id = "prism/shard_bolt"
sprite = "assets/shard_bolt.png"
behavior = "straight"
lifetime_ticks = 120

[[sound]]
id = "prism/shot"
file = "assets/shot.wav"

[[recipe]]
result = "prism/shard_bow"
station = "terraria/work_bench"

[[recipe.ingredient]]
item = "terraria/wood"
count = 5

[[drop]]
npc = "terraria/blue_slime"
item = "prism/shard_bow"
chance = 0.05
```

### 3. 带血量阶段的小 Boss，击败后触发事件

```toml
[mod]
schema = 1
id = "dawn"
name = "月卫与月夜"

[[item]]
id = "dawn/moon_token"
name = "月卫徽记"
sprite = "assets/moon_token.png"
stack = 99

[[npc]]
id = "dawn/moon_guard"
name = "月卫"
sprite = "assets/moon_guard.png"
kind = "boss"
health = 500
damage = 18
defense = 4
sprite_frames = 3

[[npc.phase]]
at_or_below_health = 1.0
attack = "dash"
cooldown_ticks = 100

[[npc.phase]]
at_or_below_health = 0.5
attack = "sweep_beam"
cooldown_ticks = 90
damage = 22

[[npc]]
id = "dawn/moon_wisp"
name = "夜色微光"
sprite = "assets/moon_wisp.png"
kind = "enemy"
health = 35
damage = 7

[[drop]]
npc = "dawn/moon_guard"
item = "dawn/moon_token"
chance = 1.0
min_count = 1
max_count = 2

[[event]]
id = "dawn/moon_watch"
name = "月夜警戒"
end = "dawn"
hud = "hidden"
enemy = "dawn/moon_wisp"
enemies_per_batch = 2
message = "月卫倒下了，夜色开始异动。"

[event.start]
kind = "npc_defeated"
npc = "dawn/moon_guard"
time = "night"
```

## 实现评审与验收顺序

AI 最容易把原版数值 ID 填进字符串字段，把 `25` 当成 `25%` 填进概率，以及把不同触发类型的参数混在一起。分别用类型和命名空间校验、概率区间和修正建议、按触发类型的互斥校验挡住。默认值只用于行为明确的字段，未知字段始终报错。

| 能力 | 当前依据和待确认事项 |
| --- | --- |
| 物品、配方、武器、弹幕 | 已有类型化能力。需要补 TOML 解析、原版名称映射、资源解码与依赖排序。现有命名配方只支持本模组自定义材料及已有原版数值 ID，跨包引用后置。 |
| 通用渔饵和原版商店扩展 | 需确认通用物品是否公开诱饵力和渔饵消耗规则。当期城镇商店接口面向本模组自定义城镇 NPC；原版渔夫开店是新增能力。 |
| 音效资源 | 现有 SDK 接收 PCM，需要资源目录解析和 WAV 解码。需确认同一模组多个物品设不同使用音效的能力；当前战斗音效按拥有者和声音用途寻址。 |
| NPC/Boss 阶段 | 已有动作、冲刺和激光能力。需把预设阶段编译成运行时数据，支持不同 Boss 各自独立的状态。 |
| 自定义及原版 NPC 掉落表 | 现有简单战利品是配置单个物品和数量。需实现原版目标匹配、随机数量、稳定的自定义物品引用，并区分击杀和离场。 |
| 条件事件与触发链 | 现有自然触发、结束条件和 HUD 已有 SDK 支持。需确认当前同一包注册多个 NPC 或事件的能力；Boss 与事件敌人同包，以及由击杀开启事件，需要新的注册模型或运行时入口。 |
| 安装与回滚 | 解析通过才能开始注册。部署到游戏后的失败需要按资源归属回滚和诊断。需核实 TEFKernel 当前可注销的对象和配方能力。 |

建议先拿示例 2 的物品、配方、弹幕核心做第一条完整链路，音效和额外掉落按能力落地顺序独立验收。示例 1 与 3 保留为明确的需求测试，缺能力时给出字段和原因。电脑端应先验证三个文件都能解析，以及错误输入被正确拒绝。设备端随后验证包可安装、物品可制作、停用后配方和内容正确清理。具体解析器文件路径、公开类型、函数签名和最小验收集由 DeepSeek 审阅后另行定稿。

