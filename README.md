# RustLoader

面向 **Terraria PE 1.4.6（Android arm64、单机）** 的 Rust 原生模组加载器。
包 ID `zhuxihan123.rustloader`，作者 `zhuxihan123`，MIT 协议。

**它首先服务于用 AI 写模组的人**：编译器是秒级、精确的裁判，
AI 改完代码可以自己验证，不需要每次都进真机看 `logcat`。

| | |
| --- | --- |
| Loader 版本 | 0.1.84 |
| 状态 | 第一个测试版（本版范围与已知问题见 [docs/release-notes.md](docs/release-notes.md)） |
| SDK ABI | 25 |
| 游戏 | 1.4.6 PE，Android arm64 |
| 运行方式 | TEFKernel 加载 `.so`（Android 上经 `memdl` 从内存加载） |
| 协议 | MIT |

## 为什么用 RustLoader

- **快**：原生代码直接读写游戏内存，没有 Lua 解释器和跨语言封送。
- **可验证**：`cargo check` / `cargo test` 在宿主上跑，毫秒级反馈。
- **错误可修正**：`ModResult<T>` 返回结构化 `ModError`，AI 能按字段判断怎么改。
- **能力可查询**：每个能力有 `Feature` 与所需 ABI，运行时可先问 `supports()`。
- **开放**：类型化 API 之上还有原始层 `unsafe { ctx.kernel() }`，
  尚未封装的能力不必等 SDK 发版。
- **稳定**：破坏性变更已冻结（[docs/compatibility.md](docs/compatibility.md)），
  编译一次、声明一次 `api_version`，之后升级加载器不用重写。

## 快速开始（5 分钟）

```powershell
# 1. 准备
rustup target add aarch64-linux-android

# 2. 从最小示例开始
cp -r examples/hello examples/my-mod

# 3. 改 examples/my-mod/src/lib.rs 里的初始化日志

# 4. 类型检查（不需要手机）
cargo check -p my-mod

# 5. 打包（需要 NDK 与 TEFKernel 的 Windows DLL）
# 新建模板：python tools/newmod.py examples/my-mod --id example.my_mod
# -Ndk 可省略：脚本会自己找 ANDROID_NDK_HOME / Android SDK 的 ndk 目录
pwsh -File .\tools\build-android.ps1 -Ndk 'D:\你的NDK' -KernelLib 'D:\你的TEFKernel.dll'
```

产物在 `dist/`，用 TEFKernel 安装到手机即可。详细步骤见
[docs/quickstart.md](docs/quickstart.md)。

## 一个 mod 长什么样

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

`export_mod!` 生成 `rust_mod_init` / `rust_mod_cleanup` 两个 C 符号，
并捕获 panic。配套文件：`rustmod.json`（`lib_name`/`api_version`）、
`Info.json`（包 ID/版本）。完整结构见 [docs/quickstart.md](docs/quickstart.md)。

## 能力一览

| 层 | 你能做什么 | 入口 |
| --- | --- | --- |
| 声明式（规划中） | 填数据描述内容 | `mod.toml` |
| 类型化（当前） | 物品、武器、弹幕、NPC、Boss、事件、音效、城镇 NPC | `Context::register_*` / `set_*` |
| 原始层 | 直接拿内核函数指针 | `unsafe { ctx.kernel() }` |

机器可读的能力表：[docs/capabilities.json](docs/capabilities.json)；
人读版：[docs/capabilities.md](docs/capabilities.md)。
生成命令：`python tools/gen_capabilities.py`。

## 目录结构

```
src/                   加载器本体（TEFKernel LoaderOps + RawContext 组装）
sdk/                   模组编译期链接的 SDK（rustloader-sdk）
sdk/src/error.rs       Feature / ModError / ModResult / Capabilities
examples/              可运行的最小示例（hello、items、combat、npc、event…）
tools/                 newmod.py、build-android.ps1、gen_capabilities.py、check.ps1、status.py、triage_log.py、mod_diagnose.py、combat_trace.py、device-test.ps1、modc.py
docs/                  上手、错误、迁移、架构、贡献、真机测试
```

## 文档

| 我想… | 看这里 |
| --- | --- |
| 跑通第一个 mod | [docs/quickstart.md](docs/quickstart.md) |
| 让 AI 帮我写 | [docs/ai-authoring.md](docs/ai-authoring.md) |
| 查某个能力/ABI | [docs/capabilities.md](docs/capabilities.md) |
| 编译/加载报错 | [docs/errors.md](docs/errors.md) |
| 从旧 SDK 迁移 | [docs/migration-0.1.67.md](docs/migration-0.1.67.md) |
| 改加载器/加能力 | [docs/architecture.md](docs/architecture.md)、[docs/contributing.md](docs/contributing.md) |
| 真机测试与日志 | [docs/device-testing.md](docs/device-testing.md) |
| 当前进度与交接 | [接力棒.md](接力棒.md) |

## 构建与打包

```powershell
tools\status.bat                      # 看进度：现在到哪了、离正式版还差什么
tools\device-test.bat <模组ID>        # 一键真机：启动、抓日志、分诊、红/绿
pwsh -File .\tools\check.ps1          # fmt + check + 能力表校验
pwsh -File .\tools\build-android.ps1 -Ndk 'D:\NDK' -KernelLib 'D:\TEFKernel.dll'
```

`-KernelLib` 指向能在打包机上运行、导出 TEFPkg API 的 TEFKernel 动态库，
用于生成并校验 `rustloader.tefpkg`；省略时只打包示例。

## 兼容性

- 加载器接受 `api_version ∈ 2..=24` 的模组；用当前 SDK 编译的模组声明 24。
- ABI 只追加不重排：旧模组在新加载器上继续可用。
- 旧 SDK 的唯一破坏性变化是错误类型改成 `ModResult`，ABI 布局未变
  （见迁移文档）。

## 现状与限制

- 只验证 Android arm64 **单机**；联机、Windows、LuaLoader 互操作未验证。
- 部分内核（TEFKernel 1.1.1）缺少配方注销/弹幕管理器导出，
  相关示例会报告 `kernel lacks ...` 并安全结束。
- 性能债：热路径有按名查字段与 `format!` 分配，尚无 benchmark。

## 参考

- [CHANGELOG.md](CHANGELOG.md)：版本与变更历史
- [TEFKernel-KernelLoader](https://github.com/eternalfuture-e38299/TEFKernel-KernelLoader)：
  ModLoader ABI
- [LuaLoader](https://github.com/lzup333/LuaLoader)：配方、资源布局、TEFPkg 约定
- 1.4.6 PE 类型签名：`_extract/1.4.6源码/PE/dump.cs`（本地工作区）

## 协议

[MIT](LICENSE)
