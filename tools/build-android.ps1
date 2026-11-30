param(
    [string]$Ndk,
    [string]$KernelLib,
    [string]$OutputDir,
    [switch]$RecipeDemo,
    [switch]$Probe,
    [ValidateRange(21, 99)][int]$Api = 24
)
$ErrorActionPreference = 'Stop'

function Find-Ndk {
    $candidates = @()
    if ($env:ANDROID_NDK_HOME) { $candidates += $env:ANDROID_NDK_HOME }
    if ($env:ANDROID_NDK_ROOT) { $candidates += $env:ANDROID_NDK_ROOT }
    $sdks = @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT)
    if ($env:LOCALAPPDATA) { $sdks += (Join-Path $env:LOCALAPPDATA 'Android/Sdk') }
    foreach ($sdk in $sdks) {
        if (-not $sdk -or -not (Test-Path -LiteralPath $sdk)) { continue }
        $ndkDir = Join-Path $sdk 'ndk'
        if (-not (Test-Path -LiteralPath $ndkDir)) { continue }
        $candidates += Get-ChildItem -LiteralPath $ndkDir -Directory |
            Sort-Object Name -Descending | Select-Object -ExpandProperty FullName
    }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath (Join-Path $candidate 'toolchains/llvm/prebuilt/windows-x86_64/bin'))) {
            return $candidate
        }
    }
    return $null
}

if (-not $Ndk) { $Ndk = Find-Ndk }
if (-not $Ndk) {
    throw "找不到 Android NDK。设置 ANDROID_NDK_HOME，或用 -Ndk <路径> 指定；下载：https://developer.android.com/ndk/downloads"
}
$ndkPath = (Resolve-Path -LiteralPath $Ndk).Path
$linker = Join-Path $ndkPath "toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android${Api}-clang.cmd"
if (-not (Test-Path -LiteralPath $linker -PathType Leaf)) { throw "Android NDK linker not found: $linker" }
if ($KernelLib) { $KernelLib = (Resolve-Path -LiteralPath $KernelLib).Path }
$previousLinker = $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER
Push-Location $PSScriptRoot/..
try {
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $linker
    $buildArgs = @('build', '--locked', '--workspace', '--target', 'aarch64-linux-android', '--release')
    if ($RecipeDemo) { $buildArgs += @('--features', 'hello/recipe-demo') }
    if ($Probe) { $buildArgs += @('--features', 'rustloader/probe') }
    cargo @buildArgs
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed' }
    $packArgs = @{}
    $outputArgs = @{}
    if ($OutputDir) { $outputArgs.OutputDir = $OutputDir }
    if ($KernelLib) { $packArgs.KernelLib = $KernelLib }
    & .\tools\package-android.ps1 @packArgs @outputArgs
    & .\tools\package-android.ps1 @outputArgs -ModDir examples/stack-weapon `
        -ModLib target/aarch64-linux-android/release/libstack_weapon.so `
        -ModOutput StarStack-android-arm64.zip
    foreach ($testMod in 'api-lifecycle', 'api-recipe', 'api-failure', 'api-npc', 'api-boss', 'api-town', 'api-natural', 'api-segment', 'api-laser', 'api-grid', 'api-twins', 'api-twin-member', 'api-event', 'api-event-nowave', 'api-event-dawn', 'api-item', 'api-combat', 'api-selftest', 'declarative-weapon', 'api-throw', 'api-rollback-check') {
        $testLibrary = $testMod.Replace('-', '_')
        & .\tools\package-android.ps1 @outputArgs -ModDir "examples/$testMod" `
            -ModLib "target/aarch64-linux-android/release/lib$testLibrary.so" `
            -ModOutput "RustLoader-$testMod-android-arm64.zip"
    }
} finally {
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $previousLinker
    Pop-Location
}

