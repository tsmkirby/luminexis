# P4-96 masks engine, part 7

**Partial.** The shared CPU post-process hook handles ordered history instances and passes a synthetic exposure-to-colour-balance raster reuse check. Display RGB selectors, transformed gradient ROIs and resident details masks pass the 1e-5 GPU gate on the RTX 4090. Lab blending, whole-graph adoption, the edited corpus frame gate and single-blend latency remain open.

## Native history integration

- `lx_pipe::masks::history::HistoryMasks` binds the graph's `MaskStage` records to the operation and multi-instance priority. It checks the order of stages represented in the imported history and bypasses blend when the input does not contain the output ROI at the same scale. Each tile or render generation owns its own mask transport and publications.
- For the P7-05 scheduler, construct the stage list in `History::order()`, including enabled upstream geometry and each potential raster producer with `writes_raster` set. Use `HistoryMasks::process` when the module already processes in its history blend space. Otherwise run the module, use `blend_space` to select the input/output conversion, then call `apply` before sending the blended result to the next stage. Supply the actual ROIs, input scale, scene and display profiles, and any registered detail plane. Operation commit, color-profile conversion and detail producer transport are graph responsibilities.
- The existing native exposure history checkpoint uses this same hook. The synthetic cross-operation test uses a version-14 history whose edit rows are in reverse pipe order. The graph runs the native exposure process before colour balance, publishes exposure's blend plane, then uses it with the colour-balance instance's own opacity. The fixture passes a wrong-order rejection check and compares both post-process results bit for bit.

## GPU operators

- The display RGB shader follows the shipped `blendop_rgb_hsl` switch in `data/kernels/blendop.cl:1097–1309` and HSL/HSV transforms in `colorspace.h:169–318`. Its selector byte includes fallback cases and reverse. The RGBA output carries the mask weight or the selected input alpha.
- Gradient ROIs share native geometry preparation with the CPU rasterizer. The host supplies the backtransformed grid and the linear or sigmoid LUT from `masks/gradient.c:1257–1425`. WGSL computes grid coverage and interpolates it into the resident plane. Matched product rounding before anchor translation preserves steep ramps.
- The resident details passes follow `blendop.cl:1672–1720` and `gaussian.cl:285–348`. They compute camera luminance with optional inverse temperature gains, replicated-border Scharr, the signed detail response, and the sigma-two blur. The blur omits out-of-image taps. A consumer can multiply a registered detail plane into coverage in a separate dispatch. The graph still needs to transport the source plane through intervening geometry.
- The Lab selector candidate follows `blendop.cl:514–799`. It is available for differential testing. Across the full signed Lab sweep, 2,292 of 626,688 samples exceed the unchanged 1e-5 gate. The worst error is 2.822876e-4. The first failure is Multiply, case 16, sample 62, at 1.5258789e-5.

## Verification

The oracle is the shipped darktable 5.6.2 DLL at `C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/bin/libdarktable.dll`, SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. Capture drivers were built into `target/p496/part7`. GPU runs were offscreen on Vulkan with shader f64 on the RTX 4090. The tests used synthetic fixtures. Corpus photos and sidecars stayed unread, and the shared bridge DLL was untouched. No command reached the ten-minute timeout.

At both one and eight workers, the new cross-operation history test and both existing native mask integration tests passed. The existing exposure history integration compared 56,007 exact RGB samples. The CPU gradient comparison matched 20 full-area cases with 1,789,420 samples and 140 ROI cases with 6,850,840 samples at each setting. The CPU refinement comparison matched all 84 planes and 531,783 samples per setting. Both `lx-blend` unit tests passed.

| GPU gate | Reference | Cases | Samples | Maximum absolute error |
|---|---|---:|---:|---:|
| Display RGB all 256 selector bytes, reverse and inherited alpha | Shipped OpenCL | 1,024 | 626,688 | 1.4007092e-6 |
| Gradient ROI with identity, translation, rotation and shipped flip point hooks | Shipped CPU | 140 | 6,850,840 | 1.7881393e-7 |
| Details luminance, with and without inverse WB gains | Shipped OpenCL | 8 | 50,646 | 1.1920929e-7 |
| Details Scharr | Shipped OpenCL | 8 | 50,646 | 1.1175871e-8 |
| Details sigmoid response, both polarities | Shipped OpenCL | 8 | 50,646 | 9.775162e-6 |
| Details sigma-two blur | Shipped OpenCL | 8 | 50,646 | 4.3958426e-7 |
| Details multiplication into resident form | Shipped OpenCL detail plane × form | 8 | 50,646 | 2.7567148e-7 |
| Lab selector candidate | Shipped OpenCL | 1,024 | 626,688 | 2.822876e-4, gate fails |

The existing GPU comparison passed 3,072 Scene RGB selector cases, 1,232 Lab parametric cases, 35 identity circle ROIs, 28 tone cases, 8 blur and blur-to-tone cases, and 6 OpenCL Gaussian cases at both worker settings. Matrix-free, linear-matrix and nonlinear matrix-LUT fixtures passed 5,016 cases per RGB space and worker setting. The maxima were 2.0861626e-6 in display RGB and 6.046146e-6 in Scene RGB. The RAW and RAW4 fixtures passed 512 selectors per fixture and 15,756 exact mask values across the three fixtures. The aligned fused RAW path also passed four cases and 10,608 samples at 1.1920929e-7 maximum error.

### Commands

Run from the masks worktree. The capture build script gives GCC workspace-local `TMP`, `TEMP` and `TMPDIR`.

```powershell
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$out = 'target/p496/part7'
$p3 = 'target/p496/part3'
$p4 = 'target/p496/part4'
$p6 = 'target/p496/part6'
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
$env:CARGO_BUILD_JOBS = '4'
& C:/msys64/ucrt64/bin/python.exe -B ports/lx-blend/oracle/build.py $dt $out scene_cl detail_cl
foreach ($space in 'display','lab') {
  & "$out/capture-scene_cl.exe" "$out/$space-cl.bin" "$dt/install/share/darktable" 'target/p496/cl-config' 'target/p496/cl-cache' $space
}
& "$out/capture-detail_cl.exe" "$out/detail-cl.bin" "$dt/install/share/darktable" 'target/p496/cl-config' 'target/p496/cl-cache'

$env:CARGO_TARGET_DIR = "$PWD/target/p496/rust"
cargo test --offline --release --manifest-path ports/lx-blend/Cargo.toml
cargo build --offline --release --manifest-path ports/lx-blend/Cargo.toml --example drawn_oracle --example refinement_oracle
$cpu = "$env:CARGO_TARGET_DIR/release/examples"

$env:CARGO_TARGET_DIR = "$PWD/target/p496/pipe"
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example color_mask_oracle --example raw_blend_oracle
$gpu = "$env:CARGO_TARGET_DIR/release/examples"
foreach ($w in 1,8) {
  $env:LX_THREADS = "$w"
  cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --lib masks::history::tests -- --nocapture
  cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test native_mask_layers -- --nocapture
  & "$cpu/drawn_oracle.exe" "$p3/gradient-$w.bin"
  & "$cpu/refinement_oracle.exe" "$p4/refinement-post-$w.bin"
  & "$gpu/color_mask_oracle.exe" "$out/detail-cl.bin" "$out/display-cl.bin" "$p3/gradient-$w.bin" "$p3/circle-$w.bin" "target/p496/lab-masks-$w.bin" "target/p496/color-0-$w.bin" "$p4/refinement-post-$w.bin" "$p6/gauss-$w.bin" "$p6/scene-cl.bin"
  foreach ($space in 0,1) {
    foreach ($profile in 0,1,2) {
      & "$gpu/color_mask_oracle.exe" "$p3/rgb-mask-$space-$profile-$w.bin"
    }
  }
}
foreach ($layout in 'raw1','raw1-aligned','raw4') {
  & "$gpu/raw_blend_oracle.exe" "target/p496/$layout-cl.bin"
}
# Strict diagnostic for the open Lab gate. Exits nonzero after scoring the full sweep.
& "$gpu/color_mask_oracle.exe" "$out/lab-cl.bin"
```

## Speed

Resident 2048 × 1536, RTX 4090, five warm-ups and 21 timed repetitions per run. The timings cover a single submission through completion without readback. The display run includes binding and dispatch setup. The fused RAW run reuses bindings for its single dispatch.

| Operation | Shipped CPU 1 / 8 workers, ms | Shipped OpenCL, ms | Vulkan WGSL, ms | Result |
|---|---:|---:|---:|---|
| Display RGB Normal with prepared mask, cropped input offset (3, 2) | — | 0.187–0.190 | 0.250–0.310 | Above OpenCL |
| RAW1 mask plus Normal, prior matched fixture | 4.674 / 3.087 | 0.061–0.070 | 0.059–0.106 | Fastest run meets OpenCL, repeatability gate open |

The display benchmark also compares all 12,582,912 output lanes to the shipped OpenCL result bit for bit. The RAW CPU and OpenCL numbers are from the retained Part 5 matched benchmark logs. The WGSL RAW numbers are current single-submission medians on that benchmark fixture.

```powershell
& "$out/capture-scene_cl.exe" "$out/display-bench.bin" "$dt/install/share/darktable" 'target/p496/cl-config' 'target/p496/cl-cache' display-bench
& "$gpu/color_mask_oracle.exe" bench-blend "$out/display-bench.bin"
& "$gpu/raw_blend_oracle.exe" 'target/p496/raw-bench.bin' bench-fused
```

## Remaining

- **Whole native graph.** The exposure checkpoint and synthetic cross-operation runner use the generic API. The P7-05 frame scheduler still needs to invoke the hook after each committed module and supply its blend-space conversions, ROI traversal and detail source. A GPU history dispatcher must bind resident module buffers, publish raster masks and transport producer planes across modules.
- **Edited corpus frames.** Zero of the four requested photos were compared. This worktree lacks a whole-history masked CPU and GPU frame endpoint with matched stage registrations and profiles. The synthetic check supplies both process callbacks and verifies orchestration, so it cannot establish CPU bit equality or GPU tolerance at the corpus frame boundary. P7-05 can use the hook above for its masked matrix.
- **Lab GPU blending.** Signed Lab Multiply already exceeds the limit, and the full selector sweep has larger errors. The shipped OpenCL binary uses a mixture of rounded products, `div.full.f32`, and device-specific hue reduction. Match those operations before qualifying this selector family.
- **Remaining GPU mask stages.** The qualified scene parametric path requires a matrix for active scene ranges, with f64 rounding for perceptual channels. Matrix-less ICC has no GPU transform in this path. Transformed circles, ellipse, path, brush and group rasterization still need resident GPU producers and shipped ROI comparisons. Full-area drawing remains on the CPU. Guided feather still needs its downsample, box statistics, solve and projection passes compared to the shipped guided-filter path. Details and gradient passed on the f64-capable adapter. The f32-only fallback is unqualified.
- **Single-blend latency.** Display Normal remains slower than the matched OpenCL image kernel. The separate simple Normal experiment measured 0.248–0.312 ms and showed no repeatable improvement over the selector shader. RAW fused results straddle the fastest OpenCL run. Stable parity with the fastest shipped latency and matched timings for the other GPU stages remain open.
- **Compatibility and independent review.** Pre-v14 blend records and pre-v6 stored forms still require migrations against the shipped object. The independent numerical review required by `docs/PORTING.md` is pending.

## Proposed STATUS row

| P4-96 | Masks engine | The generic native post-process hook blends history instances against their preserved inputs and supports cross-module raster reuse. Display RGB selectors, transformed gradient ROIs and resident details masks pass GPU oracle checks. Whole-graph integration, edited corpus frames, Lab blending, remaining GPU producers and single-blend speed qualification are open. |

## Proposed README text

The native masks engine handles stored drawn forms, parametric ranges and raster references. The native exposure history uses the same post-process blend hook available to other module stages. The GPU operators include display and scene RGB selectors, Lab and matrix-backed RGB parametric masks, identity-transform circles, transformed gradient ROIs, details masks, Gaussian blur, and mask contrast and brightness.

