# 物品使用姿态（useStyle）与投掷物 / 短剑

这份文档回答一个问题：**RustLoader 现在能不能做"投掷物"和"短剑"这类物品？**
结论：**能，而且不需要改 loader，接口已经透传。**

## 结论一句话

`register_item` 的 `ItemOptions.use_style` 会被 loader 原样写到原版 `Item.useStyle`
字段（`src/items.rs:288` 的 `set(fields.use_style, object, o.use_style)`）。所以只要在
mod 里填对 `use_style` 编号，再配 `set_item_attack` 指定弹幕，短剑、投掷物、弓、
药水、魔法杖等都能做。

> 只有"工具类"物品（pick / axe / hammer，走 `weapon.rs::item_defaults`）会把
> `useStyle` 写死成 1（挥砍）或 5（射击）。普通物品和武器都走 `register_item`，
> `use_style` 是透传的。

## 原版 useStyle 编号

编号是 Terraria 原版 `Item.useStyle` 字段的值，loader 只是透传，语义由引擎决定。
下表列的是 1.4.5.8 里实际出现的值及其代表物品（`Source-1.4.5.8/PC/Terraria/Item.cs`）：

| useStyle | 含义 | 代表物品 |
| --- | --- | --- |
| 0 | 无直接使用动作 | 材料、不可用物品 |
| 1 | 挥砍（sword / swing） | 剑、锤、手里剑（投掷物的"甩出"动画也用它） |
| 2 | 饮用 / 食用 | 药水、食物 |
| 3 | 短剑刺击（shortsword / stab） | 短剑（Item 946 / 4707） |
| 4 | 举起（hold up） | 魔法球、炸弹、信号弹 |
| 5 | 挥砍 / 射击（shoot） | 枪、弓、法杖、回旋镖 |
| 6 | 发射钩爪类 | 钩爪 |
| 8 | 放置 / 使用工具类 | 工具、召唤法杖 |
| 9 | 投掷 / 召唤类 | 投掷药水、召唤法杖 |
| 10 | 特殊（魔镜回城） | 魔镜 |
| 11 | 特殊（提灯举持） | 提灯 |
| 12 | 特殊（吉他演奏） | 吉他类 |
| 13 | 特殊（豎琴演奏） | 豎琴 |
| 14 | 特殊（口琴类） | 口琴 |
| 15 | 特殊（投掷绳 / 挥击） | 部分新武器 |
| 16 | 特殊 | 少数新物品 |

> 上面的"含义"是**从原版物品反推的概括**，供 AI 写 mod 时参考，不是引擎文档的
> 权威定义。要精确对齐某个物品的动画/判定，最稳妥的做法是照抄一个同类型原版
> 物品的整套字段。

## 关键字段怎么配

`ItemOptions`（sdk/src/lib.rs:545）里与"使用姿态"直接相关的：

- `use_style: u8` —— 上面的编号，**决定举刀/刺击/射击动画与基础判定**。
- `use_ticks: c_int` —— 使用时长（同时写 `useTime` 和 `useAnimation`，见
  `src/items.rs:264-269`）。
- `melee_damage: c_int` —— 近战接触伤害（>0 会同时置 `melee` 标志，见
  `src/items.rs:284`）。
- `knockback: f32`、`auto_reuse: bool`、`max_stack: c_int`、`consumable: bool`。

`ItemAttack`（sdk/src/lib.rs:443）里与"射出什么"相关的：

- `projectile: c_int` —— 原生弹幕 ID（填 0 表示纯接触武器）。
- `shoot_speed: f32`、`damage: c_int`、`knockback: f32`。
- `hide_item: bool` —— 使用时隐藏物品贴图（投掷物/长矛常要）。
- `no_contact_damage: bool` —— 关闭近战接触伤害（纯投掷/纯射击常要）。
- `use_ammo: c_int`、`ammo: c_int`、`channel: bool`。

## 两个例子

### 1. 短剑（useStyle = 3）

短剑的核心是 `useStyle = 3`（刺击动画）+ 近距离接触伤害，通常不射弹幕。
照抄原版短剑 Item 946 的配置（`useAnimation=22, useTime=22, damage=10, knockBack=5`）。
原版短剑还带 **`holdStyle = 2`**（持握姿势），缺了它手臂会按普通挥砍播，看起来
"动作不对"——加载器从 0.1.83 起在 `use_style == 3` 时自动补 `holdStyle = 2`，
mod 侧不用填。

另一个容易踩的坑是**贴图尺寸**：`Player.ItemCheck_GetMeleeHitbox`
（`Source-1.4.5.8/PC/Terraria/Player.cs:45489`）用 `heldItemFrame.Width` 起算判定框，
`useStyle == 3` 再乘 1.4。原版短剑贴图是 32×32，所以 16×16 的自制短剑判定长度只有
原版一半，扎起来"特别短"。做短剑请用 32×32（或更大）的贴图。

```rust
context.register_item(ItemSpec {
    name: c"PrismShiv",
    display: c"棱光短剑",
    tooltip: Some(c"快速刺击的近战短剑"),
    width: 32,
    height: 32,
    rgba: &rgba,
    options: ItemOptions {
        use_style: 3,          // 短剑刺击
        use_ticks: 22,         // 对应 useAnimation/useTime = 22
        melee_damage: 10,      // 接触伤害，且自动置 melee 标志
        knockback: 5.0,
        auto_reuse: true,
        ..Default::default()
    },
    on_use: None,
})?;
// 纯接触武器：不调 set_item_attack，或 projectile 填 0
```

### 2. 投掷物（手里剑式，useStyle = 1 + shoot）

原版手里剑（Item 42）的配法是 `useStyle = 1`（甩出动画）+ `shoot = 3`（手里剑弹幕）
+ `noUseGraphic = true` + `noMelee = true` + `consumable = true`。在 RustLoader 里对应：

```rust
context.register_item(ItemSpec {
    name: c"PrismKnife",
    display: c"棱光飞刀",
    tooltip: Some(c"可堆叠的投掷武器"),
    width: 16,
    height: 16,
    rgba: &rgba,
    options: ItemOptions {
        use_style: 1,          // 甩出动画
        use_ticks: 15,
        max_stack: 999,
        consumable: true,      // 投掷物可堆叠、用一次少一个
        ..Default::default()
    },
    on_use: None,
})?;
context.set_item_attack(
    c"PrismKnife",
    ItemAttack {
        class: AttackClass::Ranged,
        damage: 10,
        knockback: 2.0,
        projectile: 3,         // 原版手里剑弹幕 ID
        shoot_speed: 9.0,
        hide_item: true,       // 对应 noUseGraphic，甩出后隐藏物品贴图
        no_contact_damage: true, // 对应 noMelee，纯投掷无近战接触
        ..Default::default()
    },
)?;
```

`projectile: 3` 换成 `register_projectile` 注册的自定义弹幕 + `bind_item_projectile`
绑定，就能做"有自己贴图/自己 AI 的飞刀"，其余字段不变。

## 已知边界

- **`consumable` 由加载器自己扣**：原版只在 `Player.ItemCheck` 里
  `itemTime == itemTimeMax` 时才扣 stack，自定义物品的使用走内核回调、永远到不了
  那段分支，所以 0.1.83 起改由加载器在 `used()` 里扣，并把 `Item.consumable` 置
  false 防止双扣。看日志 `Item <名字>: consumed, stack <前> -> <后>` 确认。
- **工具类**（pick / axe / hammer）的 `useStyle` 会被 loader 写死成 1，`use_style`
  对它无效；这是有意设计（工具必须用挥砍动作），不是 bug。
- **`useStyle = 0` 的物品**只有在有 `heal_life` / `heal_mana` / `buff_id` /
  `melee_damage` 或 `on_use` 回调时才被视为可用（`src/items.rs:119-127` 的
  `valid_use`），否则注册会被拒。
- **编号 6~16 是"特殊姿态"**，动画/判定依赖引擎对每种 style 的专门处理，本表
  只是从原版物品反推，未在 RustLoader 里逐一定义语义。做这类物品时，先照抄一个
  同类型原版物品的整套字段真机验证，再谈自定义。
