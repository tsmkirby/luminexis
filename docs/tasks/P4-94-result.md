# P4-94 profiled denoise

The native Vulkan operator passes the unchanged `1e-5` pixel gate on **24/24** RAW-backed cases, including all 16 wavelet cases. It meets the darktable speed gate in **19/24** cases, including all full-resolution rows and all NLM rows. The native Bayer graph uses the active demosaic ROI for denoise at half scale and Fit.

## Wavelet changes and diagnosis

- The old parallel tree moved the shrink thresholds by reordering the positive f32 square additions. The CPU already followed the shipped one-worker stride-interleaved order. On Leica Fit RGB, the band-0 red threshold was `3.946546793` in the shipped DLL and `3.944347143` in the parallel GPU. The original full-frame error reached `0.0126` on Nikon. An exact serial GPU trial reduced the drift but took several seconds.
- Each chunk now summarizes the serial additions as integer shifts within a binade, with separate round-to-even results for even and odd incoming significands. The parallel prefix only supplies candidate exponents. The final reducer checks the actual start and end of each chunk. A crossing or a missed exponent replays the chunk in the shipped row order. The threshold uses the same host-rounded reciprocal pixel count as the CPU. It applies the soft threshold and accumulates the detail in ascending band order before adding the residual. Small preview buffers keep several detail planes resident so their statistics and threshold passes can run together under a 160 MiB batching budget. Bands are blended in order in one synthesis dispatch per batch.
- The Leica Fit stage captures used the shipped one-worker `P494_CPU_TRACE` hooks on the already-packed RGBA tap. Before the fixes, RGB forward VST differed in 3,200,642 of 6,822,400 lanes, and the maximum RGB coarse error grew from `2.75e-4` at band 0 to `3.60e-3` at band 4. Y0U0V0 forward VST differed in 686 lanes, and its coarse errors grew from `4.88e-4` to `1.95e-2`. All five band thresholds and synthesis steps were captured in `trace-raw-parallel.log` and the ordered trial in `trace-raw-ordered.log`. At band 0 the first ordered RGB trial reduced the red threshold error to one f32 ULP. Its final errors fell to `2.03e-6` in RGB and `3.70e-6` in Y0U0V0.
- Vulkan retains the `NoContraction` decorations on the separately rounded adds, subtractions and multiplications. Explicit fused residual steps refine forward RGB, coarse and threshold divisions. In a Leica Fit Y0U0V0 ablation, removing the decorations moved 140 final lanes outside the unchanged gate and raised the max error from `7.15e-7` to `5.95e-5`. The forward and backward power kernels use the shipped UCRT positive-normal range reduction with f64 log and exp tables formed from their mathematical definitions. The Leica Fit RGB and Y0U0V0 forward VSTs each matched all 6,822,400 shipped bits with the table path. The subsequent RAW matrix exercised the inverse VST with the reconstructed residue. The maximum wavelet output error in the final matrix was `8.34465027e-07`.
- The inverse-only probe supplied the exact shipped band-4 synthesis plus coarse residual, rounded once to f32, to the GPU inverse. Leica Fit RGB matched 4,753,696 of 6,822,400 lanes at `5.960464478e-7` maximum error. Y0U0V0 matched 6,464,780 lanes at `7.152557373e-7` maximum error. Both passed the unchanged gate.
- Darktable `denoiseprofile.c:1439-1455` uses `min(roi_in.scale / piece.iscale, 1)` for wavelets and the unscaled canvas for the band limit. Lines 1794 and 1982 derive the NLM scale from the clamped ROI scale and input scale. These scales feed the wavelet support, transform coefficients and inverse bias, and the NLM patch and search parameters. The native graph now passes the actual demosaiced extent and explicit Bayer preview scale to the existing shared parameter preparation. It retains the canvas and input-scale metadata. The full-size setter continues to honor its supplied ROI metadata when no Bayer preview is active. The native stage adds no darktable bridge dependency.

## Verification

The CPU reference was `C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/lib/darktable/plugins/libdenoiseprofile.dll` from the shipped 5.6.2 build. Its recorded SHA-256 is `FEAFCCE111BEB3F1D904ECC9FCD9BBB3BA7C72FB0B98FFAA00E9688B8C0EC0A8`. The Vulkan target was an RTX 4090 with shader f64. Prior one-worker DLL captures for Leica manual RGB and Y0U0V0 wavelets at both extents matched all 204,111,872 lanes against the eight-worker CPU port.

- The full-size and half-scale synthetic matrices each matched all 2,702,808 CPU-to-DLL lane comparisons at one and eight Rust workers. At Fit the CPU was bit-invariant across Rust worker counts. The DLL comparison had 226 alpha bit mismatches across the two worker counts, all in the legacy v8 fixture. The RGB lanes matched exactly. The same matrix covers 27 settings and histories per scale. The history checks compared 4,536 migrated bytes and the 416-byte v12 round trip.
- GPU-to-CPU synthetic results were 1,026,260/1,351,404 exact lanes at full scale, 1,033,242/1,351,404 at half scale, and 1,039,401/1,351,404 at Fit. Full and half passed all 27 cases. Fit passed 26 of 27 and had 113 out-of-gate alpha comparisons in legacy v8. Maximum finite errors were `1.04308128e-06`, `2.35438347e-06`, and `4.67896461e-06`, respectively.
- The RAW comparisons matched 877,233,395 of 1,241,197,056 lanes bit for bit. Maximum absolute error over all modes was `6.91413879e-06`. The four packed input hashes matched before and after the matrix, as recorded in the two `delivery-tap-hashes-*.csv` manifests. This continuation reused the previously captured taps without opening the source photos. The previous capture recorded matching before and after source hashes for the Leica DNG (`26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`) and Nikon NEF (`1b67d15817dbd4143a1f1089e2f09e319a2a2327c124e2643284509dd7621030`).
- Five CPU settings tests, four native stage-plan tests and both native denoise integration tests passed. The offscreen integration tests cover full-size NLM and a transition from half scale to Fit with NLM and wavelets already enabled. They check exact display dimensions, stage order, the effect of denoise and restoration of the disabled baseline. The band smoke tests matched all 1,404 flat-weight lanes and 1,392 of 1,404 shipped OpenCL lanes, with a maximum OpenCL error of `2.9802322e-8`.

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
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --test denoiseprofile_twin -- --test-threads=1
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --lib gpu::plan::tests
# The oracle folder contains capture.exe built against the shipped DLL and raw/ taps.
foreach ($entry in @(@('full','129,97,1,1'), @('half','258,194,0.5,1'), @('fit','479,360,0.2695,1'))) {
    $dir = "$work/preview-$($entry[0])"
    New-Item -Path $dir -ItemType Directory -Force | Out-Null
    Copy-Item "$work/capture.exe" $dir -Force
    $env:P494_ROI = $entry[1]
    & $py "$port/oracle/compare.py" $dt $dir $cpu --strict --gpu $gpu
}
Remove-Item Env:P494_ROI
cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile_wavelet
cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile_wavelet -- "$work/band-input.f32" "$work/band-opencl.f32"
& $py "$port/oracle/speed.py" $dt $work $cpu $gpu --image leica --image z62 --reuse-reference-timings
```

## RAW speed and pixels

Fit taps were 1600 Ãƒâ€” 1066 (Leica) and 1600 Ãƒâ€” 1065 (Nikon). Full taps were 5976 Ãƒâ€” 3984 and 6064 Ãƒâ€” 4040. The numbers are warm means in milliseconds over three calls, using the prior shipped CPU and OpenCL measurements on the same captured input. Timings exclude image transfers, readback and pipeline creation. The speed gate compares the GPU with the fastest darktable backend per row. The strict replay is in `target/p494-oracle/raw-part3-delivery.log`.

| RAW / extent | Mode | Rust CPU 8 | dt CPU 8 | dt CPU 32 | dt OpenCL | Rust GPU | Max error | Failing lanes |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Leica fit | NLM | 131.11 | 164.67 | 68.00 | 17.00 | 1.61 | 4.89e-06 | 0 |
| Leica fit | NLM auto | 158.33 | 177.67 | 75.67 | 14.00 | 1.72 | 3.81e-06 | 0 |
| Leica fit | RGB wavelets | 367.18 | 229.33 | 124.33 | 38.33 | 13.98 | 5.96e-07 | 0 |
| Leica fit | Y0U0V0 wavelets | 268.60 | 268.33 | 141.67 | 14.67 | 11.30 | 7.15e-07 | 0 |
| Leica fit | RGB wavelets auto | 291.67 | 235.67 | 124.67 | 36.33 | 24.51 | 4.77e-07 | 0 |
| Leica fit | Y0U0V0 wavelets auto | 303.32 | 184.33 | 101.67 | 33.67 | 48.03 | 7.15e-07 | 0 |
| Leica full | NLM | 2226.67 | 2483.33 | 924.33 | 247.67 | 29.98 | 2.86e-06 | 0 |
| Leica full | NLM auto | 1868.73 | 2060.67 | 878.67 | 137.33 | 114.12 | 2.86e-06 | 0 |
| Leica full | RGB wavelets | 4552.88 | 3046.33 | 1577.00 | 144.33 | 126.91 | 7.15e-07 | 0 |
| Leica full | Y0U0V0 wavelets | 4754.25 | 3013.67 | 1456.33 | 148.67 | 118.16 | 7.15e-07 | 0 |
| Leica full | RGB wavelets auto | 4307.67 | 3451.33 | 1546.33 | 145.33 | 113.70 | 7.15e-07 | 0 |
| Leica full | Y0U0V0 wavelets auto | 4031.55 | 2898.67 | 1208.33 | 172.33 | 117.77 | 7.15e-07 | 0 |
| Nikon fit | NLM | 107.65 | 144.33 | 66.00 | 102.33 | 1.30 | 4.89e-06 | 0 |
| Nikon fit | NLM auto | 128.41 | 147.00 | 64.67 | 11.00 | 1.84 | 3.58e-06 | 0 |
| Nikon fit | RGB wavelets | 242.12 | 202.67 | 113.67 | 10.67 | 14.33 | 5.96e-07 | 0 |
| Nikon fit | Y0U0V0 wavelets | 244.13 | 152.33 | 83.33 | 12.00 | 13.27 | 7.15e-07 | 0 |
| Nikon fit | RGB wavelets auto | 253.81 | 195.67 | 99.00 | 11.00 | 12.88 | 5.96e-07 | 0 |
| Nikon fit | Y0U0V0 wavelets auto | 280.06 | 171.33 | 87.67 | 11.33 | 14.48 | 3.58e-07 | 0 |
| Nikon full | NLM | 1309.14 | 2018.67 | 906.33 | 135.67 | 39.37 | 6.91e-06 | 0 |
| Nikon full | NLM auto | 1808.31 | 1973.33 | 945.67 | 150.33 | 37.99 | 6.32e-06 | 0 |
| Nikon full | RGB wavelets | 4095.46 | 3195.33 | 1443.67 | 150.67 | 109.25 | 5.96e-07 | 0 |
| Nikon full | Y0U0V0 wavelets | 4599.52 | 3042.67 | 1360.00 | 159.00 | 109.68 | 7.15e-07 | 0 |
| Nikon full | RGB wavelets auto | 4714.97 | 2913.00 | 1350.67 | 141.33 | 118.21 | 8.34e-07 | 0 |
| Nikon full | Y0U0V0 wavelets auto | 5078.48 | 3426.33 | 1443.67 | 155.33 | 112.65 | 7.15e-07 | 0 |

## Remaining items

- **Leica Fit speed.** Manual Y0U0V0 wavelets cleared the speed gate in this replay.
- **Fit speed.** The remaining misses are Leica fit Y0U0V0 wavelets auto (48.03 vs 33.67 ms), Nikon fit RGB wavelets (14.33 vs 10.67 ms), Nikon fit Y0U0V0 wavelets (13.27 vs 12.00 ms), Nikon fit RGB wavelets auto (12.88 vs 11.00 ms), Nikon fit Y0U0V0 wavelets auto (14.48 vs 11.33 ms). The GPU must apply the chunk maps in an ordered, dependent chain and replay exponent crossings to keep the CPU thresholds. Batching the statistics across bands and channels reduced the Leica Fit probes from roughly 30 ms to roughly 11 ms. Leica Fit Y0U0V0 auto measured 13.76 ms against 33.67 ms on a separate three-call recheck, with the same pixels. The 48.03 ms primary-row timing remains in the table. The four Nikon Fit rows exceeded the OpenCL references in the primary replay.
- **Legacy v8 alpha at Fit.** The shipped legacy VST uses a zero alpha coefficient. In the new Fit fixture, 113 alpha lanes differ between quiet NaN and negative zero, with exact CPU RGB at both worker counts. The nonfinite alpha behavior through the final coarse/detail addition and legacy inverse remains unresolved.
- **GPU portability.** The pixel qualification covers Vulkan with shader f64. Plain WGSL without the Vulkan rounding decorations and the f32-only power fallback have no passing RAW qualification.

## Proposed STATUS row

| Profiled denoise | Bit-exact against the shipped one-worker CPU at full and half scale. Fit RGB is bit-exact, with a legacy v8 alpha mismatch. | Native Vulkan denoise at full resolution, half scale and Fit. RAW pixel gate 24/24 on RTX 4090. | RAW speed gate 19/24 against the fastest measured darktable backend. [P4-94 results](tasks/P4-94-result.md). |

## Proposed README text

- **Profiled denoise:** Supports manual and automatic non-local means and RGB or Y0U0V0 wavelets. The native Bayer preview applies denoise after demosaic at the active preview scale. The RTX 4090 Vulkan path meets the `1e-5` RGB and alpha pixel gate against the CPU port on the two-camera Fit and full-resolution RAW benchmark.
