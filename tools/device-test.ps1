# 一键真机测试：查设备 -> 清日志 -> 启动游戏 -> 抓日志 -> 分诊 -> 红/绿
#
# 用法（在 RustLoader 仓库根目录）：
#   powershell -ExecutionPolicy Bypass -File tools\device-test.ps1 -ModId zhuxihan123.rustloader.test.api-combat
# 或双击 tools\device-test.bat，把模组 ID 作为第一个参数。
#
# 不需要 -ModId 也能用：只抓 logcat，不抓模组日志。

param(
    [string]$Serial = "",
    [string]$Package = "com.and.games505.Terraria",
    [string]$ModId = "",
    [string]$Adb = "adb",
    [int]$Port = 0,
    [int]$WaitSeconds = 45,
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"

# 输出统一成 UTF-8，避免在中文 Windows 控制台/管道里变成乱码
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch { }

$repo = Split-Path -Parent $PSScriptRoot

# -P 只在显式指定端口时传：USB 直连不需要，无线调试才用
$portArgs = if ($Port -gt 0) { @("-P", "$Port") } else { @() }
$work = Join-Path $repo "artifacts"
$adbTemp = Join-Path $work "adb-temp"
New-Item -ItemType Directory -Force -Path $adbTemp | Out-Null
$env:TEMP = $adbTemp
$env:TMP = $adbTemp

function Fail([string]$message, [int]$code) {
    Write-Host $message -ForegroundColor Red
    exit $code
}

if (-not (Get-Command $Adb -ErrorAction SilentlyContinue) -and -not (Test-Path $Adb)) {
    Fail "找不到 adb: $Adb（装 platform-tools 并加进 PATH，或用 -Adb 指路径）" 2
}

& $Adb @portArgs start-server 2>&1 | Out-Null

$deviceLines = @(& $Adb @portArgs devices 2>$null | Select-String -Pattern "`tdevice$")
if (-not $Serial) {
    if ($deviceLines.Count -eq 0) {
        Fail "没有已授权的设备。先插线/开无线调试，运行: & '$Adb' devices -l" 1
    }
    $Serial = ($deviceLines[0].Line -split "`t")[0]
}

$model = ((& $Adb @portArgs -s $Serial shell getprop ro.product.model) -join "").Trim()
Write-Host "设备: $Serial ($model)" -ForegroundColor Cyan

# PowerShell 5.1 会把原生命令写到 stderr 的行当成 ErrorRecord，
# 配合 $ErrorActionPreference = "Stop" 会直接中断（monkey 就会这样）。
# 这里统一吃掉 stderr，避免"命令其实成功了、脚本却挂了"。
function Run-Adb {
    param([Parameter(ValueFromRemainingArguments = $true)][string[]]$Arguments)
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try { & $Adb @portArgs -s $Serial @Arguments 2>&1 } finally { $ErrorActionPreference = $previous }
}

$installed = & $Adb @portArgs -s $Serial shell pm list packages $Package 2>$null
if (-not ($installed -match [regex]::Escape($Package))) {
    Fail "设备上没有安装 $Package；先装游戏和目标 Loader 包。" 1
}

$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$dir = Join-Path $work "device-test\$stamp"
New-Item -ItemType Directory -Force -Path $dir | Out-Null

$modLog = "/storage/emulated/0/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader/logs/$ModId/rustloader.log"

Write-Host "[1/4] 清空 logcat$(if ($ModId) { ' 和模组日志' })..." -ForegroundColor Cyan
& $Adb @portArgs -s $Serial logcat -c 2>&1 | Out-Null
if ($ModId) {
    Run-Adb shell "rm -f '$modLog'" | Out-Null
}

if ($NoLaunch) {
    Write-Host "[2/4] 跳过启动（-NoLaunch）" -ForegroundColor Yellow
} else {
    Write-Host "[2/4] 启动 $Package，等待 $WaitSeconds 秒..." -ForegroundColor Cyan
    Run-Adb shell monkey -p $Package -c android.intent.category.LAUNCHER 1 | Out-Null
    Start-Sleep -Seconds $WaitSeconds
}

Write-Host "[3/4] 抓日志..." -ForegroundColor Cyan
$logcatPath = Join-Path $dir "logcat.txt"
Run-Adb logcat -d -t 40000 | Out-File -FilePath $logcatPath -Encoding utf8

$loaderPath = $null
if ($ModId) {
    $loaderPath = Join-Path $dir "rustloader.log"
    Run-Adb shell "cat '$modLog'" | Out-File -FilePath $loaderPath -Encoding utf8
    if ((Get-Item $loaderPath).Length -eq 0) {
        Write-Host "      模组日志为空：模组可能没被加载，或 ModId 写错。" -ForegroundColor Yellow
    }
}

function Test-Python([string]$exe, [string[]]$extra) {
    $out = & $exe @extra --version 2>&1
    return ($LASTEXITCODE -eq 0 -and (($out -join " ") -match "Python 3\."))
}

$py = $null
$pyArgs = @()
$candidates = @()
if (Get-Command py -ErrorAction SilentlyContinue) { $candidates += , @("py", @("-3")) }
if (Get-Command python -ErrorAction SilentlyContinue) { $candidates += , @("python", @()) }
$dshPython = Get-ChildItem "$env:USERPROFILE\.dsh\dsh-runtimes\*\dependencies\python\python.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($dshPython) { $candidates += , @($dshPython.FullName, @()) }

foreach ($candidate in $candidates) {
    $exe = $candidate[0]
    $extra = $candidate[1]
    if (Test-Python $exe $extra) { $py = $exe; $pyArgs = $extra; break }
}
if (-not $py) { Fail "找不到 Python 3；安装 Python 3.11+ 或设置 PATH。" 2 }

Write-Host "[4/4] 分诊..." -ForegroundColor Cyan
$files = @($logcatPath)
if ($loaderPath -and (Test-Path $loaderPath)) { $files += $loaderPath }

& $py @pyArgs (Join-Path $repo "tools\triage_log.py") "--strict" @files
$triageCode = $LASTEXITCODE

Write-Host ""
if ($triageCode -eq 0) {
    Write-Host "结果: 绿 — 没有 panic 或 loader 错误" -ForegroundColor Green
} else {
    Write-Host "结果: 红 — 有 panic 或 loader 错误，看上面的文件:行" -ForegroundColor Red
    $shot = Join-Path $dir "screenshot.png"
    $shotArgs = $portArgs + @("-s", $Serial, "exec-out", "screencap", "-p")
    Start-Process -FilePath $Adb -ArgumentList $shotArgs -RedirectStandardOutput $shot -NoNewWindow -Wait
    Write-Host "      失败截图: $shot" -ForegroundColor Yellow
}
Write-Host "原始日志: $dir" -ForegroundColor Cyan
exit $(if ($triageCode -eq 0) { 0 } else { 1 })
