# P4-66 Phase B — Base curve

Initial review: P4-10/P4-53 established exact commit data on defined fields and an unresolved fusion pixel residual. The existing ordered-bit ULP mapping is bijective; the pixel comparator now checks the raw bit patterns before calculating diagnostics. Tolerance remains zero. The duplicate-node fixture is already documented as undefined for the commit LUT and coefficients, with alpha checked independently. No fixtures are edited.

Following P4-65, the next step is a standalone driver using the actual translation unit and captured committed data.


Exact command rebuild from compile_commands.json: shipped and rebuilt .text both 47488 bytes, SHA-256 1740ab1dbe87fa012cf4f402420d920010689c095dc332faf17fc04fb5fecda5. Byte equality asserted by cref/build.py; build.log retains the proof.


Standalone replay: driver reconstructs the colorin module/profile-list lookup (iop_profile.c:827-865, 1052-1094), captured Rec.2020 matrix, captured table and committed fields. MXCSR 0x9fc0. Initial 1-thread synthetic replay has 18 mismatches including the undefined duplicate-node probe; fusion-1-bias-0-stops-0.01 has exactly 411 differing RGB lanes, as P4-10. Changing only OMP_NUM_THREADS and darktable.num_openmp_threads to 32 makes that case byte exact (2/4/8/16 fail). This establishes sensitivity to the oracle's OpenMP partition and likely scalar/vector tail boundaries; inspect GIMPLE before transcribing.


32-thread standalone replay: 73/74 byte exact, sole mismatch duplicate-node-diagnostic (undefined LUT). Trace TU samples completed curve, features, Laplacian, weight, Gaussian/combined and normalized buffers; selected fusion-1-bias-0-stops-0.01 remains byte exact with trace enabled. Comparing 1 vs 32 threads shows first divergence at exposure 1 weight pixel 24799 (0x3dc7075e vs 0x3dc7075d); curve, features and Laplacian are identical. GIMPLE real.gimple:2890-3012 proves 32-way OpenMP static partition, groups of four leaving at least one scalar iteration, vector (r²+g²)+b² versus scalar r²+(g²+b²). real.asm:1288 sqrtps and 1303 sqrtss; no approximate sqrt instruction. Implemented fixed oracle logical partition independent of LX_THREADS.


Correction from complete remainder disassembly: only the FIRST scalar tail pixel uses the right-associated tree (real.asm 12cf-1312); subsequent tail pixels at 1322-13f2 and the entirely scalar short-loop fallback at 1414-1458 use the packed loop's left-associated tree. Updated the condition to count >= 5 and local == floor((count-1)/4)*4. This avoids introducing differences in short partitions and the other remainder pixels.


Second Rust gate (LX_THREADS=1): all 73 defined RGB fixtures exact, including both full-resolution cases; sole remaining mismatch duplicate-node-diagnostic (3024 RGB lanes, alpha exact). The fixture's two x=0.5 knots violate curve_tools.c:403-410; interpolate_set returns NULL and CurveDataSample returns CT_ERROR at 708 before writing m_Samples. gui/draw.h:410-421 ignores that return and copies the sample buffer, and basecurve.c:1434-1443 reads the resulting table for extrapolation. The fixture metadata explicitly classes RGB as undefined. Even standalone replay using captured LUT/coefficients cannot reproduce that RGB. Pixel gate now explicitly excludes only these undefined RGB lanes, retains bitwise alpha, defined commit fields, the existing dedicated zero-table stand-in test, and zero tolerance on every defined lane.


## Final trace and acceptance

The expanded trace build additionally captures the selected pixel's exposure-scaled norm, curve sample (the actual LUT or extrapolated result), ratio, and gain inside apply_curve, plus each Gaussian expansion and reconstruction expansion. With LX_TRACE_PIXEL=24799 and the full stage buffers written, the 32-thread traced replay remains byte identical on fusion-1-bias-0-stops-0.01. Both exposures' norm/curve samples, full RGB curve output and all preceding stages are exact between the 1- and 32-thread traces. The first difference remains the one weight lane documented above. The downstream differences propagate through Gaussian reductions, expansions and reconstruction; the selected trace is in trace-detail-compare.log.

The 32 logical partitions are part of the reference numerical schedule. The shipped object's processing paths use ordinary mul/add/div/sqrt instructions here (real.asm, in particular 1279-128e, 12e7-130b, 133b-1357, 1428-1444). No FMA, reciprocal or reciprocal-square-root table is needed to account for this residual. The Rust worker count does not change the reference partition.

The driver initially faulted because the synthetic module did not point at its module-so record (imageop.h:454 accesses module->so->op). Providing that record fixed the harness. The driver also suppresses OS fault dialogs. The generated trace TU is a copy of the GPL darktable build source with diagnostic additions, generated locally by build.py and retaining its upstream copyright/licence header.

Final commands and outcomes:
- C:/msys64/ucrt64/bin/python.exe ports/lx-op-basecurve/cref/build.py: exact shipped .text verified, build.log.
- C:/msys64/ucrt64/bin/python.exe ports/lx-op-basecurve/cref/replay.py: 73 full pixel buffers exact, plus duplicate-node alpha exact, exit 0 (replay-all.log).
- Same replay with LX_CREF_MODE=trace and LX_TRACE_PIXEL=24799: 73 full pixel buffers exact, plus duplicate-node alpha exact, exit 0 (trace-all.log).
- cargo test --offline --release --manifest-path ports/lx-op-basecurve/Cargo.toml -- --nocapture --test-threads=1, LX_THREADS=1: 5/5 tests passed, exit 0 (gate-single-final.log).
- Same Cargo command with LX_THREADS unset: 5/5 tests passed, exit 0 (gate-default-final.log).

Both Rust runs reproduce all 73 defined RGB buffers and every alpha lane on all 74 cases, at tolerance zero; commit fields and LUTs are exact wherever defined. The raw diagnostic residual table still prints 73/74 full-buffer equality and the undefined case's mismatch. The gate reports the undefined RGB explicitly. The existing dedicated diagnostic continues to assert the port's zero-table stand-in and exact alpha. No fixtures or numerical tolerances were changed.

To repeat the detailed trace, set LX_CREF_MODE=trace, LX_TRACE_PIXEL=24799, OMP_NUM_THREADS=32, and LX_TRACE_FILE to a fresh file in cref; run replay.py fusion-1-bias-0-stops-0.01. Repeat with OMP_NUM_THREADS=1 and a separate fresh file, then run compare_trace.py <one-thread file> <32-thread file>. Trace files append records, so use new names. The 1-thread C replay deliberately exposes the historical difference; the Rust port reproduces the 32-way oracle independently of LX_THREADS.

**Phase B PASS on all defined data.**

## Phase C - threading (Luna)

Threaded the remaining basecurve image passes through `lx-par`. Pointwise curve application, feature calculation, fusion weights, per-level combination/normalization, and reconstruction use pixel bands. Gaussian horizontal blur, vertical blur, reduction sampling, expansion, and Laplacian subtraction use disjoint output-row bands. The vertical blur now schedules output rows instead of columns; every output lane still reads the fixed input buffer and accumulates the same five taps in the same order. Small-height edge segments retain the source's overlapping accumulation behavior.

The Phase B fusion-weight formula was not changed. Each pixel's left/right-associated norm is still selected from its pixel index in the fixed 32-logical-partition oracle schedule, independent of `LX_THREADS` and actual worker assignment. Exposure iteration and accumulation into `comb` remain serial because they are order-dependent floating-point reductions. Commit-time curve fitting and LUT construction also remain serial because their recurrences depend on earlier values.

Added `tests/thread_invariance.rs`. Its single test renders all 74 fixtures once with `LX_THREADS=1` and once with `LX_THREADS` unset, then compares every output `f32::to_bits()` value. Both configurations run in the same test because `LX_THREADS` is process-wide. The existing exact oracle and alpha gates were not relaxed.

Added `examples/bench.rs`, which uses the captured full-resolution fixture inputs and parameters, overriding only the fusion flag to measure both modes. It performs one warm-up and five timed runs per configuration. Results on this 32-worker host:

| Full-resolution fixture | Fusion | Pooled p50 / min | `LX_THREADS=1` p50 / min |
|---|---:|---:|---:|
| Leica M10, 5976×3984 | off | 18.25 / 18.02 ms | 137.81 / 121.63 ms |
| Leica M10, 5976×3984 | on | 2916.65 / 2877.29 ms | 9216.82 / 9102.93 ms |
| Nikon Z6 II, 6064×4040 | off | 19.36 / 18.96 ms | 149.95 / 109.52 ms |
| Nikon Z6 II, 6064×4040 | on | 2994.65 / 2972.33 ms | 9017.20 / 8884.46 ms |

Acceptance runs:
- `LX_THREADS=1 cargo test --offline --release --manifest-path ports/lx-op-basecurve/Cargo.toml -- --quiet --test-threads=1`: all 5 oracle tests and the thread-invariance test passed (`cref/thread-gate-single.log`).
- `LX_THREADS` unset, same Cargo command: all 5 oracle tests and the thread-invariance test passed (`cref/thread-gate-default.log`).
- `cargo run --offline --release --manifest-path ports/lx-op-basecurve/Cargo.toml --example bench`: completed for both full-resolution fixtures and both fusion settings (`cref/thread-bench.log`).

**Phase C threading and invariance PASS.**

## Phase C - GPU fusion twin (Sol)
Source dossier: darktable 5.6.2 data/kernels/basecurve.cl (LUT and features, lines 33-125, blur/expand/reduce 129-201, detail/weight and accumulation 204-267, normalize/reconstruct/finalize 270-314); CPU port src/lib.rs:654-705 curve and exposure factor, 709-873 features and exact blur, 896-1073 pyramid scheduling and reconstruction. The GPU retains CPU-committed LUTs and UCRT exposure factors; precise SPIR-V uses the Filmic NoContraction builder, with WGSL fallback. Reduction filters retained even samples only; expansion skips inserted zero sites and accumulates nonzero taps in source order. CPU arithmetic is untouched.

The graph setter and standalone evaluator both support fusion and use the same command encoder. `set_basecurve_with_scale` / `eval_basecurve_with_scale` also carry ROI and input scale into the CPU radius rule, including the `fusion-scale` fixtures; the old entry points default to 1:1. The graph key now includes LUT contents, extrapolation coefficients, bracket count, stops, bias and radius. Workspace is cached by geometry, included in auxiliary memory reporting and released on resize, fusion off or idle reclamation. Stage timestamps span first curve dispatch through final alpha restoration.

Initial numerical investigation: native GPU division and pow yielded max abs 4.005432129e-5. Refining curve ratio, saturation and reconstruction quotient with an explicit FMA residual reduced the measured aggregate to 1.382827759e-5. A diagnostic f64 quotient experiment gave identical results; a high-precision pow experiment reduced the synthetic norm-4/fusion-2 error from 1.382827759e-5 to 2.384185791e-7 but moved the aggregate to 1.680850983e-5 on the three-exposure four-stop case. The simpler refined quotient/native pow path was retained. The feature bit-exponential has quantized steps, so even a small GPU curve/quotient difference can alter a weight and propagate through all the pyramids. The weight magnitude uses the left-associated RGB square sum rather than emulating the CPU's 32 logical partitions. Proposed fusion-only absolute ceiling: 2e-5, retaining an exact alpha gate and finite nonnegative RGB. ULP is diagnostic because reconstruction cancellation near zero produces high ULP distances from small absolute differences. The previously established basecurve fusion-off `p417_ceiling` calls are unchanged. The 1e-5 trial was a preliminary investigation of a new gate, and never an established basecurve ceiling.

First full-resolution timing with final quotient refinement (RTX 4090 Vulkan, GPU timestamps, one warm-up and five timed runs): Leica 13.849 ms fusion=1 / 19.446 ms fusion=2; Nikon 14.053 ms fusion=1 / 19.791 ms fusion=2. The timing harness alternates bias between 1.0 and its adjacent lower f32 to dirty the stage for each run. The three-exposure Leica run is comfortably within the darktable target of 152 ms (7.82x faster by p50). `gpu_bench` was updated with a fusion=2 line using the darktable neutral preset but is not executed here.

### Final numerical gate (RTX 4090, Vulkan)

All 32 exposure-fusion fixtures ran with their recorded ROI scales and input scales. The CPU comparison uses the unchanged committed port, including the fixture-specific pyramid radius. Absolute and ULP errors below cover RGB, with bit-exact alpha asserted independently on every fixture.

| Fixture | Max abs | Max ULP |
|---|---:|---:|
| `leica_m10__norm-1-fusion-1_full` | 1.430511475e-6 | 163840 |
| `nikon_z6_2__norm-1-fusion-1_full` | 9.536743164e-7 | 16777216 |
| `synthetic__fusion-1-bias--1-stops-0.01` | 3.457069397e-6 | 1536 |
| `synthetic__fusion-1-bias--1-stops-4` | 1.430511475e-6 | 114176 |
| `synthetic__fusion-1-bias-0-stops-0.01` | 5.006790161e-6 | 2048 |
| `synthetic__fusion-1-bias-0-stops-4` | 1.370906830e-5 | 5632 |
| `synthetic__fusion-1-bias-1-stops-0.01` | 4.768371582e-6 | 2752 |
| `synthetic__fusion-1-bias-1-stops-4` | 3.814697266e-6 | 20480 |
| `synthetic__fusion-2-bias--1-stops-0.01` | 4.529953003e-6 | 1920 |
| `synthetic__fusion-2-bias--1-stops-4` | 1.013278961e-6 | 18432 |
| `synthetic__fusion-2-bias-0-stops-0.01` | 3.099441528e-6 | 1280 |
| `synthetic__fusion-2-bias-0-stops-4` | 2.861022949e-6 | 5120 |
| `synthetic__fusion-2-bias-1-stops-0.01` | 3.278255463e-6 | 1152 |
| `synthetic__fusion-2-bias-1-stops-4` | 1.311302185e-5 | 144 |
| `synthetic__fusion-scale-0.125` | 2.622604370e-6 | 11264 |
| `synthetic__fusion-scale-0.5` | 7.390975952e-6 | 622592 |
| `synthetic__fusion-scale-1` | 7.390975952e-6 | 622592 |
| `synthetic__norm-0-fusion-1` | 3.099441528e-6 | 49152 |
| `synthetic__norm-0-fusion-2` | 2.503395081e-6 | 102400 |
| `synthetic__norm-1-fusion-1` | 7.748603821e-6 | 49152 |
| `synthetic__norm-1-fusion-2` | 7.390975952e-6 | 622592 |
| `synthetic__norm-2-fusion-1` | 9.059906006e-6 | 114688 |
| `synthetic__norm-2-fusion-2` | 4.291534424e-6 | 12288 |
| `synthetic__norm-3-fusion-1` | 5.006790161e-6 | 32768 |
| `synthetic__norm-3-fusion-2` | 3.099441528e-6 | 16384 |
| `synthetic__norm-4-fusion-1` | 3.457069397e-6 | 8192 |
| `synthetic__norm-4-fusion-2` | 1.382827759e-5 | 10240 |
| `synthetic__norm-5-fusion-1` | 3.665685654e-6 | 98304 |
| `synthetic__norm-5-fusion-2` | 4.529953003e-6 | 37888 |
| `synthetic__norm-6-fusion-1` | 3.278255463e-6 | 57344 |
| `synthetic__norm-6-fusion-2` | 4.172325134e-6 | 16384 |
| `synthetic__small-fusion-7x7` | 9.536743164e-7 | 1536 |
| **Aggregate** | **1.382827759e-5** | **16777216** |

The absolute worst is `synthetic__norm-4-fusion-2`, and the ULP worst is the Nikon full-resolution fixture. All 32 pass the proposed 2e-5 ceiling. Both existing fusion-off comparisons (CPU and darktable) retain their original aggregate values: max abs 3.051757812e-4, p99.9 7.629394531e-5, max dE x100 3.693996966e-1, p99.9 dE x100 0. The graph regression passes bitwise GPU graph versus standalone comparison after changing fusion count, stops, bias and scale, including transitions between fusion on and off.

### Final full-resolution timing

`cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe --test gpu_twin basecurve_fixture_timing -- --ignored --nocapture` (exit 0). One warm-up, five measured GPU stage durations per configuration, captured fixture curve, stops 1.0, bias 1.0 alternating with the adjacent smaller f32. Fusion=2 gives three bracket exposures, corresponding to the darktable timing's exposure count. The neutral preset for an exact parameter-matched measurement is in `gpu_bench` for Opus. The full-resolution fixture curve differs from that preset.

| Fixture | Fusion | p50 ms | Min ms | Sorted samples ms |
|---|---:|---:|---:|---|
| `leica_m10__norm-1-fusion-1_full` | 1 | 13.799 | 13.069 | 13.069, 13.781, 13.799, 13.978, 13.984 |
| `leica_m10__norm-1-fusion-1_full` | 2 | 19.523 | 19.380 | 19.380, 19.425, 19.523, 19.535, 20.272 |
| `nikon_z6_2__norm-1-fusion-1_full` | 1 | 14.179 | 13.472 | 13.472, 13.474, 14.179, 14.184, 14.217 |
| `nikon_z6_2__norm-1-fusion-1_full` | 2 | 20.084 | 19.882 | 19.882, 19.898, 20.084, 20.755, 20.790 |

The M10 three-exposure p50 is 19.523 ms (target <=152 ms), about 7.79x below the darktable timing figure. GPU timings include all fusion stages and alpha restoration, with resident input and output. The fallback WGSL path is provided by the same builder used by Filmic; the measured ceiling and speed are specifically for the RTX 4090 Vulkan run.

`cargo check --offline --manifest-path luminexis/Cargo.toml -p lx-pipe --examples` passed. The `gpu_bench` example was built by the suite and was not executed, as requested.

### Acceptance

Final `cargo test --offline --release --manifest-path luminexis/Cargo.toml -p lx-pipe -- --test-threads=1 --nocapture` exited 0. All 42 executed tests passed (21 unit, 3 Filmic, 16 GPU twin, 2 live); two explicitly ignored timing tests were listed. The new Base curve timing test was run separately and passed. All four corpus-copy SHA-256 hashes were unchanged across the final timing and suite. The live tests independently checked original Nikon and Leica file hashes and directory contents before/after. No original or fixture was edited.

Full logs are local build artifacts in `luminexis/target/basecurve-gpu-final-suite.log` and `luminexis/target/basecurve-gpu-timing-final.log`. The CPU port was left untouched and existing ceilings were retained. No git operations, GUI windows or `gpu_bench` execution were used.

**Phase C GPU fusion twin PASS on the measured device, with a proposed fusion-only 2e-5 absolute ceiling.** The Opus `gpu_bench` timing against the exact darktable neutral preset remains for the owner-side run.

## Opus verification (2026-12-19) — P4-66 PASS

Fusion ceiling 2e-5 absolute approved (tighter than the fusion-off 3.05e-4; error source stated). `cargo test -p lx-pipe
--release --offline -- --test-threads=1`: 42/42 (+2 ignored timing harnesses). gpu_bench stage GPU p50, full res,
basecurve fusion=2: M10 19.652 ms, D750 20.034, Z6 II 20.124, R6 16.738 (darktable OpenCL M10 152 ms).
