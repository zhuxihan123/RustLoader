param(
    [Parameter(Mandatory)]
    [string]$Serial,
    [string]$Adb = 'adb',
    [ValidateRange(5, 120)]
    [int]$TimeoutSeconds = 35,
    [string]$StartupList
)

$ErrorActionPreference = 'Stop'
$gamePackage = 'com.and.games505.Terraria'
$gameActivity = "$gamePackage/com.unity3d.player.UnityPlayerActivity"
$loaderPath = '/sdcard/Android/data/eternal.future.tefmanager/files/mods/zhuxihan123.rustloader'
$logPath = "$loaderPath/logs/workshop/rustloader.log"
$enablePath = "$loaderPath/enables.txt"

function Invoke-Device {
    $output = & $Adb -s $Serial @args
    if ($LASTEXITCODE -ne 0) { throw "ADB command failed: $($args -join ' ')" }
    return $output
}

function Start-GameAndWaitForMenu {
    param([int]$MenuTimeoutSeconds = $TimeoutSeconds)

    # Establish the log cursor before stopping the old process.
    $lineCount = (Invoke-Device shell wc -l $logPath) -split '\s+' |
        Where-Object { $_ } | Select-Object -First 1
    $firstNewLine = [int]$lineCount + 1
    $timer = [Diagnostics.Stopwatch]::StartNew()
    Invoke-Device shell am force-stop $gamePackage
    Invoke-Device shell am start -W -n $gameActivity -a android.intent.action.MAIN -c android.intent.category.LAUNCHER
    $processId = (Invoke-Device shell pidof $gamePackage).Trim()
    if ($processId -notmatch '^\d+$') { throw "Unexpected Terraria PID: $processId" }

    while ($timer.Elapsed.TotalSeconds -lt $MenuTimeoutSeconds) {
        $lines = Invoke-Device shell tail -n "+$firstNewLine" $logPath
        if ($lines -match "workshop: main menu ready pid=$processId\s*$") {
            $timer.Stop()
            [pscustomobject]@{
                GamePid = $processId
                MainMenuReadyMilliseconds = $timer.ElapsedMilliseconds
            }
            return
        }
        Start-Sleep -Milliseconds 250
    }

    throw "Terraria PID $processId did not report main-menu readiness within $MenuTimeoutSeconds seconds."
}

if (!$StartupList) {
    Start-GameAndWaitForMenu
    return
}

$ids = @(Get-Content -LiteralPath $StartupList | ForEach-Object { $_.Trim() } | Where-Object { $_ } | Select-Object -Unique)
foreach ($id in $ids) {
    if ($id -notmatch '\A[a-z0-9][a-z0-9._-]{0,127}\z') { throw "Invalid mod ID: $id" }
    Invoke-Device shell test -f "$loaderPath/mod/$id"
}

$transaction = [guid]::NewGuid().ToString('N')
$backup = "$enablePath.$transaction.backup"
$staged = "$enablePath.$transaction.staged"
$normalized = Join-Path ([IO.Path]::GetTempPath()) "$transaction-enables.txt"
$content = if ($ids.Count) { ($ids -join "`n") + "`n" } else { '' }
[IO.File]::WriteAllText($normalized, $content, [Text.UTF8Encoding]::new($false))
try {
    Invoke-Device shell cp $enablePath $backup
    Invoke-Device push $normalized $staged
    # Keep the manager-owned file and its permissions.
    try {
        Invoke-Device shell "cat '$staged' > '$enablePath'"
        Start-GameAndWaitForMenu
    } catch {
        $failure = $_
        try {
            Invoke-Device shell "cat '$backup' > '$enablePath'"
            Invoke-Device shell cmp $backup $enablePath
        } catch {
            throw "Could not restore the previous startup list. Backup on device: $backup. $_"
        }
        Start-GameAndWaitForMenu -MenuTimeoutSeconds 35
        throw $failure
    }
    "Previous startup list preserved at $backup"
} finally {
    [IO.File]::Delete($normalized)
}
