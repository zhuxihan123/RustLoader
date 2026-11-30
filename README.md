# RustLoader

[![CI](../../actions/workflows/ci.yml/badge.svg)](../../actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Android arm64](https://img.shields.io/badge/platform-Android%20arm64-green.svg)

**Terraria PE 1.4.6 的 Rust 原生模组加载器。**
包 ID `zhuxihan123.rustloader`，作者 `zhuxihan123`，MIT 协议。

> A native Rust mod loader for **Terraria PE 1.4.6 (Android arm64, single-player)**.
> Mods are real `.so` files: no interpreter, no marshalling, compiled-time ABI checks,
> `cargo check` in the editor instead of `logcat` on the device.
> See [docs/quickstart.md](docs/quickstart.md) — the docs are in Chinese, code and API names are English.

---

## 这是什么，为什么值得用

RustLoader 不是"又一个 Lua 加载器"。它把整个模组编译成**原生 arm64 代码**，
直接读写游戏内存，中间没有脚本解释器，也没有跨语言封送。

| | |
| --- | --- |
| Loader 版本 | **0.1.86**（第一个公开测试版） |
| 状态 | 可用；范围与已知问题见 [docs/release-notes.md](docs/release-notes.md) |
| SDK ABI | **25**（只追加，不重排） |
| 游戏 | Terraria PE 1.4.6，Android arm64，单机 |
| 运行方式 | TEFKernel 加载 `.so`；Android 上经 `memdl` 从内存加载 |
| 协议 | [MIT](LICENSE) |

**它首先服务于用 AI 写模组的人。** 编译器是秒级、精确的裁判：AI 改完代码可以自己
验证，不必每次都打包、装手机、进游戏、翻 `logcat`。为此这条链路做了四件事：

- **能力可查询**：每个能力有 `Feature` 和最低 ABI，运行时可 `supports()` /
  `requires()`，失败时拿到结构化 `ModError` 而不是一句"加载失败"。
- **错误可修正**：`ModResult<T>` + 固定措辞的错误文本，报错原文能直接映射到
  "该改哪一行"（[docs/errors.md](docs/errors.md)）。
- **规则有闸门**：`tools/check.ps1` 一条命令跑格式、类型检查、能力表一致性、
  清单 ABI 与代码所需能力的一致性（`tools/check_abi.py`）。
- **日志可断案**：启动标记、每个回调的实例标识、销毁回调，配
  `tools/combat_trace.py` / `tools/triage_log.py` 把一次复现还原成时间线。

**性能是第二目标，但不是空话**：原生调用、静态类型、无解释器；热路径的已知欠债
（按名查字段、`format!` 分配）写在 [docs/status.json](docs/status.json) 里，不藏。

**稳定性是硬约束**：ABI 只追加、不重排、不删除。为旧 ABI 编译的模组在更新的
加载器上继续可用（[docs/compatibility.md](docs/compatibility.md)）。

## 5 分钟跑通

前置：Rust（stable）、Python 3；打包另需 Android NDK 和 TEFKernel 的动态库。

```bash
# 1. 拿到代码
git clone https://github.com/zhuxihan123/RustLoader.git && cd RustLoader

# 2. 从最小示例开始
python tools/newmod.py ../my-mod --id example.my_mod     # 或 cp -r examples/hello ../my-mod

# 3. 改 ../my-mod/src/lib.rs 里的初始化日志

# 4. 类型检查（不需要手机、不需要 NDK）
cargo check -p my-mod
```

一个模组的最小形态（完整说明见 [docs/quickstart.md](docs/quickstart.md)）：

```rust
use rustloader_sdk::{export_mod, Context, InitResult, Level};

fn init(context: &Context<'_>) -> InitResult {
    context.log(Level::Info, "hello from my mod");
    Ok(())
}

fn cleanup(context: &Context<'_>) {
    context.log(Level::Info, "bye");
}

export_mod!(init, cleanup);
```

`export_mod!` 生成 `rust_mod_init` / `rust_mod_cleanup` 两个 C 符号并捕获 panic。
旁边还需要 `rustmod.json`（`lib_name`、`api_version`）和 `Info.json`（包 ID、版本）。

打包与安装：

```powershell
# 只编 mod（输出 .so）
python tools/newmod.py ../my-mod --id example.my_mod --declarative   # 可选：数据驱动模板

# 打完整安装包（需要 NDK；-Ndk 省略时脚本自己找 ANDROID_NDK_HOME / SDK ndk 目录）
pwsh -File ./tools/build-android.ps1 -Ndk 'C:/path/to/ndk' -KernelLib 'C:/path/to/libtefkernel.windows.x86_64.dll'
```

产物在 `dist/`，用 TEFKernel 管理器导入即可。**手放的 zip 不会被加载**——
清单在 TEF 的数据库里，正确流程见 [docs/install-flow.md](docs/install-flow.md)。

## 能力一览

| 层 | 能做什么 | 入口 |
| --- | --- | --- |
| 声明式 | 只填数据描述内容（物品、配方、掉落） | `mod.toml` → `tools/modc.py` |
| 类型化 | 物品、武器、弹幕、NPC、Boss、事件、音效、城镇 NPC、商店 | `Context::register_*` / `set_*` |
| 原始层 | 直接拿内核函数指针，不等 SDK 发版 | `unsafe { ctx.kernel() }` |

机器可读的能力表：[docs/capabilities.json](docs/capabilities.json)（AI 直接读它）·
人读版：[docs/capabilities.md](docs/capabilities.md) · 生成：
`python tools/gen_capabilities.py`。

## 从源码构建与验证

```powershell
tools/status.bat                       # 现在到哪了、离正式版还差什么
pwsh -File ./tools/check.ps1           # fmt + cargo check + 能力表 + 版本 + 清单 ABI
python tools/test_modc.py              # 工具自测之一；全部：for f in tools/test_*.py; do python $f; done
tools\device-test.bat <模组ID>         # 一键真机：启动、抓日志、分诊、红/绿（也可 pwsh -File ./tools/device-test.ps1）
```

CI 在 Linux 上跑 `fmt` / `check` / 能力表一致性 / 版本一致性 / 清单 ABI / 工具自测
（见 [.github/workflows/ci.yml](.github/workflows/ci.yml)）。

发布一个版本：`pwsh -File ./tools/release.ps1`，步骤与产物清单见
[docs/releasing.md](docs/releasing.md)。

## 目录结构

```
src/                 加载器本体（TEFKernel LoaderOps、RawContext 组装、回滚与隔离区）
sdk/                 模组编译期链接的 SDK（rustloader-sdk）
sdk/src/error.rs     Feature / ModError / ModResult / Capabilities
examples/            23 个可编译的最小示例（hello、items、combat、npc、boss、event…）
tools/               newmod / modc / build-android / check / release / 日志分诊
docs/               上手、错误、迁移、架构、贡献、真机测试、发布
```

## 文档

| 我想… | 看这里 |
| --- | --- |
| 跑通第一个 mod | [docs/quickstart.md](docs/quickstart.md) |
| 让 AI 帮我写（AI 的第一站） | [docs/ai-authoring.md](docs/ai-authoring.md)、[AGENTS.md](AGENTS.md) |
| 手写行为、回调、弹幕 | [docs/handwriting.md](docs/handwriting.md) |
| 查某个能力/ABI | [docs/capabilities.md](docs/capabilities.md) |
| 编译/加载报错 | [docs/errors.md](docs/errors.md) |
| 只写数据、不写 Rust | [docs/declarative-toml.md](docs/declarative-toml.md) |
| 投掷物/短剑该填什么 useStyle | [docs/use-styles.md](docs/use-styles.md) |
| 真机行为不对，先查为什么 | [docs/troubleshooting.md](docs/troubleshooting.md) |
| 从旧 SDK 迁移 | [docs/migration-0.1.67.md](docs/migration-0.1.67.md) |
| 改加载器/加能力 | [docs/architecture.md](docs/architecture.md)、[docs/contributing.md](docs/contributing.md) |
| 拿测试版给别人试 | [docs/release-notes.md](docs/release-notes.md) |
| 路线图与优先级 | [ROADMAP.md](ROADMAP.md) |

全部文档索引：[docs/README.md](docs/README.md)。

## 兼容性

- 加载器接受 `api_version ∈ 2..=25` 的模组；用当前 SDK 编译的模组声明 **25**。
- ABI 只追加、不重排：旧模组在新加载器上继续可用，只是看不到新能力。
- 清单声明的 ABI 高于宿主上限时，在**装载前**拒绝（不会进 init）。
- 旧 SDK 的唯一破坏性变化是错误类型改成 `ModResult`，ABI 布局未变
  （[docs/migration-0.1.67.md](docs/migration-0.1.67.md)）。

## 现状与限制

- 只验证 Android arm64 **单机**；联机、Windows、LuaLoader 互操作未验证。
- 部分能力受 TEFKernel 导出限制（**原版掉落表**的概率/条件/专家模式、
  **把条目加进原版 NPC 商店**），相关调用会返回 `ModError::Unsupported` 或安全结束，
  不会让加载器崩。NPC 阶段切换与事件开始条件已支持：前者用 `set_npc_action`
  读 `life`/`state` 自驱（`examples/api-boss` 三段），后者用
  `EventRules.can_start` + `random_chance`（`examples/api-event-dawn`）。
- 短剑类武器的近战判定长度取自贴图帧宽：贴图 16×16 会比原版短一半，加载器在
  注册期给 WARN。
- 性能债：热路径仍有按名查字段与 `format!` 分配，尚无 benchmark 门禁。

## 致谢

- [TEFKernel-KernelLoader](https://github.com/eternalfuture-e38299/TEFKernel-KernelLoader)：
  ModLoader ABI 与内核注入框架。
- [LuaLoader](https://github.com/lzup333/LuaLoader)：配方、资源布局、TEFPkg 约定。
- 反编译签名来自社区 1.4.6 PE 转储，仅在本地用于核对字段偏移，不随仓库分发。

## 参与

欢迎 issue / PR。先读 [CONTRIBUTING.md](CONTRIBUTING.md)（新增能力的完整链路）
和 [docs/contributing.md](docs/contributing.md)；安全问题走 [SECURITY.md](SECURITY.md)。

## 协议

[MIT](LICENSE) © 2026 zhuxihan123
