# 构建标识（反射门控的输入）

反射第一版只读原版字段，读错就会出内存问题。所以在启用反射之前，loader 必须能证明
“我现在跑的这一份游戏，就是我核对过字段表的那一份”。

识别方式是 **两个文件的 SHA-256 二元组**（见 `handoff/declarative/28-gpt-contract.md`）：

| 文件 | 作用 |
| --- | --- |
| `libil2cpp.so` | 代码与偏移：字段布局、方法体都在这份镜像里 |
| `global-metadata.dat` | 类型/字段元数据：名字、类型、静态标记的来源 |

游戏版本号只作诊断，不能作为门控——同一个 `1.4.6` 可能有不同的补丁构建。

## 真机实测（2026-12-01）

设备：`5af8ff1d`（25019PNF3C），Android 17，ABI `arm64-v8a`。
游戏：`com.and.games505.Terraria`，`versionName=1.4.6`，`versionCode=301763`，
安装时间 2026-11-29 21:50。

| 文件 | 大小 | SHA-256 |
| --- | --- | --- |
| `lib/arm64/libil2cpp.so` | 55,240,720 B | `1be99195a1da021902074a9f8a7f84ffb2f144f8501ab6d9c6f8bae3026ee28c` |
| `assets/bin/Data/Managed/Metadata/global-metadata.dat` | 9,057,940 B | `eecc3b74218249d709c336517fa3dc9f2e289167544cb6a66ccb2855db3bdcbd` |

APK：`/data/app/~~_G2kBGOMWIpfcHq-nNq8iQ==/com.and.games505.Terraria-KY7CuFODY62wyvgKBgsYNw==/base.apk`，
225,274,200 B。

## 读取路径已经验证可行

1. **`libil2cpp.so` 是解压出来的**（不是从 APK 里加载的）：
   `/data/app/<hash>/com.and.games505.Terraria-<hash>/lib/arm64/libil2cpp.so`，
   权限 `-rwxr-xr-x system system`，loader 与游戏同 uid，直接读文件即可。
2. **`global-metadata.dat` 在 APK 里是 Deflate 压缩的**（9,057,940 → 2,723,394，
   压缩率 70%），不能按偏移直接读，必须先解压。
   `unzip -p base.apk <path> | sha256sum` 实测可用。

耗时（设备上 `time`，页缓存已热）：

| 操作 | real |
| --- | --- |
| `sha256sum libil2cpp.so`（55 MB） | 0.06 s |
| `unzip -p ... \| sha256sum`（9 MB 解压 + 哈希） | 0.04 s |

冷缓存要重测（清 page cache 不可行，可重装游戏后立刻测一次）。

## 对实现的要求

- **顺序**：先限长/限块读，再哈希；不要一次把 55 MB 读进内存，分块 1 MiB。
- **解压**：Android 自带 `libz.so`，loader 已经加载系统库，不需要新增 Rust 依赖；
  用 `inflate` 流式解出 metadata 再哈希，峰值内存约 32 KiB 窗口。
- **路径来源**：APK 路径带安装哈希，不能写死。运行时从 `/proc/self/maps` 里找到
  `libil2cpp.so` 的映射路径，向上两级得到 `lib/arm64` 的父目录即安装目录，再拼
  `base.apk`；或读 `/proc/self/exe` 不可用时的兜底。
- **失败处理**：读不到、解压失败、哈希不匹配 → 反射能力标记为不可用，**其它功能照常**，
  loader 日志写一行 `reflection: build identity unavailable (<reason>)`。
- **只算一次**：结果缓存在进程内，模组初始化前必须已经确定。

## 已知风险

1. 游戏更新会同时改变两个哈希 → 反射自动关闭，直到字段表按新构建重新核对。
2. 第三方改包（签名重打包）哈希必然不同 → 这是安全边界，不是 bug。
3. `unzip -p` 依赖 `toybox`，只能用于验证；loader 里要用 `libz` 自己实现。
