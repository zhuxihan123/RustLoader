# RustLoader

面向 Terraria PE 的独立 Rust 原生模组加载器。包 ID 为 `zhuxihan123.rustloader`，作者为 `zhuxihan123`。玩家侧使用 TEFKernel 和 RustLoader，作者侧使用本仓库的 Rust SDK。

## 当前开发范围

目标为 Android arm64 单机。当前实现包括 TEFKernel 加载入口、Rust 模组初始化与清理、ABI 校验、模组日志、私有目录和配方注册。默认 Hello 示例验证加载和日志，可选的配方示例用一块木材合成一支火把。配方要求内核同时提供注册和注销符号。已检查的 Android arm64 TEFKernel 1.1.1 发布库缺少配方回调注销符号，SDK 在该版本会返回注册不可用，默认 Hello 可以继续用于加载验证。

Star Stack 示例注册一把带蓝紫色贴图的武器和带独立贴图的普通弹幕。普通弹幕每命中 NPC 一次叠一层，第三次命中额外生成一发原版叶绿弹，由游戏执行追踪。武器配方为 10 个木材，无需合成站。默认只测试单机。

NPC 测试包 `RustLoader-api-npc-android-arm64.zip` 需要 RustLoader 0.1.7。单人世界中，用 5 个木材直接制作 **Amber Slime Summon**，在开阔处使用。应出现一只使用原版史莱姆 AI 的琥珀色 NPC。日志中的 `NPC spawned` 和 `NPC defeated` 分别用于确认生成和死亡回调。推荐用测试角色和世界进行首次真机验证。

RustLoader 0.1.9 增加三组 NPC 测试。建议每次只启用一组，用测试存档验证。

- **Rust API Boss**。用 5 个木材合成 **Crimson Slime Summon**。召唤后检查 Boss 血条和头像，用普通攻击打到半血观察加速，并检查击败后是否掉落 3 个琥珀。
- **Rust API Town NPC**。用 5 个木材合成 **Jade Keeper Summon**。检查友好 NPC 能否出现、走动和交谈。当前测试对话为固定文本，住房分配、自然入住和商店尚未接入。
- **Rust API Natural NPC**。进入开阔的单人测试世界，等普通刷怪流程运行。**Azure Slime** 的测试概率为每轮自然刷怪流程首次尝试一次，每次进世界只尝试生成一只。看到后可击败并检查 5 个凝胶。日志使用 `Natural NPC spawned` 和 `NPC loot` 区别生成和掉落。

Star Stack 需要目标内核具备物品与弹幕的注册和注销、贴图、本地化及配方接口。已检查的 Android arm64 TEFKernel 1.1.1 发布库还缺少弹幕管理器相关导出。遇到内核缺失接口时，示例会在日志报告原因并结束初始化。游戏内效果、退出清理和帧耗时待真机验证。

## 在 Windows 上构建和打包

准备 Rust、PowerShell 7 和 Android NDK。添加 Android arm64 Rust 编译目标。Steam 或 PE 存档建议分别保存，首次测试使用可丢弃的单人世界和角色。

```powershell
rustup target add aarch64-linux-android
pwsh -File .\tools\build-android.ps1 -Ndk 'D:\你的NDK目录' -KernelLib 'D:\你的TEFKernel.dll'
```

`-KernelLib` 指向能在打包电脑上运行且导出 TEFPkg API 的 TEFKernel 动态库。打包工具用它生成并校验 `rustloader.tefpkg`。省略该参数时，脚本只打包示例模组。成功后在 `dist` 目录找到 ZIP。

## 写第一个模组

从 [Hello 示例](examples/hello/src/lib.rs) 开始。修改初始化函数里的日志文本，保留 `export_mod!`，SDK 会处理动态库入口和错误返回。修改模组包 ID、作者和版本，清单中的 `parentLoader` 填 `zhuxihan123.rustloader`。

模组配置文件 `rustmod.json` 指定 `lib_name`、`version`、`version_code` 和 `api_version`。当前 SDK 使用 ABI 4，RustLoader 0.1.9 也接受此前以 ABI 2 或 3 编译的模组。Android arm64 的库文件名为 `lib<lib_name>.android.arm64.so`，放在包内 `Resources/lib/`。模组日志写到内核提供的日志目录下的 `rustloader.log`，缺省时使用模组私有目录的 `logs/`。

## Android 真机检查

1. 安装新版 `RustLoader-android-arm64.zip`。用同一批生成的 `RustMod-android-arm64.zip` 替换旧 Hello，启动游戏，检查日志是否出现 `Hello from zhuxihan123.rustloader.hello`。
2. 安装 `StarStack-android-arm64.zip`，启用 Star Stack 后重启。检查其日志是否出现 `Star Stack registered`。如果出现 `kernel lacks required` 或 `kernel lacks recipe`，记录手机版内核版本和日志后结束测试。
3. 使用可丢弃的单人角色和世界，背包放 10 个木材，打开制作栏。合成 Star Stack，检查图标和手持贴图，再确认发射的普通弹幕有独立图案。
4. 找血量足够的敌怪，让普通弹幕命中三次。日志应依次记录 `stack 1/3`、`stack 2/3`、`stack 3/3` 和 `tracking projectile spawned`。场上有其他可追踪目标时，观察额外出现的绿色弹幕是否转向。下一次普通命中应从 1 层开始。
5. 关闭游戏后禁用 Star Stack，再重启。检查示例配方是否消失。记录机型、游戏版本、TEFKernel 版本和发生问题时的操作。

TEFKernel 的 ModLoader ABI 参考 [KernelLoader](https://github.com/eternalfuture-e38299/TEFKernel-KernelLoader)，游戏配方、资源布局和 TEFPkg 条目约定参考 [LuaLoader](https://github.com/lzup333/LuaLoader)。
