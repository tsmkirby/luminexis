param(
    [string]$DarktableSource = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/src',
    [string]$DarktableBuild = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build/build',
    [string]$UcrtBin = 'C:/msys64/ucrt64/bin',
    [string]$WorkDirectory,
    [switch]$X3f
)

$ErrorActionPreference = 'Stop'
$crate = Split-Path $PSScriptRoot -Parent
$work = if ($WorkDirectory) { [IO.Path]::GetFullPath($WorkDirectory) } else { Join-Path $crate 'target/p491' }
$temp = Join-Path $work 'tmp'
New-Item -ItemType Directory -Force $temp | Out-Null
$source = Join-Path $DarktableSource 'src/external/LibRaw'
$build = Join-Path $DarktableBuild 'bin/external/LibRaw-cmake'

& (Join-Path $UcrtBin 'python.exe') (Join-Path $PSScriptRoot 'metadata_fields.py') (Join-Path $source 'libraw/libraw_types.h') (Join-Path $work 'metadata_fields.h')
if ($LASTEXITCODE -ne 0) { throw "Metadata schema generation failed with exit code $LASTEXITCODE" }

# Compile against the exact private layout required by the shipped CRX helpers.
$crx = Get-Content -Raw (Join-Path $source 'src/decoders/crx.cpp')
$layout = [regex]::Match($crx, '(?s)(#define CRX_BUF_SIZE [^\r\n]+).*?(struct CrxBitstream\b.*?)(?=enum TileFlags)')
if (!$layout.Success) { throw 'Could not locate the shipped CRX layout' }
@($layout.Groups[1].Value, $layout.Groups[2].Value) | Set-Content -Encoding ascii (Join-Path $work 'crx_types.h')

$originalEnvironment = @{}
foreach ($name in 'TMP', 'TEMP', 'TMPDIR', 'PATH') {
    $originalEnvironment[$name] = [Environment]::GetEnvironmentVariable($name)
}
try {
    $env:TMP = $temp
    $env:TEMP = $temp
    $env:TMPDIR = $temp
    $env:PATH = "$UcrtBin;$env:PATH"
    $variants = @('raw', 'raw_r')
    if ($X3f) {
        $variants = @('raw')
        $build = Join-Path $work 'x3f-build'
        $cmakeSource = Join-Path $DarktableSource 'src/external/LibRaw-cmake'
        $flags = '-O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations -mtune=generic -DUNICODE -D_UNICODE'
        & cmake -S $cmakeSource -B $build -G Ninja "-DLIBRAW_PATH=$source" `
            "-DCMAKE_CXX_COMPILER=$UcrtBin/g++.exe" "-DCMAKE_MAKE_PROGRAM=$UcrtBin/ninja.exe" `
            "-DCMAKE_PREFIX_PATH=$(Split-Path $UcrtBin)" "-DCMAKE_CXX_FLAGS=$flags" `
            -DCMAKE_BUILD_TYPE=Release -DCMAKE_CXX_STANDARD=17 '-DCMAKE_POLICY_VERSION_MINIMUM=3.5' `
            -DENABLE_X3FTOOLS=ON -DENABLE_OPENMP=ON -DENABLE_LCMS=OFF -DENABLE_JASPER=OFF `
            -DENABLE_EXAMPLES=OFF -DLIBRAW_INSTALL=OFF -DLIBRAW_UNINSTALL_TARGET=OFF
        if ($LASTEXITCODE -ne 0) { throw "X3F oracle configuration failed with exit code $LASTEXITCODE" }
        & cmake --build $build --target raw --parallel 4
        if ($LASTEXITCODE -ne 0) { throw "X3F oracle build failed with exit code $LASTEXITCODE" }
    }
    foreach ($variant in $variants) {
        $defines = @('-DLIBRAW_NODLL', '-DLIBRAW_FORCE_OPENMP', '-DUSE_JPEG', '-DUSE_JPEG8', '-DUSE_ZLIB')
        if ($variant -eq 'raw') { $defines += '-DLIBRAW_NOTHREADS' }
        $name = $variant
        if ($X3f) {
            $defines += '-DUSE_X3FTOOLS'
            $name = 'raw-x3f'
        }
        $object = Join-Path $work "$name-dump.o"
        $exe = Join-Path $work "$name-dump.exe"
        $compile = @('-std=c11', '-Wall', '-Wextra', '-Werror', '-O2', '-fopenmp', "-I$source", "-I$work")
        & (Join-Path $UcrtBin 'gcc.exe') @compile @defines -c (Join-Path $PSScriptRoot 'archive_dump.c') -o $object
        if ($LASTEXITCODE -ne 0) { throw "gcc failed for $variant with exit code $LASTEXITCODE" }
        $link = @('-std=c++17', '-Wall', '-Wextra', '-Werror', '-O2', '-fopenmp', "-I$source", "-I$work")
        & (Join-Path $UcrtBin 'g++.exe') @link @defines (Join-Path $PSScriptRoot 'cr3_track.cpp') $object (Join-Path $build "lib$variant.a") -ljpeg -lz -lws2_32 -o $exe
        if ($LASTEXITCODE -ne 0) { throw "g++ failed for $variant with exit code $LASTEXITCODE" }
        Write-Output $exe
        if (!$X3f) {
            $process = Join-Path $work "$variant-process-stages.exe"
            & (Join-Path $UcrtBin 'g++.exe') @link @defines (Join-Path $PSScriptRoot 'process_stages.cpp') (Join-Path $build "lib$variant.a") -ljpeg -lz -lws2_32 -o $process
            if ($LASTEXITCODE -ne 0) { throw "Processing stage probe build failed for $variant with exit code $LASTEXITCODE" }
            Write-Output $process
        }
    }
} finally {
    foreach ($name in $originalEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name, $originalEnvironment[$name])
    }
}
