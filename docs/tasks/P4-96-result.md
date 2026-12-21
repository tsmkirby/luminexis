# P4-96 masks engine, part 8

**Partial GPU qualification.** All five drawn ROI rasterizers, guided feather, mask blur, contrast/brightness, and the tested parametric channels pass the absolute 1e-5 gate on the RTX 4090. The single-dispatch colour blend consumes parametric coverage directly. The Lab selector sweep and single-blend latency gate remain open. P7-05 owns native graph scheduling and the edited-frame comparison.

## Implemented

- **Lab and display blending.** The Vulkan selector pipeline uses filmic's `precise_shader` and SPIR-V `NoContraction` for separate f32 multiply/add/subtract operations. The Lab selector switches in darktable's `data/kernels/blendop.cl:514–799` use scaled Lab and Lab/LCh, including normalized hue and a separate lightness denominator for chroma. There is no XYZ conversion, cube root, or general power in those selector paths. The shader follows the actual OpenCL lowering for the Lab hue rational approximation and the bounded-angle sine/cosine polynomials. It retains the explicit fused operations within those polynomials and uses rounded products elsewhere. In the 1,024-case sweep this reduces failing samples from 2,292 to 152.
- **Drawn masks.** Circle and ellipse share the CPU clip and inverse-transform grid preparation from `masks/circle.c:1170–1385` and `masks/ellipse.c:1601–1953`. The Vulkan rasterizer computes coverage and interpolates that grid straight into the resident plane. Gradient uses the existing transformed grid and ramp. Brush uses the paired radial samples from `masks/brush.c:3036` and accumulates the maximum through integer atomics on positive f32 coverage. Path follows the tiled rules in `masks/path.c:3626–3970`: clip geometry and resolve border skips on the host, toggle crossings on the GPU, scan rows, and stamp the radial falloff. Path covering the whole ROI uses a fill dispatch.
- **Guided feather.** Register the RGBA guide by stride and offset and run moments, compensated horizontal/vertical box statistics, the regularized 3×3 solve, the coefficient box means and projection with two reusable scratch buffers. The result replaces the mask in place. The darktable 5.6.2 blend calls `guided_filter_cl` with `max(1, int(2 * radius * scale + 0.5))`; this entry point filters at ROI resolution. The shader follows `guided_filter.cl:22–325` and its rolling-window update order, including lines shorter than the diameter. `common/guided_filter.c:462–632` tiles vertically under memory pressure. The Vulkan wrapper currently processes one registered ROI per call and uses 64 bytes per pixel in each scratch buffer.
- **Fusion.** `ColorMaskKernels::color_mask_blend` uses the same coverage and selector functions as the standalone colour operators. It reads a resident form, evaluates active parametric ranges and blends directly into the output without a coverage buffer or copy. Use the separate path when a neighbourhood refinement or raster consumer needs that plane. Unconditional display Normal uses a dedicated 32×4 entry point and needs neither range nor profile buffers. The fused path emits coverage in the fourth lane unless the blend settings request inherited alpha.

## Verification

All runs used synthetic captures. The shipped 5.6.2 oracle was `C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/libdarktable.dll`, SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. GPU runs were offscreen on Vulkan with shader f64 on the NVIDIA RTX 4090. The separate guided capture used the shipped DLL, reported 735 OpenCL events on that device for 15 cases and logged no guided fallback. No corpus photos or sidecars were read. The shared bridge DLL was untouched. No command reached the ten-minute timeout.

| GPU gate | Oracle | Cases | Samples | Maximum absolute error |
|---|---|---:|---:|---:|
| RAW1, aligned RAW1, RAW4 selectors | OpenCL | 1,536 | 8,047,104 | 2.3841858e-7 |
| RAW masks | OpenCL | 6 | 15,756 | 0 |
| Fused aligned RAW Normal | OpenCL | 4 | 10,608 | 1.1920929e-7 |
| Display RGB selectors, prepared and fused with equivalent coverage | OpenCL | 1,024 each | 626,688 each | 8.34465e-7 |
| Scene RGB selectors, prepared and fused with equivalent coverage | OpenCL | 3,072 each | 1,880,064 each | 9.536743e-7 |
| Lab selectors, prepared | OpenCL | 1,024 | 626,688 | 1.7547607e-4, 152 above gate |
| Lab parametric, separate and fused alpha | CPU | 1,232 each | 2,100,112 each | 5.364418e-7 |
| Display RGB parametric, separate and fused alpha | CPU | 5,016 each | 8,550,456 each | 2.2053719e-6 |
| Scene RGB parametric, separate and fused alpha | CPU | 5,016 each | 8,550,456 each | 6.046146e-6 |
| Circle ROI, identity shortcut | CPU | 35 | 1,712,710 | 1.1622906e-6 |
| Transformed circle ROI | CPU | 140 | 6,850,840 | 0 |
| Transformed ellipse ROI | CPU | 140 | 6,850,840 | 2.1457672e-6 |
| Transformed gradient ROI | CPU | 140 | 6,850,840 | 1.7881393e-7 |
| Path ROI, sampled outlines | CPU, one worker | 56 | 2,740,336 | 0 |
| Brush ROI, sampled outlines and payload | CPU, one worker | 56 | 2,740,336 | 0 |
| Guided feather, tight and cropped guide registration | OpenCL | 15 | 77,280 | 0 |
| Contrast/brightness | CPU | 28 | 177,261 | 2.3841858e-7 |
| Blur and resident blur-to-tone | CPU | 8 | 50,646 | 3.5762787e-7 |
| Mask Gaussian | OpenCL | 6 | 31,577 | 7.1525574e-7 |
| Details luminance, Scharr, sigmoid, blur and apply | OpenCL | 8 per stage | 50,646 per stage | 9.775162e-6 worst stage |

The colour, drawn and refinement passing suites in `color_mask_oracle` ran with `LX_THREADS=1` and `8`. RGB parametric totals cover profile-free, linear matrix and nonlinear matrix/LUT fixtures in each space. The fused alpha comparison checks active masks against the shipped mask plane. The additional fused selector runs score all RGBA lanes with equivalent prepared coverage. For CPU regression coverage after sharing geometry, both `lx-blend` unit tests passed. At each worker setting, circle, ellipse and gradient matched all 60 full-area cases (2,525,734 samples) and 420 ROI cases (20,552,520 samples) bit for bit. Path and brush matched 16 full-area cases (747,788 samples) and 112 ROIs (5,480,672 samples) against the same shipped one-worker stroke captures. Shipped eight-worker stroke rasters have known scattered differences.

### Commands

Run in the masks worktree. The capture build script sets workspace-local GCC temporary paths for its subprocess.

```powershell
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$p = 'target/p496'
$p8 = "$p/part8"
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
$env:CARGO_BUILD_JOBS = '4'
& C:/msys64/ucrt64/bin/python.exe -B ports/lx-blend/oracle/build.py $dt $p8 guided_cl
& "$p8/capture-guided_cl.exe" "$p8/guided-cl.bin" "$dt/install/share/darktable" "$p/cl-config" "$p/cl-cache"

$env:CARGO_TARGET_DIR = "$PWD/$p/rust"
cargo test --offline --release --manifest-path ports/lx-blend/Cargo.toml
cargo build --offline --release --manifest-path ports/lx-blend/Cargo.toml --example drawn_oracle --example stroke_oracle
$cpu = "$env:CARGO_TARGET_DIR/release/examples"

$env:CARGO_TARGET_DIR = "$PWD/$p/pipe"
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example color_mask_oracle --example raw_blend_oracle
$gpu = "$env:CARGO_TARGET_DIR/release/examples"

foreach ($w in 1,8) {
  $env:LX_THREADS = "$w"
  foreach ($shape in 'circle','ellipse','gradient') {
    & "$cpu/drawn_oracle.exe" "$p/part3/$shape-$w.bin"
  }
  & "$cpu/stroke_oracle.exe" "$p/part5/brush-payload-1.bin" "$p/part5/brush-1.bin"
  & "$cpu/stroke_oracle.exe" "$p/part5/path-outline-1.bin" "$p/part5/path-1.bin"
  $bins = @(
    "$p/part7/display-cl.bin", "$p/part6/scene-cl.bin", "$p/lab-masks-$w.bin",
    "$p/color-0-$w.bin", "$p/part3/circle-$w.bin", "$p/part3/ellipse-$w.bin",
    "$p/part3/gradient-$w.bin", "$p8/guided-cl.bin", "$p/part4/refinement-post-$w.bin",
    "$p/part6/gauss-$w.bin", "$p/part7/detail-cl.bin"
  )
  foreach ($space in 0,1) {
    foreach ($profile in 0,1,2) { $bins += "$p/part3/rgb-mask-$space-$profile-$w.bin" }
  }
  & "$gpu/color_mask_oracle.exe" @bins `
    brush "$p/part5/brush-payload-1.bin" "$p/part5/brush-1.bin" `
    path "$p/part5/path-outline-1.bin" "$p/part5/path-1.bin" `
    fused-blend "$p/part7/display-cl.bin" fused-blend "$p/part6/scene-cl.bin"
}
foreach ($layout in 'raw1','raw1-aligned','raw4') {
  & "$gpu/raw_blend_oracle.exe" "$p/$layout-cl.bin"
}
# Strict Lab gate scores all cases and exits nonzero.
& "$gpu/color_mask_oracle.exe" "$p/part7/lab-cl.bin"
```

## Speed

Resident 2048 × 1536 on RTX 4090. Each timed submission contains one blend, with five warm-ups and 21 measured repetitions per run and no readback in the timing. The colour timings include dispatch and binding setup. The RAW fused timing reuses bindings. The colour benchmark input rectangle is offset by (3, 2). The fused display measurement applies an unconditional 100% mask to the same prepared form, so both colour timings use the same source data and output bits. The benchmark compared all 12,582,912 output lanes after each run.

| Operation | Shipped CPU 1 / 8 workers, ms | Shipped OpenCL, ms | Vulkan WGSL, ms | Gate |
|---|---:|---:|---:|---|
| Display RGB Normal with prepared coverage | — | 0.196 current, 0.187–0.190 retained | 0.247–0.285 in the final three paired runs | Open |
| Display RGB Normal fused with unconditional form handling | — | 0.196 for the equivalent prepared coverage | 0.233–0.274 in the final three paired runs | Open |
| RAW1 mask plus Normal, fused | 4.674 / 3.087 retained | 0.061–0.070 retained | 0.065 current | Above fastest shipped OpenCL |

The generic fused colour selector also measured 0.261 and 0.269 ms before adding the display Normal specialization. A separate earlier timing batch showed scheduler variability up to 4.117 ms for that generic fused entry point and 3.590 ms for the prepared path. RAW numbers use the retained matched captures and Part 5 oracle timings. There is no matched active-RGB-parametric or guided-feather timing in this run.

```powershell
& "$p/part7/capture-scene_cl.exe" "$p8/display-bench.bin" "$dt/install/share/darktable" "$p/cl-config" "$p/cl-cache" display-bench
foreach ($run in 1,2,3) {
  & "$gpu/color_mask_oracle.exe" bench-blend "$p8/display-bench.bin" bench-fused "$p8/display-bench.bin"
}
& "$gpu/raw_blend_oracle.exe" "$p/raw-bench.bin" bench-fused
```

## Remaining

- **Lab blending parity.** 625,530 of 626,688 samples are exact, and 152 exceed 1e-5. The first failing sample is Multiply case 16, lane 582, at 1.5258789e-5. Reverse Hue case 74, lane 137, has the largest error at 1.7547607e-4. Compiling the shipped PTX division forms for sm_89 shows that dynamic `div.full.f32` uses `MUFU.RCP` and multiply. In the worst Hue case, moving the initial angle-ratio reciprocal by one float32 ULP in a PTX-order replay reproduces both shipped chroma lanes exactly. Ordinary f32 and f64-rounded reciprocals in WGSL do not reliably reproduce that device approximation. Chroma denominator modes still have isolated residuals. A matching reciprocal lowering or a verified portable approximation is required to close the gate.
- **Remaining mask domains.** Form drawing is qualified for ROI coverage. The full-area entry points and ordered group composition remain CPU producers. The signed HDR matrix-less ICC scene route needs a resident ICC transform, and the f32-only backend lacks a qualified perceptual mask path. The guided kernel passed registered single-ROI cases, including radius larger than the short dimension. Large images still need scratch-budgeted tiling with sufficient halo and a tiled OpenCL capture.
- **Single-blend latency.** The specialized fused display path still exceeds the matched OpenCL latency. Buffer-only Vulkan currently handles full RGBA reads and an RGBA write in addition to the form read. The test has not established whether resident texture bindings or descriptor reuse can close the measured gap. Matched active RGB coverage-plus-blend timings need a shipped benchmark for that exact workload.
- **Integration and review.** P7-05 owns scheduling, mask publication and reuse across native stages, and the edited-frame gate. No edited frames were compared here. Independent review and legacy parameter migration remain open from earlier parts.

## Proposed STATUS row

| P4-96 | Masks engine | GPU ROI rasterization passes shipped-reference checks for circle, ellipse, gradient, path and brush. Guided feather, parametric masks, mask blur and tone also pass on the tested Vulkan device. Colour coverage and blending can share one dispatch. Lab selector parity and single-blend latency remain open. |

## Proposed README text

The native masks engine supports drawn forms, parametric ranges and raster references. The Vulkan operators can rasterize registered circle, ellipse, gradient, path and brush ROIs and apply guided feather, Gaussian blur, contrast and brightness to resident masks. Per-pixel parametric masks and colour blends can share one dispatch when the blend does not need a reusable mask plane.
