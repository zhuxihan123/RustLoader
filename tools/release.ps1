# 发布一个版本：跑门禁 → 构建全部产物 → 生成校验和与发布说明
#
# 用法（仓库根目录）：
#   pwsh -File ./tools/release.ps1 -Ndk 'C:/ndk' -KernelLib 'C:/libtefkernel.windows.x86_64.dll'
#   pwsh -File ./tools/release.ps1 -SkipGates            # 只重打产物
#   pwsh -File ./tools/release.ps1 -SkipBuild            # 只重算校验和与说明
#
# 产物都在 dist/：加载器包、各示例包、SHA256SUMS.txt、RELEASE-<版本>.md。
param(
    [string]$Ndk,
    [string]$KernelLib,
    [switch]$SkipGates,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch { }

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$started = Get-Date

function Step([string]$message) {
    Write-Host ""
    Write-Host "== $message" -ForegroundColor Cyan
}

function Fail([string]$message) {
    Write-Host "发布中止：$message" -ForegroundColor Red
    exit 1
}

# ---- 版本号以 Cargo.toml 为唯一来源 ----
$cargo = Get-Content -LiteralPath 'Cargo.toml' -Raw
$match = [regex]::Match($cargo, '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"')
if (-not $match.Success) { Fail 'Cargo.toml 里找不到 version' }
$version = $match.Groups[1].Value
Step "版本 $version"

# ---- 门禁 ----
if (-not $SkipGates) {
    Step '门禁：check.ps1（fmt / cargo check / 能力表 / 版本 / 清单 ABI）'
    & "$PSScriptRoot/check.ps1"
    if ($LASTEXITCODE -ne 0) { Fail 'check.ps1 失败' }

    Step '门禁：工具自测'
    $python = $env:RUSTLOADER_PYTHON
    if (-not $python) { $python = $env:PYTHON }
    if (-not $python) { $python = 'python' }
    Get-ChildItem -LiteralPath $PSScriptRoot -Filter 'test_*.py' |
        Sort-Object Name |
        ForEach-Object {
            & $python $_.FullName
            if ($LASTEXITCODE -ne 0) { Fail "工具自测失败：$($_.Name)" }
        }

    Step '门禁：文档相对链接'
    & $python "$PSScriptRoot/check_links.py"
    if ($LASTEXITCODE -ne 0) { Fail '文档链接检查失败' }
}

# ---- 构建 ----
if (-not $SkipBuild) {
    Step '构建 Android 产物（加载器 + 全部示例）'
    # 具名参数要用哈希表 splat；数组 splat 会按位置传，-KernelLib 会被当成 -Api 的值
    $buildArgs = @{}
    if ($Ndk) { $buildArgs['Ndk'] = $Ndk }
    if ($KernelLib) { $buildArgs['KernelLib'] = $KernelLib }
    & "$PSScriptRoot/build-android.ps1" @buildArgs
    if (-not $? -or $LASTEXITCODE -ne 0) { Fail 'build-android.ps1 失败' }
}

$dist = Join-Path $root 'dist'
if (-not (Test-Path -LiteralPath $dist)) { Fail '没有 dist/，先构建一次' }

$loader = Join-Path $dist 'RustLoader-android-arm64.zip'
if (Test-Path -LiteralPath $loader) {
    $named = Join-Path $dist "RustLoader-$version-android-arm64.zip"
    Copy-Item -LiteralPath $loader -Destination $named -Force
    Write-Host "加载器包：$named"
} else {
    Write-Host '警告：没找到加载器包，只处理已有产物' -ForegroundColor Yellow
}

# ---- 校验和 ----
Step '生成 SHA256SUMS.txt'
# 只收本次要发的包。dist/ 里还留着历史版本的产物，两步过滤：
#   1) 构建过：只留本次运行写出的文件（-SkipBuild 时无法区分，会给警告）
#   2) 同族只留最新：RustLoader-api-boss 与 RustLoader-api-boss-0.1.2 算一族
$candidates = Get-ChildItem -LiteralPath $dist -Filter '*.zip'
if (-not $SkipBuild) {
    $candidates = $candidates | Where-Object { $_.LastWriteTime -ge $started }
}
else {
    Write-Host '警告：-SkipBuild 无法区分新旧，dist/ 里已有的包都会计入' -ForegroundColor Yellow
}
$families = @{}
foreach ($zip in $candidates) {
    $key = $zip.Name -replace '(-\d+\.\d+\.\d+)?-android-arm64\.zip$', ''
    if (-not $families.ContainsKey($key) -or $zip.LastWriteTime -gt $families[$key].LastWriteTime) {
        $families[$key] = $zip
    }
}
$zips = @($families.Values | Sort-Object Name)
if ($zips.Count -eq 0) { Fail 'dist/ 里没有本次构建的包（先跑一次完整发布，别只 -SkipBuild）' }
$lines = foreach ($zip in $zips) {
    $hash = (Get-FileHash -LiteralPath $zip.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "{0}  {1}  {2}" -f $hash, $zip.Name, $zip.Length
}
$sumsPath = Join-Path $dist 'SHA256SUMS.txt'
$header = "# RustLoader $version  $((Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))`n# 格式：sha256 文件名 字节数"
Set-Content -LiteralPath $sumsPath -Value ($header + "`n" + ($lines -join "`n")) -Encoding UTF8
Write-Host "校验和：$sumsPath（$($zips.Count) 个包）"

# ---- 发布说明 ----
Step "生成 RELEASE-$version.md"
$python = $env:RUSTLOADER_PYTHON
if (-not $python) { $python = $env:PYTHON }
if (-not $python) { $python = 'python' }
$notesPath = Join-Path $dist "RELEASE-$version.md"
& $python "$PSScriptRoot/changelog_section.py" $version --out $notesPath
if ($LASTEXITCODE -ne 0) { Fail "CHANGELOG 里没有 $version 的小节" }

$table = "`n## 本版产物`n`n| 包 | 字节 | SHA-256 |`n| --- | --- | --- |`n"
foreach ($zip in $zips) {
    $hash = (Get-FileHash -LiteralPath $zip.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $table += "| ``$($zip.Name)`` | $($zip.Length) | ``$($hash.Substring(0, 16))…`` |`n"
}
$table += "`n完整校验和见 ``SHA256SUMS.txt``。安装步骤见 [docs/release-notes.md](docs/release-notes.md)。`n"
Add-Content -LiteralPath $notesPath -Value $table -Encoding UTF8
Write-Host "发布说明：$notesPath"

Step '完成'
Write-Host @"
下一步（手动）：
  1. 真机验收 release-notes 的清单
  2. git tag -a v$version -m "RustLoader $version" && git push origin v$version
  3. GitHub Release 用 dist/RELEASE-$version.md 作为正文，附上加载器包与 SHA256SUMS.txt
"@ -ForegroundColor Green
