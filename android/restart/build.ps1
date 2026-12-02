param(
    [Parameter(Mandatory)][string]$Jdk,
    [Parameter(Mandatory)][string]$AndroidJar,
    [Parameter(Mandatory)][string]$D8
)

$ErrorActionPreference = 'Stop'
$env:JAVA_HOME = (Resolve-Path $Jdk).Path
$working = Join-Path ([IO.Path]::GetTempPath()) ("rustloader-dex-" + [guid]::NewGuid())
$classes = New-Item -ItemType Directory -Path $working
try {
    & "$env:JAVA_HOME/bin/javac.exe" --release 8 -classpath $AndroidJar -d $classes.FullName "$PSScriptRoot/WorkshopRestart.java"
    if ($LASTEXITCODE) { throw 'javac failed' }
    & $D8 --min-api 26 --lib $AndroidJar --output $classes.FullName "$working/org/rustloader/android/WorkshopRestart.class"
    if ($LASTEXITCODE) { throw 'd8 failed' }
    $encoded = [Convert]::ToBase64String([IO.File]::ReadAllBytes("$working/classes.dex"))
    [IO.File]::WriteAllText("$PSScriptRoot/WorkshopRestart.dex.base64", $encoded)
} finally {
    [IO.File]::Delete("$working/classes.dex")
    [IO.File]::Delete("$working/org/rustloader/android/WorkshopRestart.class")
    foreach ($folder in @('org/rustloader/android', 'org/rustloader', 'org', '')) {
        $path = Join-Path $working $folder
        if ([IO.Directory]::Exists($path)) { [IO.Directory]::Delete($path) }
    }
}
