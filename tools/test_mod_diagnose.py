"""mod_diagnose.py 的回归测试：信号分类、对照计数、业务关键词、源码候选。"""

from pathlib import Path
import subprocess
import sys
import tempfile

TOOL = Path(__file__).with_name("mod_diagnose.py")
CASES = []


def case(name):
    def register(function):
        CASES.append((name, function))
        return function

    return register


def run(*arguments):
    result = subprocess.run(
        [sys.executable, str(TOOL), *map(str, arguments)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return result.returncode, result.stdout + result.stderr


def write(directory, name, lines):
    path = Path(directory) / name
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


@case("signals-are-labelled")
def signals(directory):
    log = write(
        directory,
        "build.log",
        [
            "Compiling rustloader v0.1.76",
            "error[E0308]: mismatched types",
            "[ERROR] register_item rejected (code -2)",
            "[ERROR] SELFTEST case=bind status=FAIL",
            "Fatal signal 11 (SIGSEGV)",
        ],
    )
    code, output = run(log)
    assert code == 0, output
    assert "编译" in output and "注册或初始化" in output, output
    assert "测试失败" in output and "崩溃" in output, output
    assert "error[E0308]" in output, output


@case("baseline-counts-compare")
def baseline(directory):
    failed = write(directory, "failed.log", ["error[E0308]: one", "error[E0308]: two", "error[E0308]: three"])
    ok = write(directory, "ok.log", ["Compiling rustloader", "Finished"])
    code, output = run(failed, "--baseline", ok)
    assert code == 0, output
    assert "匹配数（复现 / 对照）" in output, output
    assert "编译: 3 / 0" in output, output


@case("business-keyword-and-window")
def keyword(directory):
    log = write(
        directory,
        "session.log",
        [
            "[INFO] rustloader 0.1.76 (ABI 24) starting",
            "[INFO] Flail started spinning",
            "[INFO] recipe rejected after 2 turns",
        ],
    )
    code, output = run(log, "--from-line", "2", "--match", "recipe")
    assert code == 0, output
    assert "行 2–3" in output, output
    assert "recipe rejected" in output, output


@case("source-lookup-finds-callsite")
def source(directory):
    source = Path(directory) / "src"
    source.mkdir()
    (source / "combat.rs").write_text(
        "fn ground() {\n    report(b\"Flail landed: retained\");\n}\n", encoding="utf-8"
    )
    log = write(directory, "combat.log", ["[INFO] Flail landed: retained"])
    code, output = run(log, "--source", directory, "--source-key", "Flail landed")
    assert code == 0, output
    assert "combat.rs:2" in output, output


@case("bad-range-rejected")
def bad_range(directory):
    log = write(directory, "range.log", ["line one"])
    code, output = run(log, "--from-line", "3", "--to-line", "1")
    assert code != 0, output
    assert "行号范围" in output, output


@case("window-past-file-is-explained")
def window_past_file(directory):
    long_log = write(directory, "long.log", [f"line {index}" for index in range(1, 41)])
    short_log = write(directory, "short.log", ["error[E0308]: one"])
    code, output = run(long_log, short_log, "--from-line", "30")
    assert code == 0, output
    assert "short.log | 只有 1 行，起始行 30 超出范围" in output, output
    assert "行 30–1" not in output, output


def configure_output():
    """控制台沿用系统代码页；被重定向时统一 UTF-8（子进程输出按 UTF-8 解码）。"""
    stream = sys.stdout
    try:
        encoding = (stream.encoding or "").replace("-", "").lower()
        if not (stream.isatty() and encoding != "utf8"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    except (AttributeError, OSError, ValueError):
        pass


def main():
    configure_output()
    failures = 0
    for name, function in CASES:
        try:
            with tempfile.TemporaryDirectory() as directory:
                function(directory)
            print(f"PASS {name}")
        except AssertionError as error:
            failures += 1
            text = str(error).encode("utf-8", "replace").decode("utf-8", "replace")
            print(f"FAIL {name}: {text}")
    print(f"{len(CASES) - failures}/{len(CASES)} passed")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
