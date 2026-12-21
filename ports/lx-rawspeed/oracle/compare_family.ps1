# Compare the Rust rawspeed port with darktable's librawspeed.a on every file of a corpus folder.
# Usage: ports/lx-rawspeed/oracle/compare_family.ps1 -Folder C:/Dev/LUMINEXIS_data/corpus/rawspeed/<family>
# Needs target/p485/archive_dump.exe (oracle/build-archive.ps1) and the release compare_image example.
# Outputs go under target/p485/family-<name>; inputs are only read (hashed before and after).
param(
    [Parameter(Mandatory)][string]$Folder,
    [string[]]$Workers = @('1', '8')
)
$ErrorActionPreference = 'Stop'
$crate = Split-Path $PSScriptRoot
$archive = Join-Path $crate 'target/p485/archive_dump.exe'
$compare = Join-Path $crate 'target/release/examples/compare_image.exe'
$xml = Join-Path $crate 'data/cameras.xml'
foreach ($tool in $archive, $compare) { if (-not (Test-Path $tool)) { throw "missing $tool" } }
# archive_dump links the MSYS2 UCRT64 runtime that librawspeed.a was built against.
if ($env:PATH -notlike '*msys64\ucrt64\bin*') { $env:PATH = "C:\msys64\ucrt64\bin;$env:PATH" }
$name = Split-Path $Folder -Leaf
$out = New-Item -ItemType Directory -Force (Join-Path $crate "target/p485/family-$name")
$files = @(Get-ChildItem -LiteralPath $Folder -File | Where-Object { $_.Name -ne 'manifest.json' })
$pass = 0; $fail = 0
foreach ($file in $files) {
    $before = (Get-FileHash -LiteralPath $file.FullName).Hash
    foreach ($w in $Workers) {
        $env:LX_THREADS = $w
        $env:OMP_NUM_THREADS = $w
        $a = Join-Path $out "$($file.Name).w$w.archive.lxrs"
        $r = Join-Path $out "$($file.Name).w$w.rust.lxrs"
        $ErrorActionPreference = 'Continue'
        & $archive $xml $file.FullName $a 2>&1 | Out-Null
        $code = $LASTEXITCODE
        if ($code -eq 0) {
            $msg = & $compare $file.FullName $a $r 2>&1 | Out-String
            $code = $LASTEXITCODE
        } else {
            $msg = "archive_dump failed with exit code $code"
        }
        $ErrorActionPreference = 'Stop'
        if ($code -eq 0) { $pass++; "PASS w$w $($file.Name)" } else { $fail++; "FAIL w$w $($file.Name): $($msg.Trim() -split "`n" | Select-Object -First 1)" }
    }
    if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne $before) { throw "input changed: $($file.FullName)" }
}
"$name : $pass passed, $fail failed ($($files.Count) files x $($Workers.Count) worker counts)"
if ($fail -ne 0) { throw "$name failed the archive comparison" }
