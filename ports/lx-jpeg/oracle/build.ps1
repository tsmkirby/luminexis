param(
    [string]$Dll = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable/bin/libjpeg-8.dll',
    [string]$Toolchain = 'C:/msys64/ucrt64',
    [string]$Source = 'C:/Dev/LUMINEXIS/spikes/libjpeg-turbo/libjpeg-turbo-3.2.1',
    [ValidatePattern('^[A-Za-z0-9_-]+$')][string]$OutputSubdir = 'oracle'
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$out = New-Item -ItemType Directory -Force (Join-Path $root "target/$OutputSubdir")
$tempDir = New-Item -ItemType Directory -Force (Join-Path $out.FullName 'temp')
$version = '3.2.1'
$config = (Get-Content "$Source/src/jconfigint.h.in" -Raw).
    Replace('@BUILD@', '20261026').Replace('@HIDDEN@', '').
    Replace('@INLINE@', 'inline').Replace('@THREAD_LOCAL@', '__thread').
    Replace('@CMAKE_PROJECT_NAME@', 'libjpeg-turbo').Replace('@VERSION@', $version).
    Replace('@SIZE_T@', '8').Replace('@SIMD_ARCHITECTURE@', 'x86_64') -replace
    '(?m)^#cmakedefine (C_ARITH_CODING_SUPPORTED|D_ARITH_CODING_SUPPORTED|WITH_SIMD) 1', '#define $1 1' -replace
    '(?m)^#cmakedefine .*', ''
Set-Content -Path (Join-Path $out.FullName 'jconfigint.h') -Value $config -Encoding ascii
(Get-Content "$Source/src/jversion.h.in" -Raw).Replace('@COPYRIGHT_YEAR@', '2026') |
    Set-Content -Path (Join-Path $out.FullName 'jversion.h') -Encoding ascii
$old = @{}
foreach ($name in 'TMP', 'TEMP', 'TMPDIR') {
    $old[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    [Environment]::SetEnvironmentVariable($name, $tempDir.FullName, 'Process')
}
$oldPath = $env:Path
try {
    $env:Path = (Join-Path $Toolchain 'bin') + ';' + $oldPath
    & "$Toolchain/bin/gcc.exe" -O2 -Wall -Wextra -Werror "$PSScriptRoot/jpeg_oracle.c" `
        "-I$Toolchain/include" "-I$Source/src" "-I$Source/simd" "$Toolchain/lib/libjpeg.dll.a" `
        -o (Join-Path $out.FullName 'jpeg_oracle.exe')
    if ($LASTEXITCODE) { throw "GCC exited with code $LASTEXITCODE" }
    & "$Toolchain/bin/gcc.exe" -O2 -DUSE_SETMODE "-I$Toolchain/include" "-I$($out.FullName)" `
        "$Source/src/jpegtran.c" "$Source/src/cdjpeg.c" "$Source/src/rdswitch.c" `
        "$Source/src/transupp.c" "$Toolchain/lib/libjpeg.dll.a" `
        -o (Join-Path $out.FullName 'jpegtran_oracle.exe')
    if ($LASTEXITCODE) { throw "jpegtran GCC exited with code $LASTEXITCODE" }
    & "$Toolchain/bin/gcc.exe" -O2 "-I$Toolchain/include" "-I$($out.FullName)" "-I$Source/src" `
        "$PSScriptRoot/transupp_steps.c" "$Source/src/transupp.c" "$Toolchain/lib/libjpeg.dll.a" `
        -o (Join-Path $out.FullName 'transupp_steps.exe')
    if ($LASTEXITCODE) { throw "transupp steps GCC exited with code $LASTEXITCODE" }
} finally {
    $env:Path = $oldPath
    foreach ($name in 'TMP', 'TEMP', 'TMPDIR') {
        [Environment]::SetEnvironmentVariable($name, $old[$name], 'Process')
    }
}
Copy-Item -LiteralPath $Dll -Destination (Join-Path $out.FullName 'libjpeg-8.dll') -Force
Get-FileHash (Join-Path $out.FullName 'libjpeg-8.dll')


