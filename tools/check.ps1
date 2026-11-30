param([switch]$Fix, [string]$Python = '')

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if ($Fix) {
        cargo fmt --all
    } else {
        cargo fmt --all --check
    }
    if ($LASTEXITCODE -ne 0) { throw 'cargo fmt failed (run: pwsh -File tools/check.ps1 -Fix)' }

    cargo check --workspace --all-targets
    if ($LASTEXITCODE -ne 0) { throw 'cargo check failed' }

    # 解析顺序：-Python 参数 / RUSTLOADER_PYTHON 环境变量 / PATH 上的 py|python3|python。
    # 必须能打印 "Python 3"，否则 Windows 自带的商店占位程序会被误当成解释器。
    $python = $Python
    if (-not $python) { $python = $env:RUSTLOADER_PYTHON }
    if (-not $python) {
        foreach ($candidate in @('py', 'python3', 'python')) {
            $cmd = Get-Command $candidate -ErrorAction SilentlyContinue
            if (-not $cmd) { continue }
            $out = (& $cmd.Source --version 2>&1) -join ' '
            if ($LASTEXITCODE -eq 0 -and $out -match 'Python 3\.') { $python = $cmd.Source; break }
        }
    }
    if (-not $python) {
        throw 'python 3 not found (set RUSTLOADER_PYTHON or put python3 on PATH; the Windows Store stub does not count)'
    }

    & $python tools/gen_capabilities.py --check
    if ($LASTEXITCODE -ne 0) {
        throw 'docs/capabilities.* is out of date (run: python tools/gen_capabilities.py)'
    }

    & $python tools/check_abi.py
    if ($LASTEXITCODE -ne 0) {
        throw 'a mod manifest declares a lower api_version than its code needs (see tools/check_abi.py)'
    }

    & $python tools/check_versions.py
    if ($LASTEXITCODE -ne 0) {
        throw 'versions are inconsistent across Cargo/Info/README/loader_info (see tools/check_versions.py)'
    }

    & $python tools/check_links.py
    if ($LASTEXITCODE -ne 0) {
        throw 'a Markdown link points at a missing file (see tools/check_links.py)'
    }

    & $python tools/check_yaml.py
    if ($LASTEXITCODE -eq 1) {
        throw 'a YAML file does not parse (see tools/check_yaml.py)'
    }
    if ($LASTEXITCODE -eq 2) { Write-Host 'skip yaml (pip install pyyaml)' -ForegroundColor Yellow }

    cargo clippy --version *> $null
    if ($LASTEXITCODE -eq 0) {
        cargo clippy --workspace --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'cargo clippy failed' }
    }
    else {
        Write-Host 'skip clippy (not installed: rustup component add clippy)' -ForegroundColor Yellow
    }

    Write-Host 'check: ok'
}
finally {
    Pop-Location
}
