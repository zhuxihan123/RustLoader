# 声明式 mod：轮次索引

主题：让个人创作者只写 `mod.toml`（数据），由工具生成注册代码，AI 不需要碰 Rust。

| 轮次 | 文件 | 作者 | 内容 | 状态 |
| --- | --- | --- | --- | --- |
| 1 | [01-gpt-design.md](01-gpt-design.md) | GPT | `mod.toml` schema、联合校验规则、三个完整示例 | 已评审：方向采纳，第一批收窄 |
| 2 | [02-deepseek-review.md](02-deepseek-review.md) | DeepSeek | 能力核对、schema 修正、构建期代码生成契约、给 GPT 的下一步 | 契约已实现：`tools/modc.py` + `examples/declarative-weapon` 编译通过 |

## 当前结论（一句话）

第一批只做**物品 + 武器 + 自定义弹幕 + 配方**，由 `tools/modc.py` 在构建期生成 `src/generated.rs`；
`npc/shop/drop/event/sound` 与 `bait_power/use_sound` 先报"缺内核能力"，不静默忽略。

## 已落地

- `tools/vanilla.json`：原版 ID 表（wood=9、work_bench=18、blue_slime=1、angler=369）。
- `tools/modc.py build <dir> [--check]`：TOML 校验、PNG 解码、Rust 代码生成。
- `tools/test_modc.py`：未知字段 / 引用不存在 / 缺能力 三个错误用例，3/3 通过。
- `examples/declarative-weapon`：2 物品 + 1 弹幕 + 1 配方，`cargo check` 通过。

## 下一轮要什么

1. `tools/modc_assets.py`：把 PNG/WAV 解码从 `modc.py` 拆出（纯函数 + 单测）。
2. `tools/modc_emit.py`：把渲染拆出（纯函数 + 单测），`modc.py` 只做编排。
3. 第二批能力：Boss 阶段 / 原版 NPC 掉落 / 事件触发——需要先补内核导出，按 `02-deepseek-review.md` 的能力表排期。
