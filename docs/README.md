# RustLoader 文档

这套文档是给**写 mod 的人**（尤其是让 AI 写 mod 的人）准备的，不是给自己人看的架构笔记。
按"你现在要做什么"选一篇读：

| 你想做的事 | 先读 |
| --- | --- |
| 第一次写一个能加载的 mod | [quickstart.md](quickstart.md) |
| 手写 Rust：行为、回调、弹幕 | [handwriting.md](handwriting.md) |
| 让 AI 改动/扩展一个 mod | [ai-authoring.md](ai-authoring.md)；AI 的第一站是 [../AGENTS.md](../AGENTS.md) |
| 只写数据做 mod，不碰 Rust（`mod.toml`） | [declarative-toml.md](declarative-toml.md) |
| 查某个能力需要哪个内核/加载器版本 | [capabilities.md](capabilities.md)（自动生成） |
| 运行时报错看不懂 | [errors.md](errors.md) |
| 把旧代码升级到结构化错误 API | [migration-0.1.67.md](migration-0.1.67.md) |
| 担心以后升级要反复适配 | [compatibility.md](compatibility.md)（破坏性变更已冻结） |
| 想改加载器或 SDK 本身 | [architecture.md](architecture.md)、[contributing.md](contributing.md) |
| 真机上 mod 行为不对，想知道为什么 | [troubleshooting.md](troubleshooting.md)（先定版本和窗口，再改代码） |
| 复测四把武器、对照预期日志 | [weapon-retest.md](weapon-retest.md)（每把武器的动作脚本 + 预期 marker） |
| 做投掷物 / 短剑这类物品，查 useStyle | [use-styles.md](use-styles.md)（编号表 + 短剑 / 投掷物两个例子） |
| 在手机上验证一个包 | [device-testing.md](device-testing.md) |
| 装到手机 / 更新 / 卸载 | [install-flow.md](install-flow.md) |
| 拿一个测试版给别人试，先看什么 | [release-notes.md](release-notes.md)（本版范围、验收清单、已知问题） |
| 不想手算坐标，想拖拽排版 | [../tools/layout-editor.html](../tools/layout-editor.html) |
| 声明模组设置、控件怎么选 | [config.md](config.md) |
| 反射为什么被关掉 / 构建标识怎么算 | [build-identity.md](build-identity.md)（两个文件的 SHA-256 门控） |
| 发一个版本 | [releasing.md](releasing.md)（门禁、产物、校验和、tag 与 Release） |
| 想清楚"对比 LuaLoader 强在哪、还缺什么" | [positioning.md](positioning.md)（形态差异、反射口设计、NDK 门槛、优先级） |
| 想让开发期安装全自动（提案） | [proposal-dev-scan.md](proposal-dev-scan.md) |
| 看项目进度、离正式版还差什么 | 运行 `tools\status.bat`（数据源 `status.json`） |
| 一键真机测试（启动、抓日志、分诊） | 运行 `tools\device-test.bat <模组ID>`，见 [device-testing.md](device-testing.md) |
| 让 GPT 帮忙做设计/评审 | [gpt-brief.md](gpt-brief.md)（整段复制即可） |
| 报 bug / 提需求 / 参与开发 | [../CONTRIBUTING.md](../CONTRIBUTING.md)、[../SECURITY.md](../SECURITY.md)、[../CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md) |
| 接下来要做什么 | [../ROADMAP.md](../ROADMAP.md) |

机器可读的能力表在 [capabilities.json](capabilities.json)，AI 可以直接读取它来决定能调用哪些 API。

## 一条命令验证文档没有过期

```powershell
python tools/gen_capabilities.py --check
```

Windows 上如果 `python` 是应用商店占位程序（运行后没有任何输出），改用 `py -3 tools/gen_capabilities.py --check`，或设置环境变量 `RUSTLOADER_PYTHON` 指向真正的解释器。

`docs/capabilities.md` 和 `docs/capabilities.json` 由 `sdk/src/error.rs` 与 `sdk/src/lib.rs` 生成。
新增方法或新增 `Feature` 后忘记更新文档，这条命令会失败——这是故意的。

## 术语

| 词 | 含义 |
| --- | --- |
| 内核 / TEFKernel | 游戏侧注入框架，负责加载 loader 和暴露游戏函数 |
| 加载器 / loader | 本仓库编译出的 `rustloader.tefpkg`，负责校验 ABI、加载 `.so`、把 `Context` 交给 mod |
| SDK | `sdk/` crate，mod 编译时链接的 Rust 库 |
| mod | 你写的 `cdylib`，导出 `rust_mod_init` / `rust_mod_cleanup` |
| ABI | 加载器与 mod 之间的二进制约定，当前 25；能力按版本号逐级开放 |
| 能力 / Feature | SDK 里可查询的特性（如 `Feature::Item`），有最低 ABI 要求 |
