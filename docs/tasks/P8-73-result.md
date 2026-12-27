# P8-73 — Equal-work checks for spatial modules and masked export

## CPU modules

Milliseconds are median [min, max] from seven alternating pairs per row. Overlapping ranges count as level. Error is maximum / RMS over the image channels in linear Rec.2020. The comparator converts both Lab outputs outside the clocks and excludes unused alpha. Memory is the largest process-lifetime working set across the seven calls, in MiB, LUMINEXIS / darktable. The oracle process includes decode, upstream rendering and fixture capture. The native process includes fixture loading and comparison.

| Row | LUMINEXIS ms | darktable ms | Max / RMS | Peak MiB | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| Mixer, D750 Fit | 20.73 [18.56, 21.69] | 96.21 [91.56, 99.23] | 0 / 0 | 146 / 806 | Faster |
| Mixer, D850 Fit | 18.85 [18.19, 21.09] | 97.88 [92.58, 106.54] | 5.82e-10 / 3.63e-13 | 145 / 1418 | Faster |
| Mixer, X-T5 Fit | 20.57 [19.83, 21.06] | 98.98 [93.70, 103.11] | 3.73e-9 / 3.35e-12 | 145 / 1269 | Faster |
| Mixer, D750 full | 971.44 [949.22, 987.23] | 1687.98 [1658.53, 1721.54] | 0 / 0 | 3719 / 3204 | Faster |
| Texture, D750 Fit | 69.94 [67.34, 71.65] | 19.84 [17.59, 22.39] | 0 / 0 | 103 / 805 | Slower |
| Texture, D850 Fit | 58.38 [57.26, 60.58] | 16.47 [15.39, 19.25] | 0 / 0 | 103 / 1418 | Slower |
| Texture, X-T5 Fit | 58.18 [57.27, 60.24] | 16.37 [15.55, 19.35] | 0 / 0 | 103 / 1269 | Slower |
| Texture, D750 full | 2560.34 [2545.75, 2583.90] | 510.24 [490.71, 548.51] | 0 / 0 | 2604 / 1996 | Slower |
| Clarity, D750 Fit | 6.04 [5.56, 7.30] | 30.76 [28.66, 31.14] | 0 / 0 | 107 / 806 | Faster |
| Clarity, D850 Fit | 5.47 [5.18, 6.10] | 30.16 [29.20, 31.68] | 0 / 0 | 106 / 1418 | Faster |
| Clarity, X-T5 Fit | 5.82 [5.35, 6.54] | 30.74 [30.04, 32.73] | 0 / 0 | 107 / 1269 | Faster |
| Clarity, D750 full | 77.73 [72.96, 83.98] | 233.88 [229.74, 257.18] | 0 / 0 | 2611 / 3253 | Faster |
| Dehaze, D750 Fit | 20.46 [20.14, 23.04] | 24.79 [22.88, 28.45] | 9.54e-6 / 3.72e-7 | 127 / 805 | Level |
| Dehaze, D850 Fit | 23.91 [21.68, 28.91] | 22.87 [22.13, 25.67] | 1.43e-6 / 1.31e-7 | 126 / 1418 | Level |
| Dehaze, X-T5 Fit | 22.80 [21.12, 25.59] | 22.47 [20.73, 27.91] | 4.35e-6 / 3.88e-7 | 126 / 1269 | Level |
| Dehaze, D750 full | — | — | 1.717e-5 / 2.67e-7 | — | Excluded at the linear gate |

The slower rows are Texture on D750 Fit (+50.10 ms), D850 Fit (+41.92 ms), X-T5 Fit (+41.81 ms) and D750 full (+2050.10 ms). Each delta is inside the unblended four-channel wavelet stage. In the port, each band decomposes into a coarse plane and then runs a separate whole-plane detail synthesis pass. Shipped darktable fuses decomposition and synthesis in `eaw_decompose_and_synthesize`. Attribution within the stage remains unmeasured. The app's L-only Texture blend takes another route.

### Work inside the CPU clock

Each driver calls the module once to warm it and once under the clock. Input and output planes are prepared before the clock. The timed span includes the module's own allocations and filtering. Mixer uses its existing reusable native workspace. Dehaze includes ambient estimation and guided filtering. Reading, RAW decode, commits, fixture writes, blending and comparison are outside the clock. Shipped darktable and lx-par start with 32 workers. Darktable's Texture implementation caps some inner loops at 16 internally.

Input and output share origin `(0,0)` and extent/scale `1169×781 @ 0x1.8ce6ep-3` (D750), `1169×778 @ 0x1.20dd68p-3` (D850) and `1169×779 @ 0x1.35cc0ep-3` (X-T5) at Fit. Full uses `6032×4032 @ 1` on the D750. The capture records exact history bytes used in the darktable commit, committed structs for Clarity and Dehaze, and the committed Texture octave cap. Mixer uses a 1.4 blue saturation node with guided filtering. Texture uses active luminance nodes. Clarity uses 0.375 detail in local-Laplacian mode. Dehaze uses 0.4 strength with adaptive radii.

Each row JSON under the P8-73 work directory records the input SHA-256, capture header, RAW and decode hashes and every admitted sample. Dehaze's shipped output bytes sometimes change between processes while its input, ROI and parameters remain identical. Every changed reference is checked against native and included in the worst reported error. Full-size D750 Dehaze stopped at the first proof because its maximum exceeded the linear ceiling and a colour-distance fallback was unavailable for that CPU run.

## GPU checks

The devices share the fixture captured from the headless darktable CPU pipe. The comparison is directly against OpenCL output. The D750 full-sensor demosaic uses the separate P8-44 oracle to match CFA, method, geometry and fixture hash. All numbers below are picture differences.

| D750 row | LUMINEXIS ms | darktable ms | Max / RMS | Verdict |
| --- | ---: | ---: | ---: | --- |
| Mixer, Fit | — | — | 1.419e-5 / 1.20e-7, max ΔE 0.000502 | Proof only |
| Texture, Fit | — | — | 0 / 0 | Proof only |
| Clarity, Fit | — | — | 9.54e-7 / 2.65e-8 | Proof only |
| Dehaze, Fit | — | — | 2.15e-6 / 1.14e-7 | Proof only |
| Opposed Highlights, full sensor | — | — | 1.07e-6 / 4.46e-9 | Proof only |
| RCD Demosaic, full sensor | — | — | 1.018e-3 / 2.184e-7 | Excluded, camera-RGB linear gate exceeded |
| Color Output, full | — | — | 1.34e-7 / 4.31e-10 | Proof only |
| Finalscale, full input to 50% | — | — | 1.19e-7 / 4.83e-9 | Proof only |

The timing tool measures the resident call through device completion. Shader initialization, input upload, output readback and comparison are outside the clock. Mixer is in-place on native, so the device fixture is restored before the timer starts. Color Output uses the Lab-to-linear Rec.2020 boundary. Standalone Finalscale uses a full-input Lanczos resampler. The export halo-band path is a separate comparison.

Texture's exposed GPU entry point includes transfer. Dehaze and Opposed Highlights perform algorithm-internal host work and device transfers at different points. Those probes lack matched resident clocks. RCD exceeds the linear threshold in camera RGB and has no validated transform for a perceptual comparison.

## Masked D850 exports

The proof command writes one XMP shared by darktable-cli and the offscreen native export example, with an Exposure instance set to +0.75 EV. The masks are a feathered circle and a scene-referred input-gray luminosity range. Both programs render from the origin at scale 1 to an uncompressed float Rec.2020 TIFF, 8288×5520 pixels, 32 workers. The native example uses the export renderer and a benchmark TIFF writer. A matched CLI/app render span is still required for speed verdicts.

| D850 masked export | LUMINEXIS ms | darktable ms | Max / RMS linear | Max / RMS ΔE 2000 | Verdict |
| --- | ---: | ---: | ---: | ---: | --- |
| Radial Exposure, CPU | — | — | 8.94e-8 / 1.26e-11 | — | Picture proof passes |
| Luminosity Exposure, CPU | — | — | 8.94e-8 / 1.25e-11 | — | Picture proof passes |
| Radial Exposure, GPU | — | — | 4.68e-3 / 3.16e-6 | 1.786605 / 0.001317 | Excluded, 10 pixels at or above 0.5 ΔE |
| Luminosity Exposure, GPU | — | — | 7.46e-3 / 3.58e-6 | 1.786605 / 0.001260 | Excluded, 10 pixels at or above 0.5 ΔE |

The two GPU masks agree with the previously observed unmasked D850 OpenCL discrepancy in maximum ΔE and failure count. The current tool did not isolate the mismatched pixels to a stage. The CLI and native runs consume the same RAW snapshot and XMP. The duplicate Exposure instance requires the explicit serialized module order. On Windows the CLI writes the TIFF when given a forward-slash output path.

## Reproduction

Run from the repository root in PowerShell. Each command runs one row.

```powershell
$py = 'C:/msys64/ucrt64/bin/python.exe'
& $py -B bench/p873/run.py build-cpu
& $py -B bench/p873/run.py cpu --module colorequal --camera d750 --route fit
& $py -B bench/p873/run.py build-gpu
& $py -B bench/p873/run.py gpu --module colorequal --camera d750 --route fit --measure
& $py -B bench/p873/run.py gpu --module bilat --camera d750 --route fit --measure
& $py -B bench/p873/run.py gpu --module colorout --camera d750 --route export-render --measure
& $py -B bench/p873/run.py gpu --module finalscale --camera d750 --route export-half --measure
& $py -B bench/p873/run.py gpu --module atrous --camera d750 --route fit
& $py -B bench/p873/run.py gpu --module hazeremoval --camera d750 --route fit
& $py -B bench/p873/run.py gpu --module highlights --camera d750 --route export-render
& $py -B bench/p873/run.py gpu --module demosaic --camera d750 --route export-render
& $py -B bench/p873/run.py mask --mask radial --backend cpu
& $py -B bench/p873/run.py mask --mask luminosity --backend cpu
& $py -B bench/p873/run.py mask --mask radial --backend gpu
& $py -B bench/p873/run.py mask --mask luminosity --backend gpu
```

Run the GPU timing commands outside the sandbox. Omit `--measure` for direct picture checks. For CPU, use `--module colorequal|atrous|bilat|hazeremoval`, `--camera d750|d850|xt5` and `--route fit|export-render`. The controller saves a row-named JSON and log.

Offline release builds produced the separate P8-59 CPU driver, P8-63 GPU driver, P8-44 offscreen example and shipped-library replay executables. Verification covered 15 admitted CPU rows and 105 paired timings, one CPU row excluded at output proof, eight standalone GPU picture checks and four full-size masked picture checks. No GPU timing verdict was taken in the sandbox. No render command reached the 590-second timeout. The unit suites were not run for this measurements-only change.

Shipped darktable 5.6.2 library SHA-256 `ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456`. The separate benchmark executables use its shipped plug-ins. Photo snapshots and originals were hash-checked before and after every row. Original RAW SHA-256 values:

- D750 `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`
- D850 `0c9438258ddae5260b9f5a1aace6658a723f1cb1acace3a6cb507116dc6da4f2`
- X-T5 `b2a067e7fda16338f15c2532caa12b238b2415dc1c75a96a6d24d3445cfd0ae3`

The controller inherits the Windows headless launcher, PSAPI and WDDM counters. A macOS launcher needs native darktable plug-ins, Mach process counters and Metal device accounting. The Rust measuring calls reuse the GPU abstraction. No app dependency was added.

The final task `target/` is 1,379 MiB. Temporary RAW copies, TIFFs, module dumps and GCC scratch directories were removed.

### Remaining comparisons

- The integrator has seven-pair commands for the resident Mixer, Clarity, Color Output and standalone Finalscale. Texture, Dehaze, Highlights and Demosaic still need a common resident timing boundary. The tested RCD row also needs picture parity.
- CPU full-size Dehaze needs a colour-distance proof for the observed linear residual. Full-size CPU measurements were limited to the D750. The D850 and X-T5 were exercised at Fit.
- The CPU masked images pass the picture test. Masked speed still needs matched CLI and production export boundaries, with file reading and first-use setup outside both clocks. The GPU masked rows additionally fail the cross-program colour gate.

## Performance guide checklist

- [ ] Parity suite green before and after optimisation, same tolerances, 1 and 8 workers. This task measures existing kernels at 32 workers and adds no optimisation. The 1/8-worker suites were outside the measured rows.
- [ ] CPU kernel on lx-vmath lanes, with an eight-pixel test including NaN and −0. Existing kernels were called unchanged.
- [ ] Assembly check gives 0 calls to __mm256_. No kernel assembly changed.
- [ ] No large allocation per frame, tile or band on CPU and GPU. The measurements include kernel allocations. Fixture and proof storage is outside the clock.
- [ ] No serial part over the whole picture. Times at 1 and 32 workers. Only 32-worker comparisons were requested. Texture's timed span includes whole-plane work.
- [ ] Neutral settings skip the module completely. All spatial cases explicitly activate the edit.
- [ ] Strip fusion or tiled neighbourhood processing with halo and seams checked. The CPU rows are untiled module calls on a common ROI.
- [ ] Parameters are in the stage hash with a change test. The controller checks exact captured parameter bytes and input SHA-256 per sample.
- [ ] Fit, 100% region, Loupe, banded export, resized export, crop and rotation on Bayer and X-Trans. Coverage is limited to the listed standalone Fit and full-input rows and masked export attempts.
- [ ] App GPU twin, f32 unless proven necessary, pool, prewarm, no readback. App routing and GPU arithmetic are unchanged. Proof readbacks are outside measured spans.
- [ ] CPU, GPU and memory compared with darktable on the same work. The CPU table includes process peaks. GPU speed and memory remain with the integrator.

### Proposed performance guide clarification

Hash the input and replay header separately from the output. If the shipped module returns different output bits between samples, check every changed reference against the same native work and report the worst error once it passes the existing threshold.

### Proposed STATUS row

P8-73 measured Mixer, Texture, local-Laplacian Clarity and Dehaze individually against darktable 5.6.2. At Fit across D750, D850 and X-T5, Mixer and Clarity are faster, Dehaze is level, and the full-channel Texture module is slower. Texture is also slower at full D750 size. Two full-size D850 masked CPU exports passed the picture comparison. Standalone GPU and masked export speeds remain open.

### Proposed README text

At Fit on the D750, D850 and X-T5, matched single-module CPU tests put Mixer and Clarity ahead of darktable 5.6.2 and Dehaze level. The standalone, full-channel Texture module takes longer. See the module benchmark report for picture errors, timing ranges and coverage.

## Integrator additions

GPU rows outside the sandbox, D750, RTX 4090, seven alternating pairs, median ms [min, max]:

| Row | LUMINEXIS | darktable OpenCL | Max difference | Verdict |
|---|---:|---:|---:|---|
| Mixer, Fit | 9.50 [9.12, 10.12] | 22.21 [21.97, 22.51] | 0.0005 ΔE | Faster |
| Clarity, Fit | 0.91 [0.89, 0.96] | 6.89 [6.34, 7.20] | 9.5e-7 | Faster |
| Output profile, full | 1.16 [1.14, 1.20] | 1.58 [1.52, 1.75] | 1.3e-7 | Faster |
| Final resize to 50 % | 1.74 [1.69, 2.04] | 2.09 [1.98, 2.57] | 1.2e-7 | Level |

The slow Texture kernel is the four-channel one. CPU exports use it (`stock.rs`: the lightness-only version needs `export.is_none()`), CPU drags do not.

Suites with these tools: lx-pipe 173, lx-library 40, lx-app 214 passed (the crash-report test prints one deliberate FAILED line).
