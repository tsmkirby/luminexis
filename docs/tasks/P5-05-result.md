# P5-05 · Develop v2 stage 2

The photo and bridge integration tests use the actual 1217×814 viewport Fit at 1920×1080. A separate test exercises the explicit `LX_FIT_PX=1600` bounds. The Basic integration test also uses viewport Fit throughout.

The colour-touch fixture selects a cool Cyan/Blue-dominant pixel from the rendered frame with OKLab chroma below 0.05, then verifies that an actual drag rejects it. This selects a probe for each Fit instead of assuming the coolest or most saturated cool pixel will be neutral at every size. The test still exercises saturated fabric and checks the original calibrated Pixel response.

Settings › Touch sample offers Pixel, 3×3, 5×5 and 10×10. The Windows setting is stored in the user's local app data, with the app config directory used for `LX_DATA` and offscreen sessions. The default is 3×3. Patch sampling averages linear luminance before converting to EV. Each chromatic pixel contributes its positive native Mixer weights with the prototype's chroma gain. Coverage below 30% gives “No colour here”. Bands below 10% are discarded and the remaining weights are renormalised. Edge samples clamp to the photo. Pixel mode retains the single-pixel gate and calibrated Mixer response.

Hover highlights the tone zone and dominant colour band, with markers at the sampled EV and hue. The markers read the pressed position from each newly accepted frame during a drag. Both remain separate from the range mask and the saved keyboard target. The eight colour regions share the same piecewise Mixer hue axis for their handles, density and marker. The Live wheel retains ChromaScope's standard-wheel hue and applies the prototype's relative-chroma radial gain. The side rails are 344 px each, wide stage controls are centred over the canvas, and the tone strip uses measured label widths to switch to abbreviations. The title reads EXIF camera make and model. Nikon D750, Nikon Z 6_2, Leica M10 and Canon EOS R6 identities were checked against the local fixtures.

## Offscreen evidence

The shares are the displayed photo rectangle divided by the full window area.

- [1920×1080](../ui/shots/p5-05-1920x1080.png) · 1217×814, **47.77%**. Prototype reference **41%**.
- [2560×1080](../ui/shots/p5-05-2560x1080.png) · 1502×1004, **54.54%**. Prototype reference **49%**.
- [3440×1440](../ui/shots/p5-05-3440x1440.png) · 2040×1364, **56.17%**. Prototype reference **52%**.
- [Hover](../ui/shots/p5-05-hover.png) · linked tone and colour markers.
- [Colour touch](../ui/shots/p5-05-colourtouch.png) · live markers and the 3×3 band mix.
- [Compare](../ui/shots/p5-05-compare.png) · four full-Fit alternatives.

The D750 RAW SHA-256 was `F90DEB2819863F5A6CA9913C255FDD83A94963F4284EB88DF9D389DA7A6C7665` before and after. All screenshots used Slint's in-memory software renderer.

## Latency

Stage 1 replaced the two strip density models each time analysis completed, leaving Slint to rebuild and paint up to 192 individual bars. The controller also notified Slint for every Basic, Mixer and rendering row on each control change, even when the values matched. Stage 2 builds the strip images on the analysis thread and publishes them as two images. Analysis coalesces intermediate requests and starts after a 24 ms head start for presentation. The frame is published independently of analysis, and the UI still updates the small patch markers for every accepted frame. Rows whose values match stay in their existing models.

The unchanged `--bench-latency` slider protocol measured 20 input-to-visible samples per size with the bridge and full-window software rendering.

- **Viewport Fit, 1217×814** · p50 **46.5 ms**, p95 **49.2 ms**.
- **`LX_FIT_PX=1600`, 1600×1069** · p50 **66.7 ms**, p95 **71.2 ms**.

Both medians meet the 69 ms requirement. The cached stage-1 executable measured 67.5 ms p50 and 69.6 ms p95 at 1600 on this machine, so the local comparison did not reproduce the verifier's 91.4 ms p50. The separate colour-touch path measured 143.3 ms p50 at viewport Fit and 218.5 ms p50 at 1600.

## Verification and commands for DeepSeek

Local verification used the cached Slint build script and release dependencies, compiling the app and test executables directly with `rustc`. With `LX_FIT_PX` cleared, 24 lx-app tests and all 24 lx-semantic tests passed. The rotated GPU parity test reproduced the [P5-03v failure](P5-03v-result.md) at `gpu_rotated.rs:99` with max absolute error 0.34675905 and p99.9 error 0.020651147. The existing parity tolerances and GPU sources were preserved. The full plain-Cargo gate remains open. The staged build emitted the existing `LNK4078` warning.

The initial task-file read also ran a read-only `git status --short` before the referenced P5-03 rules were read. It was the only Git command.

Use PowerShell from the repo. The runtime's `bin` directory supplies `libgomp-1.dll` for the executables. Keep the first test run free of any Fit override.

```powershell
Set-Location C:\Dev\LUMINEXIS\luminexis
$raw = 'C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF'
$env:LX_RUNTIME = (Resolve-Path .\runtime\darktable).Path
$env:Path = "$env:LX_RUNTIME\bin;$env:Path"
$env:LX_DATA = Join-Path (Get-Location) 'target\p5-05-cargo'
Remove-Item Env:LX_GPU, Env:LX_FIT_PX -ErrorAction SilentlyContinue
$originals = @($raw, (Resolve-Path '..\bench\work\corpus\d750.nef').Path)
$before = $originals | ForEach-Object { Get-FileHash -LiteralPath $_ -Algorithm SHA256 }

cargo build -p lx-app --release
cargo test -p lx-app -p lx-semantic -- --test-threads=1
# If the first failure stops Cargo, collect the remaining target results.
cargo test -p lx-app -p lx-semantic --no-fail-fast -- --test-threads=1
cargo run --release -p lx-app -- --screenshot-v2 ..\docs\ui\shots $raw
cargo run --release -p lx-app -- --bench-latency $raw

$env:LX_FIT_PX = '1600'
try {
    cargo run --release -p lx-app -- --bench-latency $raw
} finally {
    Remove-Item Env:LX_FIT_PX
}
foreach ($file in $before) {
    if ((Get-FileHash -LiteralPath $file.Path -Algorithm SHA256).Hash -ne $file.Hash) {
        throw "Original changed: $($file.Path)"
    }
}
```
