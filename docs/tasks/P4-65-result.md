# P4-65 result â€” filmic rgb

## Phase B (Sol)

Investigation started. Acceptance is all 197 cases at tolerance zero in both thread modes. The existing fixture and alpha contracts are retained.


Shipped TU rebuild: cref/build.py extracted .text from the shipped and freshly compiled introspection_filmicrgb objects. Both 98,432 bytes, SHA-256 0a8e0621b40c564c26968e926c6efd23be10d4efe37307da2d7680597a07e947, byte-for-byte identical. Optimized GIMPLE and separately linked DLL available under cref. Gate 2 now counts differing RGB bit patterns before calculating numeric residuals.

Standalone replay (captured committed data, exact profile matrices and LCMS sRGB TRC, MXCSR 0x9fc0, OMP_NUM_THREADS=1): all 197 fixture RGB buffers byte-identical. Initial recovery replay crashed because darktable.num_openmp_threads was zero, fixed by setting it to one for the one-thread driver. Trace TU is separate and validates its final output against the same fixtures. GIMPLE 12255-12256 and 13465-13466 show b=1-(r+g) in the Yrg inverse; 770 and 966-971 show noise_level*(1/threshold) before multiplying by input. Both transcribed.

Validated traced replay: all 197/197 RGB outputs byte identical, with log/spline and norm samples, naive/max-RGB mix, Ych, plus per-scale LF/HF/smoothed HF/mask/accumulator for both reconstruction passes. On Leica defaults pixel 1052 the naive, max RGB, mix and final Ych all match the Rust sample; original sin differs by one ULP. Shipped GIMPLE 29429-29437, 29591 and real.asm c435-c46b store packed reciprocal-derived hue but also compute scalar hue for triangle tests. Transcribed the packed reciprocal sequence using the P4-43 Intel table. GIMPLE 12700-12715, 13276-13282 groups the two weighted coefficients first for gamut clipping; 12615-12617 folds the taper reciprocal epsilon. GIMPLE 23841-23853 hoists the v3 chroma desaturation reciprocal.

Step 3: both full reconstruction fixtures now bit-exact. Remaining mismatches are concentrated in a few gamut triangle boundary pixels, rational spline cases, sRGB TRC, legacy split v3 and synthetic Poisson reconstruction. Selected C trace for negative-blue synthetic v7 pixel 3 proves the naive, max and mix values exact and original packed hue exact, isolating downstream triangle handling. The shipped GIMPLE retains scalar hue products for selection and the third bound. Transcribed those distinct uses. C packed rational toe division is at GIMPLE 27848 and object c8a5-c8c7, selected for quartic shoulder with rational toe in the first two lanes. GIMPLE 14292 and object 6760-6793 lower old split log range division to packed RCP in first two lanes. Poisson uses RSQRTPS and grouped Newton sqrt (object aa4-ac8), now transcribed. The hardware table generator independently verified both exponent parities across every mantissa and all normal exponent/index combinations (exit 0).

## Phase B continuation

Resumed after step 4. Release LX_THREADS=1: Gate 1 197/197, Gate 2 193/197 (68,683,814 RGB pixels). Remaining: Leica grey source min 21 lanes, Nikon grey source min 1,971 lanes, synthetic science-ui-v3-norm-0 9 lanes (max 2.384185791e-6), synthetic special-values 9 lanes. Both reconstruction families and all rational/TRC cases now exact. Investigation continues.

Step 5, remaining lowering:
- `gamut_check_RGB` at real.asm `60f4-6104` compares the upper limit against each output lane, then performs `MAXPS(rgb, zero)` for lanes which do not exceed white. Unordered RGB therefore becomes positive zero. This resolves both grey-source-min fixtures (7 Leica pixels and 657 Nikon pixels), and the NaN-input special-values pixel. The previous GLib scalar clamp propagated NaN.
- The original hue path at real.asm `c416-c422` uses `COMISS` followed by `JE` before packed hue division. The unordered case takes the `(1,0)` branch at `c720`. Replayed special-values pixels 1 and 2 in the independent trace DLL, each with RGB output verified byte-identical. The original chroma is `0xffc00000` and the original hue is `(0x3f800000,0x00000000)` for both infinities. Transcribing this branch resolves positive and negative infinity inputs; all four special-values pixels now match.
- The legacy split v1 linear-profile luminance is specialized by GCC. GIMPLE 14278-14310 retains both scalar and packed red log values. GIMPLE 15900-15909 and 16230-16237 use the scalar red log for the profileless and linear-profile luminance (R+B)+G, while the nonlinear TRC path uses the packed values and (R+G)+B (16220-16226). Object `674e`, `67f6-680b` confirms the scalar red and grouping. The channel spline inputs still use the packed R/G log and scalar B log. This resolves all nine lanes of `synthetic__science-ui-v3-norm-0`.

Gate verification: `LX_THREADS=1 cargo test --offline --release -- --nocapture --test-threads=1` passed both gates, 197 cases each, 68,683,814 RGB pixels / 206,051,442 compared RGB lanes, zero differing bits. Log: `ports/lx-op-filmicrgb/cref/continuation-single.log`.

Undefined-in-darktable evidence: the existing alpha exclusion remains as documented in P4-21-result.md and docs/ports/filmicrgb.md (CPU `process()` lacks a final alpha copy; lane 3 may be padding or undefined). Fixture outputs zero that lane before comparison. No RGB case was excluded or classified as undefined: the zero-grey and NaN/infinity probes have reproduced RGB bit patterns. No fixture or tolerance changes were made.

## Phase B acceptance â€” PASS (2026-12-19)

- `LX_THREADS=1`: Gate 1 197/197, Gate 2 197/197, tolerance 0 (38.43 s test suite).
- `LX_THREADS` unset: Gate 1 197/197, Gate 2 197/197, tolerance 0 (37.04 s test suite). Log: `ports/lx-op-filmicrgb/cref/continuation-default.log`.
- Each Gate 2 run compared 206,051,442 RGB lane bit patterns, with zero differences.
- Retained shipped-TU identity proof and independent uninstrumented and traced replay logs: 197/197 identical in each. `cref/build.log`, `cref/replay-all.log`, `cref/trace-all.log`.
- As recorded in P4-21-result.md (P4-26), filmic `process` currently executes a serial loop even when LX_THREADS is unset. These results satisfy the two Phase B invocation modes; actual worker-pool thread invariance remains Phase C work.

Phase B complete. The GPU twin and timing work are reserved for Phase C.

## Phase C (in progress)

Phase B arithmetic remains unchanged.

### CPU threading

Every independent output pass in highlight reconstruction is banded over disjoint output rows or pixels while source buffers stay fixed for that pass:

- `mask_clipped_pixels`: banded mask evaluation and exact integer clipped-count reduction.
- `inpaint_noise`: banded by rows. Each pixel keeps its existing local-coordinate seed `(j + 1, (j + 1) * (i + 3), 1337, 666)` and the same four warm-up draws.
- Every `blur_2d_bspline` vertical-plus-horizontal blur: banded by output rows. Each worker band owns one reusable scratch row; tap order, clamping, and per-pixel arithmetic are unchanged.
- Every wavelet level's low-frequency blur, pointwise high-frequency subtraction, and HF blur: banded. Buffer swaps and levels remain sequential because each level consumes the completed preceding level.
- `init_reconstruct`, `wavelets_reconstruct_rgb`, and `wavelets_reconstruct_ratios`: banded by pixels. Per-pixel accumulator additions retain their order within each level; levels remain sequential.
- High-quality ratios: norm calculation and ratio output are computed together in one banded pixel pass. Every ratio wavelet pass and `restore_ratios` are also banded.
- Final tone-mapping/gamut: banded by whole pixels after reconstruction.

No floating-point reduction is used in reconstruction. Serial sequencing is limited to dependent wavelet levels, RGB then optional ratio reconstruction, and each pixel's unchanged arithmetic sequence. The mask count is an exact integer reduction. The C reference TU at `ports/lx-op-filmicrgb/cref/trace_filmicrgb.c:1283-1388` shows distinct LF/HF buffers and sequential scale completion. The in-place high-frequency subtraction reads and writes only its own element and reads LF from a separate fixed buffer, so it needs no copy.

`lx_par::par_bands_mut` provides output bands; `lx_par::par_bands_mut_count` adds the exact integer reduction used by mask detection; `lx_par::par_pixels2_mut` bands one scalar norm output alongside one RGBA ratio output.

### Verification and CPU timing

`cargo test --offline --release --test thread_invariance -- --nocapture --test-threads=1` passed 3/3 tests with `LX_THREADS` unset and 3/3 with `LX_THREADS=1`. Both runs include Gate 1 197/197, Gate 2 197/197 (68,683,814 RGB pixels), and fixture-by-fixture output bit invariance.

`cargo run --offline --release --example bench -- leica_m10__enable_highlight_reconstruction-1_full` (six runs, first is warmup):

- Pooled, `LX_THREADS` unset, 32 workers: measured runs 2,316.5, 2,310.2, 2,362.7, 2,324.6, and 2,316.7 ms; p50 2,316.7 ms.
- `LX_THREADS=1`: measured runs 18,232.7, 18,757.4, 17,828.0, 17,833.9, and 18,828.6 ms; p50 18,232.7 ms.

The single-worker result regresses from the earlier serial baseline (~12.9 s) despite a large pooled gain. This needs profiling and optimization before claiming an improvement in single-worker mode.

Pointwise-only timing on the same 5976x3984 source with `--no-recon` remains the earlier measurement: pooled p50 177.0 ms / min 175.8 ms; `LX_THREADS=1` p50 3,556.7 ms / min 3,472.6 ms. The darktable comparison in `docs/bench/BASELINE.md` is whole-pipeline timing and is not stage-equivalent. No GPU benchmark was run; the earlier `gpu_bench` attempt failed during darktable import of the benchmark D750 copy, as documented above.

### Phase C - GPU twin

Implementation work has not started. The OpenCL structural reference resolved from `ports/lx-op-filmicrgb/cref/build.py` is `spikes/s4_dt_build/src/data/kernels/filmic.cl` (darktable build tree `spikes/s4_dt_build/src`). Its GPU path contains pointwise `filmicrgb_chroma`/`filmicrgb_split` and, for reconstruction, `filmic_mask_clipped_pixels`, `filmic_inpaint_noise`, `init_reconstruct`, the sequential wavelet decomposition/reconstruction loop, optional `compute_ratios`/ratio reconstruction/`restore_ratios`, then tone mapping. The CPU numerical reference is `lx-op-filmicrgb::pixels::process`; its reconstruction trigger is `clipped > 9` and it derives scale count from ROI/full-buffer dimensions.

The corrected timing targets from `docs/tasks/P4-65-dt-timing.md` are OpenCL p50 22 ms pointwise and 365 ms with reconstruction actually running (forced `reconstruct_threshold = -3`); the original recon-on 22 ms row did not execute reconstruction. No GPU twin, fixture residual/ULP report, ceiling proposal, pipeline choice, or GPU timing has been produced yet. The CPU arithmetic and its tests remain untouched.

Baseline verification during Phase C work: cargo test --offline -p lx-pipe passed (unit 21/21, GPU integration 15/15, live 2/2, doc tests 0). This run does not exercise a Filmic GPU twin because none has been added yet.
## Phase C - GPU twin (Sol)

Source dossier continuation: `spikes/s4_dt_build/src/src/common/iop_order.c:619-621` places sigmoid, AgX and Filmic at 45.3, 45.5 and 46.0. Fixture Filmic order is 6100. Pointwise reference is `filmicrgb.c:936-1024,1391-2004`, the CPU lowering in `ports/lx-op-filmicrgb/src/pixels.rs:861-1273` and `color.rs:258-598`. Reconstruction reference remains `data/kernels/filmic.cl` and the sequence recorded in Luna's Phase C notes. The CPU port's arithmetic is untouched.

Implemented WGSL pointwise tone mapping for the five science versions, six preserve-colour choices, polynomial/rational splines, legacy luminance/TRC, Yrg/Ych gamut conversion and output-profile mapping. Filmic is a selectable stage at v50 46.0. It uses the existing tail ping and bypasses sigmoid and AgX when selected. The standalone eval and live dispatch use the exact CPU process for reconstruction-enabled frames (fast-pipe eval can dispatch the pointwise path). The live fallback uses full-frame scale 1. The initial headless RTX 4090 smoke test (all five versions and six norm choices, two pixels each) passed at 1e-5 abs. The benchmark example includes a separate Filmic pointwise measurement, and has not been run.

Fixture gate added; compares RGB only, logs per-case maximum absolute and ordered float ULP distance, separates reconstruction enabled/disabled. The initial unpinned shader failed the provisional 1e-5 absolute gate: max abs 0.99912286, max ULP 1626240745 (reconstruction off); recon enabled max abs 1.1920929e-7 / 18 ULP (CPU fallback except fast-pipe). The source-min endpoint has a quartic with coefficients up to 8.7e7, so cancellation makes contraction and log rounding significant. Following P4-23, a loose ceiling would conceal visible divergence. The provisional 1e-5 ceiling remains asserted. Raw ULP distances near zero are diagnostic, not an independently proposed tolerance. A second pass introduced explicit round pins and the P4-43 hardware RCP table; it still failed. A further pass introduced a matched scalar log series and separated scalar from packed hue. The latest fixture and full suite verification are in progress. No reconstruction GPU implementation is claimed pending the pointwise gate.

Pointwise gate PASS: 197 fixtures, 162 recon-off / 35 recon-on (CPU fallback except fast pipe), max abs 7.4505806e-6 / 0; raw max ULP 14680064 / 0. The large ULP value is from near-zero gamut-boundary channels; the absolute gate is the proposed 1e-5, consistent with P4-23. The fix for the source-min cancellation was an exact CRT log2f bit-indexed table over the shoulder input interval, selected for high-coefficient, extreme saturation and extended-white frames. The extended-white endpoint also needs exact scalar CRT powf samples. Ordinary frames use the f64 odd-series log and f64-rounded f32 operations. Legacy and modern science entry points are separately cached and selected per frame. Special-value branches implement the CPU unordered hue/clamp behavior. The live-tail selection test passed, including bypass of the sibling sigmoid/AgX and the CPU reconstruction fallback. See `P4-65-gpu-pointwise.log` for per-fixture residuals. No performance measurement was made.

Reconstruction source dossier: `data/kernels/filmic.cl:1035-1061` mask, 1078-1100 noise inpaint, 1104-1119 init, 1138-1189 level accumulation, 1193-1223 ratio compute/restore; host `src/iop/filmicrgb.c:2240-2341` owns sequential levels and LF ping-pong. CPU port `pixels.rs:207-418` is the numerical oracle for mask count (>9), local PRNG sequence, noise distributions and CPU arithmetic; 428-535 gives vertical-before-horizontal B-spline with separate tap trees, 538-643 gives accumulation, 648-810 scale selection and loops, 813-858 ratio normalization and clipping. OpenCL uses any clipped flag, while CPU counts >9; the GPU twin must follow the CPU count and vertical-first tap order.

GPU reconstruction implementation: mask with a workgroup reduction and frame-wide atomic clipped count, local-coordinate splitmix32/xoshiro128plus seed and four warmup draws, noise inpaint, initialization, vertical then horizontal separable B-spline at each a-trous level (the previous LF plane becomes raw HF), unit-stride HF smoothing, sequential RGB accumulator and optional repeated Euclidean-ratio reconstruction/restore. WGSL in `filmic_recon.wgsl`, host recording in `gpu/pipe/filmic_recon.rs`. The tone mapper consumes the GPU accumulator directly; <=9 clipped pixels copy through reconstruction, and fast-pipe frames bypass reconstruction. The live stage takes its beginning timestamp at the mask pass and ending timestamp at the tone pass. The benchmark includes separate pointwise and forced -3 EV reconstruction rows.

Reconstruction investigation: initial shader passed all 33 synthetic cases but the two full-resolution fixtures failed (max abs 0.017587304). An intermediate raw comparison showed a 0.051828742 RGB residual after the HQ ratio pass even though the RGB pass alone was within 5.9604645e-6. The signed maximum-absolute texture selection in the ratio pass is discontinuous at near ties. Matching just the average noise or blur error is insufficient. The fixed path uses f64-rounded CPU-operation trees and exact UCRT samples for the discrete 24-bit random radius/cos/sin domains, plus mask weights on a 2^-20 grid in [-24,16] (default feather 16 yields exactly that quantization, lower arguments round to weight one). The shared table occupies 369,098,756 bytes on the GPU, generated once per process on the host; other mask arguments use the shader exp2 path. This is a memory/initialization tradeoff and timing still needs Opus measurement. The temporary intermediate diagnostic compared raw reconstruction against the CPU public reconstruction passes with the same ratio normalization and restore; both full-resolution RGB buffers had max abs 0, max ULP 0. The diagnostic mode was removed from production code and the fixture gate remains end-to-end.

The exact raw reconstruction exposed additional near-white pointwise residuals in the full-resolution samples. Large frames now choose the same exact CRT log shoulder and scalar pow tables as the conditioned endpoints. The final recon-only gate passed 35/35: overall max abs 1.9073486e-6, max ULP 259 (synthetic cases); Leica full 4.917383e-7 / 66 ULP, Nikon full 2.9802322e-7 / 26 ULP. The asserted absolute ceiling remains 1e-5. The CPU implementation, CPU oracle tests, and existing GPU numerical tolerances were unchanged. The only edits to prior GPU stage-order assertions add the Filmic stage at iop order 6100.

### Final numerical acceptance (Sol)

`cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --nocapture --test-threads=1` completed with native Cargo exit 0: 21/21 unit, 3/3 Filmic integration, 15/15 existing GPU integration, 2/2 live, 0 doc tests (41 passed, 0 failed). The final per-fixture log is `docs/tasks/P4-65-gpu-final.log`. The live Filmic test forces >9 clipped pixels, compares displayed RGB against the CPU result, and verifies no source re-upload during mapper switching. The live suite's original-image SHA-256 hashes before and after agree (Nikon `f90deb2819863f5a6ca9913c255fdd83a94963f4284eb88df9d389da7a6c7665`, Leica `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`).

Final end-to-end gate against CPU Filmic: recon off 162/162, max abs 7.4505806e-6, max ULP 14680064; recon on 35/35, max abs 1.9073486e-6, max ULP 259. Overall 197/197 under the proposed 1e-5 absolute ceiling, overall max abs 7.4505806e-6 and max ULP 14680064. The latter is a near-zero residual diagnostic. The ceiling covers the remaining scalar transcendental and gamut arithmetic rounding differences, with a 2.55e-6 margin above the measured overall absolute maximum. No prior tolerance was changed. All reconstruction-enabled non-fast frames execute GPU reconstruction; fast frames use only GPU tone mapping.

`cargo check --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --examples` passed. `gpu_bench` now emits pointwise and forced-reconstruction Filmic stage p50 rows; it was deliberately not executed. The 22 ms and 365 ms performance targets remain to be measured by Opus. Numerical acceptance is complete; timing acceptance is pending. CPU source and arithmetic untouched, no git commands used.

## Opus verification (2026-12-19)

- `cargo test -p lx-pipe --release --offline -- --test-threads=1`: 41/41 (filmic_twin 3, gpu_twin 15, live 2, unit 21).
- Ceiling 1e-5 absolute approved: same as the AgX twin, tighter than sharpen/rgbcurve/basecurve/colorbalance.
- The 369 MB reconstruction table is input-independent exact UCRT log/cos/sin over the 2^24 random domain and the
  logistic over a 2^-20 mask grid; no CPU image results are uploaded. Memory cost noted for later.
- gpu_bench (outside the sandbox), Filmic stage GPU time p50, full res: M10 recon off 58.6 ms / on 370.6 ms; D750
  74.4 / 448.1; Z6 II 75.5 / 452.4. darktable OpenCL M10: 22 / 365 ms. **Speed parity not met** (pointwise 2.7×).

## Phase C - GPU speed (Sol)

### Fixture timestamp harness and measurements (RTX 4090, Vulkan)

`cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test filmic_twin filmic_fixture_timing -- --ignored --nocapture --test-threads=1` uses the existing pre-Filmic full-resolution `.in.f32` captures. It uploads each fixture once per variant, selects the same default Filmic parameters as `gpu_bench` (forced -3 EV for reconstruction), asserts that reconstruction has more than nine clipped pixels, warms up once, and prints the median and all five measured Filmic stage GPU timestamp durations. Input upload, LUT generation, CPU mask count, pipeline construction and display are outside the timed interval. The pointwise variant uses the same scene with reconstruction disabled. No RAW import is needed. Set `LX_FILMIC_TIMING_FIXTURE` to `leica_m10` or `nikon_z6_2` to measure one camera in an independent process.

These are fixture timings, so they are directly comparable within this experiment; Opus's original `gpu_bench` used different upstream image processing. The fixture baseline on the unchanged shader was M10 65.883/433.956 ms and Z6 II 73.932/450.440 ms (pointwise/reconstruction). The M10 target is 22/365 ms. Scaling by the pixel count gives Z6 II targets of 22.64/375.5 ms. There is no full-resolution D750 Filmic fixture, so the D750 needs a later `gpu_bench` run outside the RAW-import-restricted sandbox.

| Change | M10 pointwise (ms) | M10 recon (ms) | Z6 II pointwise (ms) | Z6 II recon (ms) |
|---|---:|---:|---:|---:|
| Fixture baseline | 65.883 | 433.956 | 73.932 | 450.440 |
| Pointwise native f32 + SPIR-V NoContraction | 15.631 | 382.131 | 46.036 | 399.799 |
| Reconstruction native f32 + NoContraction | 15.615 | 166.407 | 24.056 | 179.013 |
| Reduced odd log series and Horner exp series | 13.932 | 163.828 | 46.175 | 172.245 |
| FMA-corrected pointwise division | 6.604 | 157.113 | 34.272 | 164.545 |
| 128-anchor reduced log1p series | 5.611 | 156.862 | 32.394 | 163.551 |
| Same shader, independent Z6 II process | - | - | 9.227 | 163.572 |
| Compact mask table and explicit native-rounding variant; pointwise cases first | **5.436** | **157.002** | **9.524** | **162.984** |

The earlier Z6 II pointwise rows ran after M10 reconstruction and show a repeatable order effect. The same anchor shader measured 32.394 ms after M10 reconstruction and 9.227 ms in a fresh Z6 II process. The final harness runs both pointwise cases before any reconstruction allocations. Final sorted samples (ms): M10 off 5.432, 5.432, 5.436, 6.196, 6.333; M10 on 156.408, 156.655, 157.002, 157.277, 157.539; Z6 II off 8.848, 9.513, 9.524, 9.616, 9.723; Z6 II on 162.348, 162.905, 162.984, 163.340, 164.370.

### Pointwise profile and changes

Controlled shader substitutions identify the widespread f64 round pins as the primary cost. Unconstrained native f32 arithmetic (including an explicit fma multiply) failed the 1e-5 gate, with near-white residuals up to at least 8.9e-5. The accepted Vulkan variant validates WGSL with Naga, emits SPIR-V with bounds checks, and decorates OpFAdd, OpFSub and OpFMul results with NoContraction. This preserves the independently rounded CPU expression trees while executing normal f32 ALU operations. The existing f64 rounding helpers remain available through the standard WGSL path when SPIR-V passthrough is unavailable. No other GPU stage opts into this path. The initial pointwise-only change retained all 197 gate cases at exactly the prior aggregate residuals, and cut M10 pointwise by 50.252 ms.

For the remaining transcendental cost, the log and exp loops were replaced by range reduction and Horner polynomials, eliminating the repeated f64 divisions. Direct native log2/pow substitution failed the gate and was discarded. The final log range reduction uses 128 binary mantissa anchors, with log2(anchor) and reciprocal stored as two f32 limbs each (2 KiB appended to the existing pointwise table). The residual log1p is evaluated to degree seven on [0,1/128); its truncation error is bounded by (1/128)^8/8. The scalar exponential retains the degree-16 series with precomputed reciprocal factorials. The exact UCRT shoulder and scalar pow tables remain in use. The pointwise division computes a reciprocal and quotient, then corrects the residual with fused multiply-add; the f64 division fallback handles exceptional/underflow/overflow cases. The gate passed after each accepted change.

### Reconstruction and memory

Applying NoContraction to the reconstruction stage's scalar and vector f32 operation trees reduced M10 reconstruction from 382.131 to 166.407 ms, with the existing RGB/ratio wavelet order, buffers, taps and PRNG sequence. This exceeded the requested speed improvement without pass fusion or shared-memory retiling, so those more invasive changes were unnecessary. The final reconstruction math table skips impossible odd 2^-20 mask-grid entries on [-24,-16), where the f32 spacing is 2^-19. It retains all representable UCRT samples used by the original table and all exact random radius/cos/sin entries. Size: 352,321,540 bytes (down 16,777,216 bytes / 4.55% from 369,098,756). Further lossy compression or transcendental approximations would risk the documented discontinuous near-tie texture selection; the exact random tables are retained.

The final M10 times meet the 22/365 ms ceilings by 4.05x/2.32x. The Z6 II also meets its pixel-count-scaled ceilings. These measurements cover GPU stage timestamps only, with the exact CPU arithmetic untouched. A separate gate run forcing the standard WGSL code path on Vulkan also passed 197/197 at the same residual maxima (`P4-65-speed-fallback.log`); the fallback has not been speed-qualified on DX12.

### Final verification

`cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --no-fail-fast -- --nocapture --test-threads=1` finished with native Cargo exit 0. Unit 21/21, Filmic 3/3 (one explicitly ignored timing harness, separately passed), GPU integration 15/15, live 2/2, doc tests 0. The full Filmic fixture gate remains 197/197 (162 recon off, 35 on), max absolute residuals 7.4505806e-6 and 1.9073486e-6 respectively, exactly the pre-optimization aggregate maxima. The 1e-5 ceiling and all existing tests were retained. Live-test original RAW hashes before and after agree for both Nikon D750 and Leica M10, as in the previous acceptance run. Full log `P4-65-speed-final.log`. CPU port source untouched. No git commands or GUI windows used.

## Opus verification of GPU speed (2026-12-19) — P4-65 PASS

`cargo test -p lx-pipe --release --offline -- --test-threads=1`: 41/41 pass (+1 ignored timing harness); 1e-5 ceiling
unchanged. gpu_bench (stage GPU timestamps, p50, full res, recon off / on): M10 7.065 / 158.338 ms, D750 17.322 /
163.695, Z6 II 16.405 / 165.247, R6 11.852 / 134.100. darktable OpenCL M10: 22 / 365 ms. Fast path requires
SPIRV_SHADER_PASSTHROUGH (Vulkan); otherwise the f64-rounded WGSL path runs (correct, slower).
