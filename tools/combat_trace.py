"""Read-only timeline for one RustLoader combat reproduction (Python 3.10+)."""

import argparse
from pathlib import Path
import re
import sys

RULES = (
    ("Flail started spinning", "开始旋转", "update"),
    ("Flail released", "松手抛出", "update"),
    ("Flail held", "进入悬挂", "update"),
    ("Flail landed", "悬挂接地", "flail_ground_motion"),
    ("Flail retracting", "进入抽回", "update"),
    ("Flail recalled", "记录为收回（旧版日志）", "update"),
    ("Flail on_kill", "收到销毁回调", "projectile_killed"),
    ("Boomerang on_kill", "收到销毁回调", "projectile_killed"),
    ("Beam on_kill", "收到销毁回调", "projectile_killed"),
    ("Charge on_kill", "收到销毁回调", "projectile_killed"),
    ("Minion on_kill", "收到销毁回调", "projectile_killed"),
    ("Flail kill:", "加载器主动销毁（看 reason）", "despawn"),
    ("Boomerang kill:", "加载器主动销毁（看 reason）", "despawn"),
    ("Beam kill:", "加载器主动销毁（看 reason）", "despawn"),
    ("Charge kill:", "加载器主动销毁（看 reason）", "despawn"),
    ("Minion kill:", "加载器主动销毁（看 reason）", "despawn"),
    ("burst:", "多发发射失败", "burst_spawn"),
    ("Boomerang thrown", "回旋镖抛出", "update"),
    ("Boomerang bounced", "回旋镖撞墙回头", "own_ground_motion"),
    ("Boomerang returning", "回旋镖进入回收", "update"),
    ("Charge projectile started", "蓄力开始", "update"),
    ("Charge projectile released", "蓄力释放", "update"),
    ("Player beam started", "光束启动", "beam_hits"),
    ("Player beam hit NPC", "光束命中", "beam_hits"),
)


def configure_output():
    """控制台沿用系统代码页；被重定向（管道/文件）时统一 UTF-8，避免两边乱码。"""
    for stream in (sys.stdout, sys.stderr):
        try:
            encoding = (stream.encoding or "").replace("-", "").lower()
            if stream.isatty() and encoding != "utf8":
                continue
            stream.reconfigure(encoding="utf-8", errors="replace")
        except (AttributeError, OSError, ValueError):
            continue


def main():
    configure_output()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path, help="RustLoader 战斗模组日志")
    parser.add_argument(
        "--focus", choices=("flail", "boomerang", "charge", "beam"), default="flail"
    )
    parser.add_argument("--from-line", type=int, help="复现起始行（含）")
    parser.add_argument("--to-line", type=int, help="复现结束行（含）")
    args = parser.parse_args()
    try:
        data = args.log.read_bytes()
    except OSError as error:
        parser.error(str(error))
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    lines = data.decode(encoding, errors="replace").splitlines()
    boot = None
    for number, line in enumerate(lines, 1):
        if " starting" in line and "rustloader" in line:
            boot = (number, line.strip())
    start = args.from_line
    if start is None and boot is not None:
        start, banner = boot
        print(f"按启动标记切段：{banner}")
    if start is None:
        start = 1
    if start < 1 or (args.to_line is not None and args.to_line < start):
        parser.error("行号范围无效")
    end = min(args.to_line or len(lines), len(lines))
    prefix = {
        "flail": "Flail",
        "boomerang": "Boomerang",
        "charge": "Charge",
        "beam": "Player beam",
    }[args.focus]
    hits = []
    print(f"{args.log} | 行 {start}–{end} | {args.focus}")
    if boot is None and args.from_line is None:
        print("没有启动标记，时间窗未限定，可能混入旧版本或多次复现。")
    for number, line in enumerate(lines[start - 1:end], start):
        for marker, label, function in RULES:
            if marker.startswith(prefix) and marker in line:
                hits.append((number, line, marker))
                print(f"{number}: {label} | {line.strip()} | src/player_projectile.rs::{function}")
                break
    if not hits:
        print("未找到该武器标记。先核对实际加载的版本、日志路径和复现区间。")
        return 0

    markers = {marker for _, _, marker in hits}
    if args.focus == "flail":
        pending = None
        for number, _, marker in hits:
            if marker == "Flail held":
                pending = number
            elif marker in ("Flail retracting", "Flail recalled", "Flail on_kill"):
                pending = None
            elif marker == "Flail started spinning" and pending is not None:
                print(f"线索：第 {pending} 行悬挂后，第 {number} 行又出现旋转，中间无抽回或销毁打点。")
                pending = None
        slots = {
            match.group(1)
            for _, line, _ in hits
            if (match := re.search(r"\bslot\s+(-?\d+)", line))
        }
        if slots:
            print("日志中出现的槽位：" + "、".join(sorted(slots, key=int)))
        if "Flail landed" not in markers:
            print("缺少落地打点。检查 flail_ground_motion 是否执行、碰撞是否裁剪了向下位移。")
        if "Flail on_kill" not in markers:
            print("缺少销毁回调记录。检查回调安装和 active 状态变化。")
        print("现有日志仅能建立记录顺序。确认同一实例需要各阶段都带槽位和生成序号；销毁原因需要主动 Kill 打点或引擎侧证据。")
    elif args.focus == "boomerang":
        thrown = sum(1 for _, _, marker in hits if marker == "Boomerang thrown")
        returned = sum(1 for _, _, marker in hits if marker == "Boomerang returning")
        if returned == 0:
            print("没有回收打点：确认投出后是否到达射程（远距离才会回头），或弹幕中途被销毁。")
        elif thrown > returned:
            print(f"抛出 {thrown} 次、回收 {returned} 次：有弹幕没走到回收就消失了。")
        if "Boomerang on_kill" not in markers:
            print("缺少销毁回调记录。检查回调安装和 active 状态变化。")
        kills = [
            line
            for _, line, marker in hits
            if marker.startswith("Boomerang kill:")
        ]
        if kills:
            print("加载器主动销毁记录：")
            for line in kills:
                print(f"  {line.strip()}")
    elif args.focus == "charge" and "Charge projectile released" not in markers:
        print("未记录松手释放。检查 update 中的输入与手持物匹配，以及 mana 返回值。")
    elif args.focus == "beam" and "Player beam hit NPC" not in markers:
        print("未记录命中。先在复现中让光束穿过敌人，再检查 beam_hits 的目标过滤、线段相交和 StrikeNPC 返回值。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
