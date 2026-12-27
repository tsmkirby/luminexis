param([string]$Exe, [string]$Tag, [ValidateSet("cpu","gpu")]$Engine="gpu",
      [string]$Edits="refine ai path local-sharpen clarity presence", [string]$CameraFilter="*")
$root = "D:/Dev-temp/luminexis/P8-76"
$corpus = "C:/Dev/LUMINEXIS/bench/work"
$env:LX_BENCH_W="1920"
$env:LX_BENCH_H="1080"
$env:LX_BENCH_SCALE="1"
$env:LX_THREADS="32"
$env:LX_QUIET_CRASH="1"
$env:LX_RUNTIME="C:/Dev/LUMINEXIS/luminexis/runtime"
$env:LX_ZOOM_EDITS=$Edits
$env:LX_GPU=$env:LX_PIPELINE=$env:LX_TEST_RENDER_ENGINE=$null
if ($Engine -eq "cpu") {
    $env:LX_GPU="off"
    $env:LX_PIPELINE="native-cpu"
} else { $env:LX_TEST_RENDER_ENGINE="native-vulkan" }
foreach ($raw in "$corpus/corpus/d750.nef","$corpus/fullcorpus/nikon/Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF") {
    $camera = if ($raw -match "850") {"d850"} else {"d750"}
    if ($camera -notlike $CameraFilter) { continue }
    $dir = "$root/$Tag-$Engine-$camera-$([guid]::NewGuid())"
    New-Item -ItemType Directory -Path $dir | Out-Null
    $env:LX_DATA="$dir/data"
    $env:LX_LIBRARY_STORE="$dir/cat"
    $hash = (Get-FileHash -LiteralPath $raw).Hash
    try {
        $process = Start-Process -FilePath $Exe -WindowStyle Hidden -PassThru -ArgumentList "--bench-zoom-drag `"$raw`"" -RedirectStandardOutput "$dir/out.log" -RedirectStandardError "$dir/err.log"
        $null = $process.Handle
        if (!$process.WaitForExit(600000)) { $process.Kill(); throw "Timeout $dir" }
        $process.WaitForExit()
        Write-Output "$dir exit $($process.ExitCode)"
        Get-Content "$dir/out.log" | Select-String "^zoom-drag"
        if (($null -ne $process.ExitCode -and $process.ExitCode -ne 0) -or !(Select-String -Path "$dir/out.log" -Pattern "^zoom-drag .* 100%")) { throw "See $dir/err.log" }
    } finally {
        if ($hash -ne (Get-FileHash -LiteralPath $raw).Hash) { throw "Source changed" }
    }
}
