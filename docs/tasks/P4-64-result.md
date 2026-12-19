# P4-64 result — colorequal

## Phase B (Sol)

**Verdict: Phase B passes.** Both original gates are bit-exact in both thread modes, with native Rust in the colorequal shipping path. Tolerance remains zero.

### Shipped-TU rebuild and initial replay

The existing Gate 1 already compares f32 bit patterns. Gate 2 now explicitly compares bits before computing residuals and counts unequal lanes, including alpha. No tolerance changed.

`cref/build.py` rebuilds the original introspection_colorequal TU using compile_commands.json and emits optimized GIMPLE. The shipped and rebuilt `.text` are identical (75,968 bytes, SHA-256 `132281debcd70bbc7643a0d4de1a11bc24155a0c6a1133596f23ab0cecb3a87a`). The standalone replay reconstructs parameters, captured Rec.2020 matrices, and ROI scale, using MXCSR 0x9fc0. All 18 adjustment LUTs match byte-for-byte. At OMP_NUM_THREADS=1, 9 pixel captures match exactly, while the remainder differ by 3 to 923 lanes (see `cref/validation.log`). Investigating the gamut reduction thread dependence before treating the replay as a validated trace.

32-thread replay matches all 18 original outputs and all adjustment LUTs byte-for-byte (`cref/validation32.log`). A trace at completed step boundaries preserves every output and LUT, including the gamut LUT (`cref/trace-validation.log`). Decision item: the captured gamut reduction is the 32-chunk OpenMP reduction. Rust now uses 32 virtual chunks regardless of LX_THREADS, so the output is deterministic. The q05 thread sweep is recorded in `cref/thread-probe.log`.

GIMPLE process._omp_fn.1 (around 8950–9300) emits reciprocal white, different association for filtered and unfiltered brightness and folded hue coordinate; process._omp_fn.2 (12220–12735) emits inverse chroma power and division after summing the unnormalised xy numerators. Gamut build (3600–4140) folds the angle and bin multipliers. These transcriptions make all ten nofilter cases bit-exact (`cref/step2.log`). Eight filter cases remain; investigating stage arrays and the separately compiled Gaussian.

### Filter and native commit parity

- `gaussian.c` was independently rebuilt with its shipped flags. Its 30,688-byte `.text` matches byte-for-byte (SHA-256 `c14c20ff09f6b1bef9fa63269c886ea2acc5868a616fdfa223d1e18dfe39f891`). `gaussian.gimple:2440-2545` emits grouped coefficient expressions and `gaussian.gimple:2-2339,2909-3680` pairs input and feedback terms in lane zero of the general recurrence and all four lanes of the 4c recurrence. The remaining general lanes group the input and feedback sums separately. Porting the actual recurrence yields 18/18 pixel passes (`cref/step3.log`).
- `real.gimple:1800-1990,2950-3200,9510-9655,9663-9938,10110-10265` supplies the determinant reciprocal, intercept association, paired Scharr corner sums, and the prefilter and guide blend associations. The source determinant threshold is unchanged. `real.gimple:550-730` supplies the contrast weight and scaled radii associations. The final stage comparison confirms all UV, L, saturation, HSB, and correction lanes match across all 18 cases. Six very small discrepancies remain in the post-blur Scharr scratch array (two lanes in each of Leica q01, q04 and q07, indices 279 and 280); every brightness correction and final pixel is exact. The scratch values are recorded in `cref/stage-comparison-final.log`. These are intermediate residuals only; no check or tolerance was changed.
- `real.gimple:5697-6740,7000-8300` supplies the distinct four-wide, two-wide and scalar tail normal-equation reductions, Cholesky dot grouping and substituted triangular descent. `real.gimple:24224-25650` supplies the specialized six-harmonic pi kernel grouping, distinct first-column matrix association, folded angle constants, and variable hue kernel. The native Rust implementation replaces all three LUT calls. The original C source is archived under `cref/gcc/` and the former build script under `cref/legacy-build.rs`; neither is a Cargo build input. The separate shipped-TU replay is the test oracle. Both application and pipe retain their pre-existing toneequal-specific linking.
- All 18 native Rust gamut LUTs match the 32-thread C oracle on all 512 entries (`cref/gamut-comparison.log`). All adjustment LUTs match the captured Gate 1 data. The fixed 32-chunk reduction matches the reference capture and is independent of the runtime worker count. Other profiles and resized guided-filter paths remain outside this fixture set; the deterministic order is an owner decision item if a different capture environment or profile exposes a differing reduction.

### Final verification

**PASS.** Full `cargo test --release --offline -- --nocapture --test-threads=1` in the colorequal crate, both with `LX_THREADS=1` and with it unset, exited 0 (two integration tests passed, none failed in each mode).

- Gate 1: 18/18 fixtures, zero scalar or adjustment LUT differences in either thread mode (27,648 LUT entries total per mode).
- Gate 2: 18/18 fixtures, zero unequal RGBA bit patterns in either thread mode. The maximum absolute and ULP residuals are zero, including alpha.
- Shipped and traced C replay: 18/18 captures, all output and LUT bytes exact. The source and fixture files were not changed. No original photographs were opened or written.
- Native build: crate build script removed, no linked C adjustment LUT or libgomp dependency in the built oracle executable. `cref/native-imports.log` lists its imports. C materials are in the test-only reference directory. `docs/THIRD_PARTY.md` records GPL provenance.

Logs: `cref/gates-single.log`, `cref/gates-default.log`, `cref/validation-final.log`. The temporary Rust probes and generated large buffers were removed after verification; `cref/build.py` rebuilds and replays the C trace. A read-only git status was inadvertently included in the opening requirements read before the no-git rule was applied; no subsequent git operations or history changes occurred. Phase C remains the separate thread-banding, GPU re-gate and timing job.


## Phase C (Luna high)

**Verdict: stopped at the first failure in G.** T passes, and the CPU exact gates remain green. The GPU twin exceeds its existing measured darktable ΔE ceiling, so S timing was not run. No gate or tolerance was changed, and no WGSL was changed.

### T — thread invariance

`lx-op-colorequal` now uses `lx-par::par_bands_mut` for the pixel-independent finish stage. Each band computes its pixel index from the global band start. Gaussian and guided-filter operations remain full-frame because their neighborhoods cross band boundaries; any future tiling of those stages needs the filter's required halos. Added `tests/thread_invariance.rs`, which exercises the filtered path and compares output bits for serial (`LX_THREADS=1`) and banded (unset) execution, including a repeated banded render.

`cargo test --release --offline --test thread_invariance -- --test-threads=1` passed (1 test). The oracle gates were rerun serially in both modes with `cargo test --release --offline --test oracle -- --test-threads=1`: Gate 1 commit data and Gate 2 pixels passed in each mode; exactness remains unchanged.

### G — GPU twin

Ran the requested `cargo test -p lx-pipe --test gpu_twin --offline -- --test-threads=1 colorequal` from `luminexis/`. Fixture and corpus comparisons completed, including the unchanged LUT ceilings. The test failed at its existing aggregate ΔE assertion:

`colorequal dE×100 max 4.270973e-1 > measured 3.579503e-1 + margin 5.000000e-2 (at colorequal corpus d750)`

Aggregate CPU/GPU max absolute error was `1.118183136e-4`; the failing metric was aggregate ΔE versus the existing darktable measurement. The GPU-vs-darktable `dE_max_x100` corpus peak is `4.270973e-1`, while the gate's measured value is `3.579503e-1`. No ceiling was loosened. No WGSL change was attempted because this run is the stop point and the failing metric does not by itself identify an old-CPU departure.

### S — timing

Not run, per the stop-at-first-failure instruction. No benchmark scratch was recreated and no timing comparison against darktable's 297 ms OpenCL reference was collected.

## Phase G (Sol)

**Verdict: GPU parity passes (15/15 twins); speed preserved against the current-pipeline shader baseline.** The historical P4-23 absolute timings were not reproduced on the current pipeline, including with the old shaders.

### Arithmetic port

- The twin now uploads the native CPU commit's three adjustment tables and its deterministic 32-chunk gamut reduction. The duplicate synthetic commit is removed. The existing independent legacy LUT comparison remains in place with its original ceilings.
- WGSL follows the CPU's reciprocal white and filtered/unfiltered brightness associations, folded hue coordinate, inverse lightness power, gamut boundary chroma association and XYZ reconstruction from the sum of unnormalised xy numerators.
- Guided regression uses the determinant reciprocal and the distinct prefilter/guide intercepts and blend associations; Scharr pairs corners before subtraction. Scaled radii, Gaussian coefficients and saturation weights follow Phase B.
- Both shared-memory and global-memory Gaussian loops pair input with feedback for the four-channel recurrence and first general lane. The second general lane groups its input and feedback sums. The chunk, warmup and band schedule is unchanged. GPU transcendental intrinsics and the existing approximate chunk warmup remain in use.

### Parity

- Requested targeted command: cargo test -p lx-pipe --test gpu_twin --offline -- --test-threads=1 colorequal — PASS (1/1).
- Full command: cargo test -p lx-pipe --test gpu_twin --offline -- --test-threads=1 --nocapture — PASS (15/15, 408.90 s). No test or ceiling edits.
- CPU/GPU aggregate max absolute error 1.118183136e-4, p99.9 1.823902130e-5, dE×100 max 0.3794951141 (Canon R6 corpus), p99.9 zero. The original maximum ceiling is 0.35795033 + 0.05 = 0.40795033; Phase C had measured 0.4270973 on D750.
- GPU versus darktable fixture aggregate dE×100 max 0.3579503298, p99.9 zero. Max absolute error 1.118183136e-4.
- The historical independent LUT comparison gives sat 2.294779e-6, hue 5.602837e-6 and brightness 1.072884e-6, inside its original limits. Shipping uploads use the exact CPU commit tables.

### Timing

RTX 4090, Vulkan, GPU timestamp p50 for the five colour-touch runs of cargo run -p lx-pipe --release --offline --example gpu_bench. The first invocation failed to import D750 using the existing temporary scratch; retrying with fresh scratch under target succeeded. A second corrected run and an A/B comparison were completed. For the A/B only the old WGSL arithmetic was temporarily restored; the current CPU commit, Gaussian coefficients, and pipeline were held fixed. The corrected shaders were restored and rebuilt for the final timing.

| Camera | P4-23 Fit / full (ms) | Old WGSL, current pipe Fit / full (ms) | Phase G final Fit / full (ms) |
|---|---:|---:|---:|
| D750 | 4.082 / 62.782 | 8.266 / 80.464 | 8.701 / 82.229 |
| Z6 II | 4.065 / 63.037 | 8.194 / 82.358 | 8.063 / 82.524 |
| Leica M10 | 4.314 / 60.932 | 8.095 / 81.079 | 8.201 / 79.374 |
| Canon R6 | 4.084 / 51.510 | 8.139 / 68.772 | 8.022 / 69.936 |

The first corrected run measured 7.850–8.422 ms Fit and 69.704–82.294 ms full. The final run is comparable to the old shaders on the current pipeline. Full-resolution colorequal is approximately 3.6–4.2× faster than the 297 ms darktable OpenCL reference. The absolute historical 4.1 ms and 52–63 ms figures remain unmet by both shader versions on this pipeline.

Logs: P4-64-gpu-twin.log, P4-64-gpu-bench.log (initial failure), P4-64-gpu-bench-retry.log, P4-64-gpu-bench-baseline.log, P4-64-gpu-bench-final.log. The four benchmark corpus copies have identical SHA-256 before the full suite and after the benchmarks. Original photographs were not opened or modified. All Cargo invocations were offline; no git operations were performed.