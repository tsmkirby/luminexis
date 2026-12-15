# P4-41 result: finalscale and colorout ported (DeepSeek)

Status: **both crates ported. `finalscale` is bit-exact on every CPU case in both thread modes;
`colorout` is bit-exact on its matrix path except the extrapolation (`>= 1`) arm, whose coefficients
the fixture does not record.** No git, no GUI; edits only in `ports/lx-op-finalscale`,
`ports/lx-op-colorout` and this file. The fixtures under `ports/fixtures/{finalscale,colorout}/`
were read and are unchanged.

> **P4-45 has since closed the colorout residual and re-captured `ports/fixtures/colorout/`** (the
> extrapolation arm is now asserted at 0, and the PQ/HLG shapers are transcribed). Read the status
> above as the state at the end of P4-41; the P4-45 section at the end of this file carries the
> current one.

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

> *Both closed by P4-45; see the section at the end of this file. Kept as the record.*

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
  — *Superseded by P4-45:* with `allow_lab_output = false` XYZ is not registered for output, so
  `COUT:648-656` substitutes sRGB and the arm is the **matrix path** with sRGB's inverse; those rows
  now compare pixels. See the P4-45 section.
- **Both:** multi-instance pipes, a real scheduler's tile phase, masks/blending at the pipe level, and
  the `dylib`/GUI harness.

## What would close the two colorout residuals

> **Both are closed — see the P4-45 section at the end of this file.** Neither cause was the one
> written here: the first was the bridge's misaligned replica *and* a mis-read fit lowering, the
> second was darktable's own sampling grid rather than lcms's `pow`. The two items below are kept
> as the record of what P4-41 could see.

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


## P4-45: both colorout residuals closed — and they were not where P4-41 said

Status: **`lx-op-colorout` is bit-exact on every CPU case it captures, at tolerance 0, on both pixel
paths.** The two residuals this file measured are gone, and neither was the arithmetic the file
blamed: one was the oracle bridge's own struct layout, the other was darktable's `-ffast-math`
sampling grid rather than lcms's `pow`. No git, no GUI. Edits are in `tools/module_oracle/`,
`ports/lx-op-colorout/` and this file; the other four ports that ride the same bridge were re-gated
and needed no change (item 4).

The fixtures under `ports/fixtures/colorout/` were re-captured. All nine plan cases re-ran in their
own processes and 268 descriptors were rewritten (every JSON that carries a `piece` block, out of
275). A snapshot of the 78 files belonging to the two cases this task names
(`thread-tiles-and-lane-three-*` and `builtins-t1i0*`) was taken first, and diffing it is the
measurement that matters: **26 JSON descriptors changed, and not one `.f32` pixel buffer or `.icc`
profile byte did** — the pixels were never wrong, only the record of the piece beside them.

### 1. The capture bridge's layout, and what it was hiding

`p434_colorout_piece_t` in `tools/module_oracle/c/dtbridge.c` declared `float cmatrix[4][4]`. The
module's own member is a `dt_colormatrix_t` (`colorout.c:54`), and that type carries
`DT_ALIGNED_ARRAY` = `__attribute__((aligned(64)))` (`dttypes.h:56,63`). A plain `float[4][4]` has
alignment 4, so the compiler may place it two bytes after `lut`'s end, and every field behind it
moved **56 bytes — fourteen floats — earlier**:

| member | real offset | replica's offset |
|---|---:|---:|
| `type` / `mode` / `lut` | 0 / 4 / 8 | 0 / 4 / 8 |
| `cmatrix` | 786 496 | 786 440 |
| `xform` | 786 560 | 786 504 |
| `unbounded_coeffs` | 786 568 | 786 512 |
| `sizeof` | 786 624 | 786 552 |

So every `builtins-*` capture recorded `cmatrix[3][2..3]` — which is really the inverse's first two
entries — where the inverse should start, and the inverse's flat entries 4..=12 where the fit
belongs. That is exactly the signature `common::recorded_inverse_mid` had already documented and
`gate1` had learned to assert around.

The replica now spells `dt_colormatrix_t` and pins the layout rather than trusting it, including the
size each module's own `init_pipe` asks the allocator for:

```c
typedef struct
{
  int type;
  int mode;
  float lut[3][0x10000];
  dt_colormatrix_t cmatrix;
  void *xform;
  float unbounded_coeffs[3][3];
} p434_colorout_piece_t;

_Static_assert(_Alignof(dt_colormatrix_t) == 64, "dt_colormatrix_t carries aligned(64)");
_Static_assert(sizeof(p434_colorout_piece_t) == 786624, "colorout piece size");
_Static_assert(offsetof(p434_colorout_piece_t, cmatrix) == 786496, "cmatrix offset");
_Static_assert(offsetof(p434_colorout_piece_t, unbounded_coeffs) == 786568, "fit-triple offset");
```

and it pins the *bug* too, so it cannot come back quietly (`p434_colorout_buggy_piece_t`, asserted
to be exactly fourteen floats off). The reads go through `memcpy` from a byte base, because the
piece data `calloc` hands out is not 64-byte aligned and forming a `dt_colormatrix_t`-aligned lvalue
over it would be the undefined part — the layout is what matters, not the pointer's type.

The assertion is not decorative: `p445/p445_assert.sh` compiles the same three checks, reports that
the old replica still fails them (`BUGGY_IS_WRONG = 1`), and then compiles a deliberately wrong size
on the same struct to show it is rejected —

```
work/p445_assert_neg.c:12:1: error: static assertion failed: "the old misaligned size"
```

**Re-capture.** `p434 capture colorout` ran all nine plan cases in their own processes. The two
reference originals were hashed before and after and are unchanged:
`nikon_z6_2 1b67d158…7621030`, `leica_m10 26be5e06…25f95e` (SHA-256). The fixture set was 863 files,
58 160 698 bytes when this task started and is 863 files, 58 192 043 bytes now: the 31 345 extra
bytes are the `piece` blocks the thread-tile descriptors now carry, not new tables.

The re-capture also surfaced something P4-41 could not see, and it is a real source behaviour rather
than a bridge artefact: **the XYZ rows are the sRGB matrix path, not the LCMS arm.** With
`allow_lab_output = false` (the installed default, `darktablerc:519`) XYZ is registered for input
only (`CS:1563-1566`), so `dt_colorspaces_get_profile(XYZ, "", OUT|DISPLAY|DISPLAY2)` misses and
`COUT:648-656` substitutes built-in sRGB for the matrix and curves while `d->type` stays 5
(assigned at `COUT:621`, before the lookup). The XYZ captures carry sRGB's `0x4048974e` inverse, a
zero `lut[0][0]`, and output buffers byte-identical to the sRGB rows'. Lab is the exception the
source special-cases before the lookup (`COUT:621-627`) and stays a four-lane copy. The port models
this with `commit_requested(requested, found, intent)` and `output_registered`, and `gate3` now
asserts `has_lcms_transform` and `cmatrix[0][0]` against the capture for all 18 identity rows
instead of skipping the XYZ ones.

### 2. The extrapolation arm, asserted at 0

`gate3::the_matrix_path_rows_match_the_capture` no longer reports a bound; it asserts equality and
then `exp_residual == 0`:

```
colorout matrix: 12 cases, 1190784 lanes; LUT path 544964 exact, exp path 50428 with 0 residual
```

The 5 132 one-ulp lanes were an input problem, not an arithmetic one. With the fit recorded, the
oracle says the port's reading of `dt_iop_estimate_exp` was wrong in a way one pixel lane could not
distinguish. Three readings are separable:

| reading of `g` | sRGB bits |
|---|---|
| `logf(a) * (1/logf(b))` per term, then `g *= 1/3` | `0x3ee1ae78` ← the capture |
| `logf(a) / logf(b)` per term, then `g /= 3` (P4-41's choice) | `0x3ee1ae79` |
| `logf(a) / logf(b)` per term, then `g *= 1/3` | `0x3ee1ae7a` |

The third logarithm ratio is decisive: `bd3df019 / bdd7c745` divides to `0x3ee157bf` and multiplies
to `0x3ee157be`, and only the reciprocal gives the recorded sum. `-freciprocal-math`, which
`-ffast-math` implies, is the cause; `g *= 1.0f / cnt` stays as the source writes it, because for
`cnt == 3` it gives the same bits as a division on all twelve built-ins and the capture cannot
separate those two.

Evidence: `c/p445_fit.c` (the source's own `dt_iop_estimate_exp` built with the s4 command line, so
the oracle is the shipped lowering), `c/p445_fit2.c` (the candidate readings), `c/p445_fit4.c` and
`c/p445_fit5.c` (the per-term divide versus reciprocal, then the whole fit). `gate1` asserts all
nine recorded coefficients of all nine nonlinear built-ins; the three linear profiles (linear
Rec.709, linear Rec.2020, linear ProPhoto) carry the `-1.0f` sentinel in slot 0 instead.

### 3. PQ and HLG: darktable's grid, not lcms's `pow`

P4-41's diagnosis was that the shipped lcms build lowers `pow` differently. It does not. The
placement is `c/p445_pq.c` plus `p445/p445_model.py`, which build `_colorspaces_create_transfer` and
`cmsBuildTabulatedToneCurveFloat` twice — once with the s4 flags and once at `-O0 -fno-fast-math` —
and then re-run the port's own model of `cmsBuildSegmentedToneCurve` over **each** grid:

```
PQ  shipped    dt f32 grid -> model differs from lcms' own u16 on 0 rows; model vs captured 0 rows
PQ  sourcetext dt f32 grid -> model differs from lcms' own u16 on 0 rows; model vs captured 12 rows
HLG shipped    dt f32 grid -> model differs from lcms' own u16 on 0 rows; model vs captured 0 rows
HLG sourcetext dt f32 grid -> model differs from lcms' own u16 on 0 rows; model vs captured 11 rows
```

The port's lcms model was already exact — it reproduces the shipped build's own 16-bit table from
either grid. The two **grids** differ, on 2 046 of 4096 f32 entries for PQ and 2 012 for HLG, and
every captured difference sits where a grid value straddles a `.5` code boundary.

The lowering itself came from a `-fdump-tree-optimized` of the shipped `common/colorspaces.c`,
produced by `p445/dump_tu.py` from the build's own `compile_commands.json` (so the flags are the
shipped ones) — functions `_colorspaces_create_transfer.constprop.0` (PQ) and `.1` (HLG):

* the sampling input is **f32**: `_50 = _51 * 2.4420025874860584735870361328125e-4`, i.e.
  `(float)i * (1.0f/(size-1))`, not `i / (size - 1)`;
* PQ's zero test is on the grid value (`if (_50 == 0.0)`), its `MAX(xpo - C1, 0.0)` is a forward
  branch on `if (xpo_43 > 8.359375e-1)`, `den` is `1.88515625e+1 - xpo * 1.86875e+1` (multiply
  first), and its `MIN(res, 1.0f)` is `if (_27 < 1.0e+0)`;
* HLG's `(e - C)` with `e = x*0.96 + 0.04` is reassociated to `x*0.96 - 5.1991072949999994623…e-1`,
  dropping the intermediate add; `/3.0` and `/12.0` are `* 3.3333333333333331482…e-1` and
  `* 8.3333333333333328707…e-2`; the half branch tests `x <= 0.479166666…`; and its `MIN(res, 1.0f)`
  is `if (_41 < 1.1715331080000000341…e+1)`, the pre-image of one in `exp`.

`p445_pq2.c` writes those forms directly and is built **without** `-ffast-math`, since the forms are
already final; it reproduces the captured TRC at **0 of 4096 rows** for both PQ and HLG.
`p445_pq3.c` isolates which change moves which row: the grid alone closes all of PQ and all of HLG,
so the reassociation and the folded constants are confirmed by the dump rather than by the fixtures
— stated here rather than claimed as fixture-pinned.

`colorspaces::transfer_table` now transcribes the lowered grid and `colorspaces::pq_fct_lowered` /
`hlg_fct_lowered` the lowered arithmetic; `reversed_shaper` derives the shaper through
`reverse_tabulated` + `eval_tone_curve_16` exactly as `cmsReverseToneCurveEx` does for a
three-segment curve. `NotPorted::UnloweredCurve` is gone: no built-in's curve is declined any more,
and a dead variant claiming a closed gap is worse than no variant.

The P4-41 measurement is kept, not deleted: `colorspaces::source_text_table16` builds the same table
from the un-lowered source text, and
`gate1::the_pq_and_hlg_source_text_residual_is_still_measured` asserts its 12 PQ and 11 HLG rows per
gamut pair (46 of 16 384) alongside the shipped lowering's zero. No tolerance was loosened anywhere.
Four assertions that used to be bounds or exclusions are now equalities: the exp path's residual
(`== 0`), every entry of the twelve built-ins' inverses, every entry of the nine fits, and all
1 769 472 shaper entries (PQ and HLG were previously `continue`d past).

### Gate counts, after

| gate | what it drives | cases | result |
|---|---|---:|---|
| 1 | params, v2/v3 + v4 migrations, history, built-ins, inverse, fit, shaper LUTs | 87 migration probes, 12 built-ins × 16 inverse entries + 9 fit entries, **1 769 472 shaper entries** | **all pass, 0 residual** |
| 3 | dispatch, format guard, Lab copy, matrix path, both pixel paths | 18 identity/guard rows, 12 matrix captures (**1 190 784 lanes**) | **all pass, 0 residual — LUT 544 964 and exp 50 428 both exact** |
| — | thread invariance | unchanged from P4-41 | identical serial vs pooled |
| — | timing | full resolution, three arms | see below |

Crate totals: 36 tests (18 `lib`, 9 `gate1`, 6 `gate3`, 2 `thread_invariance`, 1 `timing`), all pass
with `LX_THREADS=1` and `LX_THREADS=0`; `cargo clippy --release --all-targets` clean.

The fixtures themselves were re-verified rather than assumed: `p434 validate colorout` reports
**275 JSON checked, 0 problems**, and `p434 verify colorout` runs all nine cases twice from cold —
**9 cases run twice, every capture byte-identical between the two runs and equal to the stored
fixture** — with both reference originals hashed unchanged before and after.

### 4. The other replicas: audited, no such bug

The bridge reads only four other modules' piece data, and each is a plain scalar aggregate with no
aligned member, so `alignof` cannot pad it. The audit is against the size each module's own
`init_pipe` asks the allocator for, read out of the shipped plugin DLLs by
`p445/p445_pieces.sh` — the immediate the build emitted, not a transcription:

| module | `init_pipe` allocation | size | the harness reads | layout |
|---|---|---:|---:|---|
| flip | `malloc(0x4)` | 4 | 4 | one `dt_image_orientation_t` |
| crop | `malloc(0x1c)` | 28 | 28 | `{aspect, cx, cy, cw, ch, ratio_n, ratio_d}`, pinned member by member |
| finalscale | `calloc(1, 0x4)` | 4 | 4 | one `int dummy` |
| colorout | `calloc(1, 0xc00c0)` | 786 624 | 786 624 | the replica above |
| gamma | **no `init_pipe` at all** | — | — | its allocation line is commented out (`gamma.c:332`), so `piece->data` stays NULL and no harness can read one |

`dtbridge.c` pins all of them with `_Static_assert`. **No layout bug anywhere else**, so under the
task's edit rule the affected ports' tests were left alone; they were re-run anyway as the task asks:

```
lx-op-flip       11 + 9 + 3 + 1 + 1 = 25 tests, all pass
lx-op-crop       13 + 14 + 6 + 1 + 1 = 35 tests, all pass
lx-op-gamma      10 + 9 + 7 + 1 + 1 = 28 tests, all pass
lx-op-finalscale 10 + 6 + 3 + 6 + 3 + 1 = 29 tests, all pass
```

### Timing, after

Same machine and method as the table above (`docs/bench/BASELINE.md`: i9-13900K, median of three
here). **`BASELINE.md` table B still has no row for colorout**, so every gap remains n/m.

| arm | 1 thread | pool | ratio |
|---|---:|---:|---:|
| sRGB matrix + three curves | 272.7–303.6 | 19.7–21.3 | 13.8–14.2 |
| linear Rec.2020 matrix | 112.1–125.5 | 18.0 | 6.2–7.0 |
| Lab identity copy | 62.9–63.4 | 37.2–40.3 | 1.6–1.7 |

Each cell is the range over repeated runs of the same case, and it is wide on purpose: read the
single-threaded column as a range on a busy machine, exactly as above. The previous task's sRGB
figure was 324.6 ms for the same code path, so the spread across tasks is larger than the change
this task made (the fit's reciprocal and HLG's reassociation are one multiply apiece, well below the
noise).

### Reproducing

```
bash tools/module_oracle/build.sh                       # the bridge, with the layout asserts
bash tools/module_oracle/p445/p445_assert.sh            # that the asserts are live, not decorative
bash tools/module_oracle/p445/p445_layout.sh            # the piece offsets and the 14-float delta
bash tools/module_oracle/p445/p445_pieces.sh            # the other four modules' piece sizes
bash tools/module_oracle/p445/p445_fit.sh               # the fit: the oracle, the candidates, the term
bash tools/module_oracle/p445/p445_pq.sh                # PQ/HLG: placement, then the transcription
python tools/module_oracle/p445/p445_model.py           # which grid, not which lcms
python tools/module_oracle/p445/dump_tu.py common/colorspaces.c -fdump-tree-optimized
tools/module_oracle/target/release/p434.exe capture colorout
cd ports/lx-op-colorout && cargo test --release && cargo clippy --release --all-targets
```

The GCC dumps themselves are not committed: they are hundreds of KB of generated text and
`dump_tu.py` regenerates them from the build's own command line in seconds. The functions to read are
named above. Everything under `tools/module_oracle/p445/` and the probes
`tools/module_oracle/c/p445_*.c` are the evidence and stay; the compiled `.exe`/`.bin` products land
in `tools/module_oracle/work/`, which is ignored.

### What is still not ported

Unchanged from the list above — the lcms2 pixel transform, soft proofing, gamut check, the OpenCL
kernel, arbitrary ICC reading, and both ports' pipe-level machinery. Nothing in this task narrowed
that list except `NotPorted::UnloweredCurve`, which is the one entry the task asked to close.


