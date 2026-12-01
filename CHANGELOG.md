# 更新日志

本项目的版本号在 `Cargo.toml`、`Info.json`、`README.md` 三处保持一致，由
`python tools/check_versions.py` 校验。破坏性变更遵循 `docs/compatibility.md`
的冻结规则：ABI 只追加、SDK 只加不删。

## 0.1.165（实验构建，2026-12-01）

- probe：原生"模组设置"条目在 0.1.164（九参 `GUITransactionButton$$Draw`）下仍崩，
  日志显示调用未返回（`native entry draw rc=` 从未出现）。本轮转为只取证、不调用：
  预钩该 Draw 抓取游戏亲手传入的 layout 指针，与 `_items` 借用元素对比，
  并 dump 两者的原始字段（+16…+284）与 Location，用于判定借用对象是否为空壳。

## 0.1.107（实验构建，2026-12-01）

- 触摸接管：暂停菜单绘制前（prefix）判断这次按下是否落在我们的第 7 行或面板内，
  是则在原版处理之前把 `Main.mouseLeft` 置 false，原版按钮（含「保存并离开」）收不到这次点击；
  我们自己的命中用同一帧捕获的坐标与按下状态，不再读被清掉的值。
- 第 7 行命中框改成和绘制完全同一个矩形（26% × 6%，y=76%），整行可点。
- 每次按下记录一行 `menu_press x=.. y=.. entry=.. back=..`，首次绘制记录 `menu_layout`，
  便于把渲染坐标和触摸坐标对齐核对。

## 0.1.108（实验构建，2026-12-01）

- 把第 7 行的位置和尺寸改回 0.1.106 的样子（宽 27%、高 10%、y=83%）；0.1.107 里改成
  26%×6%@76% 是多余的改动，视觉上反而更挤。

## 未发布

### 配置控件声明

- `config.json` 支持可选的 `control` 字段：bool 用 `checkbox`/`switch`/`segmented`，
  int 用 `stepper`/`slider`/`keypad`（可组合），enum 用 `cycle`/`dropdown`/`segmented`；
  不写就用默认组合。控件名未知报 `unknown_control`，控件与类型不匹配报 `type_mismatch`。
- 游戏内的模组设置面板按作者声明的控件显示：只声明 `keypad` 的项不再画滑条，
  只声明 `stepper` 的项不再画滑条。
- 新增 `docs/config.md`：声明格式、`control` 取值表、生效值与读取规则。

### 仓库（不影响加载器行为）

- 补齐开源发布需要的东西：`ROADMAP.md`、`CONTRIBUTING.md`、`SECURITY.md`、
  `CODE_OF_CONDUCT.md`、`.gitattributes`、`.editorconfig`，以及 GitHub 的
  issue/PR 模板。
- CI 扩成三组：Rust（fmt / clippy `-D warnings` / check / SDK 单测）、
  文档与工具（能力表、版本一致性、清单 ABI、链接、全部 `tools/test_*.py`）、
  PowerShell 脚本解析。tag `v*` 时 `release.yml` 会用 CHANGELOG 对应小节建草稿 Release。
- 新增 `tools/release.ps1`（一条命令：门禁 → 构建 → 产物 + SHA256 + 发布说明）、
  `tools/check_links.py`、`tools/changelog_section.py`，以及 `docs/releasing.md`。
- clippy 清零：修掉 170+ 条 lint；`static_mut_refs` 作为已登记债务在 `src/lib.rs`
  显式 allow，并写进 `ROADMAP.md`。
- 文档去本地化：不再写死 adb 路径、端口和机器序列号；`tools/device-test.ps1`、
  `tools/push-mod.ps1` 默认用 PATH 上的 `adb`，`-Adb`/`-Port` 都可覆盖。
- 删除内部交接文件 `接力棒.md`，其公开部分改写进 `ROADMAP.md`。

## 0.1.103（实验构建，2026-12-01）

- 修「面板开着退出世界后闪退」：世界卸载会把 GraphicsDevice 连同贴图一起换掉，
  我们缓存的菜单（贴图、绘制委托）全部失效。现在进入主菜单或 `ShutdownUI` 时
  清空菜单状态（`menu_reset`），下次打开暂停菜单再按当前设备重建。

## 0.1.102（实验构建，2026-12-01）

- 修「暂停菜单第 7 行退出重进世界后消失、偶尔闪退」：我们创建的 Texture2D 是托管对象，
  之前没有 GC root，进出世界的 GC 会把它们回收掉，之后再画就是悬空句柄（SEGV_ACCERR）。
  现在四张基础贴图和按尺寸重建的行贴图都调 `patchlib_object_root` 保活。

## 0.1.101（实验构建，2026-12-01）

- 第 7 行改成运行时生成的圆角贴图：4 角按半径裁切、外圈 3px 浅蓝边、面内自上而下加亮，
  模拟原版按钮的浮雕感（尺寸随屏幕算，换分辨率会重建）。
- 不再用「矩形叠矩形」的假描边。

## 0.1.100（实验构建，2026-12-01）

- 第 7 行外观按原版按钮改：外圈浅蓝描边 + 内层深蓝面（都是烘焙贴图，不依赖色调参数），
  文字改用 0.5/0.5 锚点居中对齐，左侧齿轮图标按行高 3/4 绘制。

## 0.1.99（实验构建，2026-12-01）

- 真机上我们画的所有矩形都是橙红色：`SpriteBatch.Draw` 的色调参数没有到达被调方。
  本版把行底色（深蓝 20/40/90）和面板底色（10/18/40）直接烘焙进 1x1 贴图，
  绘制时传白色，颜色不再依赖那个参数。
- 齿轮图标改成钢灰色写进像素并直接绘制；文字改回 0.5/0.5 锚点居中。
- 行整体上移到 77%–84%，避免落在面板外（点面板外会被原版当成"点外面"关菜单）。

## 0.1.98（实验构建，2026-12-01）

- 第 7 行画出来了（0.1.97 真机确认）。本版只调外观：
  行宽收到屏幕 27%、高度按原版按钮比例、整体下移到 83%，
  左侧加了一个 16x16 齿轮图标（4 倍放大），文字放大到 1.3 并对齐行中心。

## 0.1.97 / 0.1.96（实验构建，2026-12-01）

- 0.1.96 在 `menu: taking native pointers` 之后段错误（不是 panic）：嫌疑是两次
  `method_get_pointer` 或 `Texture2D` 创建，模组加载阶段还没有 GraphicsDevice。
- 0.1.97 把菜单初始化推迟到**第一次绘制暂停菜单**时执行，并在指针/贴图两步之间
  补了地址日志；菜单初始化失败只写日志，不影响暂停菜单本身。

## 0.1.95（实验构建，2026-12-01）

- 0.1.94 在解析完屏幕/鼠标后仍然崩溃：给菜单安装的每一步都加了阶段日志，
  并装了 panic hook，Rust panic 会先在 logcat 里打一行 `PROBE PANIC: ...`。

## 0.1.94（实验构建，2026-12-01）

- 修 0.1.93 第 7 行画不出来的原因：`screenWidth` / `screenHeight` / `mouseX` /
  `mouseY` / `mouseLeft` 在原版 PE 里是静态自动属性，没有可读的同名字段，
  加载器改为回退调用静态 getter（`get_screenWidth` 等）；首次绘制时把
  解析到的屏幕尺寸写进 `probe.log`（`menu_first_draw_宽x高`）。
- 屏幕尺寸/鼠标取不到时仍然只写日志、不画，不碰原版菜单。

## 0.1.93（实验构建，2026-12-01）

- 暂停菜单原型：在 `GUISettingsPauseMenu.Draw` 之后画第 7 行"模组设置"，
  点开是一个覆盖全屏的示例面板（标题、说明、返回按钮），返回后回到原版暂停菜单。
  绘制走 `SpriteBatch.Draw(Texture2D, Rectangle, Color)` 与
  `Utils.DrawBorderString` 的本地方法指针，全部按参数名/参数个数解析，
  解析失败只写日志、不画，避免拿错重载。
- 鼠标位置与左键状态按 `mouseX` / `mouseY` / `mouseLeft` 三个字段读取，
  取不到字段名时回退到 `<name>k__BackingField`；仍取不到就只画不响应点击。

## 0.1.92（实验构建，2026-12-01）

- 修复 0.1.88–0.1.90 启动即崩溃：探针用空实例调用了 `Main.ingameOptionsWindow`
  的静态 getter，Rust panic 在展开时踩空函数指针，导致游戏在启动阶段直接
  `SIGSEGV`，所有模组与材质包都不加载。现在不再调用该 getter，窗口开关只靠
  `set_ingameOptionsWindow` 的 postfix 记录。
- 探针改为把安装阶段写进加载器自己的 `rustloader.log`（`probe: install_once reached`
  / `probe.log opened` / `install finished hooks=[...]`），失败不再是静默返回。
- 新增关闭路径观测：挂 `GUISettings.ShutdownUI`，并把
  `Main.DrawInterface_11_IngameOptionsMenu` 的每次调用都记录（上限 6000 行），
  用于对齐打开 → 关闭 → 再打开的时序。
- 资产源扫描不再只试 `List<T>` 布局：`list_get_array` 返回空之后，继续把
  `_sources` 本身按数组读取，记录长度与每项指针；长度超出 0–64 就记为
  `assets_array_len_out_of_range` 并停止，不按偏移猜。

## 0.1.89（实验构建，2026-12-01）

- 探针拆成编译期特性：默认发布包不带 `probe.rs`，只有
  `powershell -File tools/build-android.ps1 -Probe` 才编进去，避免实验入口混进正式包。
- 探针新增一次只读资产仓库扫描：`Main.Assets` → `AssetRepository._sources`，
  只记录源个数与对象指针，任何一步取不到就停，不按偏移猜。
- 为只读扫描把 `patchlib_list_get_array` 提到 `pub(super)` 复用，没有新增内核符号。

## 0.1.86（2026-12-01）

- 城镇 NPC 建立实例时补登记图鉴标识，覆盖自然生成等路径。
- 绘制住房旗帜前校验自定义头像，贴图失效时临时使用原版头像并重新准备贴图。

## 0.1.85（公开测试候选，2026-12-01）

- 恢复原版选弹对自定义弹药的堆叠扣除。手持药剂与投掷物仍由既有使用回调扣除。
- 按 PE 字段宽度写入短剑的持握姿势，避免同一写入覆盖使用动作等相邻字段。
- 发布包在独立暂存目录生成，验证 Loader 包内版本后才生成校验和。手动发布流程要求指定已有版本 tag。

## 0.1.84（第一个测试版，2026-11-30）

本版是把 0.1.71–0.1.83 的全部改动合并后的第一个可分发测试版：链球/回旋镖行为、
弹幕自算碰撞、结构化错误与能力协商、回滚与隔离区、dev-scan、声明的 ABI 回归热修、
召唤物去重与消耗、短剑持握、以及作者侧工具（`modc`、`check_abi`、`triage_log`）。
面向测试者的说明（装什么、怎么验、已知问题）见 `docs/release-notes.md`。

### 新增
- **召唤物消耗改为加载器自己扣（0.1.83）**：0.1.82 给召唤物品标
  `consumable = true` 之后仍然不消耗——原版 `Player.ItemCheck` 的扣物品分支要求
  `itemTime == itemTimeMax`，自定义物品的使用不走那段流程，所以永远不满足。现在
  改由召唤回调自己扣 `stack`，扣到 0 时仿 `Item.TurnToAir` 把 `type` 与 `prefix`
  清零，并写 `Summon item used: stack <前> -> <后>, itemTime <n>/<max>, itemAnimation <n>`
  （这三个数是为了确认原版分支到底有没有跑）。同时把 `consumable` 置回 false，
  避免以后原版分支真的跑起来时扣两次。
- **召唤物品清掉继承来的词缀/稀有度（0.1.83）**：内核自定义物品是从模板建的，
  没被显式写过的字段会保留模板值，表现就是召唤物上冒出莫名其妙的词缀/颜色。
  现在 `item_defaults` 显式把 `prefix = 0`、`rare = 1`、`scale = 1`，并写一行
  `Summon item defaults: prefix <旧> -> 0, rare <旧> -> 1, scale <旧> -> 1`。
- **所有 `consumable` 物品改由加载器扣（0.1.83）**：同一个坑，`register_item`
  注册的可堆叠消耗品（飞刀、投掷物、自定义药水）也不能指望原版
  `Player.ItemCheck` 的扣物品分支——它要求 `itemTime == itemTimeMax`，而自定义
  物品的使用由内核回调驱动，那段永远不满足。现在 `used()` 回调里自己扣 `stack`，
  扣到 0 时把 `type`/`prefix` 清零，并写 `Item <名字>: consumed, stack <前> -> <后>`；
  `consumable` 字段同时置 false，避免原版分支真的跑起来时扣两次。
- **短剑贴图过小时注册期告警（0.1.84）**：近战判定框宽度取自贴图帧宽
  （`Player.ItemCheck_GetMeleeHitbox`），原版短剑贴图 32×32；`useStyle = 3` 的
  自定义物品用 16×16 贴图时判定长度只有原版一半，表现是"扎不到"。加载器不改数据，
  只在注册时打一条 WARN：`Item <名字>: shortsword art is 16x16 ... reach will be short`。
- **`tools/check_abi.py`：清单 ABI 与代码所需能力一致性检查（0.1.84）**：从 SDK
  源码解析 `Feature::required_abi` 与 `Context` 方法的 `require` 门，扫描 mod 源码里
  的调用，若 `rustmod.json` 的 `api_version` 低于代码所需 ABI 就报错——这正是之前
  "清单写 4、代码调 ABI 24 能力" 那类假故障的来源。已接入 `tools/check.ps1`。
- **短剑照原版补 `holdStyle`（0.1.83）**：原版短剑（Item 946/4707）是
  `useStyle = 3` + `holdStyle = 2` + `useAnimation = 22` + `useTime = 22` +
  `knockBack = 5`；我们之前只设了 `useStyle`，缺少持握姿势，动作按普通挥砍播。
  现在 `useStyle == 3` 时加载器自动补 `holdStyle = 2`（不改 SDK，不动 ABI）。
- **召唤物去重 + 消耗（0.1.82）**：召唤物品（`register_npc`/`register_slime` 内部
  私造的召唤道具）现在按 `CountNPCS(id) >= 1` 去重——同类型 NPC 世界中已存活时
  直接跳过召唤、不消耗物品，并写 `NPC summon skipped: type <id> already alive`；
  召唤物品同时标 `consumable = true`，召唤成功后正常消耗。之前 boss 与城镇 NPC
  都能重复召唤出多个、且召唤物从不消耗。
- **dev-scan（实验性，opt-in）**：开发期目录扫描，让 mod 在改完后不用走 TEF
  管理器导入也能加载。默认关闭，开关是 `<mods>/zhuxihan123.rustloader/dev-scan`
  （一行一个包 ID）。详见 `docs/install-flow.md`。
- **自测电池**：SDK 新增 `log_check!` 宏，mod 自己跑用例并打印
  `SELFTEST case=... status=PASS|FAIL` 与 `SELFTEST SUMMARY passed=N failed=M`；
  `tools/triage_log.py` 会识别并单独统计。样例见 `examples/api-selftest`。
- **声明式 mod（第一批）**：`tools/modc.py` 把 `mod.toml` 编译成 Rust 代码，
  支持物品 + 武器 + 自定义弹幕 + 配方。详见 `docs/declarative-toml.md`。
- **一键工具链**：`tools/newmod.py`（生成 mod 骨架）、
  `tools/device-test.ps1`（一键真机测试）、`tools/push-mod.ps1`（推包助手）、
  `tools/status.py`（进度自查）。
- **排障工具**：`tools/mod_diagnose.py`（编译/加载/注册/自测/崩溃五类信号扫描，
  支持 `--baseline` 对照与 `--source` 源码候选；没装 ripgrep 时用 Python 遍历）、
  `tools/combat_trace.py`（一次复现的状态转移时间线）。流程见 `docs/troubleshooting.md`。
- **启动标记**：加载器每个进程写一行 `rustloader <版本> (ABI <N>) starting`，
  日志可以按启动切段，排障工具自动从最后一个标记开始读。
- **回旋镖多发与自定义飞行速度（SDK ABI 25）**：
  `context.set_projectile_burst(name, count, speed, spread)`，一次发射
  1..=8 发、扇形角度 0..=180 度、速度 0 = 沿用武器 `shoot_speed`。
  需要 `Feature::ProjectileBurst`（`required_abi` 25）；旧 mod 照旧走 ABI ≤24 的段。
- **回旋镖自己算地形碰撞**：和链球同一个坑（`aiStyle` 0 时引擎通用碰撞会销毁弹幕），
  现在回旋镖也关掉 `tileCollide`，由加载器算位移，碰方块转回收态并打
  `Boomerang bounced`。
- **销毁理由打点**：所有加载器主动销毁弹幕的地方都会先写
  `Flail/Boomerang/Beam/Minion/Charge kill: id=<identity> slot=<slot> timeLeft=<n> reason=<原因>`，
  `on_kill` 也与 `id/slot` 对齐，能分清是引擎杀的还是加载器杀的。
- **0.1.78**：多发发射缺少 `NewProjectile` / `GetProjectileSource_Item` 时直接跳过并写
  `burst: NewProjectile/GetProjectileSource_Item missing`，不再带着空 source 调用
  （那会让游戏内部崩）。

### 修复
- **0.1.80 把 ABI 协商字段填错（回归，0.1.81 热修）**：`RawContext.abi_version`
  应该传 mod 在 `rustmod.json` 里声明的 `api_version`（协商版本）。0.1.80 一度把
  它改成宿主 `ABI_VERSION`（25），导致已发布旧二进制（SDK 0.1.67 的
  `Context::from_raw` 只接受 4..=24）在进 init 前就被拒，所有既有 Rust 模组初始化
  失败。0.1.81 恢复 `abi_version = config.api_version`，保留宿主侧
  `config.api_version <= ABI_VERSION` 校验与逐 owner 计数，并给 init 失败日志补上
  owner / 清单 ABI / 协商 ABI / 宿主上限 / 返回码。探针当初报「host provides ABI 4」
  是因为清单声明了 4 却调用 ABI 22/24 能力——把探针清单改成 24 解决，而不是改宿主；
  混版本验收：宿主 25 给清单 ABI 24 的模组传 24、给 25 的传 25，超过宿主上限在开库前拒绝。
- **0.1.80 回滚按 owner 数残余**：`rollback()` 注销完不再只看内核返回值，还会数
  注册表里该 owner 剩下的物品/弹幕/配方（含未提交事务），日志写
  `rollback: <id> left items=N projectiles=N recipes=N`，全 0 才是 INFO，否则
  ERROR 并附 `refused=...`。`api-rollback-check` 的日志也改成只声明它实际证明的
  事（失败后加载器仍可用），不再声称能证明前一个 owner 已清空——跨 owner 注册
  同名物品本来就是允许的。
- **0.1.79 收口隔离区的三个边角**：①内核不经 `load_mod` 直接再次调用 `init_mod`
  时，`cleanup_pending` 的模块只重试注销，不再重复 `init`/`cleanup`；
  ②`dev-scan` 清单里同一个 ID 写多行只处理一次，隔离区里还有该 ID 时两条入口
  都拒绝加载；③`cleanup_loader` 先重试隔离区，清不掉就返回 `ERROR`，
  不会在残留回调仍指着旧库时宣布清理成功。
- **0.1.79 版本号对齐**：`loader_info` 返回的 `version`/`version_code` 之前停在
  0.1.67/67（内核和第三方工具看到的是这份），现在与 Cargo/Info.json 一致，
  `tools/check_versions.py` 也会检查它。
- **初始化失败会清干净注册项（0.1.78）**：`dev_scan` 与 `init_mod` 现在共用同一条
  回滚路径（`rollback()`：配方 → 物品/武器 → 弹幕 → NPC → 音效 → 世界事件），
  开发路径不再把带回调的物品留在注册表里。若内核拒绝注销某些条目，日志会写明
  类别（`cleanup incomplete (items/npcs)`），原生库保留在隔离区、下一轮加载时
  只重试注销；同一 ID 在清理完成前会被拒绝再次 `load_mod`，避免旧注册项上叠加新的。
- **`modc` 物品与弹幕同名时漏生成弹幕（0.1.78）**：贴图产物以前只按 ID 命名并优先
  写回物品记录，两者同名时弹幕悄悄丢掉 `register_projectile`。现在产物按
  `assets/generated/<item|projectile>/` 分目录，宽高与像素写回各自的记录；
  同一类别里两个 ID 落到同一文件名会直接报错并给出两个原始 ID，不再静默覆盖。
- **链球（Flail）行为对齐原版 `AI_015_Flails`**：扔出后飞满 10 帧或到达射程会
  自己收回（之前会一直飞出去不回来）；飞行中再按住使用键会悬挂、受重力下坠；
  从悬挂状态松手会快速抽回。日志会打印 `Flail released` / `Flail held` /
  `Flail retracting`。
- **链球落地后消失**：根因是自定义弹幕的 `aiStyle` 为 0，引擎的通用弹幕碰撞会在
  Rust 回调之外销毁弹幕；修法与证据见下面 0.1.75 三条与 `docs/troubleshooting.md`。
- **链球碰方块不再被杀**：`tile_contact` 以前会把链球切到回收态，落地瞬间
  因为离玩家太近（<16 像素）被回收逻辑直接杀掉。现在链球碰方块不切状态，
  交给引擎挡住，按住时会老实躺在地上。
- **链球改用自己算地形碰撞（0.1.75）**：自定义弹幕的 `aiStyle` 是 0，引擎的
  通用弹幕碰撞处理会在 `tile_contact` 之外销毁弹幕；现在链球的 `tileCollide`
  默认关闭，改由加载器调用 `Terraria.Collision.TileCollision` 计算实际位移，
  悬挂着地会留在原地，抽回时仍可穿过方块。
- **重复发射不再清掉旧链球（0.1.75）**：钩住 `Player.ItemCheck_Shoot`，同一玩家
  同种链球还活着时直接跳过这次发射，保留旧球的状态；普通武器不受影响。
- **弹幕销毁有回调了（0.1.75）**：链球注册 `on_kill`，销毁时打印
  `Flail on_kill: slot N, state S, timeLeft T`，配合 `Flail landed` 定位
  "是被谁杀掉的"。
- 物品内部名只收裸名（字母/数字/下划线，≤64，不能带 `/`）；`modc` 现在会
  自动剥掉 `mod.id/` 前缀，否则真机报 `invalid or duplicate item name`。
- `dev_scan` 现在走与正常加载一致的配方事务（`recipes::begin/commit`），
  否则 `add_item_recipe` 报 `code -1`。
- 移除 `init_mod` 里从未命中的 dev-scan 分支，消除潜在的重复扫描。

### 破坏性变更
- `Result<(), &'static str>` → `ModResult<()>`（结构化错误），发生在 0.1.67，
  是最后一个计划内的破坏；此后再无破坏。详见 `docs/migration-0.1.67.md`。

## 0.1.70

- dev-scan 配方事务修复；裸名规则；真机自测 `passed=8 failed=0`，
  声明式示例注册成功，`dev-scan: 2/2 mod(s) loaded`。

## 0.1.69

- dev-scan 首次真机跑通；裸名规则落地。

## 0.1.68

- 仅版本号与 versionCode 规范化（对应"版本号不变"问题）。

## 0.1.67

- 基线（`baseline-0.1.67`）：结构化错误 `ModError`、能力协商
  （`Capabilities`/`Feature`/`supports`/`require`）、原始层逃生舱 `kernel()`。
