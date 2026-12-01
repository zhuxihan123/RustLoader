# 贡献

这份文件只说明"每个部分负责干什么、想动它要先看哪里"，不写具体流程和规则。
具体规则以代码和 `docs/` 下对应的文档为准。

## 目录各部分是干什么的

| 路径 | 干什么 | 想改它先看 |
| --- | --- | --- |
| `src/` | 加载器本体：装载、ABI 协商、回滚与隔离区、各内容类型的注册与回调 | `docs/architecture.md` |
| `sdk/` | 模组作者链接的 Rust 库（`rustloader_sdk`）：把内核能力封装成方法，错误结构化 | `docs/contributing.md` |
| `docs/` | 面向作者和贡献者的文档：快速上手、能力表、报错对照、真机排障 | `docs/README.md` |
| `tools/` | 构建、打包、真机测试、日志分诊、能力/版本/链接校验等命令行工具 | `tools/check.ps1` |
| `.github/` | CI 门禁与 issue / PR 模板 | `.github/workflows/ci.yml` |

## 提 PR

- 一个 PR 改一件事；标题写清"改了什么、为什么"。
- 先跑门禁：`pwsh -File ./tools/check.ps1`。
- 涉及行为变更，附上真机日志或测试输出；没验证的部分写出来，不要藏。

## 安全问题

不要开公开 issue，走 `SECURITY.md` 的渠道。
