"""combat_trace.py 的回归测试：启动标记切段、窗口限定、marker 落位。"""

from pathlib import Path
import subprocess
import sys
import tempfile

TOOL = Path(__file__).with_name("combat_trace.py")
CASES = []


def case(name):
    def register(function):
        CASES.append((name, function))
        return function

    return register


def run(log, *arguments):
    result = subprocess.run(
        [sys.executable, str(TOOL), str(log), *arguments],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return result.returncode, result.stdout + result.stderr


def write(directory, name, lines):
    path = Path(directory) / name
    path.write_text("\r\n".join(lines) + "\r\n", encoding="utf-8")
    return path


@case("boot-marker-starts-window")
def boot_marker(directory):
    log = write(
        directory,
        "two-sessions.log",
        [
            "[INFO] rustloader 0.1.74 (ABI 24) starting",
            "[INFO] Flail recalled",
            "[INFO] rustloader 0.1.76 (ABI 24) starting",
            "[INFO] Flail started spinning",
            "[INFO] Flail released",
            "[INFO] Flail held",
            "[INFO] Flail landed: suspended projectile retained",
            "[INFO] Flail retracting",
            "[INFO] Flail on_kill: slot 0, state 4, timeLeft 0",
        ],
    )
    code, output = run(log)
    assert code == 0, output
    assert "按启动标记切段" in output, output
    assert "0.1.76" in output, output
    assert "Flail recalled" not in output, output
    assert "Flail landed" in output and "Flail on_kill" in output, output


@case("explicit-window-overrides-boot")
def explicit_window(directory):
    log = write(
        directory,
        "explicit.log",
        [
            "[INFO] rustloader 0.1.76 (ABI 24) starting",
            "[INFO] Flail started spinning",
            "[INFO] Flail released",
            "[INFO] Flail held",
            "[INFO] Flail retracting",
        ],
    )
    code, output = run(log, "--from-line", "4")
    assert code == 0, output
    assert "按启动标记切段" not in output, output
    assert "Flail started spinning" not in output, output
    assert "进入悬挂" in output and "进入抽回" in output, output


@case("missing-markers-explain")
def missing(log_directory):
    log = write(log_directory, "empty.log", ["[INFO] other mod line"])
    code, output = run(log)
    assert code == 0, output
    assert "没有启动标记" in output, output
    assert "未找到该武器标记" in output, output


@case("bad-range-rejected")
def bad_range(log_directory):
    log = write(log_directory, "range.log", ["[INFO] rustloader 0.1.76 (ABI 24) starting"])
    code, output = run(log, "--from-line", "5", "--to-line", "2")
    assert code != 0, output
    assert "行号范围无效" in output, output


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
