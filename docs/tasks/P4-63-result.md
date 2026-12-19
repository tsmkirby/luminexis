# P4-63 result

## Phase A (Luna high)

### Capture

- Captured: **30/30** plan cases to `ports/fixtures/rgbcurve/p463/`; one cold worker process per case. All three OpenCL plan cases and the `special-inputs` CPU-isolated diagnostic captured successfully. No cases failed or were skipped during capture.
- Cases: `defaults`, `cubic-offset-endpoints`, `catmull-rom-offset-endpoints`, `monotone-offset-endpoints`, `short-last-anchor-opencl`, `manual-channel-pivots`, `manual-channel-pivots-opencl`, `linked-none`, `linked-luminance`, `linked-max`, `linked-average`, `linked-sum`, `linked-norm`, `linked-power`, `norm-opencl`, `profileless-luminance`, `profileless-compensation`, `luminance-linear-rec-2020`, `compensation-linear-rec-2020`, `luminance-linear-rec-709`, `compensation-linear-rec-709`, `luminance-srgb`, `compensation-srgb`, `monotone-plateau-near-flat`, `clipping-zero-tail`, `clipping-flat-white`, `twenty-knots`, `special-inputs`, `roi-base`, `roi-offset-scale`.
- Original source: `spikes/s3_oracle/fixtures/leica_m10.dng`, SHA-256 before and after capture: `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e` (unchanged). Each capture metadata file records the same source hash; the runner checked it before and after every worker.
- Struct assertions passed in `p463`: `ParamsV1` size 516; offsets `counts=480`, `types=492`, `autoscale=504`, `compensate_middle_grey=508`, `preserve_colors=512`. `PieceV1` size `0xc0458`, alignment 8; offsets `params=0xc0000`, `curves=0xc0208`, `unbounded_coeffs=0xc0220`, `changed=0xc0244`, `profile_type=0xc0250`, `filename=0xc0254`. These match `tools/module_oracle/c/p460_layout_check.c`.
- Capture command: `cargo run --release --offline --bin p463 -- --threads 1` from `tools/module_oracle`; completed successfully.

### Gate definitions

- **Gate 1:** bit-pattern-first, tolerance 0 over the three committed exponent triplets and all three channel LUTs (captured `uint16` samples converted to `sample / 65536`). Lanes flatten the 9 exponent values followed by three 65,536-entry LUTs.
- **Gate 2:** bit-pattern-first, tolerance 0 over captured CPU pixels with captured work-profile matrices/TRCs. `worst lane` is flattened RGBA (`pixel * 4 + channel`).
- Gate 1 has no case skips. Gate 2 skips `manual-channel-pivots-opencl`, `norm-opencl`, and `short-last-anchor-opencl` (OpenCL reference), `special-inputs` (non-finite diagnostic), plus `profileless-luminance` and `profileless-compensation` (unsupported by the port API). Gate 2 compared 24 CPU cases.

### Gate 1 residuals

Both release/offline runs produced identical rows (`LX_THREADS=1` and unset).

| Case | Max abs (threads=1) | Differing lanes (threads=1) | Worst lane (threads=1) | Max abs (unset) | Differing lanes (unset) | Worst lane (unset) |
|---|---:|---:|---:|---:|---:|---:|
| catmull-rom-offset-endpoints | 1.525878906e-5 | 61 | 12009 | 1.525878906e-5 | 61 | 12009 |
| clipping-flat-white | 1.525878906e-5 | 44 | 4518 | 1.525878906e-5 | 44 | 4518 |
| clipping-zero-tail | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| compensation-linear-rec-2020 | 6.771087646e-5 | 47787 | 2 | 6.771087646e-5 | 47787 | 2 |
| compensation-linear-rec-709 | 6.753206253e-5 | 47690 | 2 | 6.753206253e-5 | 47690 | 2 |
| compensation-srgb | 4.422618151e-1 | 65551 | 0 | 4.422618151e-1 | 65551 | 0 |
| cubic-offset-endpoints | 1.525878906e-5 | 37 | 9604 | 1.525878906e-5 | 37 | 9604 |
| defaults | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| linked-average | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| linked-luminance | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| linked-max | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| linked-none | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| linked-norm | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| linked-power | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| linked-sum | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| luminance-linear-rec-2020 | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| luminance-linear-rec-709 | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| luminance-srgb | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| manual-channel-pivots | 1.525878906e-5 | 185 | 4246 | 1.525878906e-5 | 185 | 4246 |
| manual-channel-pivots-opencl | 1.525878906e-5 | 185 | 4246 | 1.525878906e-5 | 185 | 4246 |
| monotone-offset-endpoints | 1.525878906e-5 | 77 | 11403 | 1.525878906e-5 | 77 | 11403 |
| monotone-plateau-near-flat | 1.525878906e-5 | 37 | 47268 | 1.525878906e-5 | 37 | 47268 |
| norm-opencl | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| profileless-compensation | 2.905120850e-1 | 65548 | 25210 | 2.905120850e-1 | 65548 | 25210 |
| profileless-luminance | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| roi-base | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| roi-offset-scale | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| short-last-anchor-opencl | 1.525878906e-5 | 77 | 11403 | 1.525878906e-5 | 77 | 11403 |
| special-inputs | 1.525878906e-5 | 79 | 11427 | 1.525878906e-5 | 79 | 11427 |
| twenty-knots | 1.525878906e-5 | 6 | 34460 | 1.525878906e-5 | 6 | 34460 |

### Gate 2 residuals

Both release/offline runs produced identical rows (`LX_THREADS=1` and unset).

| Case | Max abs (threads=1) | Differing lanes (threads=1) | Worst lane (threads=1) | Max abs (unset) | Differing lanes (unset) | Worst lane (unset) |
|---|---:|---:|---:|---:|---:|---:|
| catmull-rom-offset-endpoints | 5.722045898e-6 | 9 | 82 | 5.722045898e-6 | 9 | 82 |
| clipping-flat-white | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| clipping-zero-tail | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| compensation-linear-rec-2020 | 6.246566772e-4 | 54 | 82 | 6.246566772e-4 | 54 | 82 |
| compensation-linear-rec-709 | 6.227493286e-4 | 51 | 82 | 6.227493286e-4 | 51 | 82 |
| compensation-srgb | 7.716271281e-1 | 63 | 12 | 7.716271281e-1 | 63 | 12 |
| cubic-offset-endpoints | 7.629394531e-6 | 3 | 82 | 7.629394531e-6 | 3 | 82 |
| defaults | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| linked-average | 2.384185791e-7 | 5 | 26 | 2.384185791e-7 | 5 | 26 |
| linked-luminance | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| linked-max | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| linked-none | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| linked-norm | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| linked-power | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| linked-sum | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| luminance-linear-rec-2020 | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| luminance-linear-rec-709 | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| luminance-srgb | 1.549720764e-5 | 6 | 14 | 1.549720764e-5 | 6 | 14 |
| manual-channel-pivots | 4.768371582e-6 | 4 | 85 | 4.768371582e-6 | 4 | 85 |
| monotone-offset-endpoints | 3.814697266e-6 | 6 | 82 | 3.814697266e-6 | 6 | 82 |
| monotone-plateau-near-flat | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| roi-base | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| roi-offset-scale | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |
| twenty-knots | 0.000000000e0 | 0 | 0 | 0.000000000e0 | 0 | 0 |

### Test run outcome

| Command | Result |
|---|---|
| `LX_THREADS=1 cargo test --release --offline -- --nocapture --test-threads=1` | **Failed**, 0 passed / 3 failed: Gate 1, Gate 2, and retained `fixture_cases_match_darktable` 1e-5 test. |
| `LX_THREADS` unset, same command | **Failed**, 0 passed / 3 failed; same failures and identical Gate 1/Gate 2 rows. |

Run logs: [threads=1](../../tools/module_oracle/work/p463-threads1.log) and [threads unset](../../tools/module_oracle/work/p463-threads-default.log). No port implementation or tolerance was changed. No Git commands were run.

The capture and both gates are in place. The mismatches remain for Phase B investigation; this Phase A did not modify the port.

## Phase B (Sol)

Rebuilt the shipped introspection_rgbcurve and curve_tools translation units with their compile_commands.json flags. Both .text sections match their shipped objects byte for byte (44544 bytes, SHA-256 9c046a69a7d779b95913a35797a3ae0119095cbc6381827fb4d6e8ead7f22f15; 5888 bytes, SHA-256 109f502f075a6a3e5b022b564f68efc41bdb08a5d810a55f23a363359880e99a). The reproducible build and GIMPLE are under ports/lx-op-rgbcurve/cref. Transcribed curve_tools.gimple lines 120-160, 265-306, 1140-1180, 1921-1938, 2940-2945 and rgbcurve GIMPLE lines 2570-2572, 5526-5642, 6510-6645. Profile-aware commit now consumes captured output TRCs and omits compensation for absent profiles. Tests retain bit-pattern equality.


### Shipped C replay and validated trace

`cref/build.py` rebuilds both original objects with the recorded CMake commands, hashes their `.text` sections, links the original RGB curve TU, and builds a trace TU that exports the actual compensated anchors. `cref/driver.c` reconstructs the profile, transposed matrices, input/output TRCs and parameters from each p463 piece, calls `init_pipe`, `commit_params` and `process` under MXCSR 0x9fc0, and serializes pixels, nine exponent floats and three 65,536-code LUTs. The trace also serializes active anchors. The build uses the shipped libdarktable curve helper; its separately rebuilt `.text` matches the original.

Validation (`cref/validation.log`): 26/26 CPU cases byte-identical for pixels and committed data in both the uninstrumented and traced DLLs. All 26 active-anchor traces match the serialized capture anchors byte for byte. OpenCL cases and `special-inputs` retain their diagnostic status for pixel replay. No source build-tree files or captures were edited.

### Parity iteration

- `curve_tools.gimple:120-160,265-306,1921-1938,2940-2945`: use f64 Hermite basis arithmetic, the emitted grouped tangent/end-point sum, f64 cubic coefficients and nested evaluation, outer-anchor difference for the spline diagonal, and f64 addition of the half-code before integer truncation. Endpoint samples pass through the uint16 conversion. `curve_tools.gimple:1140-1180` emits `(3*delta)*alpha/sqrt(tau)` with the inclusive final limiter iteration and the source epsilon 2*FLT_MIN.
- `introspection_rgbcurve.gimple:5526-5642,5762-5813`: use the captured matrix_out, D50 Z=0.8249, emitted reciprocal Lab factors and profile output TRC. Input/profile TRC interpolation uses the emitted `t + (1-ft)` association (GIMPLE 3010-3085), per-channel linear sentinels and actual sample length. Average norm uses multiplication by 1/3 (2570-2572). The source CPU last-anchor cutoff remains strict `< 1/coeff[0]` (`rgbcurve.c:1890-1934`).
- First release run (`cref/step1.log`): Gate 2 passed all 24 then-supported CPU cases. Gate 1 had a single residual at `clipping-flat-white`, lane 2, with zero absolute difference. The capture stores exponent bits `0x80000000` (-0). The shipped unrolled exponent fit assigns its first valid indexed term directly (GIMPLE 6525-6527, 6533-6536), instead of adding it to positive zero. Preserve that signed zero and multiply by the emitted reciprocal ratios. No comparator change was needed.
- The retained legacy fixture test exposed a different default Rec.2020 matrix. The p463 default snapshot stores Y `[0.27904054522514343, 0.6753473281860352, 0.04561210051178932]`, with corresponding captured input/output colorants, while the old profile used rounded ICC colorants. Replacing both default matrices with the captured f32 values eliminated every legacy residual (`cref/step2.log`). All 30 legacy cases now report max and mean absolute residual zero.
- Added `commit_curves_with_profile` and `process_with_profile` so absent profiles bypass compensation and use the source camera luminance (GIMPLE 2774-2780). Existing default commit and explicit-profile process entry points remain available. Gate 1 uses the captured profile including both TRC directions. Gate 2 now also compares both previously skipped profileless cases; both are bit-identical.

### Final verification

Both commands completed with exit status 0, with the original tolerance and bit-pattern-first comparator. The entire retained test suite passes (3 tests, 0 failures in each mode).

| Gate | LX_THREADS=1 | LX_THREADS unset |
|---|---|---|
| Gate 1 (30 snapshots, 9 exponent + 196,608 LUT lanes each) | 30/30, zero differing bits | 30/30, zero differing bits |
| Gate 2 (26 CPU pixel cases, RGBA) | 26/26, zero differing bits | 26/26, zero differing bits |
| Retained legacy 1e-5 fixture test | 30/30, max absolute residual 0 | 30/30, max absolute residual 0 |

Commands: `cargo test --release --offline -- --nocapture --test-threads=1` from `ports/lx-op-rgbcurve`, first with `LX_THREADS=1`, then with it unset. Logs: `cref/gates-single.log`, `cref/gates-default.log`. Each contains all 56 zero-residual gate rows. Original Leica DNG SHA-256 verified against Phase A after the investigation: `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`. No Git commands were run.

### Decision items and Phase C handoff

- CPU parity is achieved. The existing `special-inputs` pixel diagnostic contains four non-finite input lanes and three non-finite output lanes. Its committed data passes Gate 1. The planned Gate 2 finite-CPU comparison retains this exclusion; a portable policy for non-finite and out-of-range C casts is an owner decision if this diagnostic is to become a pixel gate.
- `CurveType` keeps the existing port-local public discriminants for compatibility. Source/history codes are decoded explicitly in the gate parser. If raw numeric interchange is desired, the public enum migration needs an API decision (source `curve_tools.h:27-33` differs for every tag). The tests exercise all three correct algorithms.
- The three OpenCL pixel captures remain for Phase C. The short-last-anchor capture specifically exercises CPU cutoff at the fitted pivot versus the OpenCL helper cutoff at 1 (`rgbcurve.c:1904-1934`, `kernels/color_conversion.h:46-132`). GPU twin re-gating and timing belong to Phase C; its `store_rgb` caller should use the profile-aware commit entry point when re-gated. No CPU tolerance exception or pending arithmetic decision is required for either gate.

### Opus decisions (2026-12-19)
1. **`special-inputs` non-finite lanes:** the exclusion is accepted, matching the AgX precedent: darktable's own
   behaviour there is undefined (C casts of non-finite or out-of-range values). Gate 1 covers the case. Record it in
   the dossier as undefined-in-darktable.
2. **`CurveType` discriminants:** keep the port-local public enum. History is decoded through the parser, so no raw
   numeric interchange is needed.
3. **OpenCL cutoff difference** (`rgbcurve.c:1904-1934` vs `color_conversion.h`): the **CPU path is the reference**.
   Our GPU twin follows the CPU semantics (cutoff at the fitted pivot), not darktable's OpenCL helper. The OpenCL
   captures are reported for information only.

## Phase C (Luna high)

### Thread invariance

Added `serial_and_banded_processing_are_bit_exact` in `ports/lx-op-rgbcurve/src/lib.rs`. It compares the serial one-band result with the normal `lx-par` processing over 3,111 pixels, which exceeds the 1,024-pixel band threshold and exercises global source indexing across bands. Exact f32 bit patterns matched in both modes:

| Mode | Result |
|---|---|
| `LX_THREADS=1` | 1 passed |
| `LX_THREADS` unset (pooled; 32 workers reported) | 1 passed |

The pixel Gate 2 harness was not run in Phase C; Phase B recorded all 26 CPU cases bit-exact in both modes.

### GPU twin re-gate

`cargo test -p lx-pipe --test gpu_twin --offline -- --test-threads=1 rgbcurve` from `luminexis/`: **passed**, 1 test, 0 failures. The test compares against the exact CPU port and retains its approved P4-17 ceiling. No WGSL change was required. The CPU strict fitted-pivot cutoff is preserved; the OpenCL short-last-anchor capture remains informational per Opus decision 3.

### Timing

CPU timings used the existing `ports/lx-op-rgbcurve/examples/bench.rs`, release/offline, at 5976x3984 (one warmup, five measured runs):

| Kernel mode | Workers | p50 | Min |
|---|---:|---:|---:|
| Single (`LX_THREADS=1`) | 1 | 126.76 ms | 120.95 ms |
| Pooled (`LX_THREADS` unset) | 32 | 25.69 ms | 24.14 ms |

`docs/bench/BASELINE.md` has no per-module rgbcurve row. Its nearest M10 references are the whole darktable pipe (274 ms OpenCL, 344 ms CPU at full resolution; 104 ms OpenCL at 1600), which are not stage-equivalent to these CPU-kernel timings.

The requested `cargo run -p lx-pipe --release --offline --example gpu_bench` from `luminexis/` was attempted. It detected the RTX 4090/Vulkan adapter, then exited 101 before producing Fit 1600 or full stage timings: darktable `dtb_load` failed importing `C:\Users\tsmki\AppData\Local\Temp\lx-pipe-p414-bench\cache\lx-imports\1\d750.nef`. Per the stop-at-first-failure instruction, Phase C stopped at this benchmark failure; GPU stage p50 is unavailable. No tolerance was changed and no git commands were run.

### Opus: GPU timing (2026-12-19)
`gpu_bench` failed in Phase C only because a stale darktable library was left in the benchmark's temp scratch
(`%TEMP%/lx-pipe-p414-bench`). After clearing it, the rgbcurve GPU stage p50 was **0.024–0.030 ms at Fit 1600 and
0.827–0.834 ms at full resolution** across the corpus frames. **rgbcurve is at parity.**
