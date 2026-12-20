param(
    [Parameter(Mandatory)]
    [string] $Database,
    [string] $DllDirectory = 'C:/Dev/LUMINEXIS/luminexis/runtime/darktable/bin',
    [string] $Msys = 'C:/msys64/ucrt64',
    [switch] $Timings
)

$ErrorActionPreference = 'Stop'
$crate = Split-Path $PSScriptRoot
$databasePath = (Resolve-Path -LiteralPath $Database).Path
$dllPath = (Resolve-Path -LiteralPath $DllDirectory).Path
$expectedHash = 'B37CCC155B402647E7B4E2D30AC993F82EE482354321976A1B2C0E45939C4699'
if ((Get-FileHash -LiteralPath (Join-Path $dllPath 'liblensfun.dll')).Hash -ne $expectedHash) {
    throw 'The oracle DLL SHA-256 differs from darktable 5.6.2.'
}

$build = (New-Item -ItemType Directory -Force (Join-Path $crate 'target/oracle')).FullName
$temp = (New-Item -ItemType Directory -Force (Join-Path $build 'tmp')).FullName
$environment = @{
    PATH = "$(Join-Path $Msys 'bin');$env:PATH"
    CARGO_BUILD_JOBS = '8'
    LENSFUN_DATABASE = $databasePath
    LENSFUN_DLL_DIR = $dllPath
    LENSFUN_ORACLE = (Join-Path $build 'database.exe')
    LENSFUN_MODIFIER_ORACLE = (Join-Path $build 'modifier.exe')
}
$saved = @{}

try {
    foreach ($name in $environment.Keys) {
        $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, $environment[$name], 'Process')
    }

    $gpp = Join-Path $Msys 'bin/g++.exe'
    $tempSaved = @{}
    try {
        foreach ($name in @('TMP', 'TEMP', 'TMPDIR')) {
            $tempSaved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
            [Environment]::SetEnvironmentVariable($name, $temp, 'Process')
        }
        foreach ($source in @('database', 'modifier')) {
            & $gpp -std=c++17 -O2 -Wno-deprecated-declarations -I (Join-Path $Msys 'include') (Join-Path $PSScriptRoot "$source.cpp") -L (Join-Path $Msys 'lib') -llensfun -o (Join-Path $build "$source.exe")
            if ($LASTEXITCODE -ne 0) { throw "g++ failed to build $source.cpp." }
        }
    } finally {
        foreach ($name in $tempSaved.Keys) {
            [Environment]::SetEnvironmentVariable($name, $tempSaved[$name], 'Process')
        }
    }

    $manifest = Join-Path $crate 'Cargo.toml'
    & cargo test --offline --release --manifest-path $manifest -- --nocapture
    if ($LASTEXITCODE -ne 0) { throw 'Rust unit tests failed.' }
    & cargo test --offline --release --manifest-path $manifest -- --ignored --nocapture --skip coordinate_timings
    if ($LASTEXITCODE -ne 0) { throw 'The DLL oracle comparison failed.' }
    if ($Timings) {
        & cargo test --offline --release --manifest-path $manifest --test modifier_oracle coordinate_timings -- --ignored --nocapture
        if ($LASTEXITCODE -ne 0) { throw 'The timing run failed.' }
    }
} finally {
    foreach ($name in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process')
    }
}

