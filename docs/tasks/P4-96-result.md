# P4-96 Masks engine

Part 3 adds native CPU parametric masks for scene and display RGB, matrix-profile-backed channel previews, the scene mask's matrix-less LittleCMS fallback, and drawn circle, ellipse and gradient rasterizers. It also adds ordered full-area and ROI group composition with child inversion and opacity. The rasterizers take forward and backward point callbacks. The tests exercise darktable's shipped flip module through its distortion traversal and the native flip point functions through the Rust callbacks. Application registration and mask transport through geometry stages remain pending.

The native CPU engine now blends scene RGB, display RGB and Lab using registered four-channel buffers and prepared weights. It covers every serialized mode byte in each space, including legacy aliases, fallback, reverse and the individual-channel operators. Profile-free input and output channel previews and inherited mask alpha match the shipped CPU behavior. The parametric implementation supplies range defaults and prepared coefficients for all three colourspaces, plus the full Lab channel evaluator and its opacity, polarity, cancellation, inclusive and exclusive branches.

The RAW WGSL path can fuse prepared-mask opacity and inversion with a single-channel Normal blend. The aligned path reads and writes four adjacent RAW pixels per invocation. A reusable binding lets a caller encode several blends per submission. Batched throughput beat shipped OpenCL on the benchmark. Single-submission latency still exceeded OpenCL. The fused operation uses the form plane directly when the caller only needs the blended output.

## Part 3 verification

All new gates compare raw f32 bits. The captures use synthetic buffers only. Darktable was loaded offscreen from the sibling build. The shipped `libdarktable.dll` has SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456` and `libflip.dll` has SHA-256 `2acf2e8bacb6893ae5bee7dd2769728fd843e869ff22690b360758e6deda40d6`. The stand-alone drivers and captures were written under `target/p496/part3`. No source photo or corpus was read. No command exceeded ten minutes.

- **RGB masks.** At each of 1 and 8 workers, seven colourspace/profile combinations each matched 1,672 cases and 2,850,152 samples. Scene covers missing profile, linear matrix, nonlinear matrix and a forced matrix-less LittleCMS RGB-to-Lab fallback. Display covers the missing-profile gray weights, linear matrix and nonlinear matrix. The fixtures cover every input and output channel, both polarities, all combine flags, canceled and unconditional paths, mixed and open ranges, and adjacent f32 values around the four prepared R/G/B breakpoints.
- **RGB channel previews.** Both RGB spaces matched with absent, linear and nonlinear profiles. Each of the six combinations matched 726 cases and 4,950,264 samples at each worker count. The fixtures include negative and HDR samples, profile LUT interpolation and extrapolation, both preview sources and inherited alpha.
- **Circle.** The full area matched 20 cases and 434,706 samples at each worker count. The ROI path matched 140 cases and 6,850,840 samples at each worker count.
- **Ellipse.** The full area matched 20 cases and 301,608 samples at each worker count. The ROI path matched 140 cases and 6,850,840 samples at each worker count. The captures include rotated and swapped axes, absolute and proportional feather, and preservation of the caller's background outside the padded ROI grid.
- **Gradient.** The full area matched 20 cases and 1,789,420 samples at each worker count. The ROI path matched 140 cases and 6,850,840 samples at each worker count. The captures cover linear and sigmoid profiles, both signs of curvature and compression clamping.
- **Groups.** The ROI path matched 146 cases and 4,840,338 samples at each worker count, including every operator, order, opacity, inversion, conflicting flags, and missing or failed children. Full-area composition matched 36 cases and 3,146,931 samples at each worker count, including differing origins and extents, inverted children, the full-area Sum alias and operand order. Full-area fixtures start with Copy and supply available child planes because the shipped allocation and missing-child metadata are uninitialized outside that contract.
- All Part 3 CPU parity captures for 1 and 8 workers were byte-identical. The draw captures cover seven ROI shapes/scales, negative origins, clipped and out-of-frame shapes, an empty transform list, synthetic translation and transpose/flip callbacks, and a real darktable flip callback with a 90° rotation. Capture SHA-256 values are `25df64f60fab80f535960d8e11500cab106bd717ef9b6066472bd1c7f20af696` (circle), `b59c5622895b5450895be8740b53c8b8734fc15f6520feb2321d948ef5aafadd` (ellipse), `477c93eff35cc7cf4145828c055f90f6624bf0536067f6916e2dd347475d980d` (gradient), `06e54524e36a16d8a4b6b9b80d97707bd45e78f5129ea379588bb43b36df7b37` (group ROI), and `f06dc86d4fefee2bd893a5f5627408681b6ab9b7ff0137f985ff6de81c060291` (full-area group).

The C driver also captures initial Path and Brush references for subsequent ports. These are oracle-only. Each has 8 full-area and 56 ROI cases. Path has 439,808 full-area and 2,740,336 ROI samples. Brush has 307,980 full-area and 2,740,336 ROI samples. The full-area bytes agreed at 1 and 8 workers for both. Path differed by 3 ROI samples in 2 cases, and Brush differed by 144 ROI samples in 31 cases. Each one-worker capture reproduced byte-for-byte on rerun. The one-worker reference hashes are Path `0893872c6812334334310a655ff41006503e1251749803e74f7a331c0af40c8d`, Brush `17bc302c15eb769fa490d67a1c1ae3b5a8dce53c5ca4ccdc923dda540c071c55`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_TARGET_DIR = "$PWD/target/p496/rust"
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$work = 'target/p496/part3'
$flip = "$dt/install/lib/darktable/plugins/libflip.dll"
& C:/msys64/ucrt64/bin/python.exe ports/lx-blend/oracle/build.py $dt $work color drawn
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
cargo build --offline --release --manifest-path ports/lx-blend/Cargo.toml --examples
foreach ($workers in 1,8) {
  $env:LX_THREADS = "$workers"
  foreach ($space in 0,1) {
    foreach ($profile in 0,1,2,3) {
      foreach ($mode in 'rgb-mask','preview') {
        if ($profile -eq 3 -and ($space -ne 0 -or $mode -ne 'rgb-mask')) { continue }
        $capture = "$work/$mode-$space-$profile-$workers.bin"
        & "$work/capture-color.exe" $workers $space $capture $mode $profile
        & "$env:CARGO_TARGET_DIR/release/examples/color_oracle.exe" $capture
      }
    }
  }
  foreach ($mode in 'circle','ellipse','gradient') {
    & "$work/capture-drawn.exe" $workers "$work/$mode-$workers.bin" $mode $flip
    & "$env:CARGO_TARGET_DIR/release/examples/drawn_oracle.exe" "$work/$mode-$workers.bin"
  }
  foreach ($mode in 'group','group-full') {
    & "$work/capture-drawn.exe" $workers "$work/$mode-$workers.bin" $mode
    & "$env:CARGO_TARGET_DIR/release/examples/drawn_oracle.exe" "$work/$mode-$workers.bin"
  }
}
Get-ChildItem "$work/*-1.bin" | Where-Object Name -NotMatch '^(path|brush)-' | ForEach-Object {
  $one = (Get-FileHash -LiteralPath $_.FullName).Hash
  $eight = (Get-FileHash -LiteralPath ($_.FullName -replace '-1\.bin$', '-8.bin')).Hash
  if ($one -ne $eight) { throw "Worker-dependent capture $($_.Name)" }
}
```

```powershell
foreach ($mode in 'path','brush') {
  foreach ($workers in 1,8) {
    & "$work/capture-drawn.exe" $workers "$work/$mode-$workers.bin" $mode $flip
  }
  & "$work/capture-drawn.exe" 1 "$work/$mode-repeat.bin" $mode $flip
  Get-FileHash "$work/$mode-1.bin","$work/$mode-8.bin","$work/$mode-repeat.bin"
}
```

## Parts 1 and 2 verification

The two unit tests and the existing RAW, colour, Lab mask and range comparisons were rerun with the Part 3 Rust build. The Part 1–2 GPU figures below are prior runs.

The captures use the shipped darktable 5.6.2 DLL and installed OpenCL kernels from the sibling build. The DLL SHA-256 is `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The input buffers are synthetic. The runs used the Intel Core i9-13900K and offscreen RTX 4090 Vulkan and OpenCL. Build and capture files went under `target/p496`. No command exceeded ten minutes. The independent Opus review in the porting guide is outstanding.

- Scene RGB passed at 1 and 8 workers. At each count it matched 16,918 blend cases and 115,356,152 samples, plus 726 profile-free display cases and 4,950,264 samples. Three scene blend parameters and both blend directions were covered.
- Display RGB and Lab each passed at 1 and 8 workers. For each colourspace and worker count, they matched 5,654 blend cases and 38,552,056 samples, plus 726 profile-free display cases and 4,950,264 samples. The three one-worker colour captures were byte-identical to their respective eight-worker captures.
- Lab parametric masking passed 1,232 cases and 2,100,112 samples at each worker count. The capture exercises individual input and output L, a, b, C and h, both effective channel polarities, mixed and cancelling channels, all four inclusive/invert combinations and the unconditional form path. Both worker counts produced capture SHA-256 `783bad3e5359e3fc6b94cd2b495afc442aaa02eb723c1280925a17913ae324ac`.
- Parametric range defaults and coefficients matched 129 cases and 12,384 words against the shipped initialization and preparation exports. The capture includes inactive slots, open endpoints, subnormals, narrow ramps, signed Lab centering, boosts and polarity flags. Preparation runs on the calling thread. Capture SHA-256 is `b0142bbe4477bc9c2d79f5e996a6804fa57baf0f669d37bace12e0b25459fca6`.
- The two existing `lx-blend` unit tests passed. RAW CPU also matched 10,752 blend cases and 16,313,856 samples, 336 mask cases and 509,808 samples, and 21 display cases and 31,863 samples at each worker count.
- RAW1 Vulkan matched OpenCL on 512 blend cases and 1,337,856 samples with maximum absolute error `2.3841858e-7`. RAW4 matched on 512 cases and 5,351,424 samples with the same maximum error. Both layouts' 5,226 mask samples were bit-exact. A second aligned RAW1 capture matched 512 blend cases and 1,357,824 samples within `1.7881393e-7`. The fused Normal operation matched four cases each on the unaligned and aligned paths, with 10,452 and 10,608 samples and maximum absolute error `1.1920929e-7` on both. The four cases cover both directions and both mask polarities. The comparison kept the `1e-5` absolute tolerance.

Run the CPU checks from the worktree root in PowerShell.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_TARGET_DIR = "$PWD/target/p496/rust"
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$work = 'target/p496'
& C:/msys64/ucrt64/bin/python.exe ports/lx-blend/oracle/build.py $dt $work raw color ranges
$env:Path = "$dt/install/bin;C:/msys64/ucrt64/bin;$env:Path"
foreach ($workers in 1,8) {
  $env:LX_THREADS = "$workers"
  & "$work/capture-raw.exe" $workers "$work/raw-$workers.bin"
  cargo run --offline --release --manifest-path ports/lx-blend/Cargo.toml --example raw_oracle -- "$work/raw-$workers.bin"
  foreach ($space in 0,1,2) {
    & "$work/capture-color.exe" $workers $space "$work/color-$space-$workers.bin"
    cargo run --offline --release --manifest-path ports/lx-blend/Cargo.toml --example color_oracle -- "$work/color-$space-$workers.bin"
  }
  & "$work/capture-color.exe" $workers 2 "$work/lab-masks-$workers.bin" lab-mask
  cargo run --offline --release --manifest-path ports/lx-blend/Cargo.toml --example color_oracle -- "$work/lab-masks-$workers.bin"
}
& "$work/capture-ranges.exe" "$work/ranges.bin"
cargo run --offline --release --manifest-path ports/lx-blend/Cargo.toml --example ranges_oracle -- "$work/ranges.bin"
cargo test --offline --release --manifest-path ports/lx-blend/Cargo.toml
```

```powershell
$env:CARGO_TARGET_DIR = "$PWD/target/p496/pipe"
New-Item -ItemType Directory -Force "$work/cl-config","$work/cl-cache" | Out-Null
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example raw_blend_oracle
$gpu = "$env:CARGO_TARGET_DIR/release/examples/raw_blend_oracle.exe"
foreach ($layout in 'raw1','raw1-aligned','raw4') {
  & "$work/capture-raw.exe" opencl "$work/$layout-cl.bin" "$dt/install/share/darktable" "$work/cl-config" "$work/cl-cache" $layout
  & $gpu "$work/$layout-cl.bin"
}
```

## Speed

Part 3 circle timings use a 2048 × 1536 ROI at scale 1, identity geometry, a normalized radius of 0.39 and feather of 0.08. They cover the offscreen CPU raster call with a preallocated output. Each round uses five warm-ups and 21 timed calls. The median of three round medians follows, with the range of those medians in parentheses. Concurrent machine load made the eight-worker results variable.

| Circle CPU ROI | Workers | Median ms (range) |
|---|---:|---:|
| Shipped darktable | 1 | 4.298 (4.174–5.742) |
| Rust | 1 | 4.658 (4.455–6.039) |
| Shipped darktable | 8 | 16.221 (12.933–34.578) |
| Rust | 8 | 7.472 (2.129–27.806) |

```powershell
foreach ($workers in 1,8) {
  $env:LX_THREADS = "$workers"
  foreach ($round in 1..3) {
    & "$work/capture-drawn.exe" $workers - bench-circle
    & "$env:CARGO_TARGET_DIR/release/examples/drawn_oracle.exe" bench-circle
  }
}
```

The matched RAW benchmark comes from Parts 1–2.

2048 × 1536 single-channel ROI with inverted form opacity of 73.759%, followed by Normal blend. RTX 4090 GPU times cover resident encoding or enqueue through finish. The matched batch uses eight blends on the same resident buffers before a single wait. Each round uses five warm-ups and 21 timed iterations. The range in parentheses is across the three round medians. No display conversion or transfer time is included. Fresh CPU measurements varied with machine load, so the Rust CPU entries are one observed round.

| Path | Blends per submission | Median ms per blend |
|---|---:|---:|
| Shipped CPU, 1 worker | — | 9.266 (9.187–11.025) |
| Shipped CPU, 8 workers | — | 4.424 (3.703–4.653) |
| Rust CPU, 1 worker | — | 5.230 |
| Rust CPU, 8 workers | — | 2.414 |
| Shipped OpenCL | 1 | 0.066 (0.061–0.070) |
| WGSL, two dispatches | 1 | 0.180 (0.124–0.183) |
| WGSL, fused with a new binding | 1 | 0.132 (0.091–0.144) |
| WGSL, fused with a reused binding | 1 | 0.106 (0.066–0.127) |
| Shipped OpenCL, paired enqueues batched | 8 | 0.059 (0.055–0.229) |
| WGSL, fused with a reused binding, batched | 8 | 0.033 (0.032–0.034) |

The matched batch improved median throughput by about 1.8× over shipped OpenCL. The previous single-blend result was 0.167 ms WGSL versus 0.062 ms OpenCL. The fused single-blend result reduced WGSL to 0.106 ms in the repeat runs. It still needs lower submit-to-finish overhead.

```powershell
foreach ($round in 1..3) {
  & "$work/capture-raw.exe" opencl "$work/raw-bench.bin" "$dt/install/share/darktable" "$work/cl-config" "$work/cl-cache" bench
  foreach ($variant in 'bench','bench-fused-bind','bench-fused') {
    & $gpu "$work/raw-bench.bin" $variant
  }
}
foreach ($round in 1..3) {
  & "$work/capture-raw.exe" opencl "$work/raw-bench.bin" "$dt/install/share/darktable" "$work/cl-config" "$work/cl-cache" bench-batch
  & $gpu "$work/raw-bench.bin" bench-fused-batch
}
$env:CARGO_TARGET_DIR = "$PWD/target/p496/rust"
foreach ($workers in 1,8) {
  $env:LX_THREADS = "$workers"
  cargo run --offline --release --manifest-path ports/lx-blend/Cargo.toml --example raw_oracle -- "$work/raw-bench.bin" bench
}
```

## Remaining

- **Parametric and profile coverage.** The dense per-breakpoint fixture currently targets direct R/G/B. Applying it to derived channels and Lab needs exact per-channel intermediate captures to place the input around each prepared edge. The native pipeline still needs to supply the selected profile and its curves at each blend stage.
- **Colour and parametric WGSL twins.** The OpenCL colour blend, channel display and mask entry points need resident reference captures with the same colour contracts and the fixed `1e-5` absolute gate. Lab and RGB CPU speed measurements against their shipped counterparts are pending.
- **Drawn path and brush.** Initial full-area and ROI captures exist. Native rasterizers still need intermediate samples for path's adaptive Bézier subdivision, border self-intersection and integer raster fill, and brush's sampled centreline, variable radii and hardness/density falloff writes. Their shipped ROI results depend on worker count, so the repeatable one-worker captures are the reference.
- **Geometry registration.** Native crop, lens, perspective and scale still need ordered point and mask hooks tied to registered stage ROIs. The flip oracle covers point transforms. Cross-stage mask distortion, inverse mapping and resampling still need separate fixtures.
- **Refinement.** Guided-filter feather, Gaussian blur, detail thresholding, contrast and brightness need independent captured intermediate planes. Details also need the upstream WB-normalized Scharr plane and its distortion path.
- **Raster reuse across module instances.** Pipeline wiring needs publisher registration, render-generation invalidation, producer-to-consumer distortion traversal and missing-reference fixtures. Serialized parameters and drawn forms also need legacy version fixtures.
- **RAW single-submission speed.** Aligned vector loads and fused binding reuse leave an observed 0.040 ms median gap. Device timestamps paired with host timing would separate shader execution from the remaining submit and wait cost.
- **Independent review.** The porting guide calls for Opus review of the source dossier and numerical decisions. The fixture drivers and operator evidence are recorded in [blend-masks.md](../ports/blend-masks.md).

## Proposed STATUS row

| P4-96 | Masks engine | CPU RAW, scene RGB, display RGB and Lab blending, colour previews, parametric masks, circle/ellipse/gradient and drawn group combination match darktable 5.6.2 bit-for-bit on synthetic fixtures at 1 and 8 workers. Batched fused RAW Normal is 0.033 ms per blend versus 0.059 ms for OpenCL on RTX 4090. Path, brush, geometry registration, refinement, raster reuse and colour WGSL are pending. |

## Proposed README text

The native masks engine supports RAW, scene RGB, display RGB and Lab blending, profile-backed RGB channel previews, RGB and Lab parametric masks, and full-area and tiled rasterization of circles, ellipses and gradients. Drawn mask planes can be combined with per-child opacity and inversion. RAW mask opacity and Normal blend can run together on the GPU and can be batched.

