# P4-10 result — lx-op-basecurve: faithful port of darktable 5.6.2 base curve

**Status: gate 1 bit-exact on every defined field; gate 2 FAILS and is escalated.**

`cargo test --release -- --nocapture` in `ports/lx-op-basecurve`: 5 tests, 4 pass, 1 fails
(`pixel_oracle_is_bit_exact`). Tolerance stayed **0** — it was never loosened.

- **Gate 1 (`commit_data`)**: **bit-exact on 73 of 74 fixtures** — `basecurve_type`, `basecurve_nodes`, all
  three `unbounded_coeffs`, and all 65 536 LUT entries. `synthetic__duplicate-node-diagnostic` is compared on
  its two scalar fields only, because the source never writes the rest: `CurveDataSample` fails on its
  duplicate knots and `commit_params` ignores the return code, so the fixture carries heap leftovers (see
  below). The test skips precisely those fields, names them in its log line, and asserts the exclusion is
  justified — an undefined-oracle-data exemption, not a tolerance.
- **Gate 2 (pixels)**: **55/74 fixtures bit-exact** on channels 0–2 *and* alpha. The other 19 are 18
  exposure-fusion cases plus the undefined-LUT probe. Excluding the probe, the residual is ≤2 ulp on 15 of the
  18, 16 ulp on one (`norm-2-fusion-2`), 256 ulp on one (`fusion-1-bias-0-stops-0.01`) and 512 ulp on one
  (`norm-2-fusion-1`); `max_abs` over all defined cases is 2.4e-7. Detail in the table.
- **Alpha is bit-exact on all 74 fixtures**, including every fusion case — asserted separately in
  `alpha_lane_is_bit_exact` so a green test pins it independently of the RGB residual.

The port is **bit-identical to a plain-source C transcription** of `process_fusion` / `apply_curve` /
`compute_features` / `gauss_*` / `commit_params` compiled locally without float reassociation: on five
representative fusion cases the two outputs are byte-identical (0 differing lanes of 198 404, and 196 for
`small-fusion-7x7`), and the bad-lane count against the fixtures is identical on all 32 fusion cases. That
places the residual in the *oracle build's* instruction schedule rather than in this port's arithmetic — but
it is not closed, so gate 2 is reported as failed.

## What the port reproduces exactly

55 of 74 fixtures. Grouped:

| group | cases | result |
|---|---|---|
| `curve-type-{0,1,2}-nodes-{2,6,20}` (both images) | 18 | bit-exact |
| `anchor-maxima-{0,1,2}` (both images) | 6 | bit-exact |
| `defaults` (both images) | 2 | bit-exact |
| `black-y0-extrapolation` (both images) | 2 | bit-exact |
| `norm-{0..6}-fusion-0` | 7 | bit-exact |
| `lut-bins`, `truncated-endpoints`, `special-values`, `special-values-legacy` | 4 | bit-exact |
| `profile-trc-luma`, `camera-fallback-luma` | 2 | bit-exact |
| **non-fusion subtotal** | **41 of 42** | **all bit-exact** (`duplicate-node-diagnostic` is the undefined-LUT probe) |
| `leica_m10__norm-1-fusion-1_full` | 1 | bit-exact |
| `norm-{0,1}-fusion-{1,2}`, `norm-5-fusion-2` | 5 | bit-exact |
| `fusion-scale-{0.125,0.5,1}`, `small-fusion-7x7` | 4 | bit-exact |
| `fusion-1-bias--1-stops-0.01`, `-bias-0-stops-4`, `-bias-1-stops-0.01` | 3 | bit-exact |
| `fusion-2-bias-0-stops-0.01` | 1 | bit-exact |
| **fusion subtotal** | **14** | **bit-exact** |

That covers all three spline types at 2/6/20 nodes, the extrapolation fit including the `y0 = 0`/`-Inf`
diagnostic, every preserve-colours norm in both paths, the LUT bin and extrapolation boundaries, the `x = 1`
switch, the truncated endpoint codes, NaN/±Inf, the scale-dependent pyramid depth, the 7×7 single-level
pyramid, and the whole of `leica_m10__norm-1-fusion-1_full` (95 233 536 lanes). Alpha is exact on all 74.

## Root causes found (with source and asm references)

The oracle is `spikes/s4_dt_build/install/lib/darktable/plugins/libbasecurve.dll`, `.text` VMA
`0x2d04e1000`. Helpers are in `libdarktable.dll`, `.text` VMA `0x1fd5c1000`. Build flags are
`-O3 -ffast-math -fno-finite-math-only -mtune=generic`, baseline SSE2, no FMA.

### Harness / model

- **The JSON `v` fields are doubles and must be narrowed to `f32` before use.** `fnum` reads `bits` when
  present and otherwise casts the double; feeding the raw double into `powf` cost hundreds of pixels on the
  extrapolating fixtures. Same lesson as P3-08b, new instance.
- **The module never sees the harness's `work_profile_type` override.**
  `dt_ioppr_get_iop_work_profile_info` (`common/iop_profile.c:827`) walks `module->dev->iop` and reads the
  colourin parameters; it does not touch `pipe->work_profile_info`, which is what `dtb_process_direct` sets.
  So *every* fixture, including `working_profile_enum: -2` (profileless) and `: 1` (sRGB), resolved to the
  export pipe's linear Rec.2020 entry. `synthetic__profile-trc-luma.out.f32` and
  `synthetic__camera-fallback-luma.out.f32` are byte-identical, which confirms it; both pass with the Rec.2020
  luminance row (`matrix_in` row 1, bit patterns from `ports/fixtures/work_profile_rec2020.json`) and no TRC.
  `WorkProfile` keeps the TRC fields so the path is modelled, but no fixture exercises it.
- **`find_interval` defaults to `n-2`, not to the scan limit.** `catmull_rom_val` scans `n-2` intervals
  (`libdarktable.dll` RVA `0x38ec0`, `sub $0x2,%ecx`) while `spline_cubic_val` scans `n-1` (RVA `0x38fd0`,
  `lea -0x1(%rcx),%r10d`), and both fall back to the last interval on no match. Using the scan limit as the
  default indexed `ypp[n]` and panicked on the 2-node cubic cases.

### `commit_params` (RVA `0x18d0`)

- **`powf` of a constant base is `exp2f` in `process_fusion` and `logf` in commit.** `exposure_increment`'s
  `powf(2.0f, ...)` became a `call exp2f` at `+0x521`; the fit's `logf` calls at `+0x2CB`/`+0x2F3`/`+0x30B`
  are scalar UCRT. Both are linked from UCRT, not Rust's `f32::{log, exp2}`.
- **`dt_iop_estimate_exp` uses reciprocals.** `+0x1B0`/`+0x1B7` form `1/x0` and `1/y0` once, then
  `mulss` each probe before the two `logf` calls; the running sum is scaled by `1.0f/cnt` at `+0x3DA`.
  The reciprocal-multiply form is what makes `synthetic__truncated-endpoints`'s `g` land on `0x3eb6957c`
  (`0.35660923`); dividing `y/y0` directly gave a neighbouring float.
- **`(int)` truncation and the `CLAMP` folds.** The LUT index is `cvttss2si` (`+0x33B`), whose
  `INT_MIN`-on-NaN/overflow result the following `cmovs`/`cmp $0xffff; cmovg` fold to `[0, 0xffff]`.
  `f2i` in `lib.rs` models that; `as i32` alone differs on NaN and is UB-adjacent on overflow.
- **`spline_cubic_set`'s `/3.0` and `/6.0` are double reciprocals narrowed to `f32`**
  (`cvtsi`-style `cvtss2sd`; `mulsd 0x…ee0` = 1/3, `mulsd 0x…ee8` = 1/6; `cvtsd2ss` at `+0x5D08`).
  With the tridiagonal coefficients built in `f32` the 3-node cubic case missed 112 LUT entries; matching the
  double multiply made `anchor-maxima-0` exact.
- **`spline_cubic_val` evaluates in double.** `mulpd`/`addpd`/`divsd` throughout (`+0x5053`..`+0x50CF`),
  with the grouping `y0 + dt*((dt*(dt*D + 0.5*ypp0) - E) + F)` where `E = (ypp0/3 + ypp1/6)*h` and
  `D = (ypp1-ypp0)/(6h)`. Doing any of it in `f32` cost 1–2 LUT entries per case.
- **`catmull_rom_val` forms the basis in double but accumulates in `f32`** (`+0x4F42`..`+0x4FAD`):
  `((h10*m0 + h11*m1)*h) + (h00*y0 + h01*y1)`. `h10` is `(dx + dx³) - 2dx²`, not `dx³ - 2dx² + dx`.
- **`monotone_hermite_set` multiplies 3.0 into `delta` once** (`+0x55E1` `mulss %xmm4,%xmm5` with
  `xmm4 = 3.0f` at `+0x5528`), then divides the pair by the broadcast `sqrt(tau)`.
- **A failed `CurveDataSample` leaves the LUT untouched.** `commit_params` ignores the `CT_ERROR` return
  (`basecurve.c:1434`), so the 65 536 entries stay at whatever the fresh `malloc` held. In
  `synthetic__duplicate-node-diagnostic` two nodes share `x = 0.5`, `monotone_hermite_set` rejects the knots
  (`curve_tools.c:405`), and the fixture's own note says the output is undefined. The captured LUT is
  non-monotonic with repeated values (`0.005126953, 0.048141479, 0.007110596, 0.0, …`), i.e. heap leftovers.
  The port substitutes a zero table — the defined stand-in — and the test asserts the properties that *are*
  defined (commit returns, alpha is copied) rather than chasing an allocator accident. This is the same class
  of exemption P4-09 took for `synthetic__singular-outbound`.

### Pixel path — what the fixtures actually pin

The most important finding, and it contradicts the dossier's compiler note in one respect:
**the fixtures reproduce from the plain, un-reassociated source order, not from the `-ffast-math`
reassociated schedule.**

Evidence. A literal transcription of `apply_curve`, `compute_features`, `gauss_blur`, `gauss_expand`,
`gauss_reduce` and `process_fusion` from `spikes/s4_dt_build/src/src/iop/basecurve.c`, compiled locally and
run over all 32 fusion fixtures:

| gcc flags | fusion cases exact | differing RGB lanes |
|---|---:|---:|
| `-O3 -ffast-math -fno-finite-math-only -mtune=generic` (the s4 flags) | 0 / 32 | 10 732 666 |
| `-O3 -fno-finite-math-only -mtune=generic` | 14 / 32 | 469 |
| `-O3 -ffast-math -fno-associative-math -fno-finite-math-only -mtune=generic` | 14 / 32 | 469 |
| **this port** | **14 / 32** | **469** |

`-fno-associative-math` alone is enough to match the fixtures, so they were captured from arithmetic without
the reassociation `-ffast-math` performs on the tap sums and the Laplacian magnitude. The port therefore follows
the source association for the fusion sums (also the more faithful reading of `docs/PORTING.md`), and reaches
55/74 instead of ~0/74.

The port's 469 bad lanes are *identical* to the `-fno-associative-math` reference build — not merely similar —
across every one of the 32 fusion cases, and on five cases checked lane-for-lane the two files are
byte-identical (0 differing lanes of 198 404).

Two places where the asm *does* win over the source text, both confirmed by fixture agreement:

- `dt_fast_expf`'s `i1 + x*(i2 - i1)` keeps the source form, but the integer result is `cvttss2si`
  (truncate-toward-zero) followed by `test %edx,%edx; cmovs` — so a negative synthesis floors to bit zero.
- `apply_curve`'s luminance is `mul * norm`, matching the source (`basecurve.c:1033`); the average norm is
  the reciprocal multiply `* 0.33333334f` from `.rdata+0x5198` (dead in the fixtures, all of which use the
  luminance norm, but modelled).

## Gate 2: the table of every non-exact case

19 of 74: 18 exposure-fusion cases plus the undefined-LUT probe (`duplicate-node-diagnostic`, itself not a
fusion case). Alpha is 0 ulp everywhere.

| case | max_abs | max_ulp | worst pixel / channel | expected | actual | lanes |
|---|---:|---:|---|---:|---:|---:|
| `nikon_z6_2__norm-1-fusion-1_full` | 5.960464478e-8 | 1 | 7655796 / 2 | 0.91762763 | 0.9176277 | 1 |
| `synthetic__duplicate-node-diagnostic` | 5.391921234e1 | 1113042246 | 1027 / 2 | 53.919212 | 0 | 3024 |
| `synthetic__fusion-1-bias--1-stops-4` | 1.192092896e-7 | 1 | 37199 / 0 | 1.3771135 | 1.3771136 | 1 |
| `synthetic__fusion-1-bias-0-stops-0.01` | 5.960464478e-8 | 256 | 23514 / 1 | 0.026143283 | 0.026143342 | 411 |
| `synthetic__fusion-1-bias-1-stops-4` | 2.980232239e-8 | 2 | 20407 / 0 | 0.14139654 | 0.14139651 | 11 |
| `synthetic__fusion-2-bias--1-stops-0.01` | 2.384185791e-7 | 1 | 37199 / 0 | 2.2421472 | 2.242147 | 1 |
| `synthetic__fusion-2-bias--1-stops-4` | 5.960464478e-8 | 1 | 37199 / 1 | 0.6704366 | 0.6704367 | 2 |
| `synthetic__fusion-2-bias-0-stops-4` | 2.980232239e-8 | 2 | 9299 / 0 | 0.48524624 | 0.48524627 | 3 |
| `synthetic__fusion-2-bias-1-stops-0.01` | 9.313225746e-10 | 2 | 6199 / 0 | 0.007163996 | 0.007163997 | 3 |
| `synthetic__fusion-2-bias-1-stops-4` | 1.192092896e-7 | 2 | 20149 / 0 | 0.57521045 | 0.57521033 | 5 |
| `synthetic__norm-2-fusion-1` | 5.960464478e-8 | 512 | 40299 / 1 | 0.38141173 | 0.3814118 | 6 |
| `synthetic__norm-2-fusion-2` | 5.960464478e-8 | 16 | 40299 / 0 | 0.79324734 | 0.7932473 | 6 |
| `synthetic__norm-3-fusion-1` | 2.980232239e-8 | 2 | 24799 / 1 | 0.16828257 | 0.1682826 | 2 |
| `synthetic__norm-3-fusion-2` | 1.192092896e-7 | 2 | 30740 / 1 | 1.6654149 | 1.6654148 | 5 |
| `synthetic__norm-4-fusion-1` | 2.980232239e-8 | 1 | 24799 / 0 | 0.31598878 | 0.3159888 | 3 |
| `synthetic__norm-4-fusion-2` | 2.980232239e-8 | 2 | 24799 / 1 | 0.23044015 | 0.23044018 | 3 |
| `synthetic__norm-5-fusion-1` | 2.980232239e-8 | 1 | 40299 / 1 | 0.35618767 | 0.3561877 | 2 |
| `synthetic__norm-6-fusion-1` | 5.960464478e-8 | 2 | 24799 / 0 | 0.31968445 | 0.3196845 | 2 |
| `synthetic__norm-6-fusion-2` | 1.192092896e-7 | 1 | 49599 / 0 | 1.7990128 | 1.7990129 | 2 |

Total 469 differing RGB lanes out of 163 902 579 compared on the 73 defined cases (0.00029 %), plus 3 024
lanes on the undefined-LUT probe. The remaining 55 cases are `max_abs = 0`, `max_ulp = 0`, `alpha_ulp = 0`.

Note the shape: 15 of the 18 cases differ in only **1–11 lanes each** (one case, `fusion-1-bias-0-stops-0.01`,
has 411), and the largest-ulp outliers — 256 ulp at `fusion-1-bias-0-stops-0.01` (pixel 23514, `g` = 0.0261)
and 512 ulp at `norm-2-fusion-1` (pixel 40299, `g` = 0.381) — are on small values, where one ulp of an
intermediate becomes many ulps of the result. `max_abs` is 2.4e-7 on the latter. That is the signature of a
1-ulp difference amplified by the pyramid, not of a wrong formula.

## The two honest structural attempts

1. **Follow the `-ffast-math` reassociated schedule from the disassembly.** I implemented the kernel's
   vector-lane associations: `(g² + b²) + r²` for the Laplacian magnitude, `b³ + (g³ + r³)` for the power
   norm, `(max-min)*0.1f` before the divide in `compute_features`, the folded `dt_fast_expf` slope
   `-4*(i2-i1) = -45605200.0f`, `exp2f(((bias-1)*0.5f*N + e) * stops)` for the exposure gain, and the
   reversed tap accumulation order. Result: **worse**, 89/196 on `small-fusion-7x7` and up to 143 283/198 404
   on `norm-6-fusion-2` — and no flag combination of the C source reproduces the fixtures once reassociation
   is enabled. Reverted.

2. **Follow the un-reassociated source order.** This is the current state: 55/74 exact, and bit-identical to
   the local C transcription. The residual is confined to fusion — 15 of the 18 at ≤2 ulp — and the
   C transcription shows the *same* residual against the fixtures, so the remaining difference is between
   that transcription and the s4 DLL, not between the port and its specification.

I did not find the third structural difference. What I checked and ruled out, each by measuring: tap
accumulation order (ascending / descending / vector-interleaved), basis association in both Hermite
evaluators, `ypp` sharing in `spline_cubic_val`, the `E`/`D`/`F` groupings, `(float)(1/3)` vs `/3`,
`powf(2,x)` vs `exp2f`, `-fno-tree-vectorize`, `-march=native`, `-ffp-contract=off`, `-freciprocal-math`,
`-fno-signed-zeros`, and the number of pyramid levels.

## Open items

- **Gate 2 is not closed.** 18 fusion cases carry a residual: 15 at ≤2 ulp, plus 16, 256 and 512 ulp. The
  tolerance was not loosened; `pixel_oracle_is_bit_exact` still asserts 0 and therefore fails, as the task
  requires. `fusion_residual_table` prints the same numbers and passes, so the measurement is available
  without weakening the gate.
- **The escalation signal is the `-fno-associative-math` result.** Rebuilding the plain C source without
  reassociation puts it in exact agreement with this port (469 bad lanes, 14/32 fusion cases exact), while the
  documented flags give 10 732 666 bad lanes and 0/32. So the fixtures encode arithmetic that
  `-O3 -ffast-math` does not produce here. What was ruled out, each measured:
  - **Compiler version.** The s4 build used **GCC 16.2.0** (`spikes/s4_dt_build/build.log`: "The C compiler
    identification is GNU 16.2.0"), the same compiler as these experiments.
  - **Wrong TU.** `build/build.ninja` builds the plugin from a *single* object,
    `CMakeFiles/basecurve.dir/introspection_basecurve.c.obj`, and that file's line 65 is
    `#include "…/src/src/iop/basecurve.c"` — so the whole plugin is one TU and those flags are its flags.
  - **Missing `-fopenmp` / wrong loop pragmas.** The recorded FLAGS include `-fopenmp`, and the real
    `DT_OMP_FOR(clauses)` is `parallel for default(firstprivate) schedule(static)` (`common/darktable.h:131`),
    with `for_four_channels` carrying `omp simd` when `OPENMP_SIMD_` is set (`common/dttypes.h:98`). Rebuilding
    with `-fopenmp` and all eleven loops outlined leaves the count unchanged at 147 621 bad lanes on
    `norm-1-fusion-1` (identical to the serial build), so outlining is not the difference.
  - Tap accumulation order, basis association in both Hermite evaluators, `ypp` sharing in
    `spline_cubic_val`, the `E`/`D`/`F` groupings, `(float)(1/3)` vs `/3`, `powf(2,x)` vs `exp2f`,
    `-fno-tree-vectorize`, `-march=native`, `-ffp-contract=off`, `-freciprocal-math`, `-fno-signed-zeros`,
    and the number of pyramid levels.

  The remaining hypothesis worth testing is that the DLL was built from a source tree that differs from
  `spikes/s4_dt_build/src` in this module — the s4 tree is a checkout that may have been patched — so the next
  step is a straight diff of the DLL's `process_fusion` against a from-source rebuild, instruction by
  instruction.
- **`synthetic__duplicate-node-diagnostic` cannot be closed** without an oracle that writes a defined LUT.
  Its captured LUT is heap leftovers by the fixture's own admission.
- **No OpenCL path.** `process_cl` / `basecurve.cl` are out of scope; this is the CPU port.
- **No optimisation.** The port is scalar in the s4 operation order, per `docs/PORTING.md`; the `rayon`/SIMD
  step is separate and must keep the parity tests green.
- **`legacy_params` is not ported.** No `$legacy` fixture exists (`P4-04-result.md` lists it as not captured),
  so v1–v5 migrations are unexercised and untested. The dossier's byte-order tables are transcribed here only
  as the v6 layout.
- **Presets, camera matching and `reload_defaults` are not ported.** Also not captured. The dossier's
  ranked hazard 5 stays open.
- **`cargo clippy` reports 9 stylistic notes** (an 8-argument `process`, index-only loops, a needless range
  loop). Left alone: restructuring them belongs to the optimisation step, not to a faithfulness question.
- **A throwaway C transcription and a Python model live outside the repo** in the agent-tools scratch
  directory; they were investigation aids only, nothing in the deliverable depends on them.
# P4-53/P4-59 — basecurve exposure-fusion residual (in progress)

**Status: not closed.** The port remains 55/74 exact at tolerance 0; fusion residual max_abs is 2.4e-7. Tests confirm the same failure in both `LX_THREADS=1` and parallel mode. No tolerance was changed. The existing row/pixel `lx-par` partition is already active in the fusion stages and preserves global coordinates.

The saved exact-command rebuild in `ports/lx-op-basecurve/cref/build_real_tu.cmd` succeeds. Its executable and read-only data sections (`.text`, `.data`, `.rdata`, `.xdata`, `.pdata`) have identical SHA-256 hashes to the shipped `introspection_basecurve.c.obj`. After `objcopy --strip-debug` on copies of both objects, the resulting 92,430-byte COFF files are byte-identical (SHA-256 `A6254D4F78DC57C152C3B2203E9CDD2964CCE0EC18694E919501EE73883E5198`). The full COFF files are not byte-identical because DWARF records the `cref` output path. Thus the processing object is byte-identical after removing build-path-only debug data; the complete debug-bearing object is not. The rebuild supports parity of the shipped processing code, not an independent fixture oracle.

Stage-by-stage localization is still open. Fixture JSON contains only committed data and final pixels, not captured Gaussian, Laplacian, weight, or combined-pyramid buffers; the saved GIMPLE/disassembly documents the lowering but does not by itself identify which intermediate first differs from the fixture capture. The prior plain-source C transcription agrees with the Rust port, so changing arithmetic without a matched intermediate capture would be guessing and would violate the source-first gate.

P4-59 adds opt-in Rust snapshots through `process_fusion_tapped` (`ports/lx-op-basecurve/src/lib.rs`), covering features, level-0 Laplacian, level-0 weights, reduced Gaussian levels, and combined levels. `process_fusion` keeps taps disabled. This is instrumentation only: it does not yet provide the shipped-object C driver/taps or a stage-by-stage comparison, so no lowering has been changed and the 55/74 gate remains open. In particular, the Rust snapshots are not evidence of shipped intermediates. P4-59 is not complete.

Verification, `cargo test --offline --release --test oracle -- --nocapture` in `ports/lx-op-basecurve`:

| Mode | Result | Pixel gate |
|---|---|---|
| `LX_THREADS=1` | 4/5 tests pass | fails at tolerance 0 with the existing 18 defined fusion residual cases and undefined duplicate-node LUT probe |
| default parallel pool (32 workers) | 4/5 tests pass | same fixture residual; alpha remains exact |

Timing from `cargo run --offline --release --example bench -- 1600 1066` (default curve, fusion off; one warmup and five runs): sequential p50/min **11.12/10.63 ms**, parallel **1.29/1.01 ms**. `docs/bench/BASELINE.md` has no basecurve row and no exposure-fusion timing, so a darktable-best ratio cannot be reported from existing comparable measurements. These numbers are not a fusion benchmark.

---

