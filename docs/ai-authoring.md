# 让 AI 写 mod：工作循环与硬规则

这份文档是给"AI 创作者"用的操作手册：人负责定目标，AI 负责改代码，
`cargo check` 负责判对错，真机日志负责验收。

## 为什么这套组合适合 AI

- **编译器是秒级裁判。** `cargo check -p <crate>` 在 1–3 秒内给出确定性结论，
  不需要进游戏、不需要真机、不需要看 logcat。
- **错误是结构化的。** 失败会告诉你 `Unsupported { required_abi, current_abi }`
  还是 `Rejected { operation, code }`，AI 不需要猜英文报错。
- **能力是可查询的。** `docs/capabilities.json` 写清了每个方法需要哪个 ABI，
  AI 可以先查再写，而不是写完在手机上炸。
- **注册是事务性的。** `init` 返回 `Err` 时加载器回滚已注册内容，
  失败不会留下半成品状态。

## 五步循环

```
读能力表 → 找最近示例 → 改代码 → cargo check → 打包/真机日志 → 按错误表修
```

1. **读能力表**：`docs/capabilities.json`，确认要用的方法存在、ABI 够。
2. **找最近示例**：`examples/api-*` 里挑一个结构最接近的，复制而不是从零写。
3. **改代码**：只改 `init`/`cleanup` 和对应的注册块，不动导出宏。
4. **`cargo check`**：先 `cargo check -p <你的crate>`，再 `cargo check --workspace --all-targets`。
5. **真机验证**：打包、安装、抓 `rustloader.log`；对照 [errors.md](errors.md)。

## 硬规则

1. 只用 `rustloader_sdk` 的公开 API。不要 `use` 私有模块，不要复制加载器内部类型。
2. 新能力先协商：有降级路径用 `ctx.supports(Feature::X)`，没有就用 `ctx.require(Feature::X)?`。
   不要手写 `if ctx.capabilities().abi() < 22`。
3. 不要猜 ABI 数字。错误信息里已经带了 `required_abi`，照它改。
4. 错误匹配用 `ModError` 变体，不要比较字符串。
5. `init` 失败就返回 `Err`。加载器会回滚；不要"尽力而为"地继续注册。
6. `cleanup` 里不要 panic、不要阻塞、不要调用可能失败的注册函数。
7. 日志一条事实一行：`Level::Info` 用于状态，`Level::Warn` 用于降级，`Level::Error` 用于失败。
8. 每加一个能力，`cargo check` 通过后再加下一个。不要一次改五个模块。
9. 新增第三方 crate 前先确认：是否真的需要、能否编到 `aarch64-linux-android`、许可证是否兼容 MIT。
10. 不提交 `target/`、`dist/`、真机日志。提交前跑：

    ```powershell
    cargo fmt --all
    cargo check --workspace --all-targets
    python tools/gen_capabilities.py --check
    ```

## 自测电池（让 mod 自己证明）

在 `init` 里用 `log_check!` 做关键断言，一次真机测试就能覆盖多条：

```rust
use rustloader_sdk::{log_check, Context, Feature};

let items_ok = context.supports(Feature::Item);
if !log_check!(context, "supports_item", items_ok) {
    return Err("kernel is too old for items".into());
}
```

- 日志行固定为 `SELFTEST case=<名字> status=PASS|FAIL`，末尾打 `SELFTEST SUMMARY passed=N failed=M`。
- 断言失败就 `return Err(..)`，别继续注册（加载器会回滚）。
- 现成样例：`examples/api-selftest`；日志分诊见 [device-testing.md](device-testing.md)。

## 开放度：三层 API

加载器不限制 mod 类型，但 API 分层，AI 默认只用前两层。

| 层 | 形态 | 适合谁 | AI 默认 |
| --- | --- | --- | --- |
| 声明式 | `mod.toml` / JSON 描述内容（规划中） | 纯数据 mod | ✅ 可以 |
| 类型化 | `Context::register_*` / `set_*`，带能力闸门和结构化错误 | 绝大多数 mod | ✅ 可以 |
| 原始层 | `unsafe { ctx.kernel() }` 直接调用内核函数指针 | 实验性、内核未封装的能力 | ❌ 需人工确认 |

原始层是"开放度"的保险丝：任何新内容类型都不必等 SDK 发版。
但它的代价是 AI 无法自证安全，所以规则是：

- 只在确实没有类型化 API 时使用，并在注释里写明原因和对应内核符号；
- 每个 raw 调用点单独成函数，最多十几行；
- 提交前由人 review，并至少在真机跑一次 `init` + `cleanup`；
- 一旦某能力被类型化封装，就把 raw 实现迁走。

## 报错 → 动作对照

| 报错 | 判断 | 动作 |
| --- | --- | --- |
| `error[E0308]` 类型不匹配 | 参数写错 | 看编译器给的期望类型，对照 `sdk/src/lib.rs` 签名 |
| `Unsupported { required_abi: 22, current_abi: 18 }` | 宿主内核太旧 | 换成 `supports()` 降级，或用更高版本内核 |
| `Rejected { operation: "register_item", code: -2 }` | 参数被内核判非法 | 检查贴图尺寸、ID、配方字段；看日志上一行 |
| `Rejected { ..., code: -3 }` | 内核缺符号 | 该内核版本不支持此能力，换内核或降级 |
| `Internal("...")` | 调用顺序不对 | 先做前置注册（例如先注册 NPC 再设置对话） |
| `invalid recipe: count must be >= 1` 之类 | 字段非法 | 按报错里的字段名改 |
| 加载时报 `requires RustLoader SDK ABI N, but the host provides ABI M` | 清单的 `api_version` 比代码所需低 | 跑 `python tools/check_abi.py <mod 目录>`，它按 SDK 源码算出代码需要的最低 ABI |

打包前跑一次 `python tools/check_abi.py`（会扫描 `examples/` 下所有 `rustmod.json`）：
清单 `api_version` 低于代码实际调用所需 ABI 时它直接报错并指出是哪个调用。
`tools/check.ps1` 已经把它接进自检，所以"清单写 4、代码调 ABI 24 能力"这种假故障
不需要再靠猜。

## 给 AI 的系统提示词（可直接粘贴）

```text
你在 D:\opencode\RustLoader 仓库里工作，为 Terraria PE 写 Rust 原生 mod。

仓库结构：
- sdk/src/lib.rs      mod 作者唯一需要依赖的 API
- sdk/src/error.rs    ModError / Feature / ModResult
- docs/capabilities.json  能力表（方法 → 最低 ABI）
- examples/api-*      可复制的示例

工作规则：
1. 先读 docs/ai-authoring.md 和 docs/capabilities.json。
2. 只修改你被要求修改的 crate；不要改 sdk/ 或 src/，除非任务明确要求。
3. 每个新能力先做能力协商；错误用 ModError 变体匹配。
4. 每次改动后运行：cargo check -p <crate>。
5. 不新增依赖；不使用 unsafe，除非任务要求 raw 层并且你写了注释。
6. 完成后报告：改了哪些文件、新增了哪个能力、需要哪个 ABI、如何在真机验证。
```

## 怎么问才有用

- 说**效果**，不说实现："做一个命中三次后追加追踪弹的武器"比"调用 set_item_attack"好。
- 给**约束**："只能注册一个物品、必须兼容 ABI 22"。
- 给**验收标准**："日志出现 X，且不报 Unsupported"。
- 一次一个能力。多个能力一起改，出错时无法定位是哪一个。
