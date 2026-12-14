# Stage the darktable runtime the app actually loads.
# Reads spikes/s4_dt_build/install and C:\msys64\ucrt64 (read-only).
# Writes only luminexis/runtime/darktable.
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = (Resolve-Path (Join-Path $here "..\..\..")).Path
$install = Join-Path $repo "spikes\s4_dt_build\install"
$dest = Join-Path $repo "luminexis\runtime\darktable"
$shim = Join-Path $here "build\dtbridge.dll"
$ucrt = "C:\msys64\ucrt64\bin"
$bash = "C:\msys64\usr\bin\bash.exe"

if (-not (Test-Path -LiteralPath $shim)) { throw "missing $shim — run build_shim.sh first" }
if (-not (Test-Path -LiteralPath (Join-Path $install "bin\libdarktable.dll"))) {
    throw "missing $install\bin\libdarktable.dll"
}
if (-not (Test-Path -LiteralPath $bash)) { throw "missing $bash" }

function Convert-ToUnix([string]$p) {
    if ($p -match '^([A-Za-z]):\\(.*)$') {
        return ('/' + $Matches[1].ToLower() + '/' + ($Matches[2] -replace '\\', '/'))
    }
    throw "not an absolute windows path: $p"
}
function Convert-FromUnix([string]$p) {
    if ($p -match '^/([A-Za-z])/(.*)$') {
        return ($Matches[1].ToUpper() + ':\' + ($Matches[2] -replace '/', '\'))
    }
    # ldd prints MSYS prefixes (/ucrt64, /usr) when the DLL is not under a drive letter.
    if ($p -match '^/(ucrt64|usr)/(.*)$') {
        return ('C:\msys64\' + $Matches[1] + '\' + ($Matches[2] -replace '/', '\'))
    }
    return $p
}
function Test-SystemDll([string]$win) {
    $l = $win.ToLowerInvariant()
    return $l.Contains('\windows\')
}
function Test-InModules([string]$win) {
    return $win.ToLowerInvariant().Contains('\lib\darktable\')
}

if (Test-Path -LiteralPath $dest) {
    Remove-Item -LiteralPath $dest -Recurse -Force
}
$bin = Join-Path $dest "bin"
New-Item -ItemType Directory -Path $bin | Out-Null

$utf8 = New-Object System.Text.UTF8Encoding $false
function Copy-Tree([string]$src, [string]$dst) {
    New-Item -ItemType Directory -Force -Path $dst | Out-Null
    & robocopy $src $dst /E /XD .debug /NFL /NDL /NJH /NJS /nc /ns /np | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "robocopy $src -> $dst failed: $LASTEXITCODE" }
}
Copy-Tree (Join-Path $install "lib\darktable") (Join-Path $dest "lib\darktable")
Copy-Tree (Join-Path $install "share\darktable") (Join-Path $dest "share\darktable")
foreach ($name in @("LICENSE", "AUTHORS")) {
    $src = Join-Path $install $name
    if (Test-Path -LiteralPath $src) { Copy-Item -LiteralPath $src -Destination (Join-Path $dest $name) }
}
Copy-Item -LiteralPath $shim -Destination (Join-Path $bin "dtbridge.dll")
Copy-Item -LiteralPath (Join-Path $install "bin\libdarktable.dll") -Destination (Join-Path $bin "libdarktable.dll")

$rows = New-Object System.Collections.Generic.List[string]
$missing = New-Object System.Collections.Generic.List[string]
$seen = @{}

function Add-Row([string]$role, [string]$rel, [int64]$bytes, [string]$source, [string]$ucrtFlag) {
    $rows.Add("$role`t$rel`t$bytes`t$ucrtFlag`t$source")
}
function Note-Bin([string]$role, [string]$sourcePath) {
    $name = Split-Path -Leaf $sourcePath
    $rel = "bin/$name"
    $ucrtPath = Join-Path $ucrt $name
    $flag = if (Test-Path -LiteralPath $ucrtPath) { "yes" } else { "no" }
    $item = Get-Item -LiteralPath (Join-Path $bin $name)
    Add-Row $role $rel $item.Length $sourcePath $flag
    $script:seen[$name.ToLowerInvariant()] = $true
}
Note-Bin "shim" $shim
Note-Bin "darktable" (Join-Path $install "bin\libdarktable.dll")

$modDest = Join-Path $dest "lib\darktable"
$modSrc = Join-Path $install "lib\darktable"
Get-ChildItem -LiteralPath $modDest -Recurse -Filter *.dll | ForEach-Object {
    $relFrom = $_.FullName.Substring($modDest.Length).TrimStart('\')
    $src = Join-Path $modSrc $relFrom
    $rel = ("lib/darktable/" + ($relFrom -replace '\\', '/'))
    Add-Row "module" $rel $_.Length $src "no"
}

function Invoke-Ldd([string[]]$dlls) {
    $list = Join-Path $env:TEMP "lx-p101-ldd-list.txt"
    $driver = Join-Path $env:TEMP "lx-p101-ldd.sh"
    $unix = foreach ($d in $dlls) { Convert-ToUnix $d }
    [System.IO.File]::WriteAllText($list, (($unix -join "`n") + "`n"), $utf8)
    $script = @'
#!/usr/bin/env bash
export PATH="/c/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin:/ucrt64/bin:$PATH"
while IFS= read -r f; do
  f=${f%$'\r'}
  [ -z "$f" ] && continue
  echo "@@ $f"
  /usr/bin/ldd "$f" || true
done < "$1"
'@
    $script = $script -replace "`r`n", "`n" -replace "`r", "`n"
    [System.IO.File]::WriteAllText($driver, $script, $utf8)
    $unixList = Convert-ToUnix $list
    $unixDriver = Convert-ToUnix $driver
    & $bash $unixDriver $unixList
    if ($LASTEXITCODE -ne 0) { throw "ldd driver failed: $LASTEXITCODE" }
}

$pending = New-Object System.Collections.Generic.List[string]
$pending.Add((Join-Path $bin "dtbridge.dll"))
$pending.Add((Join-Path $bin "libdarktable.dll"))
Get-ChildItem -LiteralPath $modDest -Recurse -Filter *.dll | ForEach-Object { $pending.Add($_.FullName) }

$guard = 0
while ($pending.Count -gt 0) {
    $guard++
    if ($guard -gt 8) { throw "ldd dependency walk did not converge" }
    Write-Host "ldd batch $guard ($($pending.Count) files)"
    $lines = @(Invoke-Ldd @($pending.ToArray()))
    $pending = New-Object System.Collections.Generic.List[string]
    foreach ($line in $lines) {
        if ($line -like '@@ *') { continue }
        if ($line -match '=>\s+not found') {
            $missing.Add($line.Trim())
            continue
        }
        if ($line -notmatch '=>\s+(\S+)\s+\(') { continue }
        $win = Convert-FromUnix $Matches[1]
        if (Test-SystemDll $win) { continue }
        if (Test-InModules $win) { continue }
        if (-not (Test-Path -LiteralPath $win)) {
            $missing.Add("unresolved $win")
            continue
        }
        $name = Split-Path -Leaf $win
        $key = $name.ToLowerInvariant()
        if ($seen.ContainsKey($key)) { continue }
        Copy-Item -LiteralPath $win -Destination (Join-Path $bin $name)
        $ucrtPath = Join-Path $ucrt $name
        $flag = if (Test-Path -LiteralPath $ucrtPath) { "yes" } else { "no" }
        $role = if ($flag -eq "yes") { "ucrt64" } else { "dependency" }
        $item = Get-Item -LiteralPath (Join-Path $bin $name)
        Add-Row $role "bin/$name" $item.Length $win $flag
        $seen[$key] = $true
        $pending.Add((Join-Path $bin $name))
    }
}

$manifest = Join-Path $dest "dll-manifest.txt"
$header = New-Object System.Collections.Generic.List[string]
$header.Add("# lx-dtbridge runtime")
$header.Add("# darktable 5.6.2 commit 20891f6c6fa7be995e5bf9dff9d1ee5062051773")
$header.Add("# columns: role, relative path, bytes, basename exists in C:\msys64\ucrt64\bin, source")
foreach ($m in ($missing | Select-Object -Unique)) { $header.Add("# ldd: $m") }
$header.Add("role`trelative`tbytes`tucrt64_bin`tsource")
$all = @($header.ToArray()) + @($rows.ToArray())
[System.IO.File]::WriteAllLines($manifest, $all, $utf8)

$measured = Get-ChildItem -LiteralPath $dest -Recurse -File | Measure-Object -Property Length -Sum
$bytes = [int64]$measured.Sum
$mib = [math]::Round($bytes / 1MB, 2)
Add-Content -LiteralPath $manifest -Value "# total_bytes=$bytes" -Encoding UTF8
$measured2 = Get-ChildItem -LiteralPath $dest -Recurse -File | Measure-Object -Property Length -Sum
$final = [int64]$measured2.Sum
Write-Host ("runtime_dir=" + $dest)
Write-Host ("runtime_bytes=" + $final)
Write-Host ("runtime_mib=" + ([math]::Round($final / 1MB, 2)))
Write-Host ("dll_rows=" + $rows.Count)
Write-Host ("ucrt64_rows=" + (@($rows | Where-Object { $_.StartsWith("ucrt64`t") }).Count))
Write-Host ("missing_lines=" + $missing.Count)
