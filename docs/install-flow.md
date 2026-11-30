# 安装、更新、卸载：哪些能自动，哪些必须手点

## 为什么不能全自动

TEF 管理器用 `<mods>/zhuxihan123.rustloader/db/*.bin` 维护"已安装清单"，
`enables.txt` 只是启用列表。直接往 `mod/<pkgId>/` 拷文件不会登记，加载器也不扫描这个目录——
它以 db 为准。所以安装的最后一下（点"导入"）必须在 TEF 管理器里完成。

已实测的目录结构：

```
/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader/
├── db/{data.bin,index.bin,meta.bin}      # TEF 的清单（不要手改）
├── enables.txt                            # 启用的包 ID 列表
├── logs/<pkgId>/rustloader.log            # 加载器日志
├── mod/<pkgId>/                            # mod 的文件
└── private/<pkgId>/                        # SDK 给 mod 的私有目录
```

## 安装

```powershell
# 1. 打包（产出 dist/RustLoader-<名字>-android-arm64.zip）
python tools\build-android.ps1

# 2. 校验 + 推到手机（不会导入，只负责放到位）
powershell -ExecutionPolicy Bypass -File tools\push-mod.ps1 dist\RustLoader-<名字>-android-arm64.zip

# 3. 手点：TEF 管理器 -> 模组 -> 导入/安装 -> 选 Download/RustLoader 里的 zip

# 4. 验证：启动游戏并抓日志
python tools\device-test.ps1 -ModId <pkgId>
```

成功的日志应该包含：

```
[INFO] capabilities: ABI 25 (33/33 features)
[INFO] mod initialized: <你的 mod_id>
```

自测包还应有 `SELFTEST SUMMARY passed=6 failed=0`。

## 更新

1. 改版本号：`Info.json` 的 `version` / `versionCode`、`Cargo.toml` 的 `version`。
   先跑 `python tools/check_versions.py`，它会拦住"三个地方不一致"。
2. 重新打包、推送，在 TEF 里对同一个 `pkgId` 再导入一次（覆盖安装）。
3. 版本号没变时，TEF 可能认为"没更新"——这是最常见的"更新无效"原因。

两条配套规则：

- **同一个版本号只对应一份构建。** 改了代码（哪怕只是加日志）再分发，就要加 `versionCode`；否则用户和你自己都无法分辨手机上跑的是哪份。
- 改完 `Cargo.toml` 的 `version` 后先跑一次 `cargo check`（或不带 `--locked` 的 `cargo build`），让 `Cargo.lock` 跟上；`tools/build-android.ps1` 用 `--locked` 构建，直接打包会报 `cannot update the lock file ... because --locked was passed`。

`private/<pkgId>/` 的数据在覆盖安装后是否保留，尚未实测；当前按"保留"处理，实测后在此更新。

## 卸载

在 TEF 管理器里删除/禁用是正路。之后检查残留：

```powershell
$root = "/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader"
adb shell "ls -d $root/mod/<pkgId> $root/private/<pkgId> $root/logs/<pkgId> 2>/dev/null"
adb shell "grep -c <pkgId> $root/enables.txt"
```

要清干净（确认 TEF 里已经删掉之后）：

```powershell
adb shell "rm -rf $root/mod/<pkgId> $root/private/<pkgId> $root/logs/<pkgId>"
```

## 实测：手动放文件不会加载（2026-11-30）

把 `libapi_selftest.android.arm64.so` 放进 `private/<id>/lib/`、把描述文件放进 `mod/<id>`、
再把 `<id>` 追加进 `enables.txt`，启动游戏后：这个 mod **没有日志、没有 SELFTEST 输出**，
加载器完全没碰它。清理后重测，行为一致。

原因：TEFKernel 从 TEF 的 `db/data.bin`（protobuf）读出"要加载哪些 mod"的清单，
再逐个把 `path`（`mod/<id>` 描述文件）、`private_dir` 传给加载器。加载器只打开清单里的项，
不扫描目录。所以：

- 安装 = 让 TEF 导入 zip 并写 db；
- `enables.txt` 只决定"启用/禁用"，不是安装清单；
- 想全自动安装，要么改 TEF 的 db（不碰），要么让加载器支持 opt-in 的开发目录扫描
  （见 `docs/proposal-dev-scan.md`）。

## 验收清单

| 步骤 | 预期 | 不对时先看 |
| --- | --- | --- |
| 打包 | `dist/` 出现 zip，里面含三件套 | `tools/package-android.ps1` 的报错 |
| 推送 | `已推送到: ...` | `adb devices` 是否只有一台 |
| 导入 | TEF 列表出现新模组 | zip 里 `Manifest.json` 的 `parentLoader` |
| 启动 | 日志有 `mod initialized` | `logs/<pkgId>/rustloader.log` 或 logcat |
| 自测（可选） | `SELFTEST SUMMARY passed=N failed=0` | `python tools/triage_log.py --strict <log>` |
| 卸载 | 目录与 enables.txt 都不再有该 ID | 上面的残留检查命令 |

## 失败排查

| 现象 | 常见原因 | 处理 |
| --- | --- | --- |
| 导入成功，游戏里没反应 | zip 内库文件名与 `rustmod.json` 的 `lib_name` 不一致 | 看 zip 里 `Resources/lib/lib*.so` |
| 同上 | `api_version` 比加载器 ABI 新 | `rustmod.json` 改小，或升级加载器 |
| init 失败 | 看 `rustloader.log` 最后一条 ERROR | `docs/errors.md` 的对照表 |
| 覆盖安装没变化 | `versionCode` 没加 | 改版本号，重打包 |
| 卸载后重装读到旧数据 | `private/<pkgId>` 还在 | 上面的清理命令 |

## 自动化边界

- 已自动：构建、打包、三件套校验、`adb push`、抓日志、分诊、失败截图。
- 只能手点：TEF 里的"导入"（正式安装）。
- 开发期可以全自动：加载器支持 opt-in 的 dev-scan（见下），把包放进加载器自己的目录、在 `dev-scan` 里列一行，启动即加载。适合反复迭代，不适合交付给玩家。
- 如果以后 TEF 提供 intent/CLI，`push-mod.ps1` 可以在 push 之后直接触发导入，正式安装也能一条命令。

## 开发期安装：dev-scan（实验性）

前提：设备上的加载器已经是带 dev-scan 的版本（0.1.67 之后）。

设 `<mods>` = `/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods`。

1. 建开关文件 `<mods>/zhuxihan123.rustloader/dev-scan`，一行一个包 ID：

   ```
   zhuxihan123.rustloader.test.selftest
   ```

   空行和 `#` 注释会被忽略；只加载这里**明确列出**的包。

2. 按 TEF 的目录布局放文件：

   - `<mods>/zhuxihan123.rustloader/private/<pkgId>/lib/lib<lib_name>.android.arm64.so`
   - `<mods>/zhuxihan123.rustloader/mod/<pkgId>`：内容就是 zip 里的 `rustmod.json`

3. 启动游戏。加载器日志里出现 `dev-scan: N mod(s) loaded`；该 mod 的
   `logs/<pkgId>/rustloader.log` 里出现注册/SELFTEST 输出即成功。

4. 关闭：删掉 `dev-scan` 里那一行（或整个文件），重启游戏，开发包不再加载。

边界：

- TEF 已启用的同 ID 会跳过，不会加载两次；
- 不写 TEF 的 db，TEF 管理器里也不会显示这些包；
- 开关文件不存在时，行为和普通安装完全一致；
- 开发包初始化失败时会走与普通加载相同的回滚（注销物品/弹幕/NPC/音效/事件）；
  如果内核拒绝注销，日志写 `cleanup incomplete (<类别>)`，原生库保留、下一轮只
  重试注销，同一个 ID 在清理完成前不会被再次加载；
- 已知限制（明确不承诺）：不读 TEF 的 db，无法区分"被 TEF 禁用的旧包"与
  "从未导入的新包"。若把已被 TEF 禁用的包 ID 留在 `dev-scan` 清单里，它会被
  重新加载——规避办法是禁用某包时把它也从清单里删掉，开发包用独立 ID。

四类真机记录（`docs/status.json` 的 `install-flow` 也按这四种情况看）：

| 情况 | 预期 |
| --- | --- |
| 关闭开关 | 开发包不初始化；日志只有 `rustloader ... starting` |
| 只有开发包 | 初始化一次，`dev-scan: 1/1 mod(s) loaded` |
| TEF 已启用同 ID | 不重复初始化（`mods.contains_key` 跳过） |
| TEF 已禁用同 ID | 仍会被 dev-scan 加载——已知限制，不当成"禁用保护" |
