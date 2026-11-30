## 改了什么

<!-- 一句话说清目的，不要只说"修了个 bug" -->

## 为什么

<!-- 现象 / 触发条件 / 日志证据。行为变更请贴真机日志片段或测试输出 -->

## 验证

- [ ] `pwsh -File ./tools/check.ps1` 通过
- [ ] `cargo check --workspace --all-targets` 通过
- [ ] 工具自测通过（`python tools/test_modc.py` 等）
- [ ] 新增/修改的能力已同步 `docs/capabilities.*`（`python tools/gen_capabilities.py`）
- [ ] 清单 ABI 与代码所需能力一致（`python tools/check_abi.py`）

## 没验证的部分

<!-- 写出来比藏起来好：没上真机、没测覆盖安装、只在一个示例上跑过 —— 都写清楚 -->

## 关联 issue

<!-- Closes #123 -->
