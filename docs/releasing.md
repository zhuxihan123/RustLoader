# 发布一个版本

发布 = 门禁全绿 + 产物可复现 + 说明写得让人敢装。三件事都由
`tools/release.ps1` 串起来，但它不替你决定"能不能发"。

## 版本号怎么走

- `0.x.y`：测试版。破坏性变更只在这里发生，且必须写进 CHANGELOG 的"破坏性"段。
- ABI 只追加：`sdk/src/lib.rs` 的 `ABI_VERSION` 只加不减，`RawContextV{N+1}`
  包住 `V{N}`，不重排字段。
- `versionCode` 单调递增，必须与 `Cargo.toml`、`Info.json`、`README.md`、
  `src/lib.rs` 的 `loader_info` 四处一致——`tools/check_versions.py` 会拦。

## 一条命令

```powershell
pwsh -File ./tools/release.ps1 -Ndk 'C:/ndk' -KernelLib 'C:/libtefkernel.windows.x86_64.dll'
```

它按顺序做：

1. `tools/check.ps1`：`cargo fmt --check`、`cargo check --workspace --all-targets`、
   能力表是否过期、四处版本是否一致、每个 mod 的清单 ABI 是否够用。
2. 跑 `tools/test_*.py` 全部工具自测。
3. `tools/check_links.py`：文档里没有指向空文件的相对链接。
4. `tools/build-android.ps1`：交叉编译整个 workspace，打包加载器与全部示例。
5. 在独立暂存目录验证加载器元数据，再保存成 `dist/RustLoader-<版本>-android-arm64.zip`。
6. 生成 `dist/SHA256SUMS.txt`（sha256 + 文件名 + 字节数）。
7. 从 `CHANGELOG.md` 抽本版小节，生成 `dist/RELEASE-<版本>.md`（附产物表）。

`-SkipGates` 只重打产物；`-SkipBuild` 只为已存在、内嵌版本相符的 Loader 包重算校验和与说明。

## 手动发布（没有 NDK / 内核库时）

门禁可以完整跑，构建不行——`build-android.ps1` 需要 NDK 和一份能在打包机上运行的
TEFKernel 动态库（导出 TEFPkg API）来生成 `rustloader.tefpkg`。

```powershell
pwsh -File ./tools/check.ps1
pwsh -File ./tools/release.ps1 -SkipBuild      # 仅使用现有的当前版本 Loader 包
```

没有内核库也能发**示例包**（不含 `rustloader.tefpkg`），但要明确告诉用户
"这是示例，不是加载器"。

## 产物清单

| 文件 | 是什么 |
| --- | --- |
| `RustLoader-<版本>-android-arm64.zip` | 加载器安装包（TEF 导入） |
| `RustLoader-<示例名>-android-arm64.zip` | 示例模组，可单独安装 |
| `SHA256SUMS.txt` | 本轮构建产物的校验和 |
| `RELEASE-<版本>.md` | 发布说明正文（CHANGELOG 小节 + 产物表） |

安装包命名里的平台后缀必须保留：TEF 按 `android.arm64` 选 `.so`。

## 发出去之前

- [ ] 真机验收过 `docs/release-notes.md` 的清单（至少装载、一次核心交互、卸载）
- [ ] `CHANGELOG.md` 的本版小节写清了"用户能感觉到什么"，不是"改了哪几行代码"
- [ ] `docs/release-notes.md` 的"已知问题"更新到本版（宁可多写）
- [ ] `docs/status.json` 里本版相关的条目状态与注记更新
- [ ] `README.md` 的版本表、`docs/README.md` 的索引没有指向已删文件

## 打 tag 与 GitHub Release

```powershell
git tag -a v0.1.84 -m "RustLoader 0.1.84"
git push origin main v0.1.84
```

推送版本 tag 后，GitHub 工作流会创建 Release 草稿。也可在 Actions 手动指定已存在的 tag。正文用 `dist/RELEASE-<版本>.md`，附件放
加载器包、示例包和 `SHA256SUMS.txt`。**不要**把 `dist/` 提交进仓库
（已在 `.gitignore`）。

## 撤回一个版本

测试版出问题时优先**发新版本**而不是改 tag：已安装的用户手里是旧包。
如果必须撤：

1. 在 GitHub Release 上把它标记为 Pre-release 或删除附件；
2. 在 `docs/release-notes.md` 顶部写明"哪个版本有问题、回退到哪个版本、怎么装回去"；
3. 修完发新 `versionCode`，不要复用旧号（TEF 按 versionCode 判断升级）。
