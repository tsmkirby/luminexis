param(
    [string]$Dll = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable/bin/libjpeg-8.dll',
    [string]$Toolchain = 'C:/msys64/ucrt64',
    [string]$Source = 'C:/Dev/LUMINEXIS/spikes/libjpeg-turbo/libjpeg-turbo-3.2.1'
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$out = New-Item -ItemType Directory -Force (Join-Path $root 'target/oracle')
$tempDir = New-Item -ItemType Directory -Force (Join-Path $out.FullName 'temp')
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
} finally {
    $env:Path = $oldPath
    foreach ($name in 'TMP', 'TEMP', 'TMPDIR') {
        [Environment]::SetEnvironmentVariable($name, $old[$name], 'Process')
    }
}
Copy-Item -LiteralPath $Dll -Destination (Join-Path $out.FullName 'libjpeg-8.dll') -Force
Get-FileHash (Join-Path $out.FullName 'libjpeg-8.dll')


