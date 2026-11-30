# 迁移到结构化错误 API（0.1.67 / ABI 24）

本次改动只发生在 SDK 的**错误类型与能力闸门**，ABI 二进制布局没有变化：
`RawContext`、`RawContextV5..V24`、导出符号 `rust_mod_init/rust_mod_cleanup`
都和之前一致。用旧 SDK 编译的 mod 仍可加载。

## 对 mod 作者：唯一的破坏性变化

`Context` 上所有返回 `Result<(), &'static str>` 的方法，现在返回
`ModResult<()> = Result<(), ModError>`。

### 之前

```rust
if let Err(message) = ctx.set_town_dialogue(&lines) {
    if message.contains("newer kernel") {
        // 降级
    } else {
        panic!("{message}");
    }
}
```

### 之后

```rust
use rustloader_sdk::ModError;

match ctx.set_town_dialogue(&lines) {
    Ok(()) => {}
    Err(ModError::Unsupported { required_abi, current_abi, .. }) => {
        ctx.log(Level::Warn, &format!(
            "town dialogue needs ABI {required_abi}, host has {current_abi}"
        ));
    }
    Err(other) => return Err(other.into()),
}
```

如果不需要区分原因，`?` 照样能用：

```rust
ctx.set_town_dialogue(&lines)?;
```

## 旧字符串 → 新变体对照

| 旧代码判断 | 新写法 |
| --- | --- |
| `message.contains("newer kernel")` | `matches!(err, ModError::Unsupported { .. })` |
| 检查是否含某个操作名 | `err.code()` 取原始返回值；操作名在 `ModError::Rejected { operation, .. }` |
| 把错误文本直接当日志 | `Display` 已是人可读的一句话；结构化字段用于分支 |
| 用 `==` 比较错误文本 | 不要再比较文本，匹配变体 |

## 对 SDK/加载器维护者：新方法的写法

### 之前

```rust
pub fn set_town_dialogue(&self, lines: &[&CStr]) -> Result<(), &'static str> {
    if self.raw.abi_version < 5 {
        return Err("town dialogue requires a newer kernel");
    }
    let api = unsafe { &*self.extended.cast::<RawContextV5>() };
    match unsafe { (api.set_town_dialogue)(self.raw.mod_id, lines.as_ptr(), lines.len()) } {
        0 => Ok(()),
        _ => Err("kernel rejected town dialogue"),
    }
}
```

### 之后

```rust
pub fn set_town_dialogue(&self, lines: &[&CStr]) -> ModResult<()> {
    self.require(Feature::TownDialogue)?;
    let api = unsafe { &*self.extended.cast::<RawContextV5>() };
    match unsafe { (api.set_town_dialogue)(self.raw.mod_id, lines.as_ptr(), lines.len()) } {
        0 => Ok(()),
        code => Err(ModError::rejected("set_town_dialogue", code)),
    }
}
```

规则：

1. 版本判断只写 `self.require(Feature::X)?`，不要写 `if self.raw.abi_version < N`。
2. 拒绝时保留原始 `code`，操作名用 `snake_case` 方法名。
3. 参数校验失败用 `ModError::invalid("field", "reason")`，字段名要能被 grep 到。
4. 新增能力要同步更新 `Feature`、`Capability` 文档生成器、`docs/capabilities.*`。

## 迁移检查清单

- [ ] `cargo check --workspace --all-targets` 通过
- [ ] 没有残留 `Result<(), &'static str>` 签名
- [ ] 没有残留 `Err("...")` 字面量错误
- [ ] 没有残留 `abi_version <` 比较
- [ ] `python tools/gen_capabilities.py --check` 通过
- [ ] 至少一个示例跑过真机 `init` + `cleanup`

## 没有变化的部分

- `export_mod!(init, cleanup)` 宏名与用法；
- `InitResult = Result<(), Box<dyn std::error::Error>>`；
- `ABI_VERSION = 24` 与 `RawContext` 系列布局；
- 加载器的回滚语义：`init` 返回 `Err` 即回滚已注册内容；
- `rustmod.json` / `Info.json` / `Manifest.json` 字段。
