# 把打好的 mod zip 推到手机，剩下"导入"那一下由 TEF 管理器手点
#
# 用法（仓库根目录）：
#   powershell -ExecutionPolicy Bypass -File tools\push-mod.ps1 dist\RustLoader-api-selftest-android-arm64.zip
#   powershell -ExecutionPolicy Bypass -File tools\push-mod.ps1 <zip> -Serial 5af8ff1d
param(
    [Parameter(Mandatory = $true)][string]$Zip,
    [string]$Destination = "/storage/emulated/0/Download/RustLoader",
    [string]$Serial = "",
    [string]$Adb = "D:\opencode\platform-tools\adb.exe",
    [int]$Port = 5038
)

$ErrorActionPreference = "Stop"

function Fail([string]$message, [int]$code) {
    Write-Host $message -ForegroundColor Red
    exit $code
}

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

if (-not (Test-Path $Adb)) { Fail "找不到 adb: $Adb" 2 }
& $Adb -P $Port start-server 2>&1 | Out-Null

if (-not $Serial) {
    $line = @(& $Adb -P $Port devices 2>$null | Select-String -Pattern "`tdevice$") | Select-Object -First 1
    if (-not $line) { Fail "没有已授权的设备。先插线/开无线调试，运行: & '$Adb' -P $Port devices -l" 1 }
    $Serial = ($line.Line -split "`t")[0]
}

$remote = "$Destination/$(Split-Path -Leaf $zipPath)"
& $Adb -P $Port -s $Serial shell "mkdir -p '$Destination'" | Out-Null
& $Adb -P $Port -s $Serial push $zipPath $remote
if ($LASTEXITCODE -ne 0) { Fail "adb push 失败（退出码 $LASTEXITCODE）" 4 }

Write-Host ""
Write-Host "已推送到: $remote" -ForegroundColor Green
Write-Host ""
Write-Host "接下来必须手点（TEF 用 db 维护清单，拷文件不会注册）:"
Write-Host "  1. 打开 TEF 管理器 -> 模组 -> 导入/安装，选上面这个 zip"
Write-Host "  2. 启动游戏，日志出现 'mod initialized: <你的mod>' 就是装上了"
Write-Host "  3. 验证: python tools\device-test.ps1 -ModId <pkgId>"
exit 0
