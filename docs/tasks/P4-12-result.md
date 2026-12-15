# P4-12 — Multithread the ported kernels

Status: done. Measured 2026-12-14 on the baseline machine (i9-13900K, 24C/32T, RTX 4090). darktable columns are copied from `docs/bench/BASELINE.md` (darktable-cli 5.6.2, M10 5976×3984, `-d perf`). Our columns are release benches, 1 warmup + 5 timed runs, nearest-rank p50. The pool reports 32 workers (`LX_THREADS` unset). No tolerance was changed and no test was deleted. `lx-app` and `spikes/` were not touched.

## Table B — full resolution (M10 5976×3984, ms)

| module | dt OpenCL on p50/min | dt OpenCL off p50/min | dt best | our kernel p50/min | gap (ours ÷ dt best) |
|---|---:|---:|---:|---:|---:|
| exposure | 17 / 17 | 16 / 15 | 16 | 15.81 / 14.28 | 0.99 |
| sharpen | 50 / 48 | 58 / 56 | 50 | 23.87 / 23.11 | 0.48 |
| colorbalancergb | 18 / 18 | 355 / 351 | 18 | 434.35 / 426.91 | 24.1 |
| sigmoid | 16 / 16 | 70 / 69 | 16 | 73.04 / 62.84 | 4.57 |
| colorequal | 297 / 295 | 1607 / 1593 | 297 | not this task (P4-11) | n/m |
| colorin | 18 / 18 | 40 / 35 | 18 | no port | n/m |
| demosaic | 51 / 51 | 43 / 42 | 43 (CPU) | no port | n/m |
| highlights | 9 / 9 | 35 / 32 | 9 | no port | n/m |
| channelmixerrgb | 35 / 34 | 72 / 70 | 35 | no port | n/m |

Exposure and sharpen are now at or under darktable's best (OpenCL for sharpen, CPU for exposure). Sigmoid matches darktable's CPU wall (70 ms) and is 4.57× the OpenCL best. colorbalancergb is 1.22× darktable's CPU wall (355 ms) and 24.1× the OpenCL best (18 ms). The previous single-thread colorbalancergb figure was 6718 ms, 373× the OpenCL best.

At 1600×1066 (darktable `--hq false` from the baseline; our kernel on that size):

| module | dt OpenCL p50/min | dt CPU p50/min | dt best | our kernel p50/min | gap |
|---|---:|---:|---:|---:|---:|
| exposure | 2 / 2 | 1 / 1 | 1 | 0.45 / 0.39 | 0.45 |
| sharpen | 6 / 6 | 5 / 4 | 5 | 2.03 / 1.58 | 0.41 |
| colorbalancergb | 3 / 3 | 26 / 25 | 3 | 30.22 / 29.90 | 10.1 |
| sigmoid | — | — | — | 4.83 / 4.70 | n/m |

Kernels that are not in Table B, same harness, darktable has no row here:

| module | 1600×1066 p50/min | 5976×3984 p50/min |
|---|---:|---:|
| agx (defaults, Rec.2020) | 18.24 / 16.13 | 253.68 / 223.72 |
| rgbcurve (defaults) | 3.18 / 3.05 | 34.92 / 26.13 |
| basecurve (defaults, fusion off) | 1.25 / 1.10 | 20.27 / 19.10 |

## colorbalancergb

The 19× wall-clock gap in the baseline (6718 ms on one thread against 355 ms of darktable CPU wall, and 9.58 s of darktable CPU time) was the missing threads. Per CPU-second the single-thread kernel was already ahead of darktable (6718 / 9580 = 0.70).

A serial stage profile of one 5976×3984 frame (`saturation_global` 0.25, darktable UCS, the same settings as the baseline row):

| stage | ms |
|---|---:|
| `commit_params` (gamut LUT, once per call) | 0.79 |
| Yrg + grade | 3328.8 |
| perceptual (UCS) | 3996.7 |
| project back to RGB | 95.27 |
| pixel stages summed | 7420.8 |

The shipped `process` on that frame, `LX_THREADS=1`, was 7274 / 7129 ms (p50/min), measured in the same process after the parallel runs. With the 32-wide pool it is 434.35 / 426.91 ms. One full `process` performs 4 heap allocations. The pixel loop does not allocate, and the LUT is built once per call (0.79 ms), not once per pixel.

The remaining time is the per-pixel UCS chain. A sampled comparison of Rust `f32::powf` against UCRT `powf` on the UCS exponent was bit-identical and slightly faster in Rust, so swapping libm would not close the gap and would not keep results in general. The OpenCL path (18 ms) is the GPU twin's job. After threading, this CPU port is 1.22× darktable's CPU wall and 24.1× darktable's best.

## What stayed ordered

`ports/lx-par` splits independent pixels into row or tile bands. `LX_THREADS=1` is checked on every call and runs that same loop on the caller, including after the pool already exists. Any other value is capped at the logical CPU count and read once, because the rayon global pool cannot be resized.

These reductions stay in their original order:

- colorbalancergb's UCS gamut LUT sum (`ucs_22_build_gamut_lut`, 50×512 terms). darktable's OpenMP `reduction(+:)` would tree-add them and move ulps. The JzAzBz 92³ max-reduction is order-independent and is still a sequential loop; it is commit time, and the default path is UCS.
- basecurve exposure fusion walks exposures from coarse to fine in order. Pixels inside one exposure run together. Each 5-tap blur sum stays in tap order.
- sharpen's `red4` products and the vertical sum stay in their existing order, per pixel. Interior alpha is still left untouched.

Exposure, sigmoid, agx and rgbcurve have no cross-pixel reduction.

Hand-written SIMD is left for the GPU twins. Exposure's map is the per-lane `(in - black) * scale` of `DT_OMP_FOR_SIMD`, and Rust does not contract that into an FMA. Sharpen's `red4` already accumulates four lanes in the SSE2 order. colorbalancergb follows the DLL's scalar `powf`.

## Rayon inside the pipe thread

A swapped `process` is called from `develop/pixelpipe_hb.c` outside `DT_OMP_FOR`. Tiling's OpenMP regions only copy tile rows and join before `process`. The rayon workers run the kernel and join before the callback returns. They do not call back into darktable, so they do not enter an OpenMP region. The pool is capped at the logical CPU count.

`cargo test -p lx-pipe --release --test live -- --nocapture --test-threads=1` (from `luminexis/`, `LX_THREADS` unset): **ok, 2 passed**, 35.25 s. Every compared frame printed `rgb_bit_diffs=0` (preview, Fit 1600 export, and full export, exposure and sharpen, D750 and M10). Original hashes matched before and after. No deadlock.

1600 export, sharpen swapped, p50 of 5 (the lines the test prints):

| raw | stock p50 | swapped p50 |
|---|---:|---:|
| Nikon D750 | 177.5 ms | 184.6 ms |
| Leica M10 | 204.6 ms | 188.4 ms |

Baseline for the same lines was D750 167.2 vs 183.0 ms and M10 186.3 vs 207.1 ms. The whole export is still dominated by the rest of the pipe. On this run the M10 swapped export is the faster of the two.

## Tests

Release, `--test oracle -- --test-threads=1`, once with the pool and once with `LX_THREADS=1`. The two modes printed the same residuals.

| crate | pool | `LX_THREADS=1` |
|---|---|---|
| exposure | ok, `max_ulp=0` on every fixture (1.05 s) | ok (0.17 s) |
| sharpen | ok, `max_ulp=0` (2.48 s). Unit tests 7 passed | ok (1.75 s) |
| sigmoid | ok, 2 passed, `max_ulp=0` (0.78 s) | ok (0.42 s) |
| agx | ok, 2 passed, `max_ulp=0` (1.94 s) | ok (1.80 s) |
| rgbcurve | fail, pre-existing 1e-5 oracle (0.70 s) | same failure list |
| colorbalancergb | fail, pre-existing 1e-5 oracle (0.51 s) | same maxima and indices |
| basecurve | `pixel_oracle_is_bit_exact` fail; the other 4 tests ok, including `fusion_residual_table` (27.78 s) | same residual table (64.25 s) |

rgbcurve's assertion is still `max_abs <= 1e-5` and still fails. The failing set is identical in both thread modes (28 of 30 cases; both `p4_preserve_sum` cases stay under 1e-5). Several maxima sit on one LUT step (`1/65536 = 1.525878906e-5`). That is the existing port residual, unchanged by the split.

colorbalancergb's maxima and worst indices match `docs/tasks/P1-04-colorbalancergb-result.md`. leica c1 is `2.0980835e-5` at index 47950; leica c9 (JzAzBz) is `6.327629e-4` at index 59932; nikon c9 is `6.8593025e-4` at index 59641. Alpha error is 0.

basecurve's 19 residual lines match `docs/tasks/P4-10-result.md`, including `nikon_z6_2__norm-1-fusion-1_full` (`max_ulp=1`, 1 lane, pixel 7655796 channel 2) and `synthetic__norm-2-fusion-1` (`max_ulp=512`, 6 lanes). Alpha is 0 ulp. The undefined-LUT probe is unchanged.

Exposure unit tests: 4 passed. Live test: 2 passed, as above.
