# P4-94 profiled denoise

**Partial.** The CPU port passes the single-thread darktable gate on the synthetic mode and history matrix at both Rust worker counts. The native GPU stage runs all modes, and its synthetic gate passes on the RTX 4090. The RAW-backed wavelet precision gate remains open.

## Implementation

- The CPU follows the shipped SSE accumulation and threshold order. This includes the four-lane NLM distortion reduction, the NLM rolling column updates, the two rounding points in wavelet distance scaling, the separate variance exponentials, and the hoisted matrix and threshold reciprocals. The wavelet sum uses the shipped serial stride-interleaved traversal at every Rayon worker count.
- The offscreen oracle can capture the shipped VST, NLM normalized image, wavelet coarse/detail, band sums, thresholds and synthesis. The shipped DLL is the CPU reference. Its eight-worker output is captured separately to measure nondeterminism.
- The GPU runs both VSTs, manual and automatic NLM, RGB and Y0U0V0 wavelets, and the variance passthrough. The native RAW graph exposes the stage after demosaic and before lens correction. The GPU uses two-pass statistics and accumulates the thresholded detail in CPU band order. Vulkan uses the existing NoContraction shader path. Where shader f64 is available, the Y0U0V0 power calculation uses range reduction and a double-precision series. This was needed for the narrow chroma residuals in the v10 fixture.
- The native operator and graph integration add no darktable bridge dependency. The bundled profile database and all v1–12 history decoders remain available.

## Verification

The shipped Windows 5.6.2 plugin was `C:/Dev/LUMINEXIS/spikes/s4_dt_build/install/lib/darktable/plugins/libdenoiseprofile.dll`. Its SHA-256 was `FEAFCCE111BEB3F1D904ECC9FCD9BBB3BA7C72FB0B98FFAA00E9688B8C0EC0A8`. The worktree holds the tracked spike files. The DLL, full source and build headers were read from the main checkout. The companion `bin/libdarktable.dll` SHA-256 was `CA14AA1FB650C9123F463485D9F0F7A482BAB2E81EFE39A68DCF13C2861EA456`.

- Five Rust settings tests passed. The shipped migrations through v11 matched all 4,536 compared bytes. The v12 Rust round-trip matched all 416 fixture bytes. Both v9 representations passed the pixel gate. Direct DLL testing of v9 uses the padded intermediate consumed by the shipped helper.
- The final synthetic run covered 27 cases of 50,052 lanes each. Both Rust worker counts matched all **2,702,808** lane comparisons bit for bit against the one-worker DLL. The largest observed darktable drift between one and eight workers was 9,156 lanes in a 50,052-lane RGB wavelet case. NLM, both wavelet color modes, both VSTs, variance passthrough, and v1–12 histories were represented.
- The complete offscreen RTX 4090 Vulkan run passed 27 cases and 1,351,404 lanes against the Rust CPU at the unchanged `1e-5` gate. Of those, 770,412 matched bit for bit. The maximum finite error was `6.973743439e-6`. The native graph smoke test confirmed that enabling denoise changes the displayed image, reports work between demosaic and lens correction, and restores the baseline when disabled. Four stage-plan tests passed.
- The prior wavelet band smoke tests still pass. The flat-weight reference matched all 1,404 lanes. The shipped OpenCL band fixture matched 1,392 of 1,404 lanes bit for bit and had maximum absolute error `2.9802322e-8`.

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:Path = "C:/msys64/ucrt64/bin;$env:Path"
$py = 'C:/msys64/ucrt64/bin/python.exe'
$dt = 'C:/Dev/LUMINEXIS/spikes/s4_dt_build'
$wrk = 'target/p494-oracle'
$port = 'ports/lx-op-denoiseprofile'
$cpu = "$port/target/release/examples/oracle.exe"
$gpu = 'luminexis/target/release/examples/denoiseprofile.exe'

cargo test --offline --manifest-path "$port/Cargo.toml"
cargo build --offline --release --manifest-path "$port/Cargo.toml" --example oracle
cargo build --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --test denoiseprofile_twin
cargo test --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --lib gpu::plan::tests
& $py "$port/oracle/build.py" $dt $wrk
& $py "$port/oracle/compare.py" $dt $wrk $cpu --strict --gpu $gpu
& $py "$port/oracle/band.py" $dt $wrk
cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile_wavelet
cargo run --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --example denoiseprofile_wavelet -- "$wrk/band-input.f32" "$wrk/band-opencl.f32"
```

Disassembly was taken with `objdump.exe -d --disassemble=process_wavelets.constprop.0` on the plugin and `objdump.exe -d --disassemble=eaw_dn_decompose._omp_fn.0` and `objdump.exe -d --disassemble=nlmeans_denoise._omp_fn.0` on the companion DLL. See [the source dossier](../ports/denoiseprofile.md) for the shipped addresses and floating-point associations.

## RAW-backed speed and pixel gates

The shipped CLI exported camera RGB at the denoise input for early-scaled Fit and full resolution. The benchmark fed the same packed tap to each backend. The PFM stores RGB, so the packer supplied alpha zero. The harness used explicit shared settings and temperature and maximum descriptors. Fit geometry uses the ratio from the full and Fit tap extents. The timings are warm module means in milliseconds over three calls. They exclude file I/O, pipeline and shader initialization, host/image transfers and final readback. They include encoded GPU work and synchronization. The CPU references are shown at 8 and 32 darktable workers. The Vulkan GPU is compared with the best measured darktable backend for each row.

| Source | Fit | Full | SHA-256 before and after |
|---|---:|---:|---|
| Leica M10 corpus DNG | 1600 × 1066 | 5976 × 3984 | `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e` |
| Nikon Z 6II corpus NEF | 1600 × 1065 | 6064 × 4040 | `1b67d15817dbd4143a1f1089e2f09e319a2a2327c124e2643284509dd7621030` |

```powershell
$leica = 'C:/Dev/LUMINEXIS/bench/work/corpus/leica.dng'
$nikon = 'C:/Dev/LUMINEXIS_data/corpus/nikon/Nikon_-_Z_6_2_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF'
& $py "$port/oracle/raw_taps.py" $dt $wrk --image "leica=$leica" --image "z62=$nikon"
& $py "$port/oracle/speed.py" $dt $wrk $cpu $gpu --image leica --image z62
# Replay the native GPU benchmark using the recorded reference timings.
& $py "$port/oracle/speed.py" $dt $wrk $cpu $gpu --image leica --image z62 --reuse-reference-timings
```

A separate CPU parity check ran the one-worker DLL and eight-worker Rust port on Leica manual RGB and Y0U0V0 wavelets at both extents. All **204,111,872** lanes matched bit for bit. The check used the same packed inputs and parameter blobs as the speed driver. In `$wrk`, `raw-exact.log` records the four runs from `& $py "$wrk/real_exact.py"`. Each run invokes `capture.exe` with one worker, the Rust oracle with eight, and `oracle.exe compare` on the resulting files.

The final Vulkan replay reused the CPU and OpenCL timings from the first pass and regenerated the Rust CPU reference pixels. The GPU passed the speed gate in 20 of 24 rows and the pixel gate in 9 of 24 rows. All eight NLM rows passed both gates. The wavelet rows had 337,331,031 lanes outside the unchanged pixel gate. The four speed misses were all at Fit. They were Leica Y0U0V0 wavelets (15.85 vs 14.67 ms), Nikon Y0U0V0 wavelets (15.40 vs 12.00 ms), Nikon RGB wavelets auto (11.25 vs 11.00 ms), and Nikon Y0U0V0 wavelets auto (14.83 vs 11.33 ms). The strict benchmark reported 19 aggregate speed or pixel failures.

| RAW / extent | Mode | Rust CPU 8 | dt CPU 8 | dt CPU 32 | dt OpenCL | Rust GPU | GPU max error | Lanes failing |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Leica Fit | NLM | 131.11 | 164.67 | 68.00 | 17.00 | 1.49 | 4.89e-06 | 0 |
| Leica Fit | NLM auto | 158.33 | 177.67 | 75.67 | 14.00 | 1.66 | 3.81e-06 | 0 |
| Leica Fit | RGB wavelets | 367.18 | 229.33 | 124.33 | 38.33 | 9.72 | 4.14e-05 | 90,346 |
| Leica Fit | Y0U0V0 wavelets | 268.60 | 268.33 | 141.67 | 14.67 | 15.85 | 3.62e-05 | 90 |
| Leica Fit | RGB wavelets auto | 291.67 | 235.67 | 124.67 | 36.33 | 11.18 | 4.43e-05 | 92,006 |
| Leica Fit | Y0U0V0 wavelets auto | 303.32 | 184.33 | 101.67 | 33.67 | 15.67 | 3.21e-05 | 108 |
| Leica full | NLM | 2226.67 | 2483.33 | 924.33 | 247.67 | 30.99 | 2.86e-06 | 0 |
| Leica full | NLM auto | 1868.73 | 2060.67 | 878.67 | 137.33 | 38.44 | 2.86e-06 | 0 |
| Leica full | RGB wavelets | 4552.88 | 3046.33 | 1577.00 | 144.33 | 72.17 | 0.00443 | 25,199,796 |
| Leica full | Y0U0V0 wavelets | 4754.25 | 3013.67 | 1456.33 | 148.67 | 125.84 | 0.000488 | 57,917,508 |
| Leica full | RGB wavelets auto | 4307.67 | 3451.33 | 1546.33 | 145.33 | 72.07 | 0.0044 | 25,311,955 |
| Leica full | Y0U0V0 wavelets auto | 4031.55 | 2898.67 | 1208.33 | 172.33 | 130.14 | 0.00051 | 57,990,306 |
| Nikon Fit | NLM | 107.65 | 144.33 | 66.00 | 102.33 | 1.55 | 4.89e-06 | 0 |
| Nikon Fit | NLM auto | 128.41 | 147.00 | 64.67 | 11.00 | 1.54 | 3.58e-06 | 0 |
| Nikon Fit | RGB wavelets | 242.12 | 202.67 | 113.67 | 10.67 | 9.56 | 5.05e-05 | 84,605 |
| Nikon Fit | Y0U0V0 wavelets | 244.13 | 152.33 | 83.33 | 12.00 | 15.40 | 9.54e-06 | 0 |
| Nikon Fit | RGB wavelets auto | 253.81 | 195.67 | 99.00 | 11.00 | 11.25 | 5.54e-05 | 98,972 |
| Nikon Fit | Y0U0V0 wavelets auto | 280.06 | 171.33 | 87.67 | 11.33 | 14.83 | 1.29e-05 | 1 |
| Nikon full | NLM | 1309.14 | 2018.67 | 906.33 | 135.67 | 33.00 | 6.91e-06 | 0 |
| Nikon full | NLM auto | 1808.31 | 1973.33 | 945.67 | 150.33 | 38.41 | 6.32e-06 | 0 |
| Nikon full | RGB wavelets | 4095.46 | 3195.33 | 1443.67 | 150.67 | 74.44 | 0.0125 | 26,841,378 |
| Nikon full | Y0U0V0 wavelets | 4599.52 | 3042.67 | 1360.00 | 159.00 | 126.80 | 0.000525 | 58,349,904 |
| Nikon full | RGB wavelets auto | 4714.97 | 2913.00 | 1350.67 | 141.33 | 72.36 | 0.0126 | 26,968,211 |
| Nikon full | Y0U0V0 wavelets auto | 5078.48 | 3426.33 | 1443.67 | 155.33 | 129.79 | 0.000546 | 58,385,845 |

## Remaining work

- **RAW wavelet accuracy and speed.** Large-frame two-pass GPU statistics reorder the serial f32 accumulation and move the shrink thresholds. An ordered GPU trial on Leica reduced full-resolution RGB error from `4.43e-3` to `3.58e-5`, leaving 430 lanes outside `1e-5`. Full-resolution Y0U0V0 still had 1,751 outliers at up to `1.22e-4`. The ordered trial took 4.70 and 4.99 seconds, respectively, against 144 and 149 ms for shipped OpenCL. The checked-in implementation uses the parallel reduction. Matching large-frame statistics at device speed and eliminating the remaining local VST/decomposition differences block qualification.
- **Additional fixture coverage.** The broader dossier calls for direct commit captures for all 42 force samples, profile selection and auto estimates, exceptional VST inputs, and preview, canvas and tile boundaries. Those inputs are outside the verified matrices here.
- **GPU portability.** The full pixel gate was run with Vulkan and shader f64 on an RTX 4090. The plain-WGSL path on other devices and the f32-only Y0U0V0 power fallback still need qualification.
- **RAW capture artifact.** The first Leica Fit probe used darktable's `--tmpdir` option. Its debug PFM output went to `C:/Users/tsmki/AppData/Local/Temp/darktable_LBCD03/export`. The capture driver now selects the ignored workspace directory through `--dumpdir`. The initial probe did not modify the corpus.
