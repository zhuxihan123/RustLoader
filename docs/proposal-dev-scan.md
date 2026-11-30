# 提议：加载器支持 opt-in 的开发目录扫描（dev-scan）

状态：提案，未实现。默认关闭，不影响现有安装路径与 ABI。

## 为什么

真机安装必须走 TEF 管理器 UI 导入（清单在 `db/data.bin`，手动放文件不生效，已实测）。
结果是每次验证一个新包都要人手点一次，`tools/device-test.ps1` 的自动化闭环断在这里。

如果加载器能直接加载"已经放进目录里的包"，就能做到：

```
build -> package -> adb push -> 启动游戏 -> 抓日志 -> 分诊
```

全程无人值守，AI 一晚上能自己跑几十轮。

## 方案 A（推荐）：加载器扫描自己的目录

开关是一个文件（存在即启用），放在加载器自己的目录下：

```
<mods_root>/zhuxihan123.rustloader/dev-scan
```

启用后，启动时在 TEF 给的清单之外，额外扫描：

```
<mods_root>/zhuxihan123.rustloader/mod/<pkgId>          # 描述文件（JSON）
<mods_root>/zhuxihan123.rustloader/private/<pkgId>/lib/  # 实际 .so
```

对每个不在清单里的 id，用同样的结构（path / private_dir / logs_dir）走 `open_mod`。
规则：

- 去重：id 已在 TEF 清单里就跳过，避免加载两次。
- 单个失败只写日志，不中断其它 mod。
- 关闭开关后行为与现在完全一致。
- 不改 ABI、不改 `mod.toml`、不改 TEF 的 db。

代价：TEF 管理器 UI 里不会显示这些 mod（它是 db 驱动的），所以只用于开发/测试，
文档里要写清楚"正式安装仍然走 TEF 导入"。

## 方案 B：等 TEF 提供 CLI / intent

如果 TEF 接受 `adb shell am start ...` 的导入 intent，`push-mod.ps1` 就能直接触发导入，
一样能全自动，而且 db 状态正确。缺点：依赖上游，不知道什么时候有。

## 方案 C：不装到手机，用离线模拟器验证

编译期 + 桩内核验证，能挡住大多数加载/注册/闸门错误，但挡不住"真机上 .so 能不能加载"。
定位是补充，不是替代。

## 需要先确认的事

1. 内核是否也维护"已加载列表"：如果内核自己也扫描，双层扫描可能重复。
2. 重复 id 的行为：TEF 清单 + dev-scan 同时命中时，必须只加载一次。
3. TEF 写 db 时会不会清理"它不认识的项"：如果会，dev-scan 与 UI 会互相打架，
   那就只能纯开发模式使用（不改 db）。
4. `private/<pkgId>/lib` 是否会被 TEF 的"清理缓存"删掉。

## 验收

- 手动放 3 个文件（描述文件 + `.so` + 开关），启动后日志出现 `SELFTEST SUMMARY passed=N failed=0`；
- 删除这些文件，下次启动不再加载；
- 关闭开关，原有 TEF 安装的 mod 行为不变。
