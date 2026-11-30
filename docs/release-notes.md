# 测试版发布说明（0.1.86）

这是 RustLoader 的**第一个对外测试版**。目标不是"功能齐全"，而是：装上去能跑、
出问题能自己定位、坏了一条能退回上一条。逐条变更见 `CHANGELOG.md`，这里只写
测试者需要知道的。

- 产物：`RustLoader-0.1.86-android-arm64.zip`
- `version` 0.1.86 / `versionCode` 86 / `minVersion` 1.4.6 / 宿主 ABI 上限 25
- 平台：Android arm64（单机）
- 兼容：既有模组发布包无需为了本次更新重编，前提是其清单 ABI 与自身使用的接口一致（清单里声明的 ABI 会原样
  协商给 mod，宿主上限 25；清单 ABI > 25 在开库前被拒）

## 安装

1. 把 zip 放到手机后，用 TEF 管理器导入（菜单里的"导入 mod"），和其它 mod 一样。
2. 覆盖安装即可升版本；不需要先卸载。**不要**手动往 `mods/` 里放文件——清单在
   TEF 的数据库里，手放不会被加载（见 `docs/install-flow.md`）。
3. 装完进一次游戏，让加载器写启动行。

## 装完先确认这三行

日志在
`/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader/logs/<包名>/rustloader.log`
（加载器自身日志在 `.../mods/zhuxihan123.rustloader/logs/rustloader.log`）。

| 期望 | 说明 |
| --- | --- |
| `rustloader 0.1.86 (ABI 25) starting` | 版本与 ABI 协商的锚点；每次装载写一行 |
| `dev-scan: N/M mod(s) loaded` | 只有开过 dev-scan 才有 |
| 没有 `init failed` / `cleanup incomplete` | 有的话按 `docs/troubleshooting.md` 抓版本行+复现动作 |

## 这一版能做什么

按能力分四组，完整清单见 `docs/capabilities.md`（带每项所需 ABI）：

- **物品**：自定义贴图/工具/武器/弹药/饰品/盔甲/配方；短剑、飞刀、投掷物、光束；
  自定义弹幕（自算地形碰撞、多发扇形、回旋镖）、命中与销毁回调。
- **NPC**：普通怪、史莱姆、Boss（多段身体、激光、冲刺、独立可伤部位、血条）、
  城镇 NPC（对话、到访条件、商店、偏好）、召唤物（同类型全局唯一、真实消耗）。
- **世界**：世界事件（规则/结束条件/HUD 图标/音乐）、自定义音效。
- **作者侧**：结构化 `ModError` + `Feature` 能力协商、`mod.toml` 声明式内容
  （`tools/modc.py`）、`log_check!` 自测电池、`triage_log.py` / `combat_trace.py`
  日志解读、`check_abi.py` 清单 ABI 校验、`newmod.py` 一键模板。

## 请重点验的六条（每条都有对应日志）

| 动作 | 期望 |
| --- | --- |
| 召唤同一个 NPC 两次 | 第二次 `NPC summon skipped: type N already alive`，且**不扣**物品 |
| 召唤成功一次 | `Summon item used: stack 1 -> 0, itemTime <t>/<max>` |
| 看召唤物提示条 | `Summon item defaults: prefix <旧> -> 0, rare <旧> -> 1`，词缀消失 |
| 用一把自定义短剑 | 手臂持握（不是挥砍）；贴图 32×32 时长度接近原版 |
| 用可叠加投掷物 | `Item <名字>: consumed, stack N -> N-1` |
| 链球 | 扔出→按住悬挂→落地留在地上→松手抽回→`on_kill: state 4` |

链球/回旋镖的完整动作脚本与预期标记见 `docs/weapon-retest.md`。

## 已知问题（不是"待反馈"，是已经知道）

1. **短剑长度取决于贴图**：判定框宽度取自贴图帧宽，16×16 的短剑只有原版一半。
   0.1.84 起注册时打 WARN 提醒，但不会替你改贴图。动作姿态与原版仍可能有细微差别
   （只对齐了 `holdStyle`，没有逐帧复刻）。
2. **召唤物词缀**：已显式清零 `prefix/rare/scale` 并打日志；真机上是否彻底消失
   还没确认。若仍出现，请截图 + 贴 `Summon item defaults` 那行。
3. **联机**：不支持，明确后置（先单机稳定）。
4. **内核缺口**：原版掉落表（概率/条件/专家模式）与把条目加进原版 NPC 商店——
   TEFKernel 没导出这些，加载器侧做不了；mod 遇到会拿到 `Unsupported` 或安全退出，
   不崩游戏。NPC 阶段切换与事件开始条件已经支持（`set_npc_action` 自驱 /
   `EventRules.can_start`）。
5. **dev-scan 与 TEF 禁用冲突**：同一个包 ID 在 TEF 里被禁用、又写进 dev-scan 时，
   仍会按 dev-scan 加载。这是已知限制，不要同时用。
6. **覆盖安装/失败回滚**：回滚与隔离区逻辑已按日志验证过主要路径，但"新版覆盖旧版"
   与"失败后完全干净"还没有一次完整的真机回合。
7. **装错版本只在开库前拦**：清单 ABI 大于宿主时拒绝加载并写日志，不会崩游戏，
   但同一世界里的其它 mod 不受影响。

## 出问题怎么反馈

1. 先记下**版本行**（`rustloader 0.1.86 (ABI 25) starting`）和**你做了什么**。
2. 附上三样：该 mod 的 `rustloader.log`、加载器自己的 `rustloader.log`、`logcat`
   里搜 `RustLoader` 的片段。
3. 一条日志没出现不等于没发生——只说明那条打点没被走到。先看 `docs/troubleshooting.md`
   的"三步定位"，再决定改哪里。

## 回退

装上上一版 zip 即可，mod 不用动（ABI 只追加、SDK 只加不删，见
`docs/compatibility.md`）。回退后如果某个 mod 报
`requires RustLoader SDK ABI N, but the host provides ABI M`，说明它用了新版能力，
需要一起回退到匹配的 mod 版本。
