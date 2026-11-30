# 排障

真机上一个 mod 行为不对时，最贵的错误不是改错代码，是**在错的假设上改代码**。
这份文档是一套固定流程：先用日志确认"哪一版、哪个对象、走了哪条路径"，再动手。

## 四句话原则

1. **先有一个具体问题**：不是"链球怪怪的"，而是"0.1.75 上，地表扔出→按住→落地→再按 2 秒，弹幕还在不在"。
   问题写不出来，说明还不知道要看什么。
2. **一份日志只能回答一个问题**。日志是追加的，同一份文件里混着好几个版本、几十次启动；
   不切段就等于把几场战斗的数据混成一场。
3. **某条日志没出现，只说明那个打点没被观测到**，不能证明"这里没发生"。
   弹幕消失而我们的 `kill` 没打日志，恰恰说明是别人杀的——这就是链球那次的转折点。
4. **追到副作用发生处**：物品发射 → 弹幕 AI → 位移与地形碰撞 → 伤害/寿命 → 销毁。
   PC 源码看**行为**，PE dump 核实**签名**，手机日志确认**实机走的哪条路**。三者缺一，结论都只是猜测。

## 三条命令

```bash
# 1. 分类扫描：一次看编译、加载、注册、自测、崩溃五类信号
python tools/mod_diagnose.py build.log
python tools/mod_diagnose.py failed.log --baseline success.log --match "recipe" --source .
python tools/mod_diagnose.py loader.log tef.log logcat.txt --regex "shop|purchase" --source . --source-key set_town_shop

# 2. 行为时间线：一次复现里每个状态转移落在源码哪个函数
python tools/combat_trace.py rustloader.log --focus flail
python tools/combat_trace.py rustloader.log --focus flail --from-line 319 --to-line 333

# 3. 结论分诊：panic / loader 错误 / 自测失败判红
python tools/triage_log.py --strict rustloader.log
```

`mod_diagnose` 是通用的（任何 mod、任何阶段）；`combat_trace` 只认战斗那几个 marker（链球/蓄力/光束），
但它的形态值得抄：**每个 marker 对应一个源码函数和一次状态转移**。

`mod_diagnose` 的 `--baseline` 用来做同动作、同长度的对照：一次失败日志 vs 一次成功日志，
同一类信号计数从 1 变 3 才是线索；只看绝对数量没意义。

`--from-line` / `--to-line` 对**每份输入**都生效，所以行号窗口只给单个复现日志；
顺手多塞一个 build.log 时，它会提示"只有 N 行，起始行超出范围"，而不是假装没有匹配。

## 证据清单：先定版本和对象

`mod_diagnose.py` 的 `--version` / `--object` / `--expect` 把"一次复现"钉死：

```bash
python -X utf8 tools/mod_diagnose.py combat.log \
  --version "Loader 0.1.77 / api-combat 0.1.2" \
  --object "Boomerang id=41 slot=7" \
  --from-line 120 --to-line 180 \
  --expect "Boomerang thrown" --expect "Boomerang returning"
```

它会打印 `版本：… | 对象：…`，再逐条给出 `已记录：X（N 行）` 或
`未观测：X（不能据此判断该分支未执行）`。缺 version / object / to-line 时会提醒
"证据范围未定全"。

0.1.77 起，加载器主动销毁弹幕前都会写一行：

```
[INFO] Boomerang kill: id=41 slot=7 timeLeft=180 reason=boomerang returned
```

`on_kill` 回调也带同一个 `id/slot`。两者对不上的那次，就是引擎杀的。

## 切段：启动标记

0.1.76 起，加载器在每个进程的第一次 `load_mod` 往日志写一行：

```
[INFO] rustloader 0.1.76 (ABI 24) starting
```

`combat_trace.py` 自动从**最后一个**启动标记开始读。日志里没有这一行时，它只给警告，
要求你用 `--from-line` 手工限定窗口——因为老日志里的"落地就没"很可能是另一个版本的行为。

## 判断要写成能证伪的形式

改代码前先把这一段写下来（写在 issue、提交信息或 handoff 里都行）：

```
观察到的事实：0.1.74 落地后弹幕消失，但 Flail on_kill 没有输出。
推测分支：A 我们的 state 2 kill 掉了；B 引擎通用碰撞在回调外销毁。
能证伪 B 的日志：若 B 成立，on_kill 应该在消失时触发（钩子在引擎销毁路径上）。
改动：关掉引擎碰撞、自己算 TileCollision。
验收：落地后按住 2 秒，实例仍在；松手才进入抽回；销毁时有 on_kill。
```

一轮改了两个问题就写两段验收，不要合并成"现在好了"。

## 常见误判

| 现象 | 错误结论 | 实际 |
| --- | --- | --- |
| 我们的 `kill()` 没打日志，弹幕没了 | "不是我们杀的，是引擎的锅"——对了一半 | 引擎确实杀了，但**原因**是我们把 `tileCollide` 留给了引擎，通用碰撞在 Rust 回调之外生效 |
| 日志里 72 次"开始旋转" | "玩家转了 72 次" | 每次按住都会发射一个新的链球弹幕，一个实例被拆成 72 段 |
| 改完 Rust 侧的 `tile_contact` 就好了 | 落地不再被杀 | 引擎的通用碰撞不看 Rust 回调，必须把碰撞从引擎手里拿回来 |
| 在 `Player.cs` 里 grep `aiStyle == 15` 找不到 | "这个版本没有这条逻辑" | 逻辑在 `Projectile.cs` 的 AI 分派里；grep 只证明你搜的地方没有 |

## 案例：链球（0.1.71 → 0.1.75）

1. **0.1.71**：把 vanilla case 1 的 `controlUseItem → ai[0]=6` 读成"再按就收回"，
   结果按住变成倒飞。教训：vanilla 的状态机要按 `ai[0]` 的**状态**读，不能按单个 `if` 读。
2. **0.1.72–0.1.74**：补了 state 6 悬挂、续 lifetime、把 `tile_contact` 只留给回旋镖。
   真机仍然"落地就没"。
3. **转折**：拉日志发现每次按住都新生成一个弹幕，旧弹幕消失时**没有任何我们的打点**。
   按第 3 条原则，这说明销毁发生在我们的回调之外。
4. **0.1.75**：链球 `tileCollide = false`，位移改由 `Terraria.Collision.TileCollision` 自己算；
   `Player.ItemCheck_Shoot` 钩子拦住"同种链球还活着时再发射"；注册 `on_kill` 打印 slot/state/timeLeft。
5. **验收**：`combat_trace --from-line 319` 看到三次完整生命周期
   `started spinning → released → held → landed → retracting → on_kill(state 4)`。

## 相关

- 能力与报错对照：[errors.md](errors.md)
- 真机一键测试：[device-testing.md](device-testing.md)
- 安装与更新：[install-flow.md](install-flow.md)
