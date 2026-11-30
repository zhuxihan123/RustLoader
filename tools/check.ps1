param([switch]$Fix)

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

    $python = $null
    foreach ($candidate in @('py', 'python3', 'python')) {
        $cmd = Get-Command $candidate -ErrorAction SilentlyContinue
        if (-not $cmd) { continue }
        & $cmd.Source --version *> $null
        if ($LASTEXITCODE -eq 0) { $python = $cmd.Source; break }
    }
    if (-not $python) { throw 'python 3 not found (Windows Store stub does not count)' }

    & $python tools/gen_capabilities.py --check
    if ($LASTEXITCODE -ne 0) {
        throw 'docs/capabilities.* is out of date (run: python tools/gen_capabilities.py)'
    }

    & $python tools/check_abi.py
    if ($LASTEXITCODE -ne 0) {
        throw 'a mod manifest declares a lower api_version than its code needs (see tools/check_abi.py)'
    }

    Write-Host 'check: ok'
}
finally {
    Pop-Location
}
