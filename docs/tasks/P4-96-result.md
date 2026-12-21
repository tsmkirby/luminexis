# P4-96 masks engine, part 9

Lab now matches the shipped darktable 5.6.2 OpenCL selectors bit for bit on the RTX 4090. All serialized selector bytes in the RAW, Lab, display RGB and scene RGB sweeps and all defined parametric channel slots in the tested profiles pass the absolute 1e-5 gate. Reusing display Normal bindings reduces submission latency. The end-to-end speed gate remains open.

## Lab rounding

Darktable's Lab selectors use normalized Lab and LCh in `data/kernels/blendop.cl:514–799` and `data/kernels/colorspace.h:55–73`. The steps below use atan2, hypot and bounded-angle sine and cosine. The capture uses the shipped DLL, with SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`, and NVIDIA OpenCL driver 610.88.

- The PTX for the negative atan2 branch divides the angle magnitude by negative tau, then adds one. The NVIDIA OpenCL backend lowers that constant division and addition to a fused multiply-add. Preserving that contraction reduced the failing lanes from 152 to 18. The worst sample's ratio, atan2 polynomial and chroma already matched.
- Lab modes that scale chroma by lightness now preserve the numerator and the darktable division branches. The dynamic branch divides by input lightness and the clamped branch multiplies by 100, the reciprocal the shipped backend uses for the constant 0.01. With the hue fix, this brought the failures down to four. Factoring the dynamic branch into a WGSL reciprocal and product left 18 failures, and computing that reciprocal through f64 left 36.
- The remaining failures were Vivid Light. The shipped OpenCL backend contracts the reciprocal multiply with the subtraction in Lab's burn branch. Applying the same fused operation eliminated all four. The Vulkan selector still uses NoContraction for separate multiply/add/subtract steps elsewhere.

Case 74, lane 137, reversed Hue. Source Lab colors after reversal were `[67.40625, 165, -87]` and `[30.296875, 86, 203]`, with weight `0.90234375`. The CPU column is a scalar replay of the CPU port's operation order. The Vulkan values are from an instrumented offscreen shader before and after the fix. The separate OpenCL trace agreed with corrected Vulkan from hue normalization through the final lanes.

| Step | CPU replay | Prior Vulkan | Corrected Vulkan |
|---|---:|---:|---:|
| Absolute first atan2 angle | 0.5969629288 | 0.5969629288 | 0.5969629288 |
| First hue, turns | 0.9049904346 | 0.9049904346 (`3f67ad74`) | 0.9049903750 (`3f67ad73`) |
| Second hue, turns | 0.1558439732 | 0.1558439881 | 0.1558439881 |
| First chroma | 1.209121585 | 1.209121585 | 1.209121585 |
| Hue distance | 0.7491464615 | 0.7491464615 | 0.7491464019 |
| Wrap weight | -0.3021520376 | -0.3021520078 | -0.3021521270 |
| Interpolated hue after wrap | 0.1313464642 | 0.1313464642 | 0.1313467026 |
| Reconstruction angle | 0.8252741694 | 0.8252741694 | 0.8252757192 |
| Output a | 104.9874420 | 104.9874420 | 104.9872665 (`42d1f97b`) |
| Output b | 113.7129593 | 113.7129593 | 113.7131271 (`42e36d1f`) |

Case 52, lane 293, Vivid Light. Input Lab was `[10.375, 35, 152]`, filtered Lab was `[44.359375, 106, 207]`, and weight was `0.759765625`. The first output divergence follows the burn quotient. Corrected Vulkan matched the shipped capture output `44.57941818`.

| Step | CPU replay | Prior Vulkan | Corrected Vulkan |
|---|---:|---:|---:|
| Burn denominator | 0.8871874809 | 0.8871874809 | 0.8871874809 |
| Rounded quotient | 1.010214925 | 1.010214925 | 1.010214925 |
| Burn result | -0.01021492481 | -0.01021492481 (`bc275c80`) | -0.01021487545 (`bc275c4b`) |
| Mixed normalized L | 0.03796445206 | 0.03796445206 | 0.03796447814 |
| Chroma numerator | 0.04182021692 | 0.04182021692 | 0.04182024673 |
| Chroma contribution | 0.4030864239 | 0.4030864537 | 0.4030867219 |
| Output a | 44.57939911 | 44.57939911 (`4232514e`) | 44.57941818 (`42325153`) |

The other Vivid Light failure was lane 482. Its rounded and fused burn values were `0.4762218595` and `0.4762218893`. The output b values were `68.03302002` and the shipped `68.03303528`. Both failures also appeared in the inherited-alpha case. In Multiply case 16, lane 582, the shipped lightness division produced normalized chroma `-0.6726224422` and output b `-68.90457153`. The original full Vulkan kernel returned `-68.90455627`. The explicit division path returned the shipped bits. The diagnostic logs in `target/p496/part9` include `trace-vulkan.log`, `lab-replay.log` and `probe-results.log`. The fresh Lab capture and the retained capture had identical SHA-256 hashes.

## GPU coverage and verification

The color oracle now requires every selector byte at every captured exposure, source order and inherited-alpha setting. The mask oracle requires a single-channel case in both polarities for each of the 10 Lab, 14 display RGB and 14 scene RGB slots in the shipped masks in `src/develop/blend.h:126–175`. The RAW format stores 512 cases in fixed selector order per layout. The fused Lab gate now compares all four lanes across all 1,024 cases. The separate and fused parametric gates compare coverage with the shipped CPU mask plane.

| GPU gate | Oracle | Cases | Samples | Maximum absolute error |
|---|---|---:|---:|---:|
| Lab selectors, prepared and fused | OpenCL | 1,024 each | 626,688 each | 0 |
| Display RGB selectors, prepared and fused | OpenCL | 1,024 each | 626,688 each | 8.34465e-7 |
| Scene RGB selectors, prepared and fused | OpenCL | 3,072 each | 1,880,064 each | 9.536743e-7 |
| RAW1, aligned RAW1 and RAW4 selectors | OpenCL | 1,536 | 8,047,104 | 2.3841858e-7 |
| RAW masks, three layouts | OpenCL | 6 | 15,756 | 0 |
| Fused RAW1 Normal, aligned and offset | OpenCL | 8 | 21,060 | 1.1920929e-7 |
| Lab parametric, separate and fused alpha | CPU | 1,232 each | 2,100,112 each | 5.364418e-7 |
| Display RGB parametric, separate and fused alpha | CPU | 5,016 each | 8,550,456 each | 2.2053719e-6 |
| Scene RGB parametric, separate and fused alpha | CPU | 5,016 each | 8,550,456 each | 6.046146e-6 |
| Scene RGB Normal, dedicated entry point | CPU | 88 | 600,032 | 4.7683716e-7 |
| Identity circle ROI | CPU | 35 | 1,712,710 | 1.1622906e-6 |
| Transformed circle ROI | CPU | 140 | 6,850,840 | 0 |
| Transformed ellipse ROI | CPU | 140 | 6,850,840 | 2.1457672e-6 |
| Transformed gradient ROI | CPU | 140 | 6,850,840 | 1.7881393e-7 |
| Brush ROI and path ROI | CPU, one-worker captures | 56 each | 2,740,336 each | 0 |
| Guided feather | OpenCL | 15 | 77,280 | 0 |
| Contrast/brightness | CPU | 28 | 177,261 | 2.3841858e-7 |
| Blur and resident blur-to-tone | CPU | 8 | 50,646 | 3.5762787e-7 |
| Mask Gaussian | OpenCL | 6 | 31,577 | 7.1525574e-7 |
| Details luminance, Scharr, response, blur and apply | OpenCL | 8 per stage | 50,646 per stage | 9.775162e-6 |

The color, drawn and refinement commands ran with `LX_THREADS=1` and `8`. The RGB parametric totals include profile-free, linear matrix and nonlinear matrix/LUT fixtures. The new `display_normal_forms_match_with_reused_bindings` integration test checks 32,160 RGBA samples across eight combinations of reversal, inherited alpha and inverted form at partial opacity. It tests the ordinary entry point and two dispatches through the same prepared bindings on offset input and padded output.

### Reproduction

Use the existing P4-96 synthetic captures under `target/p496`. The retained RAW captures include both aligned and offset fused Normal. The separate OpenCL executable and all new diagnostics are in `target/p496/part9`.

The trace probe can replay the worst Hue and Vivid Light samples independently of the sweeps.

```powershell
& C:/msys64/ucrt64/bin/python.exe -B target/p496/part9/trace_cl.py
& C:/msys64/ucrt64/bin/python.exe -B target/p496/part9/trace_vk.py in
$env:WGPU_BACKEND = 'vulkan'
$env:LX_QUIET_CRASH = '1'
& target/p496/pipe/release/examples/p496_probe.exe
& C:/msys64/ucrt64/bin/python.exe -B target/p496/part9/trace_vk.py
```

```powershell
$p = 'target/p496'
$p9 = "$p/part9"
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_TARGET_DIR = "$PWD/$p/pipe"
$env:WGPU_BACKEND = 'vulkan'
$env:LX_QUIET_CRASH = '1'
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example color_mask_oracle --example raw_blend_oracle
$gpu = "$env:CARGO_TARGET_DIR/release/examples"

foreach ($w in 1,8) {
  $env:LX_THREADS = "$w"
  $bins = @(
    "$p/part7/lab-cl.bin", "$p/part7/display-cl.bin", "$p/part6/scene-cl.bin",
    "$p/lab-masks-$w.bin", "$p/color-0-$w.bin",
    "$p/part3/circle-$w.bin", "$p/part3/ellipse-$w.bin", "$p/part3/gradient-$w.bin",
    "$p/part8/guided-cl.bin", "$p/part4/refinement-post-$w.bin",
    "$p/part6/gauss-$w.bin", "$p/part7/detail-cl.bin"
  )
  foreach ($space in 0,1) {
    foreach ($profile in 0,1,2) { $bins += "$p/part3/rgb-mask-$space-$profile-$w.bin" }
  }
  & "$gpu/color_mask_oracle.exe" @bins `
    brush "$p/part5/brush-payload-1.bin" "$p/part5/brush-1.bin" `
    path "$p/part5/path-outline-1.bin" "$p/part5/path-1.bin" `
    fused-blend "$p/part7/lab-cl.bin" fused-blend "$p/part7/display-cl.bin" `
    fused-blend "$p/part6/scene-cl.bin"
}
foreach ($layout in 'raw1','raw1-aligned','raw4','raw1-fusion') {
  & "$gpu/raw_blend_oracle.exe" "$p/$layout-cl.bin"
}

$env:RUST_TEST_THREADS = '1'
$env:P491_DARKTABLE_RUNTIME = "$PWD/luminexis/runtime/darktable"
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast
# Diagnostic retry of the two RAW loader tests
cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test rawspeed_inputs -- --nocapture
```

The baseline full run passed 109 tests with 22 pre-existing ignored tests. The first post-change full run passed 108 tests. Two RAW loader tests failed when their oracle subprocesses returned exit code 4. An isolated retry passed both tests with zero RAW differences across 87 inputs, 12 exact CR3 inputs, and two expected X3F rejections at each of one and eight workers. The existing probes do not distinguish write failures from a missing successful-decode buffer. The final full retry passed 110 tests with zero failures and the same 22 pre-existing ignored tests.

SHA-256 manifests were taken before and after each suite and the isolated retry for the 134 files in the local working corpus and external source corpus. Every checked hash matched. All other captures and performance runs use synthetic pixels. The shared bridge and P7-05's native graph were untouched.

## Speed

RTX 4090, resident 2048 × 1536, input offset (3, 2). The wall median covers one dispatch and a completion wait after five warmups and 21 measurements. Vulkan timestamps bracket the dispatch in a separate submission so the timing readback stays outside the wall interval. OpenCL device time comes from event profiling on the shipped kernel. The final Vulkan output was bit-exact to OpenCL across all 12,582,912 lanes in each paired run.

| Configuration | Wall median, ms | Encode median, ms | Device span or event median, ms |
|---|---:|---:|---:|
| Shipped OpenCL Normal, prepared coverage | 0.186, 0.192 with profiling, 0.196 retained | — | 0.179 |
| Part 8 Vulkan fused baseline, measured with timestamps | 0.240–0.275 | 0.013–0.028 | 0.177 |
| Final Vulkan, prepared coverage | 0.235–0.260 | 0.012–0.025 | 0.176–0.181 |
| Final Vulkan, fused with fresh bindings | 0.242–0.409 | 0.014–0.032 | 0.175–0.177 |
| Final Vulkan, fused with reused bindings | 0.222–0.314 | 0.006–0.011 | 0.175–0.179 |

Reusing bindings saved 0.020, 0.095 and 0.033 ms in the three paired wall-clock medians. The 0.409 ms run's device time was 0.175 ms. The evaluated four-storage-binding push-constant variant at 64 × 2 and the 128 × 1 variant with two pixels per invocation measured 0.176–0.178 ms on the device. The production path keeps 32 × 4 and the existing buffer layout. The final prepared-binding path still exceeds the fastest shipped 0.186 ms wall-clock measurement by 0.036 ms in the best run. The device spans are comparable and the remaining measured gap is in host submission and completion.

```powershell
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
& C:/msys64/ucrt64/bin/python.exe -B "$p9/profile-capture.py"
& C:/msys64/ucrt64/bin/python.exe -B "$p9/build.py" $dt $p9 scene_cl
foreach ($kind in 'display-bench','display-profile','lab') {
  & "$p9/capture-scene_cl.exe" "$p9/$kind.bin" "$dt/install/share/darktable" "$p/cl-config" "$p/cl-cache" $kind
}
foreach ($run in 1,2,3) {
  & "$gpu/color_mask_oracle.exe" bench-blend "$p9/display-bench.bin" bench-fused "$p9/display-bench.bin"
}
```

The capture build sets its GCC subprocess temporary paths under `target/p496/part9/gcc-tmp`. No command reached ten minutes.

## Remaining

- **Fused display wall-clock gate.** Binding reuse brings the best wall median to 0.222 ms. The equivalent shipped OpenCL measurement is 0.186 ms. Workgroup and push-constant experiments left the GPU time near 0.177 ms. Closing the remaining gap requires reducing the Vulkan submit/completion cost in the resident workload, or a matched transport profiling run that isolates that cost. A matched active RGB parametric blend timing also needs a shipped capture for that workload.
- **Additional mask routes.** GPU full-area form drawing and ordered group composition need resident producers. The signed HDR matrix-less ICC scene path needs a resident ICC transform, and the f32-only backend needs separate perceptual channel qualification. Large guided-feather regions need scratch-budgeted tiling and a shipped tiled capture.
- **Integration and review.** P7-05 owns graph scheduling, publication and edited-frame comparison. The single-operation gates here use synthetic captures. Independent review and legacy parameter migration remain open.

## Proposed STATUS row

| P4-96 | Masks engine | Vulkan passes the 1e-5 selector and parametric channel gates on the RTX 4090. Lab blending is bit-exact to darktable OpenCL in both selector paths. Drawn ROI rasterization, guided feather, mask blur and tone pass the shipped-reference checks. Fused display Normal matches device timing and still trails OpenCL in single-dispatch wall latency. |

## Proposed README text

The native masks engine supports drawn forms, parametric ranges and raster references. Vulkan can rasterize registered circle, ellipse, gradient, path and brush regions and apply guided feather, Gaussian blur, contrast and brightness to resident masks. Per-pixel parametric coverage and color blending can share one dispatch. Lab selector blending matches darktable 5.6.2 OpenCL bit for bit on the tested RTX 4090.
