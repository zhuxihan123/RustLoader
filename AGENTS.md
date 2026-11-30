# AGENTS.md — 给 AI 助手的入口

这份文件是 AI 写 RustLoader mod 时的第一站。给人看的入口是 [README.md](README.md) 和
[docs/quickstart.md](docs/quickstart.md)；事实表和教程只有一份，两类读者共用。

## 先读什么（按顺序，别跳）

| 顺序 | 文件 | 为什么 |
| --- | --- | --- |
| 1 | [docs/status.json](docs/status.json) | 当前进度、哪些已完成、哪些是坑 |
| 2 | [docs/capabilities.json](docs/capabilities.json) | 机器可读的能力表：哪些 API 存在、需要哪个 ABI |
| 3 | [docs/ai-authoring.md](docs/ai-authoring.md) | 五步循环、硬规则、报错→动作 |
| 4 | [docs/quickstart.md](docs/quickstart.md) | 一个 mod 需要哪几个文件 |
| 5 | [docs/errors.md](docs/errors.md) | 报错原文 → 该改什么 |
| 6 | [docs/declarative-toml.md](docs/declarative-toml.md) | 只写数据、不写 Rust 的路径 |

真机行为不对、需要查为什么时读 [docs/troubleshooting.md](docs/troubleshooting.md)：
先确定版本和复现窗口，再用日志证明因果，最后才改代码。

只写数据的 mod 到第 6 步为止；需要新能力再读
[docs/contributing.md](docs/contributing.md)（改 SDK/加载器的九步链路）。

## 不要读（除非任务明确要求）

- `src/`：加载器内部实现。写 mod 用不到；改了要重新真机验证。
- `dist/`、`target/`、`artifacts/`：构建产物和真机日志，体积大且会过期。
- `D:\opencode\handoff\`：模型之间的留言，不是项目文档。

## 硬规则（写 mod 时）

1. 只用 `rustloader_sdk` 的公开 API，不复制加载器内部类型。
2. 新能力先协商：`ctx.require(Feature::X)?` 或 `ctx.supports(Feature::X)`。
3. 不猜 ABI 数字，错误信息里的 `required_abi` 就是答案。
4. 错误用 `ModError` 变体匹配，不比字符串。
5. `init` 失败就返回 `Err`，加载器会回滚；不要"尽力而为"。
6. 不设 `panic = "abort"`；`cleanup` 里不 panic、不阻塞。
7. 名字参数（物品/弹幕/NPC）用 `c"name"` 字面量（`&CStr`），不是 `"name"`。
8. `cargo check -p <crate>` 通过再加下一个能力，不一次改五个模块。
9. 不改破坏性接口：ABI 只追加、SDK 只加不删，见 [docs/compatibility.md](docs/compatibility.md)。

## 常用命令

| 要做什么 | 命令 |
| --- | --- |
| 新建一个能编译的 mod | `python tools/newmod.py examples/my-mod --id example.my_mod` |
| 只写数据 | 上面加 `--declarative`，然后 `python tools/modc.py build examples/my-mod` |
| 类型检查 | `cargo check -p my-mod`（全仓库：`cargo check --workspace --all-targets`） |
| 打 Android 包 | `python tools/build-android.ps1`（`-Ndk` 可省略，脚本自己找） |
| 真机测一个包 | `python tools/device-test.ps1 -ModId <pkgId>` |
| 只看日志结论 | `python tools/triage_log.py --strict <rustloader.log>` |
| 真机行为不对，查为什么 | `python tools/mod_diagnose.py <log> --match <关键词> --source .`，流程见 [docs/troubleshooting.md](docs/troubleshooting.md) |
| 看一次战斗的状态转移 | `python tools/combat_trace.py <rustloader.log> --focus flail` |
| 看还差什么才能发布 | `python tools/status.py` |
| 提交前 | `python tools/check_versions.py` + `python tools/gen_capabilities.py --check` |

## 报错 → 动作

| 看到 | 动作 |
| --- | --- |
| `Unsupported { feature, required_abi, current_abi }` | 要么换成该 ABI 支持的能力，要么在 `init` 里优雅返回 `Err` |
| `Rejected { operation, code }` | 看 `rustloader.log` 里同一操作前一行，参数不合法 |
| `Invalid { field, detail }` | 按字段名改参数值 |
| `E0308 ... expected &CStr, found &str` | 名字参数改成 `c"..."` |
| `could not execute process rustc` / 管道错误 | 换用带完整权限的 shell 或 IDE 终端 |

## 文档分工（为什么只有一份）

- 事实只存一份：`capabilities.json`（生成）、`errors.md`、`declarative-toml.md`、`status.json`。
- AI 入口：本文件 + `docs/ai-authoring.md`。
- 人入口：`README.md` + `docs/quickstart.md` + `docs/handwriting.md`（手写路线）。
- 改事实文件时两类读者同时受益；**不要复制出第二份**，否则一定会漂移。
