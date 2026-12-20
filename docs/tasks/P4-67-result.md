# P4-67 result — toneequal

## Phase B (in progress)

Baseline before source edits: `cargo test --offline --release -- --test-threads=1` with `LX_THREADS=1` passed 11/11 (oracle 4, oracle_pixels 3, residual 1, stability 1, thread_invariance 2). With LX_THREADS unset, oracle 4/4, oracle_pixels 3/3 and residual 1/1 reported PASS, but residual hung during process exit; retry reached oracle 4/4 and hung on exit. This is consistent with the existing load_gomp documentation about DLL detach. Logs are in the crate target directory. No tolerance or test changes.

Shipped TU proof: `cref/build.py` reads the exact compile_commands.json entries, changes only output paths and adds optimized GIMPLE dumping. Toneequal `.text` byte-identical, 98,784 bytes SHA-256 `a64aaf88b4986746117c41b1c56f2b0e3e9374517983ced239e2d5423687ba23`. Gaussian `.text` also byte-identical, 30,688 bytes SHA-256 `c14c20ff09f6b1bef9fa63269c886ea2acc5868a616fdfa223d1e18dfe39f891`. Disassembly and GIMPLE under `cref/`.

Swap 1 — `compute_correction_lut` / `lx_toneequal_correction_lut`: native Rust in `lut.rs`. Shipped GIMPLE 8087–8257 proves the reciprocal, folded offsets, distinct first exponent, and pairwise reduction; 29875–29897 proves sigma squared before doubling. The LX_THREADS=1 suite passed all 11 tests, exit 0. Unset: oracle 4/4, oracle_pixels 3/3, residual 1/1 reported PASS (residual exit hung); stability 1/1 and thread_invariance 2/2 passed in separate Cargo invocations, exit 0. The initial link attempt hit a locked baseline executable; a separate target directory resolved this. C remains linked for later functions.

Baseline unset remaining tests were subsequently run directly from the original binaries, stability 1/1 and thread_invariance 2/2 both reported PASS. The latter hung after reporting its result. Thus all 11 baseline test bodies passed in both modes, but only the single-worker invocation returned normally.

Swap 2 — `build_interpolation_matrix` public entry point: native Rust. Shipped commit GIMPLE 29761–29835 documents reciprocal `0.5/(sigma*sigma)`, opposite signed distances, first entry folded to 1.0. Both modes ran all 11 test bodies successfully (individual binaries used after Cargo exit hung); residual and stability binaries sometimes hang on exit. The C solve still builds its own matrix until the next swap.

Swap 3 — `lx_toneequal_factors` (matrix + pseudo_solve, Cholesky and triangular passes) native. GIMPLE 9310–9425, 9858–9969 and 9548–9778 specify separate four-column, two-column and scalar-tail normal-equation trees; 10904–11210 and 11344–11352 specify horizontal four-lane reductions in decomposition/descent; object 7def–7dfc and 815b–816b confirm the `(0+2)+(1+3)` tree. Gate 1 passed all four tests. Both modes passed all 11 test bodies in `cref/gates.py native-phase-b3 solve`; stability (1) and residual (unset) reported success before an exit timeout, all others exited zero. Remaining C is the filter chain and Gaussian.

Swap 4 — `fast_surface_blur`: native Rust orchestration (FGF:267–343 and shipped process GIMPLE 22762–23261), using the existing primitive entry points. Both modes passed all 11 test bodies, all binaries exit 0 (`fgf` logs). Primitive guided and EIGF calls still link C.

Swap 5 — `quantize` native (GIMPLE 2381–2625, scalar log2/exp2 and hoisted reciprocal). Both modes 11/11, every test binary exit 0 (`quantize` logs).

Swap 6 — `apply_linear_blending` native (GIMPLE 3395–3639, multiply/add then SSE max). Both modes 11/11; single-mode oracle_pixels reported PASS before an exit timeout, remaining binaries exited zero.

Swap 7 — `apply_linear_blending_w_geomean` native (object 33d9–33ef, 3430–344a, scalar tail 3542). Intel Filmic RSQRT table, masked zero, exact Newton tree, 32 virtual OpenMP chunks. Both modes 11/11 all exits zero.

Swap 8 — `interpolate_bilinear` native from specialized GIMPLE 12203–13550, reciprocal scale product hoisted and `(coord+1)-next` weight. All 11 test bodies pass both modes; unset residual pending exit at log collection.

Swap 9 — `variance_analyse` native (GIMPLE 2908–3393; object 2abc–2ad7), existing Rust box mean plus packed reciprocal from Filmic/P4-43 table and scalar tail. Both modes 11/11, all exits zero.

Swap 10 — `fast_eigf_surface_blur` native orchestration (EIGF:231–303 and GIMPLE 13571–14327). Temporarily exposed the C variance stages for separate swaps. Both modes 11/11, single-worker stability exit timed out after PASS; others exit zero.

Swap 11 — masked `eigf_blending` native. Object 200–2b4 and 60d–697 show packed norm reciprocal, sqrt Newton, denominator product, packed reciprocal and `(image*a+avg_m)-avg_g*a`. Both modes 11/11; single stability exit timeout after PASS.

Swap 12 — `eigf_blending_no_mask` native, object ec5–f3d and scalar GIMPLE 1313–2380, both reciprocal operations, `avg_g*(1-a)+image*a` and packed/scalar root. Both modes 11/11 all exits zero.

Swap 13 — Gaussian mean blur native, adapted repository GPL-3.0-or-later colorequal `gauss.rs` with explicit per-lane bounds for EIGF. Gaussian TU identity established above. Coefficients and distinct general-lane/4c recurrences follow GIMPLE 2–2339, 2340–2540, 2909–3680. Both modes 11/11, unset stability exit timeout after PASS. Reused file and originating GPL license recorded here because edit scope excludes docs/THIRD_PARTY.md.

Swap 14 — masked `eigf_variance_analysis` native, GIMPLE 3953–5098 (pack four statistics, min/max bounds, blur then variance and covariance subtraction). Both modes 11/11 all exits zero.

Swap 15 — `eigf_variance_analysis_no_mask` native, GIMPLE 5099–5521 and 5521 onward, two-lane pack, bounds, blur and variance subtraction. Both modes 11/11 all exits zero. All arithmetic call sites are now Rust; remaining DLL setup and linkage removal next.

## Phase B acceptance — PASS

C reference moved from `src/gcc` to `cref/gcc`. The former build script is retained as historical reference in `cref/legacy-build.rs`, outside Cargo's build-script location. The C ABI declarations, box-mean bridge and OpenMP DLL setup have been removed. No existing test requires compilation of the reference. EIGF sigma and downsample geometry now use the actual scalar division in shipped GIMPLE 13643–13744. The native table helpers reuse `lx-op-filmicrgb/src/rcp_table.rs` (P4-43 Intel RCD table) and `rsqrt_table.rs` under the repository GPL-3.0-or-later license. The virtual 32-way partition preserves the oracle's vector/scalar lane selection independently of the Rust worker pool. UCRT math imports remain for exact scalar transcendental functions.

Final fresh-target `cargo test --offline --release --manifest-path ports/lx-op-toneequal/Cargo.toml -- --nocapture --test-threads=1` returned exit 0 in each mode after C-link removal and formatting. Both runs: oracle 4/4, oracle_pixels 3/3, residual 1/1, stability 1/1, thread_invariance 2/2 (11/11). Gate 1 22/22 committed pieces and 80,001-entry LUTs at tolerance zero. Gate 2 22/22 captures, 2,030,200 RGBA lanes, tolerance zero. Zero-feathering residual 0/198,404 differing lanes in each mode; repeated stability and thread-invariance tests pass. The final logs are `cref/final-1.log` and `cref/final-unset.log`. No test source or tolerance changed.

Linkage proof (`cref/native-linkage.log`): `ar t` on the fresh release rlib lists Rust metadata and six Rust codegen objects only. `nm -A` finds zero darktable or OpenMP/bridge symbol matches. `objdump -p` on the pixel-test executable shows Windows/UCRT imports and no darktable or libgomp library. Fresh target has no Gaussian, kernels or solve_like objects, `.lib` or `.dll` artifacts. Shipping `build.rs` is absent.

The original and intermediate libgomp-backed runs sometimes hung after the harness reported success. A few early hung processes remained visible because Windows denied terminating them from a later sandbox command. The final native runs terminated normally without that dependency. No git commands, GUI windows or edits outside the permitted paths were used.

## Phase C - GPU twin (Sol)

The existing P4-44 toneequal multi-pass implementation in `lx-pipe` provides the starting point, including stage order 24.0 and LUT bin-edge correction. The native CPU arithmetic remains untouched. Source comparison with `guided.rs` and `gauss.rs` identifies resampling weight association, variance denominator association, EIGF blending association and Gaussian coefficient/recurrence differences. GPU changes align these with the native lowering and use the existing NoContraction SPIR-V path where available.

### Fixture gate

The initial GPU comparison exposed the malformed zero-feathering history (max abs 0.0548887), which is sensitive to SSE packed reciprocal special cases. The twin now uploads the existing Intel RCP/RSQRT tables and selects the packed/scalar lane according to the CPU's 32 virtual OpenMP chunks. The Gaussian uses the two lane-specific shipped recurrence associations and native coefficient association. Quantization uses CPU-derived transition edges and UCRT exp2 values for sampling >= 0.01, with the arithmetic shader fallback for smaller values. The LUT application uses the GPU log2 as a seed and the existing CPU bin edges to correct the index.

The remaining residual after the association and estimate fixes was 4.1389465e-4 / 13,888 ULP in `eigf-full-contrast`. Replacing native GPU f32 sqrt with f64 sqrt rounded back to f32 at the CPU scalar sqrtss sites reduced every fixture to bit equality. The source of that residual was GPU sqrt rounding amplified through EIGF's iterative variance/covariance calculation and discrete correction LUT bins. This yields a proposed fixture ceiling of **0 max abs / 0 ULP** on the verified Vulkan RTX 4090 path. The WGSL fallback uses the same operations; its independent adapter portability gate remains unmeasured. No existing test or tolerance was changed.

`tests/toneequal_twin.rs` shares the CPU fixture parser, processes all 22 cases through the native CPU port and GPU, and checks both absolute and ULP ceilings. Per-fixture results (max abs / max ULP):

- all-parameter-maxima: 0 / 0
- all-parameter-minima: 0 / 0
- bad-feathering-zero: 0 / 0
- basic-all-bound-min: 0 / 0
- basic-highlights-whites-max: 0 / 0
- basic-shadows-blacks-max: 0 / 0
- defaults: 0 / 0
- eigf-average: 0 / 0
- eigf-full-contrast: 0 / 0
- guided-average: 0 / 0
- guided-full-contrast: 0 / 0
- legacy-v1: 0 / 0
- lut-boundaries-and-alpha: 0 / 0
- none-and-luminance-estimators_method0: 0 / 0
- none-and-luminance-estimators_method1: 0 / 0
- none-and-luminance-estimators_method2: 0 / 0
- none-and-luminance-estimators_method3: 0 / 0
- none-and-luminance-estimators_method4: 0 / 0
- none-and-luminance-estimators_method5: 0 / 0
- none-and-luminance-estimators_method6: 0 / 0
- radius-and-iteration-extremes: 0 / 0
- roi-tile-seam: 0 / 0

Overall 22/22, 2,030,200 RGBA lanes: 0 / 0.

### Performance and integration

Darktable-free ignored `toneequal_fixture_timing` uses the saved full-size Leica M10 linear RGBA Filmic capture (5976x3984), matching the P4-67 timing params (+1 EV deep blacks/blacks/shadows, otherwise defaults). GPU timestamps cover every dispatch, with upload and commit outside the timed interval. RTX 4090 Vulkan, one discarded warmup plus five samples:

| details | p50 ms | sorted samples ms | darktable best ms |
| --- | ---: | --- | ---: |
| EIGF (4) | 6.450 | 5.503, 5.522, 6.450, 6.522, 37.640 | 78 |
| GUIDED (2) | 5.894 | 5.873, 5.885, 5.894, 6.834, 6.857 | 74 |
| AVG_GUIDED (1) | 5.954 | 5.949, 5.951, 5.954, 6.689, 6.853 | not separately measured |

The GPU stage keeps its existing iop order (24.0, after exposure and before colorin), and now has a matching `disable_toneequal` method with suffix invalidation. A new per-frame enable/disable/re-enable regression test checks that the stage is dirty on each transition and restores the prior output. `gpu_bench` includes a toneequal line for each of the three configurations; it was not executed as requested. The live app's existing working-space prefix qualification in `lx-app/worker/hybrid.rs` is separate from the `lx-pipe` graph and still restricts the app's GPU routing; this work supplies the toneequal stage for that integration.

### Full lx-pipe suite

`cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe -- --test-threads=1` ran all binaries: 21 unit, 3 Filmic, 16 GPU-twin, 2 live bridge, and 2 toneequal tests passed (44 total, 3 ignored benchmark tests, zero failures; doc tests 0). The live original-file hash assertions passed. The PowerShell redirected command wrapper returned status 1 while every Cargo test harness reported `ok`; the log includes the existing unused `rcpss_pos` warning as a PowerShell NativeCommandError and the Lensfun database warning. Full transcript: `luminexis/target/P4-67-lx-pipe-suite.log`. The ignored toneequal timing was run separately, yielding the results above. No git commands, original-photo writes, GUI windows or CPU port edits.

## Opus verification (2026-12-19) — P4-67 PASS

lx-pipe 44/44 (+3 ignored timing harnesses); toneequal 11/11. Gate is 0 abs / 0 ULP over 22 fixtures (GPU dispatch
confirmed in eval_toneequal). gpu_bench stage GPU p50, full res, details 4/2/1: M10 5.263/5.617/6.199 ms, D750
5.862 (d2)/5.906 (d1), Z6 II 5.412/6.432/5.934, R6 4.672/5.143/5.959. darktable best (CPU) M10 78 / 74 ms.

## CPU speed (Sol)

### Profiling and changes

Instrumented the existing synthetic benchmark at 5976x3984 (radius 148, method 4, one iteration, zero quantization). LX_TONEEQUAL_PROFILE=1 prints per-call elapsed milliseconds, including nested statistics and filters. Each figure below is the median of five runs after one warmup. Total includes allocation, iteration control, and temporary release; statistics are inclusive of the nested box/Gaussian timing. The benchmark originally timed GUIDED (2), so the pre-edit per-pass profile is for GUIDED and EIGF; AVG_GUIDED (1) was added during optimization. Owner's earlier pooled totals were 462 / 401 ms.

| Pass | GUIDED before / after pooled ms | GUIDED before / after 1 ms | EIGF before / after pooled ms | EIGF before / after 1 ms |
| --- | ---: | ---: | ---: | ---: |
| Estimator | 10.19 / 9.75 | 43.00 / 32.13 | 9.74 / 9.50 | 43.11 / 36.97 |
| Downscale | 11.37 / 1.18 | 11.25 / 4.23 | 11.34 / 1.10 | 11.01 / 3.79 |
| Quantizer (zero) | 0.81 / skipped | 0.81 / skipped | skipped | skipped |
| First box | 18.33 / 7.14 | 28.46 / 26.50 | - | - |
| Gaussian | - | - | 25.92 / 5.89 | 26.71 / 38.47 |
| Statistics inclusive | 25.93 / 11.29 | 36.19 / 34.12 | 28.70 / 10.24 | 29.53 / 42.54 |
| Second box | 14.11 / 3.40 | 20.66 / 15.73 | - | - |
| Upscale | 196.38 / 7.82 | 198.20 / 73.22 | 197.70 / 7.18 | 196.82 / 73.97 |
| Blend | 12.55 / 6.39 | 13.25 / 15.57 | 96.15 / 7.48 | 94.79 / 98.09 |
| LUT apply | 19.68 / 20.04 | 174.09 / 153.06 | 20.24 / 20.17 | 174.82 / 170.35 |
| Total p50 | 300.16 / 71.66 | 502.52 / 337.57 | 373.73 / 68.03 | 556.73 / 436.07 |

There is one diffusion iteration in these benchmark configurations. Its constituent passes are shown above; there is no intermediate blend in the single-iteration guided path. AVG_GUIDED final pooled / single pass medians: estimator 9.28 / 33.07; downscale 1.33 / 3.60; first box 6.93 / 25.75; statistics inclusive 10.93 / 33.43; second box 3.29 / 15.62; upscale 7.31 / 74.47; geomean blend 6.72 / 59.93; LUT 20.22 / 152.98. Total 72.50 / 388.96 ms.

- Pass 1: banded resampling with cached horizontal weights, independent quantizer and blends; intersect physical bands with the 32 virtual chunks for the exact packed/scalar tails. Reduced EIGF / GUIDED pooled p50 to 89.32 / 104.83 ms.
- Pass 2: parallel blocked transposes for box and Gaussian; Gaussian scans share the unchanged forward/backward recurrence on contiguous independent lines. EIGF / GUIDED 70.55 / 75.68 ms.
- Pass 3: banded statistic packing, specialized default estimator loop, contiguous LUT input/output iteration; EIGF / GUIDED / AVG_GUIDED 69.57 / 72.96 / 72.96 ms.
- Final: specialize resampling channel counts, reuse Gaussian transpose allocation, omit unused full-resolution mask and unused AV lanes on unquantized EIGF, alias the downscaled image for zero quantization in guided. Keep min/max bound reductions serial in their original order. No fast-math, FMA, change to the reciprocal/root tables, or changes to tests/tolerances.

### Full-resolution Leica capture

The benchmark now accepts a third argument, a read-only little-endian RGBA f32 capture. With the saved M10 input used by the GPU timing harness and the +1 EV deep blacks/blacks/shadows parameters from the darktable timing, final p50 (min) ms:

| configuration | 32 workers | LX_THREADS=1 | darktable CPU p50 |
| --- | ---: | ---: | ---: |
| NONE | 33.08 (32.55) | 217.12 (203.02) | - |
| GUIDED (2) | 72.59 (70.24) | 359.52 (341.81) | 74 |
| AVG_GUIDED (1) | 72.10 (70.99) | 390.55 (386.26) | 74 target |
| EIGF (4) | 69.78 (66.62) | 405.27 (396.06) | 78 |

The 74 ms darktable measurement is GUIDED (2), as established in P4-67-dt-timing.md. Both guided variants meet that target. Serial Gaussian is slower with staging; overall single-worker time improves on the comparable pre-edit synthetic benchmarks. The timing margin for guided is small and varies by run; LUT application and memory traffic remain substantial. Logs in the crate target directory (speed-before-*, speed-pass1/2/3-pool, speed-final-*, speed-final-real-*). PowerShell's stderr redirection reports NativeCommandError for timing messages; the benchmark completed the printed cases.

Reproduce from repository root with `cargo run --release --offline --manifest-path ports/lx-op-toneequal/Cargo.toml --example bench -- 5976 3984 ports/fixtures/filmicrgb/leica_m10__enable_highlight_reconstruction-1_full.in.f32`. Enable profiling via LX_TONEEQUAL_PROFILE=1 and repeat with LX_THREADS=1 and unset.


### Final gates

Final release offline toneequal suite with LX_THREADS=1 and unset: 11/11 passed in each mode, exit 0. Oracle 4/4, oracle_pixels 3/3, residual 1/1, stability 1/1, thread_invariance 2/2. The existing exact fixture and LUT gates are unchanged. From luminexis/, cargo test -p lx-pipe --release --offline --test toneequal_twin: 2 passed, 1 ignored timing harness, exit 0 (22 fixtures, 0 abs / 0 ULP). No git commands, changes to highlights source, GUI windows, or original photograph writes.
