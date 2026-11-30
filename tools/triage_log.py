#!/usr/bin/env python3
"""把真机日志分诊成"哪一类、哪一行、该看什么"，替代人工通读。

支持三种输入（可混着传）：
  - rustloader.log   （loader 自己的日志：`[INFO] ...`）
  - runtime_*.log    （TEFKernel 启动日志：`[时间] [ERROR] ...`）
  - logcat 导出      （`MM-DD HH:MM:SS.mmm L/Tag ( pid): ...`）

用法：
  python tools/triage_log.py <日志...>            # 中文分诊报告
  python tools/triage_log.py --strict <日志...>   # 有 panic/loader 错误时退出码 1
  python tools/triage_log.py --summary-only ...   # 只输出一行机器可读摘要
  python tools/triage_log.py --all ...            # 每类不截断

退出码：0 正常；1 = --strict 且发现 panic 或 loader 错误；2 = 文件读不了。
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path

MAX_SHOWN = 8
TRUNCATE = 180

ORDER = ["panic", "selftest", "error", "capability", "abi", "register", "warn", "info"]
TITLES = {
    "panic": "崩溃 / panic",
    "selftest": "自测失败（SELFTEST FAIL）",
    "error": "错误（loader 或内核）",
    "capability": "能力 / ABI 闸门",
    "abi": "清单 / 加载",
    "register": "注册 / 引用",
    "warn": "警告",
    "info": "关键信息",
}
SEVERITY = {
    "panic": 3,
    "selftest": 3,
    "error": 2,
    "capability": 1,
    "abi": 1,
    "register": 1,
    "warn": 1,
    "info": 0,
}

RULES = [
    (
        "panic",
        (
            "panic",
            "fatal signal",
            "sigsegv",
            "sigabrt",
            "rust_begin_unwind",
            "index out of bounds",
            "abort message",
        ),
    ),
    ("error", ("[error]", " e/", "error:", "failed", "failure")),
    ("capability", ("capabilities:", "needs abi", "unsupported", "kernel lacks", "missing feature")),
    (
        "abi",
        (
            "api_version",
            "rustmod.json",
            "manifest",
            "memdl",
            "dlopen",
            "could not open",
            "missing rust_mod",
            "load_mod",
            "minversion",
        ),
    ),
    ("register", ("register_", "registered", "duplicate", "rejected", "code -2", "code -3")),
    ("warn", ("[warn]", " w/")),
]

RUSTLOADER_LINE = re.compile(r"\[(INFO|WARN|ERROR)\]")
SELFTEST_RE = re.compile(r"SELFTEST\s+case=(\S+)\s+status=(PASS|FAIL)", re.IGNORECASE)


@dataclass
class Finding:
    category: str
    path: str
    line_no: int
    text: str
    origin: str = "logcat"


@dataclass
class Report:
    files: int = 0
    lines: int = 0
    findings: list[Finding] = field(default_factory=list)
    system_signals: list[Finding] = field(default_factory=list)
    selftest_passed: int = 0
    selftest_failed: int = 0

    def add(self, finding: Finding) -> None:
        self.findings.append(finding)

    def count(self, category: str) -> int:
        return sum(1 for item in self.findings if item.category == category)

    @property
    def loader_errors(self) -> int:
        """panic、SELFTEST 失败全算；error 只算 loader/设备日志，TEF 内核自身的错误单列。"""
        return (
            self.count("panic")
            + self.selftest_failed
            + sum(1 for item in self.findings if item.category == "error" and item.origin != "kernel")
        )


def detect_kind(path: Path) -> str:
    name = path.name.lower()
    if name.endswith("rustloader.log") or name == "rustloader.log":
        return "loader"
    if "runtime_" in name or "tefkernel" in name:
        return "kernel"
    return "logcat"


def in_scope(line: str, kind: str) -> bool:
    low = line.lower()
    if "rustloader" in low or "rust_mod" in low or "rustmod" in low:
        return True
    if kind == "loader":
        return True
    if kind == "kernel" and ("[error]" in low or "[warn]" in low):
        return True
    return False


def classify(line: str, kind: str) -> str | None:
    low = line.lower()
    for category, needles in RULES:
        if any(needle in low for needle in needles):
            return category
    if kind == "loader" and RUSTLOADER_LINE.search(line):
        return "info"
    return None


def scan(path: Path, report: Report, show_all: bool) -> None:
    kind = detect_kind(path)
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError as error:
        print(f"triage: 读不了 {path}: {error}", file=sys.stderr)
        raise SystemExit(2)
    report.files += 1
    for index, line in enumerate(text.splitlines(), start=1):
        report.lines += 1
        stripped = line.strip()
        if not stripped:
            continue
        low = stripped.lower()
        match = SELFTEST_RE.search(stripped)
        if match:
            if match.group(2).upper() == "PASS":
                report.selftest_passed += 1
            else:
                report.selftest_failed += 1
                report.add(Finding("selftest", str(path), index, stripped, origin=kind))
            continue
        if "fatal signal" in low and not in_scope(stripped, kind):
            if len(report.system_signals) < MAX_SHOWN * (4 if show_all else 1):
                report.system_signals.append(
                    Finding("panic", str(path), index, stripped, origin=kind)
                )
            continue
        if not in_scope(stripped, kind):
            continue
        category = classify(stripped, kind)
        if category is None:
            continue
        report.add(Finding(category, str(path), index, stripped, origin=kind))


def short(text: str) -> str:
    text = " ".join(text.split())
    return text[:TRUNCATE] + ("…" if len(text) > TRUNCATE else "")


def print_report(report: Report, show_all: bool) -> None:
    limit = 10_000 if show_all else MAX_SHOWN
    print(f"== 分诊：{report.files} 个文件，{report.lines} 行 ==")
    for category in ORDER:
        items = [item for item in report.findings if item.category == category]
        if not items:
            continue
        print(f"\n[{TITLES[category]}] {len(items)} 条")
        for item in items[:limit]:
            print(f"  {item.path}:{item.line_no}: {short(item.text)}")
        if len(items) > limit:
            print(f"  … 还有 {len(items) - limit} 条（加 --all 显示全部）")

    if report.system_signals:
        print(f"\n[系统级崩溃信号] {len(report.system_signals)} 条（多半与本 mod 无关，仅在栈里出现本包 .so 时才查）")
        for item in report.system_signals[:limit]:
            print(f"  {item.path}:{item.line_no}: {short(item.text)}")

    print(
        "\ntriage: "
        + " ".join(f"{name}={report.count(name)}" for name in ORDER)
        + f" system_signals={len(report.system_signals)}"
        + f" selftest_passed={report.selftest_passed} selftest_failed={report.selftest_failed}"
    )
    if report.selftest_failed:
        print("结论：SELFTEST 有用例失败，先修 FAIL 的 case；它们是 mod 自己打印的断言，比画面现象更早暴露问题。")
    elif report.loader_errors:
        print("结论：有 panic 或 loader 错误，先修这一类；看上面的文件:行，对照 docs/errors.md。")
    elif report.count("capability"):
        print("结论：能力/ABI 闸门相关，确认内核版本与 rustmod.json 的 api_version。")
    else:
        print("结论：没有 panic 或 loader 错误；若现象仍在，属于数值/画面/联机问题，加 SELFTEST 探针或人工看。")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="triage_log")
    parser.add_argument("files", nargs="+")
    parser.add_argument("--all", action="store_true", help="每类不截断")
    parser.add_argument("--strict", action="store_true", help="有 panic/error 时退出码 1")
    parser.add_argument("--summary-only", action="store_true", help="只输出机器可读摘要")
    args = parser.parse_args(argv)

    report = Report()
    for name in args.files:
        path = Path(name)
        if not path.is_file():
            print(f"triage: 找不到 {name}", file=sys.stderr)
            return 2
        scan(path, report, args.all)

    if args.summary_only:
        print(
            "TRIAGE "
            + " ".join(f"{name}={report.count(name)}" for name in ORDER)
            + f" system_signals={len(report.system_signals)}"
            + f" selftest_passed={report.selftest_passed} selftest_failed={report.selftest_failed}"
        )
    else:
        print_report(report, args.all)

    if args.strict and report.loader_errors:
        return 1
    return 0


if __name__ == "__main__":
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8")
        except (AttributeError, ValueError):
            pass
    sys.exit(main(sys.argv[1:]))
