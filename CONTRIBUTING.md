# 贡献

感谢你愿意帮忙。这个仓库的目标不是"功能越多越好"，而是**让作者少踩坑**：
每加一个能力，都要让"用 AI 写模组的普通人"能查得到、能自己验证、报错能读懂。

## 提交之前

```powershell
pwsh -File ./tools/check.ps1     # fmt + cargo check + 能力表 + 版本 + 清单 ABI
python tools/test_modc.py        # 工具自测（还有 test_newmod / test_triage / …）
```

CI 会跑同样的门禁。"本机跑不起来"请写清楚是哪一条、报什么，而不是跳过。

## 能改什么

| 想做的事 | 先读 | 注意 |
| --- | --- | --- |
| 加一个能力（内容类型/回调/字段） | [docs/contributing.md](docs/contributing.md) | 端到端一条链：内核导出 → ABI → SDK → 文档 → 示例 → 测试 |
| 改加载器行为（装载、回滚、隔离区） | [docs/architecture.md](docs/architecture.md) | 先写清失败路径，再写 happy path |
| 修一个真机 bug | [docs/troubleshooting.md](docs/troubleshooting.md) | 先证明"谁干的"，再改；没日志的因果不要写成结论 |
| 补文档/示例 | [docs/README.md](docs/README.md) | 示例要能 `cargo check`，文档里的事实要能被 `check.ps1` 校验 |
| 加工具 | `tools/` + 对应的 `test_*.py` | 工具也是产品：要能一条命令跑、失败要说人话 |

## 硬规则

1. **ABI 只追加**。不能重排、不能删字段；旧模组依赖旧布局。
2. **错误要结构化**。新能力返回 `ModResult<T>`；错误文本要能映射到"该改哪一行"。
3. **能力要有门**。新增函数指针必须配 `Feature` + `required_abi`，并让
   `docs/capabilities.*` 能重新生成（`python tools/gen_capabilities.py`）。
4. **示例要编译**。`examples/` 里每个 crate 都在 workspace 里，
   `cargo check --workspace --all-targets` 必须绿。
5. **清单 ABI 不能低于代码所需**。`python tools/check_abi.py` 会拦。
6. **失败路径不许静默**。注册失败要 `INVALID`/`ERROR`，回调错误要写日志。

## 提 PR

- 一个 PR 一件事；标题写清"改了什么、为什么"。
- 涉及行为变更的，附上真机日志片段或测试输出；涉及新能力的，附
  `capabilities.json` 的 diff。
- 先跑门禁，再描述"我验证了什么、没验证什么"。没验证的部分写出来比藏起来好。

## 不接受的改动

- 为了让某个示例跑通而放宽校验（比如"清单 ABI 不够也放行"）。
- 在热路径里新增按名字查字段或分配，且没有性能数据支撑。
- 只改文档措辞但和代码实际行为不符——这类会被 `gen_capabilities.py --check` 抓到。

## 安全问题

不要开公开 issue，走 [SECURITY.md](SECURITY.md)。
