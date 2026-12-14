# P4-01 table C: lx-app measurements (offscreen, release).
#
#   pwsh -File bench/lx_bench.ps1 -Mode bench -Swap off|all [-Raw <path>] [-Runs 1]
#   pwsh -File bench/lx_bench.ps1 -Mode cold
#
# "bench" runs `lx-app --bench-latency`, sampling WorkingSet64/PeakWorkingSet64
# every 100 ms so the peak survives the process, and keeps stdout in a log.
# "cold" runs `lx-app --screenshot` (offscreen) and reads the `loaded ...` line
# the app logs: engine_init_ms + load_and_first_render_ms is process start ->
# first frame, less binary/Slint start-up, which is reported separately as the
# wall time of the whole offscreen run.
param(
  [string]$Mode = "bench",
  [string]$Swap = "all",
  [string]$Raw = "C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
  [int]$Runs = 1,
  [string]$Tag = ""
)
$ErrorActionPreference = "Stop"
$root = "C:\Dev\LUMINEXIS"
$exe = Join-Path $root "luminexis\target\release\lx-app.exe"
$logs = Join-Path $root "bench\work\logs"
$out = Join-Path $root "bench\work\out"
New-Item -ItemType Directory -Force -Path $logs, $out | Out-Null
if (-not $Tag) { $Tag = "$Mode-$Swap" }
$env:LX_SWAP = $Swap
# Keep the app's config/cache inside bench/work so nothing is written elsewhere.
$env:LX_DATA = Join-Path $root "bench\work\lx-app"
New-Item -ItemType Directory -Force -Path $env:LX_DATA | Out-Null

function Run-Sampled([string[]]$ArgList, [string]$LogPath) {
  $sw = [System.Diagnostics.Stopwatch]::StartNew()
  $p = Start-Process -FilePath $exe -ArgumentList $ArgList -NoNewWindow -PassThru `
       -RedirectStandardOutput $LogPath -RedirectStandardError "$LogPath.err"
  $peak = 0; $maxWs = 0; $firstFrameS = $null
  while (-not $p.HasExited) {
    try {
      $q = Get-Process -Id $p.Id -ErrorAction Stop
      if ($q.WorkingSet64 -gt $maxWs) { $maxWs = $q.WorkingSet64 }
      if ($q.PeakWorkingSet64 -gt $peak) { $peak = $q.PeakWorkingSet64 }
    } catch { }
    if (-not $firstFrameS -and (Test-Path "$LogPath.err")) {
      # Rust's stderr is unbuffered: the line lands as soon as the frame is shown.
      if (Select-String -Path "$LogPath.err" -Pattern "loaded baseline" -Quiet) {
        $firstFrameS = [math]::Round($sw.Elapsed.TotalSeconds, 3)
      }
    }
    Start-Sleep -Milliseconds 50
  }
  $p.WaitForExit()
  $sw.Stop()
  try {
    $q = Get-Process -Id $p.Id -ErrorAction Stop
    if ($q.PeakWorkingSet64 -gt $peak) { $peak = $q.PeakWorkingSet64 }
  } catch { }
  [pscustomobject]@{ Exit = $p.ExitCode; WallS = [math]::Round($sw.Elapsed.TotalSeconds, 3);
                     FirstFrameS = $firstFrameS;
                     PeakMB = [math]::Round($peak / 1MB, 1); MaxWsMB = [math]::Round($maxWs / 1MB, 1) }
}

for ($i = 1; $i -le $Runs; $i++) {
  if ($Mode -eq "cold") {
    $shot = Join-Path $out "cold-$Tag-$i.png"
    $r = Run-Sampled @("--screenshot", $shot, $Raw) "$logs\lx-cold-$Tag-$i.log"
    $loaded = Select-String -Path "$logs\lx-cold-$Tag-$i.log.err" -Pattern "loaded baseline" | Select-Object -Last 1
    $initMs = $null; $loadMs = $null; $firstMs = $null
    if ($loaded) {
      if ($loaded.Line -match 'engine_init_ms=([0-9.]+)') { $initMs = [double]$Matches[1] }
      if ($loaded.Line -match 'load_and_first_render_ms=([0-9.]+)') { $loadMs = [double]$Matches[1] }
      if ($loaded.Line -match 'first_render_ms=([0-9.]+)') { $firstMs = [double]$Matches[1] }
      if ($loaded.Line -match 'swaps=(\S+)') { $swapSeen = $Matches[1] } else { $swapSeen = "?" }
    }
    "cold-start[$Tag #$i] offscreen_wall_s=$($r.WallS) to_first_frame_polled_s=$($r.FirstFrameS) peak_working_set_mb=$($r.PeakMB) swaps=$swapSeen engine_init_ms=$initMs load_and_first_render_ms=$loadMs first_render_ms=$firstMs app_reported_to_first_frame_ms=$([math]::Round($initMs + $loadMs,0))"
    Get-Content "$logs\lx-cold-$Tag-$i.log" | Where-Object { $_ -match '^slider|^colour-touch|^variation|^compare|^release' } | ForEach-Object { "  $_" }
  } else {
    $log = "$logs\lx-bench-$Tag-$i.log"
    $r = Run-Sampled @("--bench-latency", $Raw) $log
    "bench-latency[$Tag #$i] exit=$($r.Exit) peak_working_set_mb=$($r.PeakMB) sampled_max_ws_mb=$($r.MaxWsMB)"
    Get-Content $log | ForEach-Object { "  $_" }
    if (Test-Path "$log.err") { Get-Content "$log.err" | Where-Object { $_ -match 'swaps=|error' } | ForEach-Object { "  err: $_" } }
  }
}
