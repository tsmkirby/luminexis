# P7-06 Native Vulkan parity and throughput

## Qualification

Vulkan passed **48/48** returned frames at each of one and eight workers against the existing `1e-5` ceiling. All 48 Vulkan frame hashes agreed across worker counts. The highest returned-frame error was `6.765127e-6`. CPU matched all **48/48** packed oracle frames bit for bit at each worker count. The gate includes 40 smoke frames and eight drawn-mask frames.

| Previously failing frame | Final Vulkan peak at either worker count |
| --- | ---: |
| Canon R6 Mixer full | `4.231930e-6` |
| Canon R6 AgX full | `4.023314e-6` |
| Leica M10 Mixer Fit | `5.312264e-6` |
| Leica M10 Mixer full | `6.765127e-6` |
| Leica M10 AgX full | `5.602837e-6` |
| Nikon Z6 II Mixer full | `4.023314e-6` |
| Nikon Z6 II AgX full | `3.844500e-6` |

The final Vulkan GPU twin suite passed **18/18** enabled tests. The X-Trans suite passed **5/5**. Each retained one existing ignore. All 7,492 protected input hashes matched. The shared oracle DLL SHA-256 was `64027131a7195c32577fbd98e676fa54f66a4c0ed915a15a40016f47354c5b4d`.

## Intermediate comparisons

The Part 1 Leica Fit Color Equalizer result was already within the isolated tolerance. The full-resolution Mixer taps showed that Color Calibration was bit-exact on Canon R6, Leica M10 and Nikon Z6 II. Color Equalizer peaked at `1.907e-6`, `8.345e-6` and `4.292e-6` respectively. The following Color Balance RGB stage peaked at `7.558e-5`, `7.641e-5` and `7.427e-5`, respectively. The corresponding Part 1 Sigmoid checkpoints still exceeded `1e-5`.

The Leica Fit Color Balance RGB replay used the same packed Color Equalizer output for both operators, with the +12 Vibrance edit. CPU replay reproduced the archived native stage bit for bit. The first differing stage in the instrumented replay was the input LMS matrix. The GPU upload had used a separate fused matrix builder. Reusing the CPU matrix commit made LMS, Yrg, Ych and the scene-referred XYZ stage bit-exact across 53,248 sampled pixels. The shader also follows the CPU reciprocal and UCS evaluation order, with a separately rounded square root and accurate soft clipping. The final same-input replay covered 1,705,600 pixels and reduced the peak from `3.671646e-5` to `3.814697e-6`. No RGB sample exceeded `1e-5`, and alpha matched bit for bit.

The initial fused build passed 47/48 returned frames. Its remaining Leica Mixer full frame peaked at `1.707673e-5` after return. A separate diagnostic run saved 17 pixels at the worst Sigmoid coordinates, including 15 blue samples over tolerance. On exact CPU inputs the Color Balance RGB replay at those coordinates matched bit for bit and the Sigmoid replay differed by at most `2.980232e-7`. CPU replay on the GPU inputs reproduced the downstream amplification.

At those Leica full-resolution coordinates, Color Equalizer UV, saturation, lightness, prefilter output and guided corrections matched bit for bit. Before the last math change, one HSB saturation differed by two ULPs and the 17-pixel finish crop differed in 44 RGB words. The Scharr mean differed at one unused control coordinate by `3.682459e-31`. The corrected build used a range-reduced exponential in the UCS soft knee and retained the low-order rounding points in the power and trigonometric functions. The same 17-pixel finish crop then matched bit for bit. An ablation held the finish inputs, gamut table and other math fixed and substituted only the native exponential. It differed in 40 words with a peak of `6.854534e-6`. The precise exponential matched all 68 packed words. The Leica full Mixer returned-frame peak fell below `1e-5`. AgX retained its existing fast shader.

## Throughput changes

Color Equalizer combines guide cross-moment initialization with covariance initialization. The solve now centers the moments and consumes them directly, replacing four standalone pipeline entries. Gaussian passes select the active lanes at stores and carry the other packed lanes through. The Vulkan path retains separate rounding for covariance solving, filtering and UCS transforms. The initialization pass uses the standard WGSL pipeline. Range-reduced UCS log, exp and trig evaluate high-order polynomial terms in f32 and keep the more sensitive terms and f32 rounding boundaries in f64.

Both grading operators can bypass gamut evaluation below a conservative lower bound for the soft knee over the committed LUT and lightness range. The regular gamut calculation covers the rest. Color Balance RGB skips opacity evaluation for neutral mask settings and specializes its two saturation formulas into separate pipelines. Color Equalizer and Color Balance RGB share the Vulkan device pipeline cache, with the active Color Balance pipeline prepared alongside the Color Equalizer pipelines on the first native edit.

## Verification

All Cargo commands ran with `CARGO_BUILD_JOBS=4`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`, and `--offline --locked`. The Vulkan probe set `WGPU_BACKEND=vulkan` and ran offscreen. The supplied source photos and drawn-mask sidecar were hashed before and after each probe. Frame comparisons validated the archived reference SHA-256 before and after reads. The protected GPU twin inputs and shared bridge DLL were hashed around the suite. The bridge remained the test oracle.

```powershell
cargo build --offline --locked --manifest-path luminexis/Cargo.toml --config target/p706/part2/trace-opt.toml --target-dir target/p706/build -p lx-app --bin lx-app
C:/msys64/ucrt64/bin/python.exe -B target/p706/part2/trace-frames.py target/p706/part2/lx-app-part1.exe canon.cr3:mixer-full leica.dng:mixer-full z62.nef:mixer-full
C:/msys64/ucrt64/bin/python.exe -B target/p706/part2/trace-crop.py leica-fused-crop leica.dng mixer-full
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --config target/p706/part2/trace-opt.toml --target-dir target/p706/build -p lx-pipe --lib p706_full_ce_crop -- --nocapture
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --config target/p706/part2/trace-opt.toml --target-dir target/p706/build -p lx-pipe --lib p706_ce_finish_exp_ablation -- --nocapture
cargo test --offline --locked --manifest-path luminexis/Cargo.toml --config target/p706/part2/trace-opt.toml --target-dir target/p706/build -p lx-pipe --test p706_scratch -- --nocapture --test-threads=1
C:/msys64/ucrt64/bin/python.exe -B target/p706/part2/qualify-final.py qualify
C:/msys64/ucrt64/bin/python.exe -B target/p706/additional_gates.py cpu
C:/msys64/ucrt64/bin/python.exe -B target/p706/part2/twins.py
C:/msys64/ucrt64/bin/python.exe -B target/p706/part2/paired-final.py all
C:/msys64/ucrt64/bin/python.exe -B target/p706/part2/paired-final.py warm
C:/msys64/ucrt64/bin/python.exe -B target/p706/part2/paired-chunk.py all
```

The probe executable was selected with `P705_DIAGNOSTIC_APP`. The CPU gate used the Part 2 build immediately before the final Vulkan-only throughput changes. The crop instrumentation and scratch tests were temporary. The production test suite retains a Vulkan regression for Color Balance RGB on four Leica pixels. Logs and packed crops are under `target/p706/part2`.

## Speed

Median wall time in milliseconds across the four offscreen smoke photos, at eight workers on an RTX 4090. P7-05, Part 1 and the final build were run consecutively for each photo, rotating order by photo. Timing starts at render entry after load and ends before hashing. Edited cases share the earlier history replay. Archived darktable OpenCL stock medians are from a separate run.

| Edited workload | P7-05 Vulkan | Part 1 Vulkan | Part 2 Vulkan | Part 2 vs P7-05 |
| --- | ---: | ---: | ---: | ---: |
| Mixer Fit | 839.269 | 638.933 | 654.406 | -22.0% |
| Mixer full | 839.446 | 924.878 | 934.554 | +11.3% |
| AgX Fit | 441.587 | 471.976 | 438.728 | -0.6% |
| AgX full | 920.386 | 1,025.992 | 909.429 | -1.2% |

| Stock workload | P7-05 Vulkan | Part 1 Vulkan | Part 2 Vulkan | Archived darktable OpenCL |
| --- | ---: | ---: | ---: | ---: |
| First Fit | 2,165.839 | 2,213.550 | 2,200.054 | 435.990 |
| First full | 556.928 | 604.417 | 589.741 | 541.833 |
| Repeated Fit | 4.024 | 4.067 | 4.109 | 14.281 |
| Repeated full | 490.221 | 546.342 | 481.840 | 530.053 |

The final Mixer full median remained 11.3% above the paired P7-05 build. The original 18.2% Part 1 result came from a different timing pass.
A second paired pass measured 956.356 ms for the final build and 963.110 ms for P7-05 (-0.7%). The larger Gaussian chunk trial measured 1,041.903 ms in that pass. The verified chunk geometry was retained. Full throughput recovery was inconsistent across the two comparisons.

## Remaining items

- **Full Mixer throughput.** The fused implementation still runs the separately rounded IIR recurrences and the precision-sensitive UCS finish and Color Balance transforms over the full image. The observed return-frame failure when the finish uses the native exponential rules out removing that precision. The edited workload requires another repeatable throughput gain to clear the slower of the two paired comparisons.
- **Cold stock Fit.** Its first-use native RAW pipeline setup remains slower than the archived OpenCL Fit run. The edited color pipeline changes do not address that cold stock path.

Removed the scratch Cargo build, experiment executables and full-frame diagnostic dumps. Final `target/` size is **11,869,354,556 bytes (11.05 GiB)**, including the inherited P7-05 references.

## Proposed STATUS row

| P7-06 | Native Vulkan Color Equalizer, Color Balance RGB and AgX | Partial | Vulkan passes all 48 frames at one and eight workers at `1e-5`. CPU matches all packed references. Full Mixer recovery varied across the two paired timing passes. |

## Proposed README text

The offscreen Native Vulkan pipeline meets the render tolerance on all 48 qualification frames at one and eight workers, including Mixer, AgX and drawn masks. Develop and Export use darktable by default.

