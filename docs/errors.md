# 报错对照表

出错时按这个顺序看：**加载器日志 → 错误类型 → 错误字段 → 修复动作**。
加载器日志路径：

```
/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/
  zhuxihan123.rustloader/logs/<你的 pkgId>/rustloader.log
```

## 1. SDK 侧错误：`ModError`

mod 里每个可失败的调用返回 `ModResult<T> = Result<T, ModError>`。

| 变体 | 字段 | 含义 | 修复 |
| --- | --- | --- | --- |
| `Unsupported` | `feature`, `required_abi`, `current_abi` | 宿主加载器的 ABI 低于该能力要求 | 用 `ctx.supports(Feature::X)` 降级；或让用户升级 RustLoader/内核 |
| `Rejected` | `operation`, `code` | 请求格式正确，但内核拒绝执行 | 按 `code` 查第 2 节；同时看日志上一行 |
| `Invalid` | `field`, `detail` | 参数本身不合法（空、越界、尺寸不对） | 按字段名修数据 |
| `Internal` | `&str` | 调用顺序/前置条件不满足 | 先完成前置注册（例如先注册物品再设置攻击） |

`Display` 输出示例：

```
invalid recipe: ingredient count must be >= 1
kernel rejected register_item (code -2); see the preceding rustloader.log entry
custom projectile requires RustLoader SDK ABI 24, but the host provides ABI 22
```

`?` 在 `fn init(...) -> InitResult` 里可以直接把 `ModError` 转成 `Box<dyn Error>`。

## 2. 内核返回码

加载器把内核的返回值原样放进 `Rejected { code }`。约定：

| code | 常量 | 含义 | 常见来源 |
| --- | --- | --- | --- |
| `0` | `OK` | 成功 | — |
| `-1` | `ERROR` | 通用失败 | 内核内部错误、init 返回非 0 |
| `-2` | `INVALID` | 参数非法 | 贴图尺寸、ID 冲突、清单字段不合法 |
| `-3` | `MISSING` | 找不到对象/符号 | 内核缺该函数导出，或 mod 未 load |

`init` 返回非 0 时，加载器会：

1. 调用你的 `cleanup`；
2. 丢弃本次注册的物品、武器、NPC、音效、世界事件；
3. 配方走 `begin/commit`，未提交的一律丢弃；
4. 给内核返回 `-1`，mod 标记为未初始化。

所以"失败即回滚"是加载器保证的，你不需要手写回滚。

## 3. 加载阶段失败（还没进 `init`）

| 日志/现象 | 含义 | 修复 |
| --- | --- | --- |
| `missing rust_mod_init` / `missing rust_mod_cleanup` | 没导出入口 | 保留 `export_mod!(init, cleanup)`，且 crate 类型是 `cdylib` |
| `api_version` 不匹配 | `rustmod.json` 的 ABI 超出加载器支持 | 用与加载器一致的 SDK 重新编译 |
| 找不到 `lib<name>.android.arm64.so` | 文件名与 `lib_name` 不一致 | 改 `rustmod.json` 的 `lib_name` 或改库名 |
| 包不被识别 | `Manifest.json` 的 `parentLoader` 不对 | 必须是 `zhuxihan123.rustloader` |
| 清单解析失败（`INVALID`） | JSON 字段缺失/类型错 | 对照 [quickstart.md](quickstart.md) 的五份文件 |

## 4. 排查顺序（照着做）

1. `capabilities: ABI N (...)` 这行在不在？不在说明 `init` 没跑到——先查第 3 节。
2. 第一个 `Error` 行是 `Unsupported` 还是 `Rejected`？
3. `Unsupported`：算差几个版本，决定降级还是要求升级。
4. `Rejected`：找日志里紧邻的上一行，内核通常写了原因。
5. `Invalid`：只改报错点名的字段，不要顺手重构。
6. 都正常但游戏里没效果：把日志级别调成 `Info`，在关键分支各加一条事实日志，再复现一次。

## 5. 提 issue 时附什么

- `rustloader.log` 中**本次复现**的完整片段（不要整份历史日志）；
- 加载器版本、内核版本、mod 的 `Info.json`；
- `capabilities: ABI ...` 那一行；
- 复现步骤（哪个物品/事件、点了什么、期望与实际）。
