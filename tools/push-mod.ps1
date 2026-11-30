# 把打好的 mod zip 推到手机，剩下"导入"那一下由 TEF 管理器手点
#
# 用法（仓库根目录）：
#   powershell -ExecutionPolicy Bypass -File tools\push-mod.ps1 dist\RustLoader-api-selftest-android-arm64.zip
#   powershell -ExecutionPolicy Bypass -File tools\push-mod.ps1 <zip> -Serial <serial>
param(
    [Parameter(Mandatory = $true)][string]$Zip,
    [string]$Destination = "/storage/emulated/0/Download/RustLoader",
    [string]$Serial = "",
    [string]$Adb = "adb",
    [int]$Port = 0
)

$ErrorActionPreference = "Stop"

function Fail([string]$message, [int]$code) {
    Write-Host $message -ForegroundColor Red
    exit $code
}

# -P 只在显式指定端口时传：USB 直连不需要，无线调试才用
$portArgs = if ($Port -gt 0) { @("-P", "$Port") } else { @() }

if (-not (Test-Path -LiteralPath $Zip)) { Fail "找不到 zip: $Zip" 2 }
$zipPath = (Resolve-Path -LiteralPath $Zip).Path

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
try {
    $names = @($archive.Entries | ForEach-Object { $_.FullName })
}
finally {
    $archive.Dispose()
}

foreach ($required in @("Info.json", "Manifest.json", "rustmod.json")) {
    if ($names -notcontains $required) {
        Fail "zip 里缺少 $required。重新跑 tools\package-android.ps1，或检查 mod 目录三件套。" 3
    }
}

if (-not (Get-Command $Adb -ErrorAction SilentlyContinue) -and -not (Test-Path $Adb)) {
    Fail "找不到 adb: $Adb（装 platform-tools 并加进 PATH，或用 -Adb 指路径）" 2
}
& $Adb @portArgs start-server 2>&1 | Out-Null

if (-not $Serial) {
    $line = @(& $Adb @portArgs devices 2>$null | Select-String -Pattern "`tdevice$") | Select-Object -First 1
    if (-not $line) { Fail "没有已授权的设备。先插线/开无线调试，运行: & '$Adb' devices -l" 1 }
    $Serial = ($line.Line -split "`t")[0]
}

$remote = "$Destination/$(Split-Path -Leaf $zipPath)"
& $Adb @portArgs -s $Serial shell "mkdir -p '$Destination'" | Out-Null
& $Adb @portArgs -s $Serial push $zipPath $remote
if ($LASTEXITCODE -ne 0) { Fail "adb push 失败（退出码 $LASTEXITCODE）" 4 }

Write-Host ""
Write-Host "已推送到: $remote" -ForegroundColor Green
Write-Host ""
Write-Host "接下来必须手点（TEF 用 db 维护清单，拷文件不会注册）:"
Write-Host "  1. 打开 TEF 管理器 -> 模组 -> 导入/安装，选上面这个 zip"
Write-Host "  2. 启动游戏，日志出现 'mod initialized: <你的mod>' 就是装上了"
Write-Host "  3. 验证: pwsh -File ./tools/device-test.ps1 -ModId <pkgId>"
exit 0
