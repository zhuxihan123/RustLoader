# 定位、对比与下一步

这份文档回答三个问题：

1. **RustLoader 相对 LuaLoader 到底强在哪、弱在哪**——不是感觉，是能指出代码位置的差别。
2. **当前最大的两个短板怎么补**——反射口（reflection API）与工具链门槛（NDK）。
3. **按什么顺序做**——哪些是转化率问题，哪些是说服力问题。

数据截至 0.1.86：加载器 + SDK 约 1.5 万行 Rust，47 个 SDK 公开函数，34 个能力（`Feature`），23 个可编译示例（约 2,100 行），20 篇文档，27 个工具，ABI 25。

## 1. 一句话定位

**不做"更快的 LuaLoader"，做"给 TEFKernel 的原生 mod 框架，为 AI 作者设计"。**

理由：拿生态量和上手速度去比 LuaLoader，必输；而在"编译期判错、每帧开销、机器可读的文档与错误"这三件事上，LuaLoader 的运行时形态决定了它补不上来——这不是功能差距，是架构差距。

对外话术（README/发布说明可直接用）：

> RustLoader 让 mod 的错在 `cargo check` 就暴露，而不是进游戏看 logcat。
> 能力表、错误类型、示例都是机器可读的，AI 能查、能试、错了能拿到明确报错。
> 加载失败会回滚并留下日志，不把半注册的状态留在内存里。

## 2. 与 LuaLoader 的形态差异

| | RustLoader | LuaLoader |
| --- | --- | --- |
| 执行方式 | 原生 `.so`，回调是函数指针 | Lua 5.5.1 解释执行（无 JIT） |
| 每帧路径 | 直接读写内核结构体字段 | 过 VM + 栈封送 + 按名查表 |
| 类型检查 | `cargo check`（秒级） | 运行时，通常在手机上才发现 |
| 能力声明 | `Feature` 枚举 + `ctx.require/supports` 协商 | 无版本协商 |
| 文档形态 | `capabilities.json`（机器可读）+ 20 篇 md | `doc/api.md`（676 行，面向人） |
| 失败处理 | 结构化 `ModError` + 回滚 + 隔离区 | 返回值/日志 |
| 分发物 | `.tefpkg` 内一个 `.so`（二进制） | `.lua` 明文 |
| 上手成本 | Rust + NDK + 交叉编译 | 写个 `main.lua`，存盘重启 |

规模对照：LuaLoader 自身 C/C++ 约 9,400 行（`src/` + `mod-api`），另内嵌 Lua 5.5.1 与 GUI/日志第三方库；RustLoader 加载器 + SDK 约 1.5 万行 Rust，示例 23 个。

## 3. 具体的五个优点（每项都有代码依据）

### 3.1 错误提前到编译期

- 命名参数是 `&CStr`（`c"name"`），拼错编译不过；Lua 拼错只是运行时 `nil`。
- `ModError` 是枚举（`sdk/src/error.rs`），按变体匹配，不比字符串。
- 能力协商双层：`ctx.require(Feature::X)?` 运行期校验 + `Feature::required_abi()` 声明门槛；`tools/check_abi.py` 还会扫源码里调用的方法，对不上清单的 `api_version` 就报错。

对 AI 的意义：**能自己判错的裁判**。写错当场红，不用等人上真机。

### 3.2 每帧没有解释器与封送

- 弹幕 `on_tick`、NPC `set_npc_action` 都是原生回调，直接改内核字段。
- 对比 LuaLoader：每帧要重建 Lua 栈、做类型转换、按名字解析字段。

**现状约束**：还没有 bench 数据（`docs/status.json` 的 bench 门禁是 open 项，见 ROADMAP 中期）。所以对外只能说结构性差异，**不能给倍数**。给数字要先做第 6 节那套 harness。

### 3.3 面向 AI 作者的部分是可查的

- `docs/capabilities.json`：36 行能力表，每条带 ABI 门槛。
- `docs/errors.md`：报错原文 → 该改什么。
- `AGENTS.md`：先读哪五份、不要读 `src/`。
- 23 个示例从"最小 mod"到"三段 boss"到"声明式武器"，`tools/newmod.py` 一条命令生成骨架。

LuaLoader 侧不是空白：社区有 LuaModQuickAPI 提供五章指南与 AI 辅助。差别在于它需要第三方补，这里是内建的。

### 3.4 失败可诊断、可回滚

- 启动标记 `rustloader 0.1.86 (ABI 25) starting`，日志能按启动切段。
- dev-scan 隔离区：初始化、注销失败时保留 `.so`，下一轮重试，不产生悬空函数指针。
- `rollback: {id} left items=N projectiles=N recipes=N` 给出逐 owner 计数。
- `tools/triage_log.py` / `combat_trace.py` / `mod_diagnose.py` 把日志变成状态转移和源码位置。

单人维护 + AI 迭代，这一项的权重很高：不提升上限，但决定"出问题多久能定位"。

### 3.5 源码保护

分发物是 `.so`；Lua 的 `.lua` 明文可读可改。

## 4. 目前真实落后的两点

### 4.1 上手门槛相反

LuaLoader：装 loader → 写 `main.lua` → 重启见效，手机上就能改。
RustLoader：Rust 工具链 + Android NDK（**2.1 GB**）+ 交叉编译 + 打包。

AI 能写代码，但**装不了 NDK**（没权限、没带宽、没法接受 licence）。这是转化率最大的漏斗，详见第 5 节。

### 4.2 没有反射口

LuaLoader 的 `mod.patch` 能按名字访问内核里**任何**类型/字段/方法/数组/容器：

```lua
local player = mod.patch.get_type("Terraria", "Player")
local field  = mod.patch.get_field(player, "statLife")
mod.patch.set_field_value(field, p, 400, "int32")
```

RustLoader 的 SDK 只有 47 个手写函数，**没有等价的按名出口**。内核有、SDK 没包的能力，Lua 用户今天就能碰；Rust 作者必须"提需求 → 改 SDK → 升 ABI → 重编 loader"。

这是唯一的结构性被动点，第 7 节给设计。

## 5. 工具链门槛：NDK 与 CI 构建

### 5.1 NDK 是什么

Android Native Development Kit，官方交叉编译工具链。内含：

| 组件 | 作用 |
| --- | --- |
| `aarch64-linux-android<api>-clang` | 产出 arm64 手机可执行的机器码 |
| `sysroot`（bionic libc） | Android 自己的 C 库头文件与库，不是 glibc/MSVCRT |
| `lld`、`llvm-*` | 链接与目标文件工具 |
| CMake / ndk-build 工具链文件 | 传统 C/C++ 项目用 |

Rust 目标三元组 `aarch64-linux-android` 需要它提供链接器与 sysroot：

```text
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=<ndk>/toolchains/llvm/prebuilt/<host>/bin/aarch64-linux-android24-clang.cmd
```

### 5.2 三种降低门槛的方案

| 方案 | 成本 | 用户端体验 | 结论 |
| --- | --- | --- | --- |
| **GitHub Actions 模板（推荐）** | 一个 reusable workflow | fork → 改代码 → push → 下载 Artifacts，**零安装** | 转化率最高 |
| 预打包 NDK | 2.1 GB，不能进 git | 仍需下载/配置/联网 | 只能放 Release 附件，收益低 |
| 一键 setup 脚本 | 中 | 解决配置，不解决带宽与权限 | 辅助手段 |

推荐做法：仓库提供 `build-mod.yml`（`workflow_call`），用户仓库加 3 行：

```yaml
jobs:
  build:
    uses: zhuxihan123/RustLoader/.github/workflows/build-mod.yml@main
    with:
      mod-dir: .
```

workflow 内部：`ubuntu-latest` + `dtolnay/rust-toolchain` + runner 自带的 `$ANDROID_NDK_LATEST_HOME` → `cargo build --target aarch64-linux-android --release` → `pwsh tools/package-android.ps1` → `actions/upload-artifact`。失败时把 `cargo check` 的 `--message-format short` 摘要写进 job summary，让 AI 和人一眼看到错在哪。

## 6. 性能证据：bench 计划

没有数字，第 3.2 节就只能停留在"结构性差异"。最小可行的方案：

| 项 | 内容 |
| --- | --- |
| 场景 A | 200 个自定义 NPC 同屏，`set_npc_action` 每帧改速度 |
| 场景 B | 300 个自定义弹幕，`on_tick` 每帧改速度与旋转 |
| 场景 C | 自定义事件 tick + 波次生成 |
| 指标 | 每 tick 调用耗时（avg / p99，µs）、主循环 FPS、分配次数 |
| 做法 | 一个 `examples/bench` mod，用内核时间源采样，把结果写日志；`tools/bench_report.py` 汇总成表 |
| 门禁 | 回归阈值（如 p99 超过基线 20% 失败），进 CI 的 device job 或手动 |

注意：本机 `cargo test` 因缺 `dlltool.exe` 起不来，所以 bench 不能走 Rust 自带 harness，走"真机 mod + 日志解析"这条路线更现实。

## 7. 反射口设计（详细）

### 7.1 能力已经在，只是没开

加载器内部一直在用内核的 patchlib 反射层（`src/*.rs`）：

```text
patchlib_type_get_field      按名字取字段
patchlib_field_get_value     读
patchlib_field_set_value     写
patchlib_method_invoke_args  按名字调方法
patchlib_array_at/length/set 数组
patchlib_object_root/unroot  托管对象保活
patchlib_string_create/cstr  托管字符串
```

但 `sdk/src` 里 `patchlib` 的引用数为 0——mod 作者拿不到。

### 7.2 为什么不直接照搬 Lua 的 `mod.patch`

| 代价 | 具体表现 |
| --- | --- |
| 性能 | 每次按名查字段 = 字符串哈希 + 遍历类型表；放进 `on_tick` 会拖垮帧率 |
| 类型安全 | 类型名写错（`"int32"` → `"int"`）编译器管不了，运行时静默写坏内存或崩溃 |
| 版本稳定 | 字段名/偏移随游戏版本变，暴露等于对内核实现细节做长期承诺 |
| 可校验 | `capabilities.json` 无法声明"会碰哪些字段"，加载器无法在注册期拦错 |

### 7.3 三层设计

**第 1 层：句柄 + 偏移缓存（推荐先做）**

```rust
// init 阶段解析一次；名字或类型不对就返回 Err，加载器自动回滚
let life: Field<i32> = ctx.resolve_field(c"Terraria.Player", c"statLife")?;
let max: Field<i32> = ctx.resolve_field(c"Terraria.Player", c"statLifeMax2")?;

// 每帧：纯指针运算，无字符串、无查表
life.set(player, 400)?;
```

API 草案：

```rust
pub struct Field<T> { offset: usize, _marker: PhantomData<T> }

impl Field<T> {
    pub fn get(&self, instance: Handle) -> Result<T, ModError>;
    pub fn set(&self, instance: Handle, value: T) -> Result<(), ModError>;
}

impl Context {
    pub fn resolve_field<T: Reflect>(&self, ty: &CStr, name: &CStr) -> Result<Field<T>, ModError>;
    pub fn resolve_method(&self, ty: &CStr, name: &CStr, arity: i32) -> Result<Method, ModError>;
    pub fn resolve_array<T: Reflect>(&self, ty: &CStr, name: &CStr) -> Result<ArrayField<T>, ModError>;
}

impl Method {
    pub fn invoke0(&self, instance: Handle) -> Result<(), ModError>;
    pub fn invoke1<T: Reflect>(&self, instance: Handle, a: T) -> Result<(), ModError>;
}
```

要点：

- 泛型参数在解析时校验类型，失败是 `ModError::Invalid { field, detail }`。
- 句柄可放入 `OnceLock`/结构体，生命周期与 mod 相同；不注册清理，随模块卸载失效。
- 用新 `Feature::FieldAccess`（ABI 26）门控，`ctx.require(Feature::FieldAccess)?`，老加载器上 `supports()` 返回 false 可降级。

**第 2 层：声明式绑定（对 AI 最友好）**

`mod.toml` 里写目标，`modc` 在构建期生成第 1 层的代码：

```toml
[[bind.field]]
type  = "Terraria.Player"
name  = "statLife"
rust  = "life"
kind  = "i32"
```

AI 只需填数据，不写 Rust，也不容易写错类型。

**第 3 层：全量 `patch`（仅 debug）**

对标 LuaLoader 的完整反射，放在 `debug-patch` feature 后面，只用于探索期定位字段名。不进入正式 mod，因为性能与稳定性代价由使用者承担。

### 7.4 风险与缓解

| 风险 | 缓解 |
| --- | --- |
| 热路径误用 | 文档明确"每帧路径必须缓存句柄"；第 3 层默认关闭 |
| 类型不匹配 | 解析期校验 + 明确错误信息（含字段名与实际类型） |
| 内核版本变化 | 解析失败 → `ModError::Unsupported`，mod 可在 `init` 里降级 |
| 破坏 ABI 冻结 | 纯加法：新增 `Feature`、新增 `pub fn`，不删不改 |
| 可校验性下降 | `resolve_*` 调用记录到启动日志，`check_abi` 扫到 `resolve_field` 时要求清单声明该 feature |

### 7.5 实施清单

1. `sdk/src/reflect.rs`：`Field`/`Method`/`ArrayField` + 类型校验（约 200 行）。
2. `sdk/src/error.rs`：`Feature::FieldAccess = 26`、`MethodInvoke = 27`（分开，先发便宜的）。
3. `src/lib.rs`：`RawContextV26` 追加 `resolve_field`/`resolve_method` 函数指针（只追加字段）。
4. `tools/gen_capabilities.py`：把反射能力纳入能力表（自动生成，不手写）。
5. `examples/api-reflect`：读改 `Player.statLife`、调 `NPC.Transform` 之类的一个小例子。
6. `docs/reflection.md`：字段命名、缓存规则、失败处理。
7. 真机验收：示例注册成功、改血量生效、错误字段名给出明确报错、老版本加载器上降级不崩。

**验收标准**：`cargo check` 绿、`check_abi` 通过、示例在真机改出可见效果、日志有一行 `reflect: resolved 2 field(s) for Player`。

## 8. 优先级

| 优先级 | 事项 | 为什么 |
| --- | --- | --- |
| P0 | **CI 构建模板**（`build-mod.yml`） | 直接决定有没有人用；零安装出包 |
| P1 | 反射口第 1 层 + 示例 | 补上唯一的结构性被动点，AI 自己就能试错 |
| P2 | **游戏内配置浮层**（第 10 节） | LuaLoader 有 `mod.on_gui`，这边没有；"调设置/开 mod"是刚需 |
| P3 | bench 三场景 + 报告工具 | 把"更快"从主张变成数字 |
| P4 | 反射口第 2 层（声明式绑定） | 让 AI 完全不写 Rust |
| P5 | 短剑逐帧、召唤词缀、飞刀重力 | 内容质量问题，不影响框架定位 |

## 9. 明确不做

- 不做 LuaLoader 的替代品：不与它比内容量与上手速度。
- 不重排 ABI：只追加，不破坏已发布 mod。
- 不暴露全量 `patch` 作为正式能力：避免热路径与稳定性风险。
- 不承诺"彻底完善端口"：以闭环 + 覆盖率指标为准（见 `docs/status.json`）。

## 10. 游戏内原生界面（可行性评估）

问题：**能不能在游戏里画自己的界面**——调 mod 设置、开关 mod、切材质包。

### 10.1 结论

**能，而且基础件已经在仓库里了**，缺的是一层 SDK 出口和一层控件代码。目前 `sdk/src` 里**没有任何绘制 API**（`grep -i "draw|sprite|gui"` 只命中注释），所以 mod 作者今天做不到，但加载器自己已经在这条路上跑：

| 需要的件 | 现状 | 位置 |
| --- | --- | --- |
| 进入绘制时机 | 已 hook 住 UI 绘制方法（此时 `SpriteBatch` 已 `Begin`） | `src/npc.rs:411-460`：`Main.DrawInterface_38_MouseCarriedObject`、住房菜单 `Draw`、`Main.DrawNPCHousesInWorld` |
| 创建贴图 | 内核导出 `terraria_texture2d_create(w,h,format,buf,size)` + `terraria_asset_create` | `src/weapon.rs:43-51`；已用于物品/弹幕/NPC/护甲贴图（`src/items.rs:221`、`src/projectile:599`、`src/npc.rs:1460`、`src/armor_visual.rs:70`） |
| 画矩形 | 用 `TextureAssets.MagicPixel` 的 1×1 贴图拉伸即可（原版 UI 就这么做） | 原版 `Main.cs:28475` 等 |
| 画文字 | `Utils.DrawBorderString(spriteBatch, text, Vector2, Color, ...)`，需托管字符串 | `Utils.cs:2667`；字符串用 `patchlib_string_create` |
| 调方法/传结构体 | `patchlib_method_invoke_args(method, obj, result, *mut Handle)` 支持按值结构体（Vector2/Color/Matrix 的指针入参） | `src/weapon.rs:73`，用法见 `src/weapon.rs:571` |
| 输入 | `Main.mouseX/mouseY`、`Main.mouseLeft`、`Main.mouseInterface` 字段可读 | 需要新增字段解析 |
| 设置持久化 | 已有 `private_dir`，写 JSON 即可 | `sdk` 的 `private_dir()` |

对比：LuaLoader 已经有完整的 `mod.on_gui()` 即时模式窗口（可拖动/收起、text/button/checkbox/slider/input_text、标题与图标、IME 虚拟键盘），见其 `doc/gui.md`（111 行）。这是真实功能差距，不是错觉。

### 10.2 分层设计与工作量

| 阶段 | 内容 | 规模 | 风险 |
| --- | --- | --- | --- |
| **P1 浮层** | 一个 hook 点 + `rect()` / `text()` / `button()` 命中测试 + 设置读写 | SDK 2-3 个函数、加载器约 400 行、示例 1 个；真机调 3-5 天 | 低 |
| **P2 窗口** | 拖动、折叠、slider、checkbox、滚动、多面板、z 序 | +3-5 天 | 中（坐标/缩放） |
| **P3 文本输入** | Android 软键盘（IME） | 需要 JNI 桥，加载器目前没有；1-2 周 | 高 |
| **P4 材质包开关** | 运行时切材质包 | 先确认 TEFKernel 是否支持材质包；热切换要重载 `TextureAssets` | 高，可能只能"下次进世界生效" |

P3 的替代：自绘小键盘（数字/枚举/预设值），够用于"设个数值、选个模式"，把"改名字"这类需求推后。

### 10.3 必须处理的坑

| 坑 | 处理 |
| --- | --- |
| 点击穿透 | 命中自己的控件时置 `Main.mouseInterface`（或对应 block 字段），否则点按钮会同时挥武器 |
| 坐标缩放 | UI 走 `UIScaleMatrix`，鼠标是屏幕坐标；移动端还有 zoom，需要一次换算并真机校准 |
| GC 压力 | 每帧 `DrawString` 都要托管字符串 → 生成垃圾；文本必须缓存句柄，只在内容变化时重建 |
| 崩溃敏感 | UI hook 出错直接崩游戏（比战斗 hook 更敏感）；所有 `invoke` 前判空、失败只记日志并跳过本帧 |
| 遮挡顺序 | 选错 hook 点会被背包/常驻 UI 盖住；`DrawInterface_38_*` 系列是已验证的可用点 |

### 10.4 API 草案（mod 侧）

```rust
// init
ctx.set_overlay(OverlayOptions { width: 360, height: 220, draggable: true })?;

// 每帧（只会在这块 UI 可见时调用）
fn draw(ui: &mut Ui, state: &mut State) {
    ui.text("我的模组设置");
    ui.separator();
    state.speed = ui.slider("速度", state.speed, 1.0, 10.0);
    state.enabled = ui.checkbox("启用", state.enabled);
    if ui.button("重置") { *state = State::default(); }
}
```

加载器负责：进入 UI 绘制时机、裁剪、鼠标/触摸命中、拖动与折叠、把点击写回；mod 只写布局。这层做好后，"控制 mod 开关"就是读 `mods` 目录 + 写一个启用列表，材质包开关同理（受 P4 限制）。

### 10.5 建议顺序

先做 P1（配置浮层），它能直接兑现"在游戏里调设置"这个诉求，也是最能和 LuaLoader 拉平的一项；材质包开关最后做，先确认内核能力再排期。

