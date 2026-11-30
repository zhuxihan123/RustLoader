# 三把武器的复测脚本与预期日志

这份文档给"一次导入、一次会话测完"用：每把武器都有固定的动作、预期出现的
日志标记、以及失败时该看哪里。日志全部来自 `examples/api-combat`（包 ID
`zhuxihan123.rustloader.test.api-combat`）。

先决条件：加载器 0.1.77 或更新；进入世界后先看日志第一行
`rustloader 0.1.77 (ABI 25) starting`，确认版本，再开始动作。

## 0. 取日志

```powershell
$adb = "D:/opencode/platform-tools/adb.exe"
$pkg = "zhuxihan123.rustloader.test.api-combat"
& $adb -P 5038 -s 5af8ff1d shell "cat '/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader/logs/$pkg/rustloader.log'" > combat.log
```

看时间线（自动从最后一个启动标记切段）：

```powershell
python -X utf8 tools/combat_trace.py combat.log --focus boomerang
python -X utf8 tools/combat_trace.py combat.log --focus flail
python -X utf8 tools/combat_trace.py combat.log --focus charge
python -X utf8 tools/combat_trace.py combat.log --focus beam
```

每行都带 `id=<identity> slot=<槽位>`，同一次投掷的生成、碰撞、销毁应该能对上
同一个 `id`。对不上就说明中间被引擎换掉了或日志窗口混了别的版本。

## 1. 回旋镖：靛蓝回旋镖（`IndigoDisc`）

**动作**：站在平地上，朝右按一次使用。等它飞出去再回来。

**预期标记顺序**（同一 `id`）：

1. `Boomerang thrown id=.. slot=..` —— 抛出（一次三发，应该出现三行）
2. 到射程后 `Boomerang returning id=.. slot=..` —— 开始回收
3. 回到玩家身边 `Boomerang on_kill: id=.. slot=.. state 2.0, timeLeft ..`，
   或者 `Boomerang kill: id=.. slot=.. timeLeft=.. reason=boomerang returned`

**碰到方块**：应该出现 `Boomerang bounced id=.. slot=..`，然后 `Boomerang returning`。

**失败判读**：

| 现象 | 先查 |
| --- | --- |
| 只抛出 1 发 | `burst: projectile source unavailable` / `burst: NewProjectile failed` 是否出现 |
| 抛三次回收次数少 | `combat_trace.py --focus boomerang` 会提示"有弹幕没走到回收就消失了"；对照最后一条 `kill:` 的 reason |
| 完全没有 `on_kill` | 回调没装上，查加载器日志里有没有注册失败 |

## 2. 光束杖：靛蓝光束杖（`IndigoBeam`）

**动作**：按住使用，把光束扫过一个敌人，松手。

**预期标记**：`Player beam started` → 命中时 `Player beam hit NPC` → 松手后
`Beam kill: .. reason=beam not held`（或蓝耗尽 `reason=beam out of mana`）。

## 3. 蓄力杖：靛蓝蓄力杖（`IndigoCharge`）

**动作**：按住 2 秒再松手，看弹幕是否变大变快。

**预期标记**：`Charge projectile started` → 松手
`Charge projectile released: <n> ticks, damage <d>` → 命中/超时后
`Charge on_kill` 或 `Charge kill: .. reason=..`。

## 4. 链球（回归验证）

0.1.75 已确认修好，每次改完别的东西时顺手复测一次：

**动作**：朝右扔出 → 立刻再按住 → 让球落到地上 → 继续按 2 秒 → 松手。

**预期**：`Flail started spinning` → `Flail released` → `Flail held` →
`Flail landed: suspended projectile retained` → `Flail retracting` →
`Flail on_kill ... state 4.0, timeLeft 0`。

## 5. 报告格式

测完按这个格式回话就够定位问题了：

```
版本：Loader 0.1.77 / api-combat 0.1.2
窗口：combat.log 行 120–180
对象：Boomerang id=41 slot=7
动作：平地朝右扔出，等回收
观察：抛出 3、回收 1；id=43 没有 returning，最后一行是 "Boomerang kill: ... reason=boomerang out of range"
```
