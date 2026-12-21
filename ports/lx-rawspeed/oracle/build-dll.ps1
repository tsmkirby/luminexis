param(
    [string]$DarktableSource = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src',
    [string]$DarktableBuild = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/build',
    [string]$Runtime,
    [string]$UcrtBin = 'C:/msys64/ucrt64/bin',
    [switch]$LibRaw,
    [switch]$Stream
)
$ErrorActionPreference = 'Stop'
$crate = Split-Path $PSScriptRoot -Parent
$repo = Split-Path (Split-Path $crate -Parent) -Parent
if (!$Runtime) { $Runtime = Join-Path $repo 'luminexis/runtime/darktable' }
$source = Join-Path $DarktableSource 'src'
$work = Join-Path $crate $(if ($Stream) { 'target/p532' } else { 'target/p485' })
$temp = Join-Path $work 'tmp'
New-Item -ItemType Directory -Force $temp | Out-Null
$stem = if ($LibRaw) { 'libraw_dll_dump' } else { 'dll_dump' }
if ($Stream) { $stem += '_stream' }
$exe = Join-Path $work "$stem.exe"
$loaderFlags = @()
if ($LibRaw) { $loaderFlags += '-DLX_DUMP_LIBRAW' }
$originalEnvironment = @{}
foreach ($name in 'TMP', 'TEMP', 'TMPDIR', 'PATH') {
    $originalEnvironment[$name] = [Environment]::GetEnvironmentVariable($name)
}
try {
    $env:TMP = $temp
    $env:TEMP = $temp
    $env:TMPDIR = $temp
    $env:PATH = "$UcrtBin;$env:PATH"
    $pkgConfig = Join-Path $UcrtBin 'pkg-config.exe'
    $packages = @('gtk+-3.0', 'librsvg-2.0', 'json-glib-1.0', 'lua5.4', 'libsoup-3.0',
        'lensfun', 'libxml-2.0', 'libsecret-1', 'osmgpsmap-1.0', 'Imath', 'OpenEXR',
        'sqlite3', 'lcms2', 'libpng', 'libcurl', 'libjpeg', 'libtiff-4', 'exiv2', 'libraw')
    $flags = (& $pkgConfig --cflags @packages) -split '\s+' | Where-Object { $_ }
    if ($LASTEXITCODE -ne 0) { throw 'pkg-config failed' }
    $libs = (& $pkgConfig --libs glib-2.0 gobject-2.0 gmodule-2.0) -split '\s+' | Where-Object { $_ }
    if ($LASTEXITCODE -ne 0) { throw 'pkg-config failed' }
    $compiler = Join-Path $UcrtBin 'gcc.exe'
    & $compiler -DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES -D__USE_MINGW_ANSI_STDIO=1 `
        -DGDK_DISABLE_DEPRECATED -std=gnu99 -O2 "-I$DarktableBuild/bin" "-I$source" `
        "-I$source/external/LuaAutoC" "-I$source/external/whereami/src" `
        -isystem "$source/external" -isystem "$source/external/OpenCL" @flags `
        @loaderFlags (Join-Path $PSScriptRoot 'dll_dump.c') (Join-Path $Runtime 'bin/libdarktable.dll') @libs -o $exe
    if ($LASTEXITCODE -ne 0) { throw "gcc failed with exit code $LASTEXITCODE" }
} finally {
    foreach ($name in $originalEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name, $originalEnvironment[$name])
    }
}
Write-Output $exe
