# 手写 mod 指南（不依赖 AI，也不依赖数据模板）

声明式 `mod.toml` 只覆盖"数据能描述"的部分；只要需要状态、计时、命中效果、AI 回调，
就得手写 Rust。这份指南给手写的人，路线和 AI 用的是同一套（见 [AGENTS.md](../AGENTS.md)），
区别只是节奏由你自己掌握。

## 1. 什么时候手写

| 需求 | 走哪条路 |
| --- | --- |
| 物品、武器、弹幕、配方的数值/贴图 | `mod.toml` + `tools/modc.py`（见 [declarative-toml.md](declarative-toml.md)） |
| 弹幕每帧改速度、命中上 buff、追踪 | 手写：`register_projectile` + `on_tick` / `on_hit` |
| 物品使用时的分支逻辑 | 手写：`ItemSpec.on_use` 或 `ItemAttack.on_input` |
| NPC/事件/商店 | 先查 [capabilities.md](capabilities.md)；没开放的能力看 [errors.md](errors.md) |

## 2. 骨架

```powershell
python tools/newmod.py examples/my-mod --id example.my_mod
cd examples/my-mod
cargo check
```

生成的文件：

| 文件 | 作用 |
| --- | --- |
| `Cargo.toml` | `crate-type = ["cdylib"]`，依赖 `rustloader-sdk` |
| `src/lib.rs` | `fn init(&Context) -> InitResult`、`fn cleanup(&Context)`，末尾 `export_mod!` |
| `Info.json` | 包 ID、显示名、版本（TEF 管理器读它） |
| `rustmod.json` | `lib_name`、`api_version`（声明你能接受的 ABI 下限/上限） |
| `Manifest.json` | 告诉 TEF 这是 Mod、入口是 `rustmod.json` |

`init` 只做注册；行为放在回调里。`init` 返回 `Err` 时加载器会回滚，不会留下半个 mod。

## 3. 物品 + 配方（最小可运行）

```rust
use rustloader_sdk::{export_mod, Context, InitResult, ItemIngredient, ItemOptions, ItemSpec};

fn init(context: &Context<'_>) -> InitResult {
    context.require(rustloader_sdk::Feature::Item)?;
    context.require(rustloader_sdk::Feature::ItemRecipe)?;

    context.register_item(ItemSpec {
        name: c"PrismShard",
        display: c"棱光碎片",
        tooltip: Some(c"合成材料"),
        width: 16,
        height: 16,
        rgba: &sprite(c"shard"),          // 见 examples/api-item 的 sprite()
        options: ItemOptions {
            max_stack: 99,
            material: true,
            value: 100,
            research_count: 10,
            ..Default::default()
        },
        on_use: None,
    })?;

    context.add_item_recipe(
        c"PrismShard",
        5,
        &[ItemIngredient::Vanilla { item: 9, count: 1 }],   // 9 = 木头
        None,                                               // None = 徒手
    )?;
    Ok(())
}

fn cleanup(_context: &Context<'_>) {}
export_mod!(init, cleanup);
```

完整版本见 `examples/api-item/src/lib.rs`。`None` 的 station 表示徒手；
工作台是 `Some(18)`（图格 ID，不是物品 ID）。

## 4. 武器 + 自定义弹幕

```rust
extern "C" fn bolt_motion(frame: &mut ProjectileFrame) {
    frame.velocity_y = (frame.velocity_y + 0.055).min(12.0);
}

extern "C" fn bolt_hit(hit: &mut ProjectileHit) {
    hit.buff_id = 24;
    hit.buff_ticks = 180;
}

fn init(context: &Context<'_>) -> InitResult {
    let bolt = c"IndigoPlasmaBolt";
    context.register_projectile(
        bolt,
        12, 12,
        &projectile_pixels([120, 161, 255]),
        ProjectileOptions {
            penetrate: 2,
            on_tick: Some(bolt_motion),
            on_hit: Some(bolt_hit),
            ..Default::default()
        },
    )?;

    // 物品本体：见第 3 节，然后：
    context.set_item_attack(c"IndigoRepeater", ItemAttack {
        class: AttackClass::Ranged,
        damage: 12,
        shoot_speed: 10.0,
        ..Default::default()
    })?;
    context.bind_item_projectile(c"IndigoRepeater", bolt, ProjectileTrigger::NormalUse)?;
    Ok(())
}
```

顺序有讲究：先 `register_projectile`，再 `set_item_attack`，最后 `bind_item_projectile`。
回调函数必须是 `extern "C"`，不能捕获环境（没有闭包）。

## 5. 错误处理

- 所有注册方法返回 `ModResult<()>`，直接 `?`；`init` 会把它变成 `InitResult`。
- 需要判断"是不是老内核"时用 `supports`/`require`，不要比 ABI 数字：

```rust
use rustloader_sdk::{Level, ModResult};

fn add_shop(context: &Context<'_>, offers: &[ShopOffer]) -> ModResult<()> {
    match context.set_town_shop(offers) {
        Ok(()) => Ok(()),
        Err(err) if err.is_unsupported() => {
            context.log(Level::Warn, "shop skipped: kernel too old");
            Ok(())
        }
        Err(err) => Err(err),
    }
}
```

`set_town_shop` 作用于本包注册的城镇 NPC（不是原版 NPC），只传 `offers`。

完整对照见 [errors.md](errors.md)。

## 6. 日志与自测

```rust
context.log(Level::Info, "my mod: registering 3 items");
let ok = log_check!(context, "register_item", context.supports(Feature::Item));
if !ok { return Err("item API missing".into()); }
```

一条事实一行；失败用 `Level::Error`。`log_check!` 会打 `SELFTEST case=... status=...`，
真机跑一次就能看到哪些断言挂了（见 [device-testing.md](device-testing.md)）。

## 7. 调试闭环（手写时最常用）

```powershell
cargo check -p my-mod                    # 秒级，先过类型
python tools/build-android.ps1           # 自动找 NDK
# TEF 管理器导入 dist/RustLoader-my-mod-android-arm64.zip
python tools/device-test.ps1 -ModId example.my_mod
```

红了先看 `artifacts/device-test/<时间>/` 里的分诊结论，不要一上来读全量 logcat。
IDE 里装 rust-analyzer，补全和跳转对 `Context` 方法都有效。

## 8. 和 AI 一起用

- 人类负责：目标、取舍、真机手感、代码 review。
- AI 负责：批量改、补注册、写文档、跑 `cargo check` 修类型。
- 同一份代码两边都能改；规则写在 [AGENTS.md](../AGENTS.md)，不要另起一份"AI 专用代码"。
- 给 AI 的 prompt 里直接贴：`cargo check` 报错原文 + `docs/capabilities.json` 里相关条目。

## 9. 风格建议

1. 名字用 `c"..."` 常量，一个 mod 内保持前缀一致（如 `Indigo...`）。
2. 按能力拆函数（`add_items`、`add_projectiles`、`add_recipes`），`init` 只负责顺序调用。
3. 先跑通一个物品，再加速度、再弹幕；不要一次写五个。
4. 不复制加载器内部类型；只用 `rustloader_sdk` 公开 API。
5. 提交前跑 `cargo fmt --all` 和 `cargo check --workspace --all-targets`。
