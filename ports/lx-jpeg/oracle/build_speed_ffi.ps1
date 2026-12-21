param(
    [string]$Dll = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable/bin/libjpeg-8.dll',
    [string]$Toolchain = 'C:/msys64/ucrt64',
    [string]$Source = 'C:/Dev/LUMINEXIS/spikes/libjpeg-turbo/libjpeg-turbo-3.2.1'
)

$ErrorActionPreference = 'Stop'
$expected = '22286acc18b907d03eec1177c99f54a802a6f8437888d1abb79e65a7ecd14605'
if ((Get-FileHash -LiteralPath $Dll).Hash -ne $expected) {
    throw "Unexpected JPEG 8 DLL hash for $Dll"
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$out = New-Item -ItemType Directory -Force (Join-Path $root 'target/speed-ffi')
$tempDir = New-Item -ItemType Directory -Force (Join-Path $out.FullName 'temp')
$old = @{}
foreach ($name in 'TMP', 'TEMP', 'TMPDIR') {
    $old[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    [Environment]::SetEnvironmentVariable($name, $tempDir.FullName, 'Process')
}
$oldPath = $env:Path
try {
    $env:Path = (Join-Path $Toolchain 'bin') + ';' + $oldPath
    & "$Toolchain/bin/gcc.exe" -O2 -Wall -Wextra -Werror -shared "$PSScriptRoot/speed_ffi.c" `
        "-I$Toolchain/include" "-I$Source/src" "-I$Source/simd" "$Toolchain/lib/libjpeg.dll.a" `
        -o (Join-Path $out.FullName 'speed_ffi.dll')
    if ($LASTEXITCODE) { throw "GCC exited with code $LASTEXITCODE" }
} finally {
    $env:Path = $oldPath
    foreach ($name in 'TMP', 'TEMP', 'TMPDIR') {
        [Environment]::SetEnvironmentVariable($name, $old[$name], 'Process')
    }
}
Copy-Item -LiteralPath $Dll -Destination (Join-Path $out.FullName 'libjpeg-8.dll') -Force
