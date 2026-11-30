# 真机测试

所有结论以 Android arm64 真机为准。宿主上的 `cargo test` 只能验证纯逻辑
（Windows 缺 `dlltool.exe`，链接测试会失败）。

## 一键（推荐）
仓库根目录：

```powershell
powershell -ExecutionPolicy Bypass -File tools\device-test.ps1 -ModId zhuxihan123.rustloader.test.api-combat
```

或双击 `tools\device-test.bat`，把模组包 ID 当第一个参数（可省略，省略时只抓
logcat）。流程：查设备 → 清空 logcat（给了 `-ModId` 时同时删旧的
`rustloader.log`）→ 启动游戏 `com.and.games505.Terraria` → 等 45 秒 → 抓 logcat 和模组日志 →
`tools/triage_log.py` 分诊 → 绿/红。产物在 `artifacts/device-test/<时间>/`，
红时附 `screenshot.png`。

脚本只负责启动和取证；进游戏后的点击、走到指定场景仍需手动完成。

如果加载器开了 dev-scan（见 `install-flow.md`），连"TEF 导入"都省了：每次迭代只要
`build → push → 跑 device-test.ps1`，适合一个人连跑几十轮。

只分诊已有日志：

```powershell
python tools/triage_log.py <logcat.txt> <rustloader.log>
python tools/triage_log.py --strict <...>   # 有 panic/loader 错误时退出码 1
```

## 连接

```powershell
$adb = 'D:/opencode/platform-tools/adb.exe'
& $adb -P 5038 devices -l
```

以上次使用的端口 **5038** 和序列号 **5af8ff1d** 为起点；换机后以
`devices -l` 显示的已授权设备为准。Windows ADB 若报无法打开临时目录里的
`adb.log`，先把本次命令的 `TEMP`/`TMP` 指到可写目录：

```powershell
$env:TEMP = 'D:\opencode\RustLoader\artifacts\adb-temp'
$env:TMP  = $env:TEMP
```

## 安装包推送

统一推到 `/storage/emulated/0/Download/自制loader/`，并在手机上核对哈希：

```powershell
$device = '5af8ff1d'
& $adb -P 5038 -s $device push .\dist\RustLoader-0.1.67-android-arm64.zip /storage/emulated/0/Download/自制loader/
Get-FileHash .\dist\RustLoader-0.1.67-android-arm64.zip -Algorithm SHA256
& $adb -P 5038 -s $device shell "sha256sum '/storage/emulated/0/Download/自制loader/RustLoader-0.1.67-android-arm64.zip'"
```

## 日志

模组日志：

```
/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader/logs/<pkgId>/rustloader.log
```

抓取：

```powershell
$device = '5af8ff1d'
$base = '/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader/logs'
& $adb -P 5038 -s $device shell "cat '$base/zhuxihan123.rustloader.test.api-combat/rustloader.log'"
& $adb -P 5038 -s $device logcat -d -t 12000
```

同时看 TEF 的启动/加载日志，确认实际加载的是哪个 Loader 和模组版本。
同一份日志会累积旧报错，**只看最新复测段**。需要用户用 LogFox 导出时，
先说清要的是 LogFox、TEF 日志还是 `logcat`。

## 自测电池（SELFTEST）

模组可以自己跑断言，把结果写进 `rustloader.log`，这样一次真机测试能顶多次手工点：

```rust
use rustloader_sdk::{log_check, Context};

if log_check!(context, "supports_item", context.supports(Feature::Item)) { /* ... */ }
```

- 日志格式：`SELFTEST case=<名字> status=PASS|FAIL`，最后一行 `SELFTEST SUMMARY passed=N failed=M`。
- 任意 FAIL 时 `init` 应返回 `Err`，加载器会回滚本次注册。
- `tools/triage_log.py --strict` 把 FAIL 判红，`--summary-only` 末尾会带 `selftest_passed` / `selftest_failed`。
- 现成样例：`examples/api-selftest`（六个 case，覆盖能力协商、物品、弹幕、绑定、配方）。
- 真机跑法：安装该示例 → 启动游戏 → `python tools/device-test.ps1 -ModId zhuxihan123.rustloader.test.selftest`。

## 一次测试卡要记录的东西

| 字段 | 说明 |
| --- | --- |
| 机型 / 系统版本 | `adb shell getprop ro.product.model` |
| 游戏版本 | 1.4.6（当前目标） |
| TEFKernel 版本 | 从 TEF 的关于页或启动日志 |
| Loader 版本 / ABI | 日志第一行的 `capabilities: ABI n` |
| 模组包 ID / 版本 | `rustmod.json` |
| 操作步骤 | 复现最短路径 |
| 日志段落 | 只贴最新一段 |
| 预期 vs 实际 | 分开写 |

## 0.1.67 待复测项

| 项目 | 预期 | 排查入口 |
| --- | --- | --- |
| 靛蓝链球 | 长按绕角色旋转，松手朝准心抛出，到尽头或撞墙回收 | `src/player_projectile.rs` 的 `update`/`tile_contact`/`chain_ends`；日志 `Flail started spinning`、`Flail released` |
| 靛蓝回旋镖 | 抛出时手上不再有模型，飞回 | `examples/api-combat/src/lib.rs` 已设 `hide_item`；看 `src/item_combat.rs` 的 `noUseGraphic` |
| 靛蓝光束杖 | 按住可见、耗蓝；中段命中远处敌人持续扣血；松手/缺蓝停止 | `beam_hits`/`beam_draw`；日志 `Player beam started`、`Player beam hit NPC` |
| 靛蓝蓄力杖 | 弹幕停在身前，松手飞出，长按约一秒伤害更高 | 日志 `Charge projectile started`、`Charge projectile released: … ticks, damage …` |

四项已编译、真机表现未确认；复测先抓最新战斗模组日志，再对照 TEF 和
`logcat`。只复现一项就集中修那项。

## 常见失败与含义

| 日志 | 含义 | 处理 |
| --- | --- | --- |
| `kernel lacks required` / `kernel lacks recipe` | 内核没有该导出 | 记录内核版本，这段能力暂时不可用 |
| `missing rust_mod_init` / `missing rust_mod_cleanup` | 符号没导出去 | 检查 `export_mod!`、`no_mangle`、包内 `.so` 是否正确 |
| `api_version` / `INVALID` | 清单 `api_version` 不合法 | 当前 SDK 填 24；旧 SDK 填 2/3 |
| `could not open ...so` | 库路径不对 | 确认 `<private>/lib/lib<name>.android.arm64.so` |
| 初始化失败后配方消失 | 预期行为（事务回滚） | 查失败原因，修好后再测 |
| 游戏闪退 | mod panic 或 ABI 布局不符 | 看 `logcat` 的 panic 栈；确认 SDK/ABI 匹配 |

## 回归清单（发布前）

- [ ] Hello 示例加载并打印初始化日志
- [ ] 失败示例回滚，配方不残留
- [ ] 通用物品：配方、贴图、使用、本地化
- [ ] 战斗包每个武器至少一次命中
- [ ] NPC：召唤、自然生成、血条、掉落
- [ ] 事件与音效：手动 + 自然触发、BGM
- [ ] 退出游戏后禁用模组再进：配方消失、无残留
