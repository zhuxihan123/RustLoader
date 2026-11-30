# 从零写第一个 mod

目标：在 10 分钟内得到一个能在手机上加载、能在日志里看到自己输出的 mod。

## 0. 准备

| 需要 | 用途 | 没有也能做吗 |
| --- | --- | --- |
| Rust stable (`rustup`) | 编译 | 不能 |
| `aarch64-linux-android` 目标 | 交叉编译到手机 | 不能打包，但可以 `cargo check` |
| Android NDK（r26+） | 链接 Android `.so` | 同上 |
| TEFKernel + RustLoader | 手机上加载 mod | 不能真机验证 |

```powershell
rustup target add aarch64-linux-android
```

## 0.5 一条命令生成骨架（推荐）

在仓库根目录：

```powershell
python tools/newmod.py examples/my-mod --id example.my_mod --name "我的剑"
```

生成的目录里 `Cargo.toml` / `src/lib.rs` / `Info.json` / `rustmod.json` 都已填好，
`cargo check` 应当直接通过；改 `src/lib.rs` 即可。

只写数据、不写 Rust 的话加 `--declarative`：会生成 `mod.toml` 模板并自动跑一次
`modc`，之后改 `mod.toml` 再执行 `python tools/modc.py build <目录>`。

打包时 `python tools/build-android.ps1` 可以不带 `-Ndk`：脚本会依次查
`ANDROID_NDK_HOME`、`ANDROID_NDK_ROOT`、Android SDK 的 `ndk\` 目录；都找不到才报错。

下面的章节解释每个文件，手改时对照看。

## 1. 最小 mod 的四个文件

```
my-mod/
├─ Cargo.toml
├─ src/lib.rs
├─ Info.json
├─ Manifest.json
└─ rustmod.json
```

`Cargo.toml`：

```toml
[package]
name = "my-mod"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
rustloader-sdk = { path = "../../sdk" }   # 改成本地 sdk 的实际路径
```

> 不要设置 `panic = "abort"`。加载器用 `catch_unwind` 接住 panic，abort 会让整个游戏退出。

`src/lib.rs`：

```rust
use rustloader_sdk::{export_mod, Context, InitResult, Level};

fn init(ctx: &Context<'_>) -> InitResult {
    ctx.log_capabilities(); // 先记录宿主 ABI 和能力，排查问题时非常有用
    ctx.log(Level::Info, "hello from my-mod");
    Ok(())
}

fn cleanup(ctx: &Context<'_>) {
    ctx.log(Level::Info, "bye from my-mod");
}

export_mod!(init, cleanup);
```

`Info.json`（包信息，`pkgId` 必须唯一）：

```json
{
  "pkgId": "yourname.rustloader.my-mod",
  "name": "My Mod",
  "author": "yourname",
  "description": "第一个 Rust mod",
  "version": "0.1.0",
  "versionCode": 1,
  "dependence": [],
  "support": { "android": { "arm64": true } }
}
```

`Manifest.json`（告诉 TEFKernel 这是 RustLoader 的子 mod）：

```json
{
  "type": "Mod",
  "file": "rustmod.json",
  "parentLoader": "zhuxihan123.rustloader",
  "resources": "Resources",
  "modloader": { "type": "null" },
  "plugins": { "type": "null" },
  "tefkernel": { "minVersion": "1.0.0" }
}
```

`rustmod.json`（加载器读取的运行参数）：

```json
{
  "lib_name": "my_mod",
  "version": "0.1.0",
  "version_code": 1,
  "api_version": 24,
  "multiplayer_safe": false
}
```

- `lib_name` 决定库文件名：`Resources/lib/libmy_mod.android.arm64.so`
- `api_version` 是你编译时使用的 SDK ABI，当前为 `24`；用旧 SDK 编译就填旧值
- `multiplayer_safe` 在未验证联机前保持 `false`

## 2. 本地类型检查（不需要 NDK，秒级）

```powershell
cargo check -p my-mod
```

这一步是 AI 写 mod 的主要反馈回路：类型错误、拼写错误、错误处理漏项都会在这里报出来。

## 3. 交叉编译并打包

```powershell
pwsh -File .\tools\build-android.ps1 `
  -Ndk 'D:\你的NDK目录' `
  -KernelLib 'D:\你的TEFKernel.dll'
```

产物在 `dist/`。`-KernelLib` 指向能在打包电脑上运行、导出 TEFPkg API 的内核动态库；省略时只打包已有示例。

## 4. 安装并确认加载

1. 先装 TEFKernel，再装 `RustLoader-android-arm64.zip`，最后装你的 mod 包。
2. 启动游戏，日志在：
   `/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader/logs/<pkgId>/rustloader.log`
3. 看到 `hello from my-mod` 和 `capabilities: ABI 25 (33/33 features)` 就成功了。

## 5. 常见失败

| 现象 | 原因 | 处理 |
| --- | --- | --- |
| 日志里没有你的包 | `Manifest.json` 的 `parentLoader` 写错 | 必须是 `zhuxihan123.rustloader` |
| `kernel lacks required` | 内核版本低于 API 需要 | 看 [errors.md](errors.md) 的 `Unsupported` |
| 加载后立刻报错并回滚 | `init` 返回了 `Err` | 日志里就是 `Display` 的错误文本 |
| 游戏闪退 | 设置了 `panic = "abort"`，或用了 `unsafe` 乱指针 | 去掉 abort；raw 层代码最小化 |
| `api_version` 不匹配 | 填了比加载器还新的 ABI | 用与加载器一致的 SDK 重新编译 |

## 6. 下一步

- 想加物品/武器/事件：先看 [capabilities.md](capabilities.md) 选能力，再看 `examples/api-*` 对照写法。
- 想确认"AI 应该怎么改代码"：读 [ai-authoring.md](ai-authoring.md)。
- 想了解为什么某个 API 长这样：读 [architecture.md](architecture.md)。
