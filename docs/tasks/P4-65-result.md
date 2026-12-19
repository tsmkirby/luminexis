# P4-65 result — filmic rgb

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

## Phase B acceptance — PASS (2026-12-19)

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

### GPU twin (pending)

No WGSL stage, CPU/GPU fixture residual, ULP maximum, ceiling proposal, or per-frame Filmic/AgX pipeline choice is recorded yet. Reconstruction remains CPU-side. Phase C remains incomplete pending the WGSL tone-mapping/gamut stage, supported-fixture CPU comparison with a proposed ceiling, pipeline selection/routing, and GPU timing outside this sandbox.
