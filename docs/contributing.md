# 贡献指南：新增一个能力要走完的链路

RustLoader 的"能力"是端到端的一条链，任何一环没做，AI 或用户就会踩坑。
以"新增一个内容类型"为例，按顺序完成：

## 1. 内核侧确认

先确认目标内核导出了需要的函数（或在补丁库里能拿到）。在
`src/<模块>.rs` 里实现注册表与回调，保证：

- 注册失败返回 `INVALID`（参数问题）或 `ERROR`（运行时问题），不要吞错；
- 注册项按 `mod_id` 可移除，支持 `init` 失败回滚；
- 热路径不按名字查字段、不分配。

## 2. 扩展 ABI（只有需要新函数指针时）

在 `sdk/src/lib.rs`：

1. 追加 `RawContextV{N+1} { base: RawContextV{N}, ...新函数 }`；
2. `ABI_VERSION` 加一；
3. `Context::from_raw` 的范围自动跟随常量，无需改。

在 `src/lib.rs`：

1. 组装 `RawContextV{N+1}` 的嵌套字面量；
2. `LoaderInfo.api_version` 同步。

> **ABI 只能追加，不能重排或删除字段。** 旧 mod 依赖旧布局。

## 3. 结构化能力

在 `sdk/src/error.rs`：

1. 给 `Feature` 加变体（带注释）；
2. 加进 `ALL`；
3. `name()` 加人类可读名；
4. `required_abi()` 填新 ABI。

在 `sdk/src/lib.rs` 的 `Context` 方法里：

```rust
pub fn set_something(&self, value: X) -> ModResult<()> {
    self.require(Feature::Something)?;
    let api = unsafe { &*self.extended.cast::<RawContextV25>() };
    match unsafe { (api.set_something)(self.raw.mod_id, value) } {
        0 => Ok(()),
        code => Err(ModError::rejected("set_something", code)),
    }
}
```

规则：

- 参数在 SDK 侧能校验的先校验，用 `ModError::invalid("字段", "原因")`；
- 不把加载器内部结构（`EquipFrame`、`RawPlayerProjectile` 等）暴露给 mod；
- 方法名统一动词：注册用 `register_*`，给已注册对象设参数用 `set_*`；
- 文档注释写"什么时候被调用"，不写实现细节。

## 4. 重新生成能力表

```powershell
python tools/gen_capabilities.py
```

会更新 `docs/capabilities.md` 与 `docs/capabilities.json`。
CI 会用 `--check` 验证没有过期。

## 5. 示例与打包

1. 在 `examples/api-<能力>/` 加最小示例（复制 `examples/hello`）；
2. 更新 `Info.json` 的 `pkgId/name/version`、`rustmod.json` 的 `api_version`；
3. 在 `tools/build-android.ps1` 的示例循环里登记。

## 6. 文档

- `docs/capabilities.*`：自动生成，不改手写内容；
- `docs/quickstart.md`：只在"最小 mod 结构"变化时改；
- `docs/errors.md`：新增错误码或失败路径时补一行；
- `README.md`：只在项目定位/上手路径变化时改；
- `ROADMAP.md`：接下来做什么；`docs/status.json`：各项完成状态与真机验证注记。

## 7. 本地检查

```powershell
pwsh -File .\tools\check.ps1
```

等价于：

```powershell
cargo fmt --all --check
cargo check --workspace --all-targets
python tools/gen_capabilities.py --check
```

## 8. 提交约定

| 前缀 | 内容 |
| --- | --- |
| `sdk:` | `sdk/` 的 API/错误/文档 |
| `loader:` | `src/` 的注册表、ABI 组装、生命周期 |
| `example:` | `examples/` 下的示例 |
| `docs:` | `docs/`、README、ROADMAP |
| `tools:` | 构建/打包/生成脚本 |

一个提交只做一件事，提交信息用祈使句，例如
`sdk: gate projectile registration behind Feature::Projectile`。

## 9. 评审清单

- [ ] `cargo check --workspace --all-targets` 通过
- [ ] 新能力有 `Feature` + `require` 闸门
- [ ] 错误保留原始 `code`
- [ ] 能力表已重新生成
- [ ] 有一个能运行的示例
- [ ] 真机至少跑过一次 `init` + `cleanup`
- [ ] 没有新增不必要依赖
- [ ] 没有 `unsafe` 超出必要范围
