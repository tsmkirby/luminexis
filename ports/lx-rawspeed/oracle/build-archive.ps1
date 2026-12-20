param(
    [string]$DarktableSource = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src',
    [string]$DarktableBuild = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/build',
    [string]$UcrtBin = 'C:/msys64/ucrt64/bin'
)

$ErrorActionPreference = 'Stop'
$crate = Split-Path $PSScriptRoot -Parent
$work = Join-Path $crate 'target/p485'
$temp = Join-Path $work 'tmp'
New-Item -ItemType Directory -Force $temp | Out-Null
$source = Join-Path $DarktableSource 'src/external/rawspeed/src'
$build = Join-Path $DarktableBuild 'lib/darktable/rawspeed'
$exe = Join-Path $work 'archive_dump.exe'
$originalEnvironment = @{}
foreach ($name in 'TMP', 'TEMP', 'TMPDIR', 'PATH') {
    $originalEnvironment[$name] = [Environment]::GetEnvironmentVariable($name)
}
try {
    $env:TMP = $temp
    $env:TEMP = $temp
    $env:TMPDIR = $temp
    $env:PATH = "$UcrtBin;$env:PATH"
    $compiler = Join-Path $UcrtBin 'g++.exe'
    & $compiler -std=c++20 -O3 -DNDEBUG -fopenmp "-I$source/librawspeed" "-I$source/external" "-I$build/src" `
        (Join-Path $PSScriptRoot 'archive_dump.cpp') (Join-Path $build 'librawspeed.a') `
        -lpugixml -ljpeg -lz -o $exe
    if ($LASTEXITCODE -ne 0) { throw "g++ failed with exit code $LASTEXITCODE" }
} finally {
    foreach ($name in $originalEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name, $originalEnvironment[$name])
    }
}
Write-Output $exe
