"""Read-only evidence collection for mod builds and game reproductions."""
import argparse
from collections import Counter
from pathlib import Path
import re
import subprocess
import sys

SIGNALS = {
    "编译": r"\berror\[E\d+\]|could not compile|linking with .* failed|Traceback",
    "加载": r"load_mod failed|failed to (load|open)|missing rust_mod_init|ABI.*(?:unsupported|required)",
    "注册或初始化": r"register.*(?:failed|rejected)|could not register|init.*fail|invalid item options|缺内核能力",
    "测试失败": r"SELFTEST.*(?:FAIL|failed=[1-9])|test result: FAILED",
    "崩溃": r"FATAL EXCEPTION|Fatal signal|SIGSEGV|panicked at|panic:",
}


def read(path):
    data = path.read_bytes()
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    return data.decode(encoding, errors="replace").splitlines()


def scan(paths, start, end, patterns, context, limit):
    counts = Counter()
    for path in paths:
        lines = read(path)
        if start > len(lines):
            print(
                f"\n{path} | 只有 {len(lines)} 行，起始行 {start} 超出范围"
                "（行号窗口一般只给单个复现日志，多文件时每份都按同一窗口切）"
            )
            continue
        last = min(len(lines), end or len(lines))
        print(f"\n{path} | 行 {start}–{last}")
        matched = []
        for row in range(start - 1, last):
            labels = [name for name, pattern in patterns if pattern.search(lines[row])]
            if labels:
                counts.update(labels)
                matched.append((row, labels))
        for row, labels in matched[:limit]:
            print(f"  {row + 1}: [{', '.join(labels)}] {lines[row].strip()}")
            for index in range(max(start - 1, row - context), min(last, row + context + 1)):
                if index != row:
                    print(f"    {index + 1}: {lines[index].strip()}")
        if len(matched) > limit:
            print(f"  另有 {len(matched) - limit} 行匹配。计数包含这些行。")
        if not matched:
            print("  未匹配。请确认复现区间或补充业务关键词。")
    return counts


SOURCE_SUFFIXES = (".rs", ".py", ".ps1", ".cs", ".cpp", ".h", ".toml", ".json")
SOURCE_SKIP = {"target", "dist", ".git", "artifacts", "node_modules"}


def python_source_locations(root, query, limit):
    """没有 rg 时的退路：只读遍历源码后缀，逐行做大小写不敏感的包含匹配。"""
    needle = query.lower()
    found = 0
    for path in sorted(Path(root).rglob("*")):
        if found >= limit:
            break
        if not path.is_file() or path.suffix.lower() not in SOURCE_SUFFIXES:
            continue
        if any(part in SOURCE_SKIP for part in path.parts):
            continue
        try:
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        except OSError:
            continue
        for number, line in enumerate(lines, 1):
            if needle in line.lower():
                print(f"{path}:{number}: {line.strip()}")
                found += 1
                if found >= limit:
                    break
    if not found:
        print("未找到字面匹配。可用 --source-key 指定函数名或日志里的稳定片段。")


def source_locations(root, queries, limit):
    for query in queries:
        try:
            result = subprocess.run(
                ["rg", "--no-heading", "--color", "never", "-n", "-i", "-F",
                 "-M", "500", "-g", "*.{rs,py,ps1,cs,cpp,h,toml,json}",
                 "-g", "!target/**", "-g", "!dist/**", "--", query, str(root)],
                capture_output=True, encoding="utf-8", errors="replace", check=False,
            )
        except FileNotFoundError:
            print(f"\n源码候选：{query}（未安装 ripgrep，改用 Python 遍历）")
            python_source_locations(root, query, limit)
            continue
        print(f"\n源码候选：{query}")
        lines = result.stdout.splitlines()
        if result.returncode > 1:
            print(result.stderr.strip())
        elif lines:
            print("\n".join(lines[:limit]))
        else:
            print("未找到字面匹配。可用 --source-key 指定函数名或日志里的稳定片段。")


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
    parser.add_argument("logs", nargs="+", type=Path)
    parser.add_argument("--version", help="本次实际加载的 Loader 和模组版本")
    parser.add_argument("--object", help="对象 ID、槽位和生成序号等")
    parser.add_argument("--expect", action="append", default=[], help="本次预期观察到的日志标记，可重复")
    parser.add_argument("--baseline", action="append", type=Path, default=[])
    parser.add_argument("--match", action="append", default=[], help="业务关键词，可重复")
    parser.add_argument("--regex", action="append", default=[], help="业务正则，可重复")
    parser.add_argument("--from-line", type=int, default=1)
    parser.add_argument("--to-line", type=int)
    parser.add_argument("--context", type=int, default=1)
    parser.add_argument("--limit", type=int, default=20)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--source-key", action="append", default=[])
    args = parser.parse_args()
    if args.from_line < 1 or args.limit < 1 or args.context < 0 or (
        args.to_line is not None and args.to_line < args.from_line
    ):
        parser.error("行号范围、上下文或输出上限无效")
    try:
        patterns = [(label, re.compile(pattern, re.I)) for label, pattern in SIGNALS.items()]
        patterns += [(word, re.compile(re.escape(word), re.I)) for word in args.match]
        patterns += [(expr, re.compile(expr, re.I)) for expr in args.regex]
        patterns += [(marker, re.compile(re.escape(marker), re.I)) for marker in args.expect
                     if marker not in args.match]
        if args.expect:
            print(f"版本：{args.version or '未提供'} | 对象：{args.object or '未提供'}")
            if not args.version or not args.object or args.to_line is None:
                print("证据范围未定全：补上版本、对象和本次复现的行号范围。")
        print("复现日志（多文件按输入顺序列出，行号范围分别应用）")
        observed = scan(args.logs, args.from_line, args.to_line, patterns, args.context, args.limit)
        if args.expect:
            print("\n证据清单（当前窗口）")
            for marker in dict.fromkeys(args.expect):
                count = observed[marker]
                if count:
                    print(f"  已记录：{marker}（{count} 行）")
                else:
                    print(f"  未观测：{marker}（不能据此判断该分支未执行）")
            print("命中表示文字出现过。对应版本和对象仍需核对日志原文。")
        if args.baseline:
            print("\n对照日志（整份）")
            baseline = scan(args.baseline, 1, None, patterns, 0, args.limit)
            print("\n匹配数（复现 / 对照）")
            for label in sorted(observed.keys() | baseline.keys()):
                print(f"  {label}: {observed[label]} / {baseline[label]}")
        if args.source:
            source_locations(args.source, dict.fromkeys(args.source_key + args.match), args.limit)
    except (OSError, re.error) as error:
        parser.error(str(error))
    print("\n判读：计数和源码位置是线索。先核对版本与复现区间，再用同一次执行的记录验证因果。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
