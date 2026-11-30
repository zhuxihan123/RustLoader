# 声明式 mod：轮次索引

主题：让个人创作者只写 `mod.toml`（数据），由工具生成注册代码，AI 不需要碰 Rust。

| 轮次 | 文件 | 作者 | 内容 | 状态 |
| --- | --- | --- | --- | --- |
| 1 | [01-gpt-design.md](01-gpt-design.md) | GPT | `mod.toml` schema、联合校验规则、三个完整示例 | 已评审：方向采纳，第一批收窄 |
| 2 | [02-deepseek-review.md](02-deepseek-review.md) | DeepSeek | 能力核对、schema 修正、构建期代码生成契约、给 GPT 的下一步 | 合同已出，待 GPT 交付 |

## 当前结论（一句话）

第一批只做**物品 + 武器 + 自定义弹幕 + 配方**，由 `tools/modc.py` 在构建期生成 `src/generated.rs`；
`npc/shop/drop/event/sound` 与 `bait_power/use_sound` 先报"缺内核能力"，不静默忽略。

## 下一轮要什么

1. `tools/modc_assets.py`：PNG/WAV 解码（纯函数，带单测）。
2. `tools/modc_emit.py`：把校验后的模型渲染成 Rust（纯函数，带单测）。
3. 三个错误用例：未知字段、引用不存在、缺能力，断言退出码与错误文本。
