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
    [string]$Python,
    [switch]$SkipGates,
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch { }

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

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
if (-not $SkipBuild -and -not $KernelLib) {
    Fail '构建 Loader 发布包必须提供 -KernelLib'
}
$pythonCandidates = @($Python, $env:RUSTLOADER_PYTHON, $env:PYTHON, 'py', 'python3', 'python')
$python = $null
foreach ($candidate in $pythonCandidates) {
    if (-not $candidate) { continue }
    $command = Get-Command $candidate -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if (-not $command) { continue }
    try {
        $output = (& $command.Source --version 2>&1) -join ' '
        if ($LASTEXITCODE -eq 0 -and $output -match 'Python 3\.') {
            $python = $command.Source
            break
        }
    } catch { }
}
if (-not $python) { Fail '未找到 Python 3，请用 -Python 指定解释器' }

# ---- 门禁 ----
if (-not $SkipGates) {
    Step '门禁：check.ps1（fmt / cargo check / 能力表 / 版本 / 清单 ABI）'
    & "$PSScriptRoot/check.ps1" -Python $python


    Step '门禁：工具自测'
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

# ---- 构建或重新校验 ----
$dist = Join-Path $root 'dist'
$versionedName = "RustLoader-$version-android-arm64.zip"
$namedLoader = Join-Path $dist $versionedName

function Assert-LoaderPackage([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "缺少加载器包：$Path" }
    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    try {
        $infoEntry = $zip.GetEntry('Info.json')
        if (-not $infoEntry -or -not $zip.GetEntry('Manifest.json') -or
            -not $zip.GetEntry('rustloader.tefpkg')) {
            throw "加载器包缺少必要文件：$Path"
        }
        $reader = [IO.StreamReader]::new($infoEntry.Open())
        try { $info = $reader.ReadToEnd() | ConvertFrom-Json }
        finally { $reader.Dispose() }
        if ($info.version -ne $version -or $info.pkgId -ne 'zhuxihan123.rustloader') {
            throw "加载器包的版本或包 ID 与本次发布不一致：$Path"
        }
    } finally {
        $zip.Dispose()
    }
}

if ($SkipBuild) {
    Assert-LoaderPackage $namedLoader
    $zips = @(Get-Item -LiteralPath $namedLoader)
    Write-Host '-SkipBuild：只为当前版本的 Loader 包生成发布记录'
} else {
    Step '构建 Android 产物（加载器 + 示例）'
    New-Item -ItemType Directory -Path $dist -Force | Out-Null
    $staging = Join-Path $dist ('.release-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $staging | Out-Null
    try {
        $buildArgs = @{ KernelLib = $KernelLib; OutputDir = $staging }
        if ($Ndk) { $buildArgs.Ndk = $Ndk }
        & "$PSScriptRoot/build-android.ps1" @buildArgs
        if (-not $? -or $LASTEXITCODE -ne 0) { throw 'build-android.ps1 失败' }
        $loader = Join-Path $staging 'RustLoader-android-arm64.zip'
        Assert-LoaderPackage $loader
        Rename-Item -LiteralPath $loader -NewName $versionedName
        $zips = @(Get-ChildItem -LiteralPath $staging -File -Filter '*.zip' |
            Sort-Object Name | ForEach-Object {
                Copy-Item -LiteralPath $_.FullName -Destination $dist -Force -PassThru
            })
    } finally {
        Get-ChildItem -LiteralPath $staging -Force -File | ForEach-Object {
            Remove-Item -LiteralPath $_.FullName -Force
        }
        Remove-Item -LiteralPath $staging
    }
}

Step '生成 SHA256SUMS.txt'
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
