# P7-06 Color Equalizer and AgX Vulkan parity

**Partial.** Vulkan passed **41/48** returned frames at each of one and eight workers at the existing `1e-5` ceiling. All **36/36** previously passing frames still pass, including all eight drawn-mask frames. All **48/48** GPU frame hashes agree across worker counts. The CPU route matched the packed reference on **48/48** frames at each worker count. The Canon R6 and Nikon Z6 II now pass both edited Fit cases. The Leica M10 now passes AgX Fit.

## Color Equalizer

The isolated replay used the packed 1600 × 1066 working Rec.2020 buffer immediately after Color Calibration, the native Fit scale `f32(1600/5976)`, the serial gamut commit and the Mixer edit's +9° red hue node. Its CPU output reproduced the native Mixer Color Equalizer checkpoint bit for bit. Both operators read the same **1,705,600** pixels.

| Intermediate | Original peak absolute error | Corrected peak absolute error |
| --- | ---: | ---: |
| UCS UV | `1.169e-7` | 0 |
| Input saturation and its Gaussian mean | `2.384e-7` | 0 |
| UCS lightness | `4.768e-7` | `2.384e-7` |
| Prefilter means, covariance and variance | `1.155e-7` | 0 |
| Prefilter a/b, their blurs and prefilter apply | `1.155e-7` | 0 |
| HSB hue | `1.041909e-2` | `3.725e-9` |
| HSB saturation / brightness | `5.245e-6 / 5.960e-7` | `1.490e-8 / 2.384e-7` |
| Scharr gradient | `6.706e-8` | 0 |
| Guided hue/saturation targets after mean | `4.576e-4` | 0 |
| Guided centered covariance and cross-covariance | `1.034e-8` | `1.137e-13` |
| Guided a/b, their blurs and guide apply | `4.576e-4` | `2.183e-11` |
| Final working RGB | `2.908707e-5` | `6.556511e-6` |

The first intermediate above `1e-5` was HSB hue, with **252,607** samples outside the ceiling. The initial UV errors were below tolerance in absolute units. Near neutral chroma, the signed UV components were small enough for those errors to change the angle and the interpolated hue correction. Applying SPIR-V `NoContraction` through the existing precise shader builder and refining division with the fused quotient residual made the front UV, saturation and entire prefilter bit-exact. Applying the same independently rounded operations to the regression and Gaussian stages preserves the CPU's recurrence and subtraction order. Both a planes were zero in this specific Fit replay. The trace includes the actual Gaussian means, variances, cross-covariances, a/b planes, their Gaussian blurs and the final filter apply.

Once UV matched, the first hue error fell below `2.4e-7`, but the final inverse UCS transform still exceeded `1e-5`. Range-reduced f64 power and trigonometry round back to f32 at the CPU libm call boundaries. The Scharr norm uses double intermediates as in the shipped module's `_hypot` call. The resulting trace has zero samples outside `1e-5` at every checkpoint. Lightness has 101 differing words and hue has two. Backends without the Vulkan precision features use WGSL intrinsics. Vulkan prepares pending Color Equalizer pipelines in up to four concurrent groups at first use, then dispatches in the existing stage order. The serial and parallel preparations returned identical packed hashes on all 40 unmasked frames at eight workers.

## AgX and the remaining frames

The existing Vulkan AgX shader processed the exact native CPU pre-AgX buffers. The comparison covered gamut compression, inset matrix, log encoding, curve, look, gamma, hue restore and outbound matrix. The CPU trace reproduced each packed native AgX checkpoint. Across **73,594,596** pixels, gamut compression and alpha matched bit for bit and every stage met `1e-5`. AgX uses the existing fast shader for these committed parameters.

| Camera | Fit AgX operator peak | Full AgX operator peak |
| --- | ---: | ---: |
| Canon R6 | `5.960e-7` | `6.557e-7` |
| Leica M10 | `5.960e-7` | `7.153e-7` |
| Nikon Z6 II | `6.557e-7` | `7.153e-7` |

On the Leica Fit frame, a separate Color Balance RGB replay used the exact CPU Color Equalizer output, with the native +12 Vibrance edit. The CPU replay matched the captured native Color Balance checkpoint bit for bit. The GPU differed by up to `3.671646e-5` on identical input, with **2,657 / 825 / 21,979** R/G/B samples over `1e-5`. Color Balance RGB is outside the shader and wrapper scope of this task.

| Returned frame still over `1e-5` | Max absolute error at either worker count |
| --- | ---: |
| Canon R6 Mixer full | `2.0951033e-5` |
| Canon R6 AgX full | `1.8507242e-5` |
| Leica M10 Mixer Fit | `1.5974045e-5` |
| Leica M10 Mixer full | `2.9802322e-5` |
| Leica M10 AgX full | `1.8447638e-5` |
| Nikon Z6 II Mixer full | `1.7181039e-5` |
| Nikon Z6 II AgX full | `1.5959144e-5` |

The Leica full Mixer peak is higher than P7-05's `2.3305416e-5`, although its blue samples above the limit dropped from 470 to 294. Resolving the seven returned-frame failures requires a Color Balance RGB same-input trace and mapper/late-stage replay at the failing coordinates. The Leica Fit Color Balance error is independently reproduced. Its contribution to each remaining full-frame peak has yet to be measured.

## Verification

Commands run from the worktree, with `CARGO_BUILD_JOBS=4`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`, `WGPU_BACKEND=vulkan` for GPU runs, and the headless crash mode:

```powershell
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --config target/p706/p706-capture-opt.toml --target-dir target/p706/build -p lx-app --bin lx-app
cargo rustc --offline --locked --manifest-path luminexis/Cargo.toml --config target/p706/p706-capture-opt.toml --target-dir target/p706/build -p lx-app --bin lx-app -- "--emit=link=$PWD/target/p706/lx-app-p706.exe"
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --target-dir target/p706/build -p lx-pipe --lib p706_leica_ce -- --nocapture
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --config target/p706/p706-capture-opt.toml --target-dir target/p706/build -p lx-pipe --lib p706_agx --no-run
C:/msys64/ucrt64/bin/python.exe -B target/p706/agx_guard_logs.py
$env:P705_DIAGNOSTIC_APP = Join-Path $PWD 'target/p706/lx-app-p706.exe'
C:/msys64/ucrt64/bin/python.exe -B target/p706/qualify.py qualify
$env:P705_DIAGNOSTIC_APP = Join-Path $PWD 'target/p706/build/debug/lx-app.exe'
C:/msys64/ucrt64/bin/python.exe -B target/p706/additional_gates.py cpu
C:/msys64/ucrt64/bin/python.exe -B target/p706/twins.py
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --config target/p706/p706-capture-opt.toml --target-dir target/p706/build -p lx-pipe --test gpu_twin colorequal_vulkan_twin_tracks_neutral_and_hdr_pixels -- --nocapture
$env:P705_DIAGNOSTIC_APP = Join-Path $PWD 'target/p706/lx-app-p706.exe'
$env:P706_TIMING_MODE = 'all'
C:/msys64/ucrt64/bin/python.exe -B target/p706/additional_gates.py timing
```

The evidence is under `target/p706`. The Leica stage comparison is in `ce-stages-baseline.txt`, `ce-stages-round-div.txt`, `ce-stages-pow.txt` and `ce-stages-trig.txt`. The AgX logs are `agx-*-trace.log`. The temporary trace source copies and capture scripts can regenerate the probes. The harness compared the eight AgX stages over the full dimensions using row bands to limit scratch memory. The frame tests compare against the 40 smoke and eight drawn-mask frames from the shipped 5.6.2 one-worker reference. Results are in `cpu-gate.log`, `gate-parallel.log` and `gate-delta.log`. Protected photos, sidecars, fixtures and frame references were checked with SHA-256 before and after reads. The shared `dtbridge.dll` SHA-256 is `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

The existing Vulkan GPU twin suite passed **16/16** enabled tests, and X-Trans passed **5/5** enabled tests. Each suite retained its existing ignored test. The run checked **7,492** protected hashes. The added Vulkan Color Equalizer regression uses four Leica RGB samples in a 32 × 32 image. Its original shader failed by `2.05e-5` on lane 66, and the corrected shader passed the `1e-5` RGB and bit-exact alpha checks. The test selects Vulkan explicitly. An exploratory run through the f32 DX12 fallback peaked above the Vulkan test ceiling.

The first unoptimized offline probe overflowed its main stack. The optimized offscreen probe completed. A concurrent relink encountered LNK1104 while its twin executable was running. The subsequent build succeeded after the test exited.

## Speed

Median render milliseconds over the four smoke photos at eight workers on the RTX 4090. Timing begins at render entry after load and ends before hashing. Baseline and candidate were paired by photo, alternating execution order. The first stock Fit includes lazy pipeline setup. Repeated Fit includes the cache return copy. Edited times use the stock-to-edits replay and include its shared prefix reuse. CPU verification was running concurrently.

| Stock workload | P7-05 Vulkan | P7-06 Vulkan | Shipped darktable OpenCL, archived P7-05 |
| --- | ---: | ---: | ---: |
| First Fit | 1,922.925 | 1,880.705 | 435.990 |
| First full | 523.774 | 512.740 | 541.833 |
| Repeated Fit | 3.904 | 3.896 | 14.281 |
| Repeated full | 457.922 | 460.647 | 530.053 |

| Edited workload | Paired P7-05 Vulkan | Paired P7-06 Vulkan | Change |
| --- | ---: | ---: | ---: |
| Mixer Fit | 722.636 | 795.711 | +10.1% |
| Mixer full | 839.225 | 991.776 | +18.2% |
| AgX Fit | 436.220 | 464.492 | +6.5% |
| AgX full | 851.933 | 943.666 | +10.8% |

The serial precise build took 1,110.043 ms median for Mixer Fit in its paired run. Parallel first-use preparation lowered the median to 795.711 ms in the follow-up. Stock timing stayed within 2.2% of the paired baseline. The edited regressions remain material, especially full Mixer. The OpenCL column is a historical stock reference from a separate run. First Fit remains slower than that reference.

## Remaining items

- **Native Vulkan qualification.** Seven edited outputs remain outside the frame ceiling. Color Balance RGB still exceeds the ceiling on identical input in the isolated Leica Fit replay. Full-frame attribution needs the corresponding Color Balance, mapper and post-mapper taps.
- **Reference throughput.** Full Mixer is 18.2% slower than the paired previous Vulkan build, and first stock Fit remains slower than the archived darktable OpenCL timing. Further reducing the cost of high-precision per-pixel math without losing the Leica parity improvement is the throughput blocker.

The stale Cargo build and intermediate frame dumps were removed. Final `target/` size is **11,861,857,289 bytes (11.05 GiB)**, including the inherited P7-05 references. P7-06 retains **3,743,691 bytes** of logs, hashes and reproduction sources.

## Proposed STATUS row

| P7-06 | Native Vulkan Color Equalizer and AgX | Partial | Color Equalizer meets the isolated Leica Fit gate, and AgX passes on matched inputs from six edited frames. Native Vulkan meets the returned-frame ceiling on 41/48 cases. Seven edited frames and full Mixer throughput remain gated. |

## Proposed README text

The offscreen Native pipeline includes Vulkan Color Equalizer and AgX. Vulkan meets the render tolerance on 41 of 48 qualification frames. Develop and Export use darktable by default.
