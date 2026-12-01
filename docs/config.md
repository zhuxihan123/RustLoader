# config.json — 模组设置声明

模组可以在自己的包里放一个 `config.json`，声明它想让玩家在游戏内调整的设置项。
加载器会把声明和玩家改过的值分开存：声明在包内（只读），生效值写进模组私有目录的
`config.values.json`。

```json
{
  "schema_version": 1,
  "settings": [
    {
      "key": "power",
      "label": "威力",
      "type": "int",
      "default": 3,
      "min": 1,
      "max": 8,
      "step": 1,
      "control": ["stepper", "slider", "keypad"]
    },
    {
      "key": "mode",
      "label": "模式",
      "type": "enum",
      "default": "normal",
      "options": [
        { "key": "fast", "label": "快速" },
        { "key": "normal", "label": "普通" },
        { "key": "heavy", "label": "重击" }
      ],
      "control": ["cycle"]
    },
    {
      "key": "verbose",
      "label": "详细日志",
      "type": "bool",
      "default": false
    }
  ]
}
```

## 字段

| 字段 | 适用 | 说明 |
| --- | --- | --- |
| `key` | 全部 | 稳定标识，存进 `config.values.json` 的就是它；发布后不要改名 |
| `label` | 全部 | 显示名，最多 128 个字符 |
| `type` | 全部 | `bool` / `int` / `enum` |
| `default` | 全部 | 默认值，必须满足该类型的约束 |
| `min` `max` `step` | int | 范围与步长；`step` 必须为正，`default` 必须落在网格上 |
| `options` | enum | 有序选项，每项 `{ "key", "label" }`，最多 64 项；存盘用 `key` |
| `control` | 全部（可选） | 用哪些控件来调这一项，见下一节；不写就用该类型的默认组合 |

上限：一份 `config.json` 最多 200 项，文件最大 256 KiB（超限在解析前就被拒绝）。

## width 字段（自己排版）

每一项可以声明 `width`（百分比，20..=100，默认 100）。小技巧：

- `width` 小于 100 的项会**接着上一项往右排**，放不下自动换行。
- 例如 `width: 60` + `width: 40` 就是同一行的左右两栏。
- 内容多的项给 100 独占一行；开关类小项给 33 可以三个一行。
- 越界（<20 或 >100）会报 `out_of_range`，并按 100 处理。

```json
{ "key": "mode", "label": "模式", "type": "enum", "width": 60,
  "options": [{"key":"fast","label":"快速"},{"key":"heavy","label":"重击"}] },
{ "key": "shiny", "label": "流光", "type": "bool", "width": 40 }
```

## 画布：拖拽排版

不想手算百分比就打开 `tools/layout-editor.html`（单个 HTML，双击即用，不用装任何东西）：

1. 左上角按钮加「开关 / 数值 / 枚举」，拖动方块移动、拉右下角蓝点改大小；
2. 右侧面板改 key、label、控件、默认值；
3. 点「导出 JSON」，把内容贴进模组的 `config.json`；
4. 也能反过来「导入 config.json」，把现有布局拖成你想要的样子。

画布里的比例和游戏里一致（面板占屏幕 73%×78%，头部 10%）。

## x / y / w / h 自由坐标

只写 `width` 是"流式排版"；要完全自由摆放就写 `x`、`y`、`w`、`h`（都是**百分比**，相对设置区）。一旦写了任何一个，这一项就脱流，按百分比绝对定位：

```json
{ "key": "mode",  "label": "模式", "type": "enum",
  "x": 0, "y": 0, "w": 58, "h": 12 },
{ "key": "shiny", "label": "流光", "type": "bool",
  "x": 60, "y": 0, "w": 38, "h": 12 }
```

- `x + w` 和 `y + h` 超过 100 会报 `out_of_range`。
- 行高按 `h` 算，滑条、按钮的尺寸都会跟着行高缩放（行越高滑块越大）。
- 百分比在所有屏幕上等比缩放，不需要为不同分辨率写两套。

## control —— 作者声明控件

`control` 可以是字符串，也可以是字符串数组（数组按声明顺序展示）。

| 控件 | 可用类型 | 外观 |
| --- | --- | --- |
| `checkbox` | bool | 勾选框（默认） |
| `switch` | bool | 开关 |
| `segmented` | bool / enum | 分段按钮 |
| `stepper` | int | −/+ 按钮 |
| `slider` | int | 滑动条 |
| `keypad` | int | 点数值弹出数字键盘 |
| `cycle` | enum | ‹ › 循环切换（默认） |
| `dropdown` | enum | 下拉列表 |

不写 `control` 时的默认组合：bool → `checkbox`；int → `stepper` + `slider`；
enum → `cycle`。

控件名写错会报 `unknown_control`；控件和类型不匹配（比如给 int 配 `switch`）会报
`type_mismatch`。两种错误都会让这份声明被拒绝，加载器退回默认组合并写进日志。

## 生效值

玩家改动后，加载器把整份生效值写到模组的私有目录：

```json
{
  "schema_version": 1,
  "values": { "power": 5, "mode": "heavy", "verbose": true }
}
```

读取规则：

- 声明里没有的键、或者类型不对的值会被忽略并回落到默认；
- 单个值损坏只影响它自己，其余照常；
- 整份文件损坏时全部用默认，**不会**覆盖玩家原来的文件。

## 在模组里读取（接口待接入）

加载器侧已经能解析声明、校验、保存和读取生效值；SDK 侧的读取接口（`Context::config()`、
`ConfigView`、`on_config_applied`）还在按 31 号契约推进，尚未进公开 API。在那之前，模组可以
自己读私有目录里的 `config.values.json`：

```rust
let path = ctx.private_dir().join("config.values.json");
let text = std::fs::read_to_string(path).unwrap_or_default();
```

数值改动在面板里是按"点一下就存一次"落盘的，文件本身是
`{ "schema_version": 1, "values": { ... } }` 的形状。
