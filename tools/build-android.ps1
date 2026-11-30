param(
    [Parameter(Mandatory)][string]$Ndk,
    [string]$KernelLib,
    [switch]$RecipeDemo,
    [ValidateRange(21, 99)][int]$Api = 24
)
$ErrorActionPreference = 'Stop'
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
    cargo @buildArgs
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed' }
    $packArgs = @{}
    if ($KernelLib) { $packArgs.KernelLib = $KernelLib }
    & .\tools\package-android.ps1 @packArgs
    & .\tools\package-android.ps1 -ModDir examples/stack-weapon `
        -ModLib target/aarch64-linux-android/release/libstack_weapon.so `
        -ModOutput StarStack-android-arm64.zip
    foreach ($testMod in 'api-lifecycle', 'api-recipe', 'api-failure', 'api-npc', 'api-boss', 'api-town', 'api-natural', 'api-segment', 'api-laser', 'api-grid', 'api-twins', 'api-twin-member', 'api-event', 'api-event-nowave', 'api-event-dawn', 'api-item', 'api-combat') {
        $testLibrary = $testMod.Replace('-', '_')
        & .\tools\package-android.ps1 -ModDir "examples/$testMod" `
            -ModLib "target/aarch64-linux-android/release/lib$testLibrary.so" `
            -ModOutput "RustLoader-$testMod-android-arm64.zip"
    }
} finally {
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $previousLinker
    Pop-Location
}

