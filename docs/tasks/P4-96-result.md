# P4-96 Masks engine

The native CPU engine now blends scene RGB, display RGB and Lab using registered four-channel buffers and prepared weights. It covers every serialized mode byte in each space, including legacy aliases, fallback, reverse and the individual-channel operators. Profile-free input and output channel previews and inherited mask alpha match the shipped CPU behavior. The parametric implementation supplies range defaults and prepared coefficients for all three colourspaces, plus the full Lab channel evaluator and its opacity, polarity, cancellation, inclusive and exclusive branches.

The RAW WGSL path can fuse prepared-mask opacity and inversion with a single-channel Normal blend. The aligned path reads and writes four adjacent RAW pixels per invocation. A reusable binding lets a caller encode several blends per submission. Batched throughput beat shipped OpenCL on the benchmark. Single-submission latency still exceeded OpenCL. The fused operation uses the form plane directly when the caller only needs the blended output.

## Verification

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

- **Profile-backed channel previews and RGB parametric masking.** Colour fixtures need work-profile matrix, LUT and unbounded extrapolation data. Scene RGB additionally needs the mask-only D65 adaptation and the shipped profile-presence and LCMS fallback branches. The Lab mask gate still needs an exhaustive around-breakpoint grid for each individual channel.
- **Colour and parametric WGSL twins.** The OpenCL colour blend, channel display and mask entry points need resident reference captures with the same colour contracts and the fixed `1e-5` absolute gate. Lab and RGB CPU speed measurements against their shipped counterparts are pending.
- **Drawn forms.** The five CPU form producers need shipped full-frame and ROI captures to specify rasterization, feathering and edge treatment at each scale. The transform fixtures need registered ROIs and actual distortion callbacks. Group operation fixtures need child order, inversion and missing children.
- **Refinement.** Guided-filter feather, Gaussian blur, detail thresholding, contrast and brightness need independent captured intermediate planes. Details also need the upstream WB-normalized Scharr plane and its distortion path.
- **Raster reuse across module instances.** Pipeline wiring needs publisher registration, render-generation invalidation, producer-to-consumer distortion traversal and missing-reference fixtures. Serialized parameters and drawn forms also need legacy version fixtures.
- **RAW single-submission speed.** Aligned vector loads and fused binding reuse leave an observed 0.040 ms median gap. Device timestamps paired with host timing would separate shader execution from the remaining submit and wait cost.
- **Independent review.** The porting guide calls for Opus review of the source dossier and numerical decisions. The fixture drivers and operator evidence are recorded in [blend-masks.md](../ports/blend-masks.md).

## Proposed STATUS row

| P4-96 | Masks engine | CPU RAW, scene RGB, display RGB and Lab blending, profile-free colour channel previews, and Lab parametric masks match darktable 5.6.2 bit-for-bit at 1 and 8 workers on synthetic fixtures. Batched fused RAW Normal is 0.033 ms per blend versus 0.059 ms for OpenCL on RTX 4090. Profile-backed previews, RGB parametric masks, drawn masks, refinement, raster reuse and colour WGSL are pending. |

## Proposed README text

The native masks engine supports RAW, scene RGB, display RGB and Lab blend modes, profile-free colour channel previews, and Lab parametric masks. RAW mask opacity and Normal blend can run together on the GPU and can be batched. The blend operators accept registered weight planes shared among callers.

