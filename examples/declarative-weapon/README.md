# declarative-weapon

所有内容来自 [mod.toml](mod.toml)，`src/generated.rs` 与 `assets/generated/*.rgba`
由 `tools/modc.py` 生成。

```powershell
# 改完 mod.toml 后重新生成
python tools/modc.py build examples/declarative-weapon

# 只要校验（CI 用，不写文件）
python tools/modc.py build examples/declarative-weapon --check

# 编译
cargo check -p declarative-weapon
```

生成物已提交，CI 不需要先跑生成器也能编译；如果改了 `mod.toml` 却忘了重新生成，
`tools/status.py` 的示例检查会提示。

错误格式：`mod.toml:<行>: [<路径>] <消息>`；退出码 1 = 校验失败，2 = 缺内核能力。
