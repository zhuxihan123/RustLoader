param(
    [string]$KernelLib,
    [string]$ModDir,
    [string]$ModLib,
    [string]$ModOutput = 'RustMod-android-arm64.zip',
    [string]$OutputDir
)
$ErrorActionPreference = 'Stop'
# Windows PowerShell 5.1 默认没加载压缩程序集；pwsh 7 里这行也没坏处。
Add-Type -AssemblyName System.IO.Compression -ErrorAction SilentlyContinue
Add-Type -AssemblyName System.IO.Compression.FileSystem -ErrorAction SilentlyContinue
$root = Split-Path -Parent $PSScriptRoot
$release = Join-Path $root 'target/aarch64-linux-android/release'
if ($ModDir) {
    if (-not $ModLib) { throw 'package-android: -ModLib is required with -ModDir' }
    $ModDir = (Resolve-Path -LiteralPath $ModDir).Path
    $ModLib = (Resolve-Path -LiteralPath $ModLib).Path
} elseif (-not $KernelLib) {
    throw 'package-android: provide -KernelLib to package the loader, or -ModDir and -ModLib for a mod'
}
if (-not $OutputDir) { $OutputDir = Join-Path $root 'dist' }
$dist = $OutputDir
New-Item -ItemType Directory -Path $dist -Force | Out-Null

function Write-Zip($Output, $Entries) {
    $temporary = "$Output.$([guid]::NewGuid().ToString('N')).tmp"
    try {
        $zip = [IO.Compression.ZipFile]::Open($temporary, 'Create')
        try {
            foreach ($entry in $Entries.GetEnumerator()) {
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                    $zip, $entry.Value, $entry.Key) | Out-Null
            }
        } finally {
            $zip.Dispose()
        }
        if (Test-Path -LiteralPath $Output) { Remove-Item -LiteralPath $Output -Force }
        [IO.File]::Move($temporary, $Output)
    } finally {
        if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) }
    }
}

if ($KernelLib) {
    $KernelLib = (Resolve-Path -LiteralPath $KernelLib).Path
    # PowerShell 5.1 只有 .NET Framework，没有 NativeLibrary / SetDllImportResolver。
    # 先把内核库复制成固定文件名，LoadLibraryW 按绝对路径装进来，
    # DllImport 再用固定文件名命中"已加载模块"（Windows 按模块基名复用）。
    $packKernel = Join-Path $env:TEMP 'RustLoaderTEFPkg.dll'
    Copy-Item -LiteralPath $KernelLib -Destination $packKernel -Force

    # 内核库是 MinGW 构建，依赖 libwinpthread-1.dll。把它复制到临时目录并把
    # 该目录放进 PATH，LoadLibraryW 解析依赖时才能找到。
    $packDir = Split-Path -Parent $packKernel
    $pthread = Join-Path (Split-Path -Parent $KernelLib) 'libwinpthread-1.dll'
    if (-not (Test-Path -LiteralPath $pthread)) {
        $rustc = Get-Command rustc -ErrorAction SilentlyContinue
        if ($rustc) { $pthread = Join-Path (Split-Path -Parent $rustc.Source) 'libwinpthread-1.dll' }
    }
    if (-not (Test-Path -LiteralPath $pthread)) {
        $found = Get-ChildItem -Path (Join-Path $env:USERPROFILE '.rustup\toolchains') -Filter 'libwinpthread-1.dll' -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) { $pthread = $found.FullName }
    }
    if (Test-Path -LiteralPath $pthread) {
        Copy-Item -LiteralPath $pthread -Destination $packDir -Force
        $env:PATH = "$packDir;$env:PATH"
    } else {
        Write-Warning "找不到 libwinpthread-1.dll（MinGW 运行库），打包会失败。请把 mingw64\bin 加进 PATH。"
    }
    if (-not ('RustLoaderPackaging.TefPackage' -as [type])) {
        Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Runtime.InteropServices;

namespace RustLoaderPackaging {
    public static class TefPackage {
        private const string Native = "RustLoaderTEFPkg";
        private const ulong Fingerprint = 0x114514;
        private static string configuredLibrary;

        [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
        private static extern IntPtr LoadLibraryW(string path);

        [DllImport(Native, CallingConvention = CallingConvention.Cdecl)]
        private static extern int tefpkg_create_reserved_from_memory(ushort count, out IntPtr package);
        [DllImport(Native, CallingConvention = CallingConvention.Cdecl)]
        private static extern int tefpkg_add_entry_from_memory(IntPtr package, byte compression, byte level, byte[] data, uint size);
        [DllImport(Native, CallingConvention = CallingConvention.Cdecl)]
        private static extern int tefpkg_sign_package(IntPtr package, ulong fingerprint);
        [DllImport(Native, CallingConvention = CallingConvention.Cdecl)]
        private static extern int tefpkg_save_memory_file([MarshalAs(UnmanagedType.LPUTF8Str)] string output, IntPtr package, ulong fingerprint);
        [DllImport(Native, CallingConvention = CallingConvention.Cdecl)]
        private static extern int tefpkg_open_readonly([MarshalAs(UnmanagedType.LPUTF8Str)] string output, out IntPtr package);
        [DllImport(Native, CallingConvention = CallingConvention.Cdecl)]
        private static extern int tefpkg_verify_pkg(IntPtr package);
        [DllImport(Native, CallingConvention = CallingConvention.Cdecl)]
        private static extern int tefpkg_verify_signature(IntPtr package, ulong fingerprint);
        [DllImport(Native, CallingConvention = CallingConvention.Cdecl)]
        private static extern void tefpkg_close(IntPtr package);

        public static void Configure(string library) {
            if (configuredLibrary == library)
                return;
            if (configuredLibrary != null)
                throw new InvalidOperationException("Use a fresh PowerShell session to change the TEFKernel library.");
            IntPtr handle = LoadLibraryW(library);
            if (handle == IntPtr.Zero)
                throw new InvalidOperationException("LoadLibrary failed: " + Marshal.GetLastWin32Error());
            configuredLibrary = library;
        }

        private static void Check(string operation, int status) {
            if (status != 0)
                throw new InvalidOperationException(operation + " failed (TEFPkg code " + status + ")");
        }

        public static void Build(string library, string output) {
            byte[] binary = File.ReadAllBytes(library);
            byte[] fileList = new byte[4];
            byte[] placeholder = new byte[] { 255 };
            IntPtr package;
            Check("Create package", tefpkg_create_reserved_from_memory(12, out package));
            try {
                for (int entry = 0; entry < 12; entry++) {
                    // Reserved entry 0 is the file list. Entry 1 is Android arm64.
                    byte[] bytes = entry == 0 ? fileList : entry == 1 ? binary : placeholder;
                    Check("Write entry " + entry, tefpkg_add_entry_from_memory(package, 0, 0, bytes, (uint)bytes.Length));
                }
                Check("Sign package", tefpkg_sign_package(package, Fingerprint));
                Check("Save package", tefpkg_save_memory_file(output, package, Fingerprint));
            } finally {
                tefpkg_close(package);
            }
            Check("Reopen package", tefpkg_open_readonly(output, out package));
            try {
                Check("Verify package", tefpkg_verify_pkg(package));
                Check("Verify signature", tefpkg_verify_signature(package, Fingerprint));
            } finally {
                tefpkg_close(package);
            }
        }
    }
}
"@
    }
    [RustLoaderPackaging.TefPackage]::Configure($packKernel)
    $package = Join-Path $dist "$([guid]::NewGuid().ToString('N')).tefpkg"
    try {
        [RustLoaderPackaging.TefPackage]::Build((Join-Path $release 'librustloader.so'), $package)
        Write-Zip (Join-Path $dist 'RustLoader-android-arm64.zip') ([ordered]@{
            'Info.json' = Join-Path $root 'Info.json'
            'Manifest.json' = Join-Path $root 'Manifest.json'
            'rustloader.tefpkg' = $package
        })
    } finally {
        if ([IO.File]::Exists($package)) { [IO.File]::Delete($package) }
    }
}

if (-not $ModDir) { return }

$config = Get-Content -LiteralPath (Join-Path $ModDir 'rustmod.json') -Raw | ConvertFrom-Json
if ($config.lib_name -cnotmatch '\A[A-Za-z0-9_-]+\z') { throw 'Invalid lib_name' }
$entries = [ordered]@{}
foreach ($file in 'Info.json', 'Manifest.json', 'rustmod.json') {
    $entries.Add($file, (Join-Path $ModDir $file))
}
$libraryEntry = "Resources/lib/lib$($config.lib_name).android.arm64.so"
$resources = Join-Path $ModDir 'Resources'
if (Test-Path -LiteralPath $resources) {
    foreach ($file in Get-ChildItem -LiteralPath $resources -File -Recurse) {
        $entry = [IO.Path]::GetRelativePath($ModDir, $file.FullName).Replace('\', '/')
        if ($entry -ne $libraryEntry) { $entries.Add($entry, $file.FullName) }
    }
}
$entries.Add($libraryEntry, $ModLib)
if ([IO.Path]::GetFileName($ModOutput) -ne $ModOutput -or $ModOutput -notmatch '\.zip$') {
    throw 'ModOutput must be a ZIP filename'
}
Write-Zip (Join-Path $dist $ModOutput) $entries
