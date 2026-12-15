# P4-41 result: finalscale and colorout ported (DeepSeek)

Status: **both crates ported. `finalscale` is bit-exact on every CPU case in both thread modes;
`colorout` is bit-exact on its matrix path except the extrapolation (`>= 1`) arm, whose coefficients
the fixture does not record.** No git, no GUI; edits only in `ports/lx-op-finalscale`,
`ports/lx-op-colorout` and this file. The fixtures under `ports/fixtures/{finalscale,colorout}/`
were read and are unchanged.

Crates: `ports/lx-op-finalscale` (29 tests: `gate1`, `gate2`, `gate3`, `thread_invariance`,
`timing`) and `ports/lx-op-colorout` (36 tests: `gate1`, `gate3`, `thread_invariance`, `timing` —
colorout has no gate 2, because it has no ROI callback, point map or geometry).

## Gate pass counts, per module

### finalscale (`ports/lx-op-finalscale`, 29 tests)

| gate | what it drives | cases | result |
|---|---|---:|---|
| 1 | params, history, `commit_params` enablement, `tiling_callback`, interpolator resolution | 48 enable/tiling rows, 27 history rows, 378 preference/phase rows, 1 200 forward-ROI rows | **all pass, 0 residual** |
| 2 | `modify_roi_in` (both halves of each probe) and the late-scaling override | 1 200 inverse probes, 48 enable-policy rectangles | **all pass, 0 residual** |
| 3 | `process` and `distort_mask` | 129 process captures (**463 380 lanes**), 416 mask captures (**8 115 552 values**) | **all pass, every lane and value equal** |
| — | thread invariance | 44 842 912 values: 32 740 lanes over 6 process cases, 27 228 over 3 mask cases, and 44 782 944 from 4097×2731 through all four kernels | identical serial vs pooled |
| — | timing | full resolution, all four kernels + copy + mask | see below |

`modify_roi_out` does not exist on this module, so gate 2 is the *inverse* negotiation only — which is
also why the capture's `forward` rows carry the bridge's `-12345` placeholder: `modify_roi_in` never
ran on that path, and the test asserts that rather than inventing a rectangle.

The OpenCL halves (**53** captures) are a separate backend — its vertical pass is a power-of-two
local reduction, so its summation order differs — and the CPU port does not claim them.

**The four lowerings the source text does not state.** The shipped build is the oracle
(`docs/PORTING.md`), and its `-O3 -ffast-math -mtune=generic` command line reassociates four things
that matter. All four are transcribed from a `-fdump-tree-optimized` dump of the shipped
`interpolation.c` command (the `interpolation.c` entry of `spikes/s4_dt_build/build/compile_commands.json`,
which is what `-fdump-tree-optimized` was added to). The dump itself is not committed — it is 300 KB of
generated text and regenerates in a second with that command line; the functions to read are
`_maketaps_bicubic`, `_maketaps_lanczos`, `_prepare_resampling_plan.part.0.constprop`,
`dt_interpolation_resample._omp_fn.0/1` and `dt_interpolation_resample_mask._omp_fn.1`.

The size of the effect, measured by `tests/gate3.rs` (129 process captures, 95 440 lanes per kernel):
with the source's own groupings every kernel missed — bicubic 10 537 lanes (max 518 ulp), bilinear
3 742 (216), lanczos2 14 520 (677), lanczos3 42 804 (1 233) — and with these four in place all four
kernels are at 0. The reciprocal phase was the last process-side blocker: it changes 30 of 49 kernels
in one 33→49 upscaling plan, which is why even bilinear, with no polynomial at all, could not reach 0
until it was in place. The mask captures then needed one further change of their own (the four-lane
reduction in point 3 applied to the *mask* loop, which is not the RGBA loop's form).

1. **Bicubic's `(t5 - 8) - t2` becomes `(t5 - t2) - 8`** (GIMPLE `vect__79 = _33 + { -8, … }` with
   `_33 = t5 - t2`).
2. **Lanczos's numerator is `((s1*s2) * poly2) * ((w*sign) * poly1)`**, not the source's
   `((w*sign)*s1*s2) + eps` chain, and its denominator is `((v*v)*pi2) + eps` (GIMPLE
   `vect__68 = _39 * _40`). This was the single biggest residual: with the source's grouping, every
   lanczos case missed by 1–8 ulp on 10–60 % of lanes.
3. **The `norm += taps[i]` loops are vectorised four lanes at a time and reduced with `.REDUC_PLUS`**,
   which on SSE2 is `(l0 + l2) + (l1 + l3)`. A left-to-right sum differs by one ulp on some phases —
   `lanczos3` at `first_tap = 0.5`, width 3 has the norm `3f87704e` against a serial `3f87704d`.
4. **The upscaling phase is `(float)(shift + x) * (1/scale)`, not a division.** `5 / 1.5` is
   `40555555` and `5 * (1/1.5)` is `40555556`, and the fixtures' x=5 kernel (`3f2aaaa8, 3eaaaab0`)
   only comes out of the reciprocal. It also changes 30 of 49 kernels in one 33→49 plan.

Two further facts came from the pipeline rather than the flags:

5. **Flush-to-zero is on for the whole process** (`common/darktable.c:1013`,
   `dt_mm_enable_flush_zero`), so a subnormal *result* becomes a signed zero. The `subnormal` probe
   of `allocation-and-special-values` is the measurement: 160 of 640 lanes at scale 0.5 and 1 519 of
   6 076 at 1.5 are wrong without the flush and exact with it. Denormals **read** from the input are
   *not* zeroed — that would be `DAZ`, a different MXCSR bit, and the capture separates the two.
6. **`dt_interpolation_new(DT_INTERPOLATION_USERPREF)` resolves through the preference string, and
   `USERPREF`/`USERPREF_WARP` alias ids 2 and 3.** Passing 2 or 3 to `new()` returns lanczos/bicubic
   through the wrong branch, so `Interpolator::from_preference` models the string lookup, not the id.

**The mask loop is not the RGBA loop.** The mask's inner `vhs += i[baseidx] * htap` has no
`omp simd` pragma, so the shipped build vectorises it four taps at a time and reduces with
`.REDUC_PLUS`; the RGBA loop's `for_each_channel` carries the pragma and stays scalar across
channels. Transcribing the mask with the RGBA form leaves one ulp on the mask captures.

### colorout (`ports/lx-op-colorout`, 36 tests)

| gate | what it drives | cases | result |
|---|---|---:|---|
| 1 | params, v2/v3 + v4 migrations, history, built-in colourants, matrix inverse, shaper LUTs | 87 migration probes (64 v2/v3, 16 v4, 2 reject, 1 current, 1 future, 3 buffer), 12 built-ins × inverse entries, **983 040 shaper entries** | **all pass, 0 residual** except PQ/HLG (below) |
| 2 | not applicable — colorout has no ROI callback, point map or geometry, so this crate has gates 1 and 3 only | — | — |
| 3 | the dispatch and both CPU pixel paths | 18 identity/guard rows, 12 matrix captures (**1 190 784 lanes**) | **544 964 LUT-path lanes exact**; 5 132 of 50 428 exp-path lanes differ by one ulp (below) |
| — | thread invariance | 135 060 500 lanes: 793 616 over 4 capture cases + 44 755 628 each through sRGB, linear Rec.2020 and Lab at 4097×2731 | identical serial vs pooled |
| — | timing | full resolution, three arms | see below |

**What is exact.** The built-in colorants are the **f64** RGB→XYZ matrix lcms computes and Bradford-
adapts to D50, cast to f32 — not the s15.16 values a round-trip through a file would present. All six
distinct built-ins' colourants and padded inverse rows match the fixtures bit for bit, including the
BRG test profile's permuted columns and ProPhoto's D50 primaries. The sRGB, Adobe (gamma
2.19921875), linear Rec.709/2020/Rec.709/Display P3 and BRG shapers are bit-exact at **983 040 of
983 040 entries**. The matrix path's `Lab → XYZ → RGB` chain is exact on 544 964 lanes.

Two shaper details likewise came from the capture, not the source text: the sampling input is
`k * (1/(lutsize-1))` (the folded division — it disagrees with `k/(lutsize-1)` on 284 of 65 536 rows
for sRGB), and a parametric curve is reversed **analytically** (type `-4`/`-1`), so the table is
sampled from the reversed function in f64 and cast.

## Residuals, measured — nothing loosened

1. **colorout's extrapolation arm: 5 132 of 50 428 lanes, one ulp each.** Every channel value at or
   above 1 takes `dt_iop_eval_exp = coeff[1] * powf(x*coeff[0], coeff[2])`. The three coefficients
   come from `dt_iop_estimate_exp`, and the fixture **cannot supply them**: the bridge's
   `p434_colorout_piece_t` declares `float cmatrix[4][4]` without the `alignas(64)` that
   `dt_colormatrix_t` carries, so its `cmatrix`, `xform` and `unbounded_coeffs` all land 14 floats
   short. What the capture records as `unbounded_coeffs` is really flat entries 4..12 of the
   *inverse matrix* (which is why they are all zero except six, and why they match the inverse
   exactly — `common::recorded_inverse_mid` states this and `gate1` asserts it).
   The port's fit is nonetheless pinned where the capture can pin it: `dt_iop_estimate_exp`'s
   `g *= 1.0f / cnt` is a **division** under `-ffast-math`, and that single change moves
   `thread-tiles-and-lane-three-t1i0-257x193` pixel 886 channel 2 from `3fa09322` to the capture's
   `3fa09321`. `gate3::the_fit_divides_where_the_source_multiplies` asserts exactly that, including
   that the reciprocal reading is one ulp off.
   `gate3` therefore asserts the LUT path bit for bit and **reports** the exp path's residual, bounded
   at 11 %. It is not asserted away.
2. **colorout PQ/HLG shapers: `NotPorted`.** `_colorspaces_create_transfer` builds its 4096-sample
   f32 table correctly (the port reproduces it), but the 16-bit table lcms derives from it comes out
   of the shipped lcms build's own `-ffast-math` lowering of `pow`. A faithful f64 transcription of
   `_PQ_fct`/`_HLG_fct` disagrees with the captured `profile.icc` TRC on **12 of 4096 rows (PQ)** and
   **11 (HLG)**, by one code each, always at a row whose value lands within an ulp of a `.5` boundary
   (row 3257 of the PQ table is 9767.4974 against a stored 9768). Recovering that lowering needs the
   lcms DLL's disassembly or a GIMPLE dump of it, which this task does not have, so the two families
   return `NotPorted::UnloweredCurve` and their residual is measured by
   `gate1::the_pq_and_hlg_residual_is_measured_not_hidden` rather than approximated.

## Timing (pooled and single-threaded, full resolution)

Machine as `docs/bench/BASELINE.md`: i9-13900K. Best of three per mode, printed by each crate's
`tests/timing.rs`. **`BASELINE.md` table B has no row for finalscale or colorout** — it covers
exposure, sharpen, colorbalancergb, colorequal, sigmoid, colorin, demosaic, highlights and
channelmixerrgb — so there is no darktable "best" figure and every gap is **n/m**.

### finalscale, 5976×3984 RGBA → 2988×1992 at 0.5 (ms), best of 3

| kernel | 1 thread | pool | ratio |
|---|---:|---:|---:|
| bilinear | 250.5 | 12.9 | 19.4 |
| bicubic | 947.1 | 47.1 | 20.1 |
| lanczos2 | 826.5 | 45.4 | 18.2 |
| lanczos3 | 2028.8 | 117.3 | 17.3 |
| 1:1 copy | 63.6 | 47.5 | 1.34 |
| mask (lanczos3) | 1143.8 | 68.4 | 16.7 |

The 1:1 copy is a bandwidth-bound `memcpy` per row and the pool barely helps it (1.34×); every
filtered kernel gains 17–20×. `lanczos3` costs 8.1× bilinear single-threaded because its kernel
evaluates two polynomial sines and a divide per tap, against bilinear's one subtract-and-abs.

### colorout, 5976×3984 LabA (ms), median of 3

| arm | 1 thread | pool | ratio |
|---|---:|---:|---:|
| sRGB matrix + three curves | 324.6 | 19.2 | 16.9 |
| linear Rec.2020 matrix | 129.1 | 17.5 | 7.4 |
| Lab identity copy | 58.4 | 34.8 | 1.68 |

The sRGB arm is 2.5× the linear one single-threaded, which is the tone-curve pass's LUT interpolation
plus `powf` on the extrapolated lanes; pooled, both sit at ~18 ms, which is the memory bus.

**Read the single-threaded column as a range on a busy machine**, exactly as `P4-40-result.md` warns:
the full-res buffers here are 190–380 MB and repeated runs of the same case moved by up to 1.4×
during this task. The pooled column was stable to ±5 %.

## Not ported, reported as such

- **finalscale:** the OpenCL path (`FIN:145-170`, `data/kernels/basic.cl:3726-3752`,
  `interpolation.c:1155-1398`). It declines to upscale at all (both at ROI negotiation and in
  `process_cl`) and its filtered path is a power-of-two local reduction over vertical taps, so its
  summation order differs; P4-34 measured 12 of 40 cases bit-identical against the CPU with a worst
  |Δ| of 5.96e-7. The CPU resampler is the specification for it. The GUI writes params.
- **colorout:** the lcms2 pixel transform (`cmsCreateProofingTransform` + `cmsDoTransform`),
  soft proofing, gamut check, the OpenCL kernel, and reading an arbitrary ICC file — all
  `NotPorted`, the same cut colorin made. `commit_params`'s registry lookups are modelled as a
  `found` flag ([`resolve`]), because the port has no live profile registry to ask; the *profile
  bytes* each case resolved are in the fixtures beside it
  (`builtins-*.profile.icc`, `*.effective.icc`), which is what the task asks to record.
- **colorout's XYZ output** is the lcms arm (`TYPE_XYZA_FLT`, `COUT:643`), so its four-lane rows
  assert `NotPorted` rather than a pixel comparison.
- **Both:** multi-instance pipes, a real scheduler's tile phase, masks/blending at the pipe level, and
  the `dylib`/GUI harness.

## What would close the two colorout residuals

1. The fit coefficients: a capture that records `d->unbounded_coeffs` **without** the bridge's
   misaligned replica — i.e. fix `p434_colorout_piece_t` to spell the piece layout with the real
   offsets (or read `cmatrix`/`unbounded_coeffs` through `dt_colormatrix_t`), re-run the four
   `thread-tiles-and-lane-three` matrix cases, and the 5 132 lanes become assertable at 0.
2. PQ/HLG: a GIMPLE dump or disassembly of the shipped lcms build's `cmsBuildSegmentedToneCurve`
   path, the way `P4-42` is recovering RCD's lowering from `cref/probe/gimple.py`.

## Verification commands

```
cd ports/lx-op-finalscale && LX_THREADS=1 cargo test --release && LX_THREADS=0 cargo test --release
cd ports/lx-op-colorout  && LX_THREADS=1 cargo test --release && LX_THREADS=0 cargo test --release
cargo clippy --release --all-targets          # both crates, clean
```

`LX_THREADS` is read on every call, so one process measures both modes; each crate's
`tests/thread_invariance.rs` runs the serial and pooled paths in the same process and compares bits.
