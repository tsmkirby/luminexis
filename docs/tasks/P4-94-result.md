# P4-94 profiled denoise

The CPU port matches the shipped darktable 5.6.2 one-worker output bit for bit on all 81 synthetic cases at both one and eight Rust workers. The native Vulkan operator passes the unchanged `1e-5` GPU pixel gate on those 81 cases and on **24/24** RAW cases. It passes **4/4** Nikon Fit wavelet speed rows in both runs. The primary replay passes **21/24** RAW speed rows and the timing-only repeat passes **24/24** against darktable's fastest recorded backend.

## Legacy v8 history and Fit alpha

- The v8 fixture migrates to wavelets auto, RGB, `wb_adaptive_anscombe=1`, `fix_anscombe_and_nlmeans_norm=0` and `use_new_vst=1`. Darktable carries those flags through the v8-to-v9 and v9-to-v10 steps, inserts two zero points before the five historical force points, adds the Y0/U0V0 curves and defaults the old color mode to RGB. The v10-to-v11 strength adjustment applies to Y0U0V0 wavelets, and v12 adds a disabled highlight compensation flag. The migration bytes already matched the DLL. The fixture reaches `precondition_v2` and `backtransform_v2` with the old normalization. See `src/iop/denoiseprofile.c:570–685,690–770,1211–1246,1479–1542,1584–1593` in the shipped source.
- The 129 × 97 Fit tile uses the 479 × 360 unscaled canvas with ROI scale 0.2695 and input scale 1. The wavelet support test produces four bands. The old wavelet WB weights are `[2, 1, 2, 0]` times the processed maxima, scaled by strength and the active ROI. The alpha divisor stays zero while the RGB transform changes with scale. The shipped forward trace has 11,855 positive infinities and 658 zero alpha lanes. Both ports compute edge weights from RGB alone, then multiply all four lanes by those weights.
- The first divergence was ten band-0 alpha lanes. Each had an infinite-alpha tap whose weight was normal before multiplication by the 5 × 5 filter coefficient and subnormal afterward. The shipped SSE worker flushes the product, so that tap contributes `0 × +Inf` and the coarse alpha becomes NaN. The old Rust port produced `+Inf` in those ten lanes. The difference spread through the coarser bands to 122 lanes by band 3. Detail synthesis clamps NaNs to zero with zero alpha threshold. At inverse, the shipped `MAXPS` at `backtransform_v2._omp_fn.0+0xfe` selects zero for NaN. With this fixture's negative adjusted bias and positive `b`, that path returns `-0`. A remaining infinity returns negative quiet NaN when multiplied by zero WB. Those paths accounted for all 113 final mismatches.
- A separate C probe called the unmodified shipped DLL. Its initial MXCSR was `0x9fe0` with flush-to-zero and denormals-are-zero enabled. Clearing both bits reproduced the old Rust frame byte for byte, including the 113 alpha lanes. The CPU and GPU now flush subnormal tap weights at the coefficient product. The GPU explicitly mirrors the shipped NaN clamps during synthesis and RGB inverse. The final v8 Fit alpha matches all 12,513 shipped alpha lanes, including 6,059 negative zeros and 6,454 negative quiet NaNs. The CPU also matches every RGB bit. The Vulkan twin's remaining finite RGB error stays within the original gate.

## Nikon Fit wavelet profiling

Nikon Fit is 1600 × 1065. All four configurations use five bands and 3,329 statistics chunks of at most 512 pixels each. Per-dispatch Vulkan timestamps came from an offscreen pass, resolved after the operator. Warm wall means used 20 calls per mode. The three-call gate replay below used the regular example build.

| Dispatch | Workgroups per dispatch | Group size | Before (ms) | After (ms) |
|---|---:|---:|---:|---:|
| Forward VST | 26,800 | 64 | 0.316–0.329 | 0.337–0.349 |
| Five decomposition passes, combined | 26,800 each | 64 | 0.446–0.476 | 0.471–0.473 |
| Estimate chunk sums | 16,645 | 128 | 0.185–0.530 | 0.184–0.185 |
| Estimate chunk prefixes | 5 | 128 | 0.022 | 0.022–0.023 |
| Build round-to-even chunk maps | 16,645 | 128 | 0.154–0.155 | 0.154–0.157 |
| Ordered thresholds | 15 | 64 | 1.272–1.515 | 1.335–1.581 |
| Synthesis | 26,800 | 64 | 0.141–0.157 | Fused |
| Inverse VST | 26,800 | 64 | 0.326–0.343 | 0.352–0.372, including synthesis |

- The RTX 4090 reports 128 SMs, 32 threads per warp and up to 1,536 resident threads and 24 resident workgroups per SM. The per-pixel and per-chunk dispatches launch enough groups to fill the device. The prefix dispatch can cover at most five SMs. The ordered threshold dispatch can cover at most 15 SMs, with two warps per group and one lane per group applying the dependent sum and serial fallback. These are launch-geometry bounds. Hardware-counter occupancy was unavailable for this Vulkan workload.
- The chunk sums and prefixes estimate the exponent of each chunk's running total. The next pass composes even/odd integer shifts for the predicted binade and its lower neighbor. The last pass applies those maps in the shipped row order and replays any chunk crossing a binade or missing the exponent window. Thresholds stay on the GPU. Native execution records one compute pass and one submission per capture, with a host wait only after the complete operator. Darktable OpenCL uses two reduction dispatches per band, then a blocking partial-sum readback and host threshold calculation before synthesis. See `src/iop/denoiseprofile.c:2418–2456`.
- The single-batch path now keeps one scratch set per operator instance and reuses it at the same byte extent and band count. Every dispatch chain writes its scratch before reading it, and complete chains execute in queue order. The last dispatch accumulates the thresholded bands in ascending order, adds the residual and runs the inverse VST. That removes one dispatch and the intermediate accumulation image. The existing memory-budgeted multi-batch path continues to serve full-size taps. The Nikon Fit profile went from 12 to 11 dispatches and from 10.89–12.21 ms to 3.74–3.88 ms warm wall time. The four timestamp captures after fusion span 2.87–3.14 ms. The instrumented first calls included 4.52–7.46 ms of host encoding and setup, while warm encodes took 0.10–0.31 ms. The ordered threshold is still the largest individual GPU dispatch.

## Verification

The oracle was `C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/lib/darktable/plugins/libdenoiseprofile.dll`, SHA-256 `FEAFCCE111BEB3F1D904ECC9FCD9BBB3BA7C72FB0B98FFAA00E9688B8C0EC0A8`. The GPU target was an RTX 4090 on Vulkan with shader f64. The port adds no app dependency on the darktable bridge.

The native Bayer graph applies the operator after demosaic with the active preview ROI and retains the unscaled canvas metadata for wavelet support. The Vulkan shaders preserve separately rounded arithmetic and use the f64 power tables established in the earlier port. Earlier one-worker shipped captures for Leica manual RGB and Y0U0V0 wavelets at Fit and full resolution matched 204,111,872/204,111,872 lanes against the eight-worker CPU port.

- Each of the three synthetic scales tested 27 cases and matched all 2,702,808 Rust-to-DLL lanes across both worker counts. The histories matched 4,536 migrated bytes and the 416-byte current-format round trip per scale. All 81 GPU comparisons passed. Exact lane counts and maximum errors were full 1,026,260/1,351,404 exact (1.0430813e-06 max), half 1,033,242/1,351,404 exact (2.3543835e-06 max), fit 1,039,514/1,351,404 exact (4.6789646e-06 max).

- Five CPU settings tests, both offscreen native denoise integration tests and four native stage-plan tests passed. The standalone band smoke tests matched 1,404/1,404 flat-weight lanes and 1,392/1,404 shipped OpenCL lanes, with at most `2.9802322e-8` absolute error.

- The RAW replay matched 877,233,395 of 1,241,197,056 lanes bit for bit against the Rust CPU. Its maximum error was `6.9141388e-06` and it rejected 0 lanes. The four packed taps and the four PFM inputs used for the ROI dimensions had identical before and after SHA-256 manifests. This final replay used the captured taps without opening the source photos. The Nikon profiling runs also recorded matching packed Fit input hashes before and after.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$py = 'C:/msys64/ucrt64/bin/python.exe'
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$work = 'target/p494-oracle'
$port = 'ports/lx-op-denoiseprofile'
$cpu = "$port/target/release/examples/oracle.exe"
$gpu = 'luminexis/target/release/examples/denoiseprofile.exe'
cargo test --offline --manifest-path "$port/Cargo.toml"
cargo build --offline --release --manifest-path "$port/Cargo.toml" --example oracle
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile
foreach ($entry in @(@('full','129,97,1,1'), @('half','258,194,0.5,1'), @('fit','479,360,0.2695,1'))) {
    $env:P494_ROI = $entry[1]
    & $py "$port/oracle/compare.py" $dt "$work/preview-$($entry[0])" $cpu --strict --gpu $gpu
}
Remove-Item Env:P494_ROI
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --test denoiseprofile_twin -- --test-threads=1
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --lib gpu::plan::tests
cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile_wavelet
cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile_wavelet -- "$work/band-input.f32" "$work/band-opencl.f32"
& $py "$work/part4-verify.py" raw
& $py "$work/part4-recheck.py"
& $py "$work/part4-speed-repeat.py"
```

The synthetic and RAW logs are `part4-synthetic-{full,half,fit}.log` and `part4-raw.log` under `target/p494-oracle`. The RAW replay wrapper hashes the inputs around `oracle/speed.py --image leica --image z62 --reuse-reference-timings`. Per-dispatch timestamp logs are `part4-profile-baseline-*.log` and `part4-profile-11-*.log`. The float-mode probe is built separately via `python.exe target/p494-oracle/part4-ftz/build.py <s4_dt_build> target/p494-oracle/part4-ftz`, with that helper setting GCC's temporary paths inside the workspace. Running `part4-ftz/capture.exe` at the v8 Fit ROI with `P494_DISABLE_FTZ=1` clears both FTZ and DAZ before calling the shipped operator.

## RAW speed and pixels

Fit taps are 1600 × 1066 (Leica) and 1600 × 1065 (Nikon). Full taps are 5976 × 3984 and 6064 × 4040. Times are warm means in milliseconds over three calls. The replay times the GPU again, reuses the recorded CPU and OpenCL timings on the same packed inputs and regenerates the CPU reference pixels. The speed gate uses the fastest recorded darktable backend for each row. Timings exclude pipeline creation, source upload and final image readback. The timing-only repeat runs every GPU row with the same three-call harness and reference timings. It hashes the four packed inputs again before and after.

| RAW / extent | Mode | Rust CPU 8 | dt CPU 8 | dt CPU 32 | dt OpenCL | Rust GPU primary | Rust GPU repeat | Max error | Failing lanes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Leica fit | NLM | 131.11 | 164.67 | 68.00 | 17.00 | 3.51 | 1.41 | 4.89e-06 | 0 |
| Leica fit | NLM auto | 158.33 | 177.67 | 75.67 | 14.00 | 2.01 | 1.46 | 3.81e-06 | 0 |
| Leica fit | RGB wavelets | 367.18 | 229.33 | 124.33 | 38.33 | 4.17 | 3.74 | 5.96e-07 | 0 |
| Leica fit | Y0U0V0 wavelets | 268.60 | 268.33 | 141.67 | 14.67 | 4.43 | 3.78 | 7.15e-07 | 0 |
| Leica fit | RGB wavelets auto | 291.67 | 235.67 | 124.67 | 36.33 | 6.72 | 3.53 | 4.77e-07 | 0 |
| Leica fit | Y0U0V0 wavelets auto | 303.32 | 184.33 | 101.67 | 33.67 | 3.65 | 3.59 | 7.15e-07 | 0 |
| Leica full | NLM | 2226.67 | 2483.33 | 924.33 | 247.67 | 31.78 | 29.40 | 2.86e-06 | 0 |
| Leica full | NLM auto | 1868.73 | 2060.67 | 878.67 | 137.33 | 49.65 | 36.65 | 2.86e-06 | 0 |
| Leica full | RGB wavelets | 4552.88 | 3046.33 | 1577.00 | 144.33 | 242.86 | 109.45 | 7.15e-07 | 0 |
| Leica full | Y0U0V0 wavelets | 4754.25 | 3013.67 | 1456.33 | 148.67 | 124.44 | 113.52 | 7.15e-07 | 0 |
| Leica full | RGB wavelets auto | 4307.67 | 3451.33 | 1546.33 | 145.33 | 118.47 | 116.17 | 7.15e-07 | 0 |
| Leica full | Y0U0V0 wavelets auto | 4031.55 | 2898.67 | 1208.33 | 172.33 | 116.65 | 126.08 | 7.15e-07 | 0 |
| Nikon fit | NLM | 107.65 | 144.33 | 66.00 | 102.33 | 2.99 | 1.45 | 4.89e-06 | 0 |
| Nikon fit | NLM auto | 128.41 | 147.00 | 64.67 | 11.00 | 4.48 | 1.99 | 3.58e-06 | 0 |
| Nikon fit | RGB wavelets | 242.12 | 202.67 | 113.67 | 10.67 | 4.12 | 3.33 | 5.96e-07 | 0 |
| Nikon fit | Y0U0V0 wavelets | 244.13 | 152.33 | 83.33 | 12.00 | 3.46 | 3.22 | 7.15e-07 | 0 |
| Nikon fit | RGB wavelets auto | 253.81 | 195.67 | 99.00 | 11.00 | 3.27 | 4.87 | 5.96e-07 | 0 |
| Nikon fit | Y0U0V0 wavelets auto | 280.06 | 171.33 | 87.67 | 11.33 | 3.73 | 5.08 | 3.58e-07 | 0 |
| Nikon full | NLM | 1309.14 | 2018.67 | 906.33 | 135.67 | 73.57 | 31.09 | 6.91e-06 | 0 |
| Nikon full | NLM auto | 1808.31 | 1973.33 | 945.67 | 150.33 | 58.15 | 45.93 | 6.32e-06 | 0 |
| Nikon full | RGB wavelets | 4095.46 | 3195.33 | 1443.67 | 150.67 | 159.05 | 115.76 | 5.96e-07 | 0 |
| Nikon full | Y0U0V0 wavelets | 4599.52 | 3042.67 | 1360.00 | 159.00 | 322.74 | 127.32 | 7.15e-07 | 0 |
| Nikon full | RGB wavelets auto | 4714.97 | 2913.00 | 1350.67 | 141.33 | 123.67 | 125.88 | 8.34e-07 | 0 |
| Nikon full | Y0U0V0 wavelets auto | 5078.48 | 3426.33 | 1443.67 | 155.33 | 116.53 | 119.62 | 7.15e-07 | 0 |

The primary speed misses and their three-call A/B rechecks are recorded in `part4-recheck.log`. The rechecked inputs and both binaries' outputs were byte-identical within each row.

- Leica full RGB wavelets measured 242.86 ms in the primary replay against a 144.33 ms gate. The consecutive current-binary checks measured 127.19 and 140.05 ms.
- Nikon full RGB wavelets measured 159.05 ms in the primary replay against a 150.67 ms gate. The consecutive current-binary checks measured 116.18 and 117.20 ms.
- Nikon full Y0U0V0 wavelets measured 322.74 ms in the primary replay against a 159.00 ms gate. The consecutive current-binary checks measured 222.61 and 137.83 ms.

## Remaining items

- The repeat passed every speed row. Full-resolution timing varied across runs despite identical output hashes on the three rechecked rows. A controlled GPU session is needed to determine the cause of the timing outliers.
- GPU parity is qualified on Vulkan with shader f64 and the explicit rounding decorations. Further backends and f32-only power need equivalent rounding and a passing RAW matrix.

## Proposed STATUS row

| Profiled denoise | Bit-exact with shipped one-worker CPU in all 81 synthetic cases at one and eight Rust workers. | Native Vulkan denoise at full resolution, half scale and Fit. RAW pixel gate 24/24 on RTX 4090. | RAW speed gate 21/24 in the primary replay and 24/24 in the repeat against the fastest measured darktable backend. [P4-94 results](tasks/P4-94-result.md). |

## Proposed README text

- **Profiled denoise** supports manual and automatic non-local means and RGB or Y0U0V0 wavelets at the active Bayer preview scale. On RTX 4090 Vulkan, it meets the `1e-5` pixel gate in 24 of 24 cases and meets the darktable speed gate in 24 of 24 cases in a repeat across the two-camera Fit and full-resolution benchmark.
