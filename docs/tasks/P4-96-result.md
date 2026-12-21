# P4-96 masks engine, part 4

Part 4 adds CPU mask transport to `lx-pipe` and CPU refinement to `lx-blend`. Path and brush now have repeatable outline captures alongside their single-worker raster references. The Rust rasterizers and the colour, parametric and drawn WGSL twins are pending.

## Delivered

- `MaskRender` composes forward and backward points through the blend stage. Raster transport starts after the publishing instance and ends at the consuming instance's output. It calls the native lens, flip, crop and rotatepixels mask operators with each piece's processed ROIs. A piece that changes ROI requires a mask callback. Rotatepixels produces the zero plane specified by its shipped callback.
- Each render owns the published masks and cached geometry outputs. Consumers share immutable mask data, apply their own inversion and opacity, and receive zero coverage for a missing reference. Replacing or removing a publication invalidates its derived planes.
- `lx-blend::refinement` provides tiled guided feather, recursive Gaussian mask blur, white-balance-normalized Scharr, detail thresholding and fixed 9×9 detail blur, registered detail multiplication, and the opacity-aware contrast and brightness curve. `PostRefinement::apply` supports input and output feather guides before or after blur. It crops a larger input guide to the mask ROI and applies tone last.
- The shipped path and brush function tables supplied eight outline cases per shape across two forms and four transforms. The path outline capture sets two unwritten companion words per control knot to zero and preserves all coordinates, offsets and skip indices.

The ordered mask API is exercised by a synthetic render. Application render entry points still need to drive it from edit history.

## Verification

Synthetic inputs only. The offscreen oracle was the shipped darktable 5.6.2 build at `C:/Dev/LUMINEXIS/spikes/s4_dt_build`. The installed `libdarktable.dll` SHA-256 was `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The drivers and binary output went under `target/p496/part4`. GCC used a command-local temporary directory there. No source photos or corpus files were read. No command exceeded ten minutes.

- **Transport.** At each of 1 and 8 workers, 96 point coordinates and 9 raster planes containing 20,727 samples matched the shipped pipe bit-for-bit. This includes active embedded Sony correction with Lanczos3, crop as a consumer, downstream reuse, disabled stages, rotatepixels, a missing distortion hook and a self-reference. Rust checks also cover allocation sharing, independent producer invalidation, removal, a new render and missing-reference opacity. Both worker captures have SHA-256 `cdeef785a9142b3816ff9aef9857bcd74adc4da38d980ef1015bcc0990983778`.
- **Refinement.** All 84 cases and 531,783 samples matched at each worker count, including guide weights 1, 10 and 100, a tile boundary at 512 pixels, both details polarities, white-balance normalization, scaled blur, opacity cutoffs and four guide placements through the shipped RGB blend dispatcher. Both captures have SHA-256 `dc0fec5446676398c1645d044fed9944f61ab8fbd4057767ef4a8ddd5918c3e4`.
- **Path and brush.** Both one-worker raster captures reproduced the Part 3 hashes and repeated byte-for-byte. Each shape has 8 full-area and 56 ROI cases. Path has 439,808 full-area samples and 2,740,336 ROI samples. Brush has 307,980 full-area samples and 2,740,336 ROI samples. The eight-worker run differed in 9 path samples across 1 ROI case and 319 brush samples across 35 ROI cases. Part 3 observed 3 path and 144 brush sample differences. Full-area output agreed in both runs. **The raster reference is the one-worker capture.** Its SHA-256 is `0893872c6812334334310a655ff41006503e1251749803e74f7a331c0af40c8d` for path and `17bc302c15eb769fa490d67a1c1ae3b5a8dce53c5ca4ccdc923dda540c071c55` for brush. Outline captures agreed at one and eight workers and on a one-worker repeat. Each path outline file has 80,088 centerline or control coordinate pairs and 80,088 border pairs. Each brush outline file has 88,492 pairs of each type.
- **CPU regression gates.** Two unit tests passed. At each worker count, RAW matched 10,752 blend, 336 mask and 21 display cases. Scene RGB matched 16,918 blend cases. Display RGB and Lab matched 5,654 blend cases each. Each space matched 726 profile-free preview cases. Seven RGB mask-profile configurations each matched 1,672 cases. Six RGB preview configurations each matched 726 cases. Lab parametric masking matched 1,232 cases. The ranges gate matched 129 cases and 12,384 coefficients. Circle, ellipse and gradient each matched 20 full-area and 140 ROI cases. Groups matched 36 full-area and 146 ROI cases.
- **Offscreen RAW GPU regression.** RTX 4090 Vulkan matched the saved shipped OpenCL references for 512 blend cases per layout. Maximum absolute errors were `2.3841858e-7` over 1,337,856 RAW1 samples, `1.7881393e-7` over 1,357,824 aligned RAW1 samples and `2.3841858e-7` over 5,351,424 RAW4 samples. All 15,756 mask samples were bit-exact. The aligned fused kernel matched 4 cases and 10,608 samples within `1.1920929e-7`. The comparison used the existing `1e-5` gate.

### Reproduce

Run from the worktree root in PowerShell. The regression commands use the saved synthetic captures from Parts 1–3.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$plugins = "$dt/install/lib/darktable/plugins"
$work = 'target/p496/part4'
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
& C:/msys64/ucrt64/bin/python.exe ports/lx-blend/oracle/build.py $dt $work registration refinement drawn

$env:CARGO_TARGET_DIR = "$PWD/target/p496/rust"
cargo test --offline --release --manifest-path ports/lx-blend/Cargo.toml
cargo build --offline --release --manifest-path ports/lx-blend/Cargo.toml --examples
$cpu = "$env:CARGO_TARGET_DIR/release/examples"
$env:CARGO_TARGET_DIR = "$PWD/target/p496/pipe"
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example mask_registration_oracle --example raw_blend_oracle
$pipe = "$env:CARGO_TARGET_DIR/release/examples"

foreach ($w in 1,8) {
  $env:LX_THREADS = "$w"
  & "$work/capture-registration.exe" $w "$work/registration-lens-$w.bin" "$plugins/libflip.dll" "$plugins/libcrop.dll" "$plugins/librotatepixels.dll" "$plugins/liblens.dll"
  & "$pipe/mask_registration_oracle.exe" "$work/registration-lens-$w.bin"
  & "$work/capture-refinement.exe" $w "$work/refinement-post-$w.bin"
  & "$cpu/refinement_oracle.exe" "$work/refinement-post-$w.bin"
  foreach ($mode in 'path','brush','path-outline','brush-outline') {
    & "$work/capture-drawn.exe" $w "$work/$mode-$w.bin" $mode "$plugins/libflip.dll"
  }
  foreach ($mode in 'circle','ellipse','gradient','group','group-full') {
    & "$cpu/drawn_oracle.exe" "target/p496/part3/$mode-$w.bin"
  }
  & "$cpu/raw_oracle.exe" "target/p496/raw-$w.bin"
  & "$cpu/color_oracle.exe" "target/p496/lab-masks-$w.bin"
  foreach ($space in 0,1,2) { & "$cpu/color_oracle.exe" "target/p496/color-$space-$w.bin" }
  Get-ChildItem target/p496/part3 -Filter "*-$w.bin" |
    Where-Object Name -Match '^(rgb-mask|preview)-' |
    ForEach-Object { & "$cpu/color_oracle.exe" $_.FullName }
}
foreach ($mode in 'path','brush','path-outline','brush-outline') {
  & "$work/capture-drawn.exe" 1 "$work/$mode-repeat.bin" $mode "$plugins/libflip.dll"
}
& C:/msys64/ucrt64/bin/python.exe ports/lx-blend/oracle/check_strokes.py $work
& "$cpu/ranges_oracle.exe" 'target/p496/ranges.bin'
foreach ($layout in 'raw1','raw1-aligned','raw4') {
  & "$pipe/raw_blend_oracle.exe" "target/p496/$layout-cl.bin"
}
```

## Speed

2048 × 1536 single-channel ROI, RTX 4090, inverted form at 73.759% opacity followed by Normal blend. Timings cover resident encoding or enqueue through completion. Each round uses five warm-ups and 21 timed calls. Ranges span the three round medians.

| RAW path | Blends per submission | Median ms per blend | Evidence |
|---|---:|---:|---|
| Shipped OpenCL | 1 | 0.061 (0.060–0.061) | Part 4 rerun |
| Vulkan WGSL, fused with binding reused | 1 | 0.056 (0.054–0.059) | Part 4 rerun |
| Shipped OpenCL | 1 | 0.066 (0.061–0.070) | Parts 1–2 |
| Vulkan WGSL, fused with binding reused | 1 | 0.106 (0.066–0.127) | Parts 1–2 |
| Shipped OpenCL, paired enqueues | 8 | 0.059 (0.055–0.229) | Parts 1–2 |
| Vulkan WGSL, fused with binding reused | 8 | 0.033 (0.032–0.034) | Parts 1–2 |

The existing fused path met the single-blend comparator in all three Part 4 rounds. The historical and current timings use the same dispatch and show timing variation across sessions.

```powershell
foreach ($round in 1..3) {
  & 'target/p496/capture-raw.exe' opencl "$work/raw-bench.bin" "$dt/install/share/darktable" 'target/p496/cl-config' 'target/p496/cl-cache' bench
  & "$pipe/raw_blend_oracle.exe" "$work/raw-bench.bin" bench-fused
}
```

## Remaining

- **Path and brush rasterizers.** Path still needs native adaptive subdivision, border skip handling, integer scan conversion and ROI falloff. Brush needs a capture of the hardness/density payload next to the centerline and border, followed by the stamp and ROI falloff port. Use the one-worker raster reference for both.
- **Live render wiring.** Native graph requests need a per-instance blend settings and forms contract. They must supply the processed ROIs, publish masks from the real stages, generate details at demosaic or rawprepare and pass that plane through to consumers. Finalscale, additional ROI-changing stages and tile overlap still require separate transport fixtures.
- **Colour blend, parametric mask and drawn shape WGSL.** The port needs resident OpenCL colour and parametric fixtures, including profile selection, and a device-side drawn-point and raster path scored against the shipped CPU producer.
- **Refinement speed and GPU.** Matched shipped OpenCL and native resident benchmarks for feather, blur and detail refinement are needed to establish speed parity.
- **Legacy data and independent review.** Blend and form migrations still need shipped conversion fixtures. The independent review required by [PORTING.md](../PORTING.md) is outstanding. The source and numerical decisions are indexed in [blend-masks.md](../ports/blend-masks.md).

## Proposed STATUS row

| P4-96 | Masks engine | CPU blending, parametric masks, circle/ellipse/gradient, group composition, registered lens/flip/crop/rotatepixels mask transport, raster reuse and refinement match darktable 5.6.2 on synthetic fixtures. Path and brush have single-worker references. Live render wiring and colour, parametric and drawn GPU kernels remain open. Fused RAW Normal measured 0.056 ms versus 0.061 ms for OpenCL on RTX 4090. |

## Proposed README text

The native masks engine supports RAW, scene RGB, display RGB and Lab blending, RGB and Lab parametric masks, and full-area and tiled rasterization of circles, ellipses and gradients. Its CPU mask API can carry a published raster mask through lens correction, flip, crop and sensor rotation for reuse by later module instances. Mask refinement includes guided feathering, blur, detail selection, contrast and brightness. RAW mask opacity and Normal blend can run together on the GPU.
