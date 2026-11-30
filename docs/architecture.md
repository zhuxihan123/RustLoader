# 架构

## 1. 分层

```
┌──────────────────────────────────────────────────────┐
│ 游戏（Terraria PE 1.4.6）                             │
├──────────────────────────────────────────────────────┤
│ TEFKernel：注入、补丁库、memdl 函数表                  │
├──────────────────────────────────────────────────────┤
│ RustLoader（src/，cdylib → rustloader.tefpkg）        │
│  · 发现并加载 mod 的 .so                              │
│  · 校验 ABI / 清单                                    │
│  · 用 RawContextV24 把内核函数指针交给 mod            │
│  · 注册表、回滚、日志                                 │
├──────────────────────────────────────────────────────┤
│ sdk/（rustloader-sdk）：mod 编译期链接的 API           │
│  · Context 方法（类型化层）                            │
│  · Feature / ModError / ModResult（能力与错误）        │
│  · export_mod!（入口点 + panic 捕获）                  │
├──────────────────────────────────────────────────────┤
│ 你的 mod（cdylib）：lib<name>.android.arm64.so        │
└──────────────────────────────────────────────────────┘
```

加载器本身也是一个 TEFKernel 的 ModLoader：它实现
`LoaderOps { load_mod, unload_mod, reload_mod, init_mod,
get_multiplayer_info, init_ml, cleanup_ml, get_info }`，由内核回调。

## 2. 加载一个 mod 的时序

1. 内核把 `Manifest { path, mod_id, private_dir, logs_dir }` 交给 `load_mod`。
2. 加载器读取 `rustmod.json`（`lib_name/version/version_code/api_version/multiplayer_safe`），
   校验 `api_version ∈ 2..=ABI_VERSION`（当前 25）、版本号非空、`lib_name` 只含 `[A-Za-z0-9_-]`。
3. 解析库路径：`<private_dir>/lib/lib<lib_name>.<os>.<arch>.so`，
   找不到再退回 `lib<lib_name>.<os>.so`。
4. 读入 `.so` 字节，Android 上走 `memdl`：
   内核导出的 `memdl_open/memdl_sym/memdl_close/memdl_error` 函数指针槽，
   从内存加载而不是 `dlopen`。
5. 取符号 `rust_mod_init` / `rust_mod_cleanup`；缺任意一个返回 `INVALID`。
6. 构造 `RawContextV24`（逐层嵌套 `base`），把内核函数指针填进去，
   `abi_version` 取 mod 清单里声明的值。
7. 内核调用 `init_mod` → 加载器调用你的 `rust_mod_init(context)`。
8. 返回 0：提交配方事务，标记已初始化；非 0：调用 `cleanup`、清掉
   物品/武器/NPC/音效/世界事件、丢弃未提交配方、返回 `ERROR`。

## 3. ABI 隧道

内核函数是以"版本链"暴露的：

```rust
pub struct RawContextV5 { pub base: RawContext, pub set_town_dialogue: ... }
pub struct RawContextV6 { pub base: RawContextV5, pub set_town_arrival: ... }
// ... 一直到 V24
```

- `RawContext` 是最老的 4 个函数（日志、武器、配方、NPC）。
- 每个新能力追加在下一版结构体里，旧 mod 只看到自己那层，布局不变。
- `Context::from_raw` 接受 `4..=24`，这让同一份 SDK 能同时跑在旧/新加载器上。
- 类型化方法里用 `&*self.extended.cast::<RawContextVN>()` 取函数指针，
  前面用 `self.require(Feature::X)?` 保证宿主真的有这一层。

> 旧 SDK 编译的 mod 自带旧 `from_raw`，所以 `api_version` 仍然可以声明 2 或 3；
> 用当前 SDK 编译的 mod 应声明 25。

## 4. 注册与回滚

`Context` 的注册方法写入加载器侧的注册表：
`items`、`weapon`、`npc`、`audio`、`world_event`、`recipes`。

- 配方是事务性的：`init` 期间 `recipes::begin(id)` 累积，成功后 `commit`，
  失败整体丢弃。
- 其它注册表按 mod id 记录，失败时 `remove(id)` 逐项清掉。
- `unload_mod` 和 `Drop for LoadedMod` 都会调用 `cleanup`，并移除注册项。
  你的 `cleanup` 只负责"自己申请的非注册表资源"。

## 5. 线程与生命周期

- 加载器用 `Mutex<HashMap<mod_id, LoadedMod>>` 串行化所有对 mod 的调用。
- `Context<'a>` 带 `PhantomData<*mut ()>`，不是 `Send`/`Sync`：
  **不能把 `Context` 存进全局或发到别的线程**。
- `export_mod!` 用 `catch_unwind` 包住 `init`/`cleanup`：
  `init` panic → 记日志并返回 `-1`；`cleanup` panic → 记日志。
  因此 mod 不要设置 `panic = "abort"`。
- `init` 里注册的回调（NPC tick、事件、装备效果）由游戏主线程调用，
  同样不能阻塞、不能长时间持锁。

## 6. 开放度：为什么是三层

加载器限制的是 ABI，不限制 mod 能做什么。API 分三层是为了同时满足
"AI 不容易写错"和"高级作者不被卡死"：

| 层 | 入口 | 安全边界 | 状态 |
| --- | --- | --- | --- |
| 声明式 | `mod.toml` / JSON（规划） | 纯数据，SDK 校验 | GPT 扩展项 |
| 类型化 | `Context::register_*`、`set_*` | `Feature` 闸门 + `ModError` | 已完成地基 |
| 原始层 | `unsafe { ctx.kernel() }` → `&RawContext` | 调用者自担 ABIs | 已提供逃生舱 |

`Context::kernel()` 返回的 `&RawContext` 里就是内核函数指针表，
包括尚未封装成类型化 API 的能力。这样任何新内容类型都不必等 SDK 发版——
这也是"开放度要高"的实现方式。

代价与约束：

- raw 调用不走 `Feature` 闸门，AI 无法判断宿主是否支持，必须自己检查 `abi_version`；
- 指针生命周期只在当前 `init`/`cleanup` 内有效，不能存；
- 一旦某能力被类型化封装，raw 代码应迁移过去。

## 7. 源码地图

| 文件 | 负责 |
| --- | --- |
| `src/lib.rs` | LoaderOps、清单解析、`RawContextV24` 组装、生命周期 |
| `src/memdl.rs` | 从内存加载 `.so`（Android） |
| `src/items.rs` / `src/recipes.rs` | 通用物品、贴图、本地化、命名配方 |
| `src/weapon.rs` / `src/item_combat.rs` | 武器参数、攻击方式、装备 |
| `src/armor_visual.rs` | 套装/饰品贴图与装备效果 |
| `src/ammo_group.rs` / `src/player_projectile.rs` | 选弹、弹幕、充能、链球、回旋镖、光束、召唤物 |
| `src/npc.rs` / `src/npc_attack.rs` / `src/npc_action.rs` / `src/npc_chain.rs` / `src/npc_laser.rs` | NPC/Boss 行为 |
| `src/town_*.rs` | 城镇 NPC 对话、商店、入住、心情 |
| `src/audio.rs` / `src/world_event.rs` | 音效、世界事件 |
| `sdk/src/lib.rs` | 对 mod 暴露的全部 API |
| `sdk/src/error.rs` | `Feature` / `ModError` / `ModResult` / `Capabilities` |

## 8. 已知限制与性能债

- 只验证 Android arm64 单机；联机、Windows 目标未验证。
- `patchlib_type_get_field` 按字段名查偏移在热路径上反复调用——应缓存。
- 部分 tick 回调里有 `format!` / 每帧分配——事件和弹幕多时会造成 GC 压力。
- 没有 benchmark harness，性能结论只能靠实测帧时间。
- 没有离线模拟器，`cargo test` 只能在宿主做纯逻辑测试，游戏行为必须真机验证。

这些都在 `ROADMAP.md` 的后续任务里。
