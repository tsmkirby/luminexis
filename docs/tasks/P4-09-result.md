# P4-09 result — lx-op-agx: faithful Rust port of darktable 5.6.2 AgX

Verdict: **PASS, with one documented exemption** that comes from the oracle, not the port.

`cargo test --release -- --nocapture` in `ports/lx-op-agx` is green (2 tests, 0 failed). Tolerance stayed **0**.

- **Gate 1 (`commit_data`)**: 115/115 fixtures, **0 field diffs**. 46 fields per fixture (31 `tone_mapping`, 15
  `primaries`), 5290 field comparisons, all bit-identical — including the `bool` fields, which match as 0/1.
- **Gate 2 (pixels)**: **114/115 fixtures bit-exact** on channels 0–2 *and* alpha (0 ulp everywhere), i.e. 32 477 127
  RGB lanes and 10 825 709 alpha lanes with zero error. The one remaining fixture is
  `synthetic__singular-outbound`, which the capture contract itself classifies as undefined output; the port is
  asserted on the defined properties there instead (inversion failure taken, alpha exact). See "The one exemption".

The oracle is `spikes/s4_dt_build/install/lib/darktable/plugins/libagx.dll` (`.text` VMA `0x23a671000`), not the
introspection object: `commit_params` RVA `0x88e0`, `_calculate_tone_mapping_params` RVA `0x1b50`,
`_create_matrices` RVA `0x1700`, `process._omp_fn.0` RVA `0x22b0`. Helpers are in
`spikes/s4_dt_build/install/bin/libdarktable.dll` (`.text` VMA `0x1fd5c1000`): `mat3SSEinv` RVA `0xd08c0`,
`dt_make_transposed_matrices_from_primaries_and_whitepoint` RVA `0x33ab0`, `dt_rotate_and_scale_primary`
RVA `0x355c0`.

Build is `-O3 -ffast-math -fno-finite-math-only -mtune=generic`, baseline SSE2, **no FMA** (`DT_FMA` expands to a
plain multiply-add: `common/darktable.h:297-301` and no `vfmadd*` in the listing). `powf`, `log2f`, `fminf`,
`fmaxf`, `remainderf`, `atan2f` are the UCRT imports those DLLs tail-call — Rust's own `f32` functions do not
match. `sqrtf` is folded to `sqrtss` (Rust `f32::sqrt`) and `floorf` to a `cvttss2si` sequence (see `floor_f`).

## Root causes

Every item below was confirmed the same way: revert it to the source-faithful form, and gate 2 goes red. The
`X → FAILED` notes record that.

### Harness / model

- **`statics`, not `const`s, for the profile table.** `pipe_work_profile == base_profile` is a *pointer* compare
  (`agx.c:1374`), and a `const` item has no guaranteed stable address: the compiler may give each use its own
  copy, so `core::ptr::eq` returned `false` for the WORK→Rec2020 identity case and the whole non-identity
  `pipe_to_base` multiply was taken. → reverting to `const` FAILED on **63** of the 114 defined-RGB fixtures, 11 of
  them pinned at exactly 256 ulp (the identity branch's zero-multiply vs the matrix path). The table is now
  `static`, and the fixtures that pin both branches (`synthetic__base-1` = WORK, `synthetic__base-2` = explicit
  Rec2020, plus the four Rec.709 cases) agree.
- **The pipe's work profile is not always Rec.2020.** `working_profile_enum` is `3` (linear Rec.709) on
  `synthetic__base-2..5`, which are exactly the cases that exercise the non-identity `pipe_to_base` path; the rest
  are `4`/`-1` (linear Rec.2020). The test passes the right profile in, and `process` takes it as an argument
  rather than assuming one.
- Fixture `bits` fields are `0x…` hex strings of the *value*, not a little-endian memory image; read via
  `u32::from_str_radix`. Reading them as bytes silently produced denormals (visible as a nonsense
  `range_in_ev = 4.7e-41`).

### Derived parameters (`_calculate_tone_mapping_params`, RVA `0x1b50`)

The C source reads as a plain sequence of expressions; `-O3 -ffast-math` rewrote several of them. Each of the
floating-point ones below is a 1-ulp effect on `commit_data`, and gate 1 catches every one of them.

- **`range_adjusted_slope` is `(1/16.5 * contrast) * range_in_ev`, not `contrast * (1/16.5 * range_in_ev)`**
  (`agx.c:860-861`). The listing multiplies the `.rdata` `1/16.5f` (`+0x3b8`) by `p->contrast` first
  (`+0x262`, `mulss xmm0,[rbp+0x28]`), then by `range_in_ev` (`+0x26C`, `mulss xmm6,xmm0`). Two roundings, in
  that order. → source order FAILED on 2 fixtures (`range_white_relative_ev-min`, both images: 7 field diffs
  each, starting at `slope` and running through the derived toe/shoulder fields).
- **`_calculate_slope_gamma_compensation` (`agx.c:811-835`) is fully folded.** The source divides two products
  of `gamma * pow(...)`; the compiler turned it into `(pow(pivot_y, g-1) * pow(pivot_y_at_default_gamma, -1.2)) *
  (1/2.2f * g)`. Both `_default_gamma * pow(...)` products became the `.rdata` constants `+0x3b0` (`0x3ee8ba2e`,
  `1/2.2f`) and `+0x3b4` (`0xbf99999a`, `-(2.2f-1)`); the two powers are multiplied at `+0x255`
  (`mulss xmm9,xmm0`), and `(1/2.2f) * g` at `+0x267` (`mulss xmm9,xmm10`) multiplies that, with the `1/gamma`
  hoisted at `+0x1BA` (`divss xmm15,xmm9`). The exponent `g-1` is `+0x221` (`subss xmm1,xmm8`), and the whole
  factor divides `range_adjusted_slope` at `+0x2A7` (`divss xmm6,xmm9`). → source form FAILED (`slope`, and
  everything downstream of it).
- **`_calculate_fallback_curve_coefficient` (`agx.c:700-705`) is a multiply, not a division.** `-ffast-math` turns
  `dy / powf(dx, exponent)` into `powf(dx, -exponent) * dy`: the toe's `powf` is at `+0x3CD` with the negated
  exponent built at `+0x3C0` (`xorps` with the `-0.0` constant), and the product with `dy` is at `+0x5A7`
  (`mulss xmm1,xmm5`). This also changes overflow behaviour: the source's division yields `Inf` where the emitted
  multiply yields the finite `powf(dx, -p) * dy`. Fixtures hit exactly that at
  `curve_linear_ratio_below_pivot = 1` and `_above_pivot = 1`, where the `toe_fallback_coefficient` /
  `shoulder_fallback_coefficient` are `+Inf` (`leica_m10__curve_linear_ratio_*_pivot-max`, both images). →
  source form FAILED.
- **`scale_of` takes pre-rounded rises.** `_scale` (`agx.c:531-553`) receives `limit_x - transition_x` and
  `limit_y - transition_y`; the inlined callers pass `fmaxf(eps, dx) * slope` and `fmaxf(eps, dy)` already formed
  as one f32 each (toe: `+0x2FF` `subss xmm9,xmm12` gives `remaining - toe_dy`), and the exponent of the final
  `powf` is `-1.0 / power`: `-1.0f` is loaded at `+0x4CF` and divided by the power at `+0x4D7`, rather than
  computing `1/power` and negating it. The `-power` used by the two `powf(x, -power)` calls is a separate
  `xorps` negation at `+0x3C0`.
- **`intercept` shares the `slope * toe_transition_x` product with the toe fallback.** The listing forms it once
  with `mulss xmm3,xmm10` at `+0x3A4`, spills it to `[rsp+0x40]`, and the intercept subtraction reads that slot
  at `+0x54E` (`subss xmm2,DWORD PTR [rsp+0x40]`); bit-identical either way, so this is documented rather than
  load-bearing.
- **The `bool` fields are stored as 4-byte 0/1** and are compared field-wise, not as floats-with-tolerance.

### Per-pixel (`process._omp_fn.0`, RVA `0x22b0`)

- **`_compress_into_gamut` (`agx.c:707-771`) is reassociated, and the fixtures are sensitive to it.** The compiled
  body (`+0x307`..`+0x4D9`) distributes and regroups both compensated-luminance expressions instead of evaluating
  `max_opp - opp_y + input_y` left to right. The two blocks are `+0x384`..`+0x3DF` and `+0x48F`..`+0x4D9`:
  - `y_compensate_negative = ((max_opp + b*LB) - (o.g*LG + o.r*LR)) + ((LR*r + LG*g) - o.b*LB)`
  - `y_new = ((ro.b*LB + max_inv) - (oo.g*LG + oo.r*LR)) + ((LR*ro.r + LG*ro.g) - oo.b*LB)`

  Every term is visible: `mulss xmm8,[+0x3f8]` (the `0.1357…` weight on blue), `mulss xmm1,[+0x3fc]` (`0.2658…`
  on red), `addss xmm0,xmm1` / `addss xmm10,xmm1` for the two-term groups, `subss xmm7,xmm10` then
  `addss xmm7,xmm1` for the `(t1 - t2) + d` shape. This was the single largest gate-2 residual before it was
  matched (`synthetic__base-4` pixel 7: 8 945 226 ulp on channel 1; `nikon_z6_2__defaults` off by hundreds of ulp
  at the darker samples). → source order FAILED.
- **`floorf` folds to a `cvttss2si` sequence whose predicate is `f > x`, not `f >= x`.** Every instance in the
  outlined loop is `cvttss2si` → `cvtsi2ss` → `cmpnless` (predicate 6 = `!(f < x)`, inverted into a mask, then
  subtracted): `+0xA2B`, `+0xC61`, `+0xCE8`, `+0xD2F`. A value that is already an exact integer is left alone.
  `f >= x` looks equivalent but differs for exact integers, and it moved `rgb_2_hsv`'s hue by a whole sextant.
  → `f >= x` FAILED on **35** fixtures (worst: `nikon_z6_2__defaults` 64 ulp;
  `synthetic__look_original_hue_mix_ratio-min` 42 ulp).
- **The HSV sextant is `hue * (1/6f)`, not `hue / 6.f`** (`+0x9F6` and `+0xC38`, both `mulss` against `.rdata`
  `+0x408` = `0x3e2aaaab`). The blue offset is a separate `addss` against `.rdata` `+0x404` (`+0xE3A`, `+0xE54`).
  → `/ 6` FAILED on **99** fixtures (the hue is wrapped for nearly every pixel).
- **`_scaled_sigmoid` (`agx.c:563-571`) turns `_sigmoid`'s division into a reciprocal multiply.** The source is
  `scale * (u / powf(1 + powf(u, power), 1/power)) + ty` with `u = slope*(x - tx)/scale`. As emitted
  (toe branch `+0x7E7`..`+0x82C`): `u`, then `z = powf(u, power)`, then
  `(u * scale) * powf(1 + z, -1/power) + ty`, with `-1/power` formed at `+0x815` (`xorps` with `-0.0`) and the
  `scale` folded into the `u` product at `+0x803`. Because `powf(1+z, -1/p)` is not the exact reciprocal of
  `powf(1+z, 1/p)`, the two differ in the last bit. → keeping the division FAILED. (Re-associating `scale*u` as
  `u*scale` also passes; the fixtures do not discriminate a commutative multiply, so that is documented only.)
- **`_apply_slope_lift` (`agx.c:640-648`) is `(x + lift) * m`.** `+0xA66` (`addss xmm0,xmm6`) adds `lift` to `x`
  first, then `+0xA77` multiplies by the hoisted `m = slope / (1 + lift)` (`divss` at `+0xA6F`); it is not
  `m*x + b` with `b = lift*m`. → source form FAILED (`synthetic__look_lift-min`, `look_slope-max`, …).
- **`remainderf` is the x87 `fprem1` loop** (`+0xCA0`: `fld1` / `fld x` / `fprem1` / `fnstsw` / `test ah,0x4`),
  used by `_lerp_hue`. The port calls UCRT `remainderf`, same as the DLL.
- Alpha: `pix_out[3] = sanitised_in[3]` (`agx.c:1411`), after the same NaN→0 and ±1e6 clamp as RGB. Bit-exact on
  every fixture including `synthetic__special-values` (`NaN`, `±Inf`).

### Where the fixtures do **not** discriminate (kept at the source form or the asm form)

These were tested by substitution and stayed green either way; recorded so nobody "fixes" them later believing
they are load-bearing.

- Whether the toe's `actual_rise` reuses `(pivot_y - target_black) - toe_dy` or recomputes
  `toe_transition_y - target_black`: algebraically equal, and the fixture set does not separate them.
- Whether `intercept` shares the `slope * toe_transition_x` product used by the toe fallback (the listing does
  share it, spilling it to `[rsp+0x40]` at `+0x3AF` and re-reading it at `+0x54E`); recomputing is bit-identical
  because an f32 multiply is commutative and deterministic.
- `slope_matching_power` vs the shared product for `toe_fallback_power`: identical for the same reason.
- A hand-rolled `x - round(x)` in place of `remainderf` in `_lerp_hue`: the sampled hue differences never exceed
  ±0.5, so no fixture crosses the branch where `remainderf` and the round-to-nearest form differ. The port
  follows the asm (`fprem1` → UCRT `remainderf`), which is also what the source asks for.
- `_luminance_from_matrix` (`agx.c:483-489`) via `dt_apply_transposed_color_matrix` vs an inlined row-1 dot
  product: the same `(m0*r + m1*g) + m2*b` association, so both are exact.
- **`CLAMPF`'s NaN direction.** Both lowering sites send a NaN to the lower bound (`+0x127`→`+0x668` and
  `+0x5BF`→`+0x67B`, both via `comiss` setting CF), and the port reproduces that. But substituting the
  branch-free `fmaxf(lo, fminf(x, hi))` form — which sends NaN to the upper bound — also passes every fixture,
  so no case actually clamps a NaN. `auto-gamma-zero` builds the ingredients (`slope = -Inf`,
  `intercept = +Inf`, so the linear segment is NaN at `x = 0`) but never evaluates that point.

## The one exemption: `synthetic__singular-outbound`

The port is bit-exact on the derived parameters for this fixture (gate 1, 0 field diffs) but cannot reproduce its
RGB lanes, and should not try:

- `master_outset_ratio = 2`, `outset = {0.5, 0.5, 0.5}`, so every outbound scaling is
  `1 - 2*0.5 = 0`. `dt_rotate_and_scale_primary` then returns the white point for all three primaries, and
  `dt_make_transposed_matrices_from_primaries_and_whitepoint` builds a **rank-1** matrix: the assembled `tmp`
  (`agx.c:1309-1318`) is exactly all-zeros and its determinant is 0.
- `mat3SSEinv` (`libdarktable` RVA `0xd08c0`) tests `abs(det) < 1e-7` and, on failure, jumps straight to its
  epilogue (`1fd69193d` / `ja 1fd691a60`) **without writing the destination**. The destination,
  `rendering_to_base_transposed` (`agx.c:1318`), is an uninitialised local of `_create_matrices`, and
  `_create_matrices` discards the return code (`agx.c:1319`, and likewise `:1252`).
- The fixture's own note says what to do about it: *"Capture inversion failure and status, without treating
  undefined RGB as parity data"*, and the dossier ranks "singular inverse handling at extreme masters" as hazard
  1.

So the reference lanes are whatever that stack slot held in the s4 process. They are consistent with a rank-1
leftover: fitting `expected = M · rgb` over the 669 nonzero pixels gives rows that are proportional to each other
across all three columns (row 1 ≈ 2.615 × row 2, row 0 ≈ −1.43e9 × row 2). The values are finite but absurd
(−2.45e16, 4.48e7, 1.71e7 at pixel 1027). This is not a rounding difference to chase: matching it would mean
reproducing an allocator/stack accident.

What the port does: it substitutes a zeroed stand-in for the failed inverse (the documented, defined behaviour of
a matrix the DLL leaves unwritten) and reports the failure through
`create_matrices_checked(...) -> (…, outbound_singular: bool)`. The test uses that flag: for this fixture it
asserts the **failure is taken** and that **alpha is bit-exact on all 1028 pixels**, and skips the undefined RGB
lanes. The exemption is listed in one place (`UNDEFINED_RGB` in `tests/oracle.rs`) with the reason inline.

Gate-2 error table, the only non-exact case:

| case | max_abs | max_ulp | worst pixel / channel | expected | actual |
|---|---|---|---|---|---|
| `synthetic__singular-outbound` | 2.451381790e16 | 1521364577 | 212 / 0 | −2.4513818e16 | 0 |

All other 114 fixtures: `max_abs = 0`, `max_ulp = 0`, `alpha_ulp = 0`.

## Coverage the fixtures give

| branch | fixtures |
|---|---|
| `need_convex_toe` | 12 |
| `need_concave_shoulder` | 14 |
| both fallbacks at once | 8 |
| `look_tuned` (slope/lift/power/saturation) | 9 |
| `restore_hue` = false (`look_original_hue_mix_ratio = 0`) | 1 |
| `auto_gamma` = true (incl. the zero-gamma and fallback cases) | 6 |
| `toe_power` / `shoulder_power` at the 0.01 floor | 2 / 2 |
| `curve_pivot_x` at the `1 − 1e-6` clamp | 2 |
| `+Inf` in a derived field (`slope`, fallback powers/coefficients) | 14 instances |
| `base_primaries`: Rec2020 / Work / P3 / Adobe RGB / sRGB | 111 / 1 / 1 / 1 / 1 |
| non-identity `pipe_to_base` (Rec.709 pipe) | 4 |
| `look_lift = −1` (the divide-by-zero lift) | 1 |
| NaN / ±Inf input sanitiser (`special-values`) | 1 |

## Open items

- **No OpenCL path.** `process_cl` / `agx.cl` are deliberately out of scope; this is the CPU port only.
- **No optimisation.** The port is the s4 operation order, scalar. Per `docs/PORTING.md` the `rayon`/SIMD/LUT work
  is a separate gated step. `cargo clippy` reports four stylistic notes (an 8-argument `edge_t`, three
  index-only loops); they were left alone because restructuring them is that step's business, not a
  faithfulness question.
- **The GUI-derived paths have no fixtures**, so they are not ported and not tested: the pickers
  (`color_picker_apply`, `_apply_auto_*`), `gui_changed` renormalisation (`agx.c:1754-1812`),
  `_update_pivot_x` / `_adjust_relative_exposure_from_exposure_params`, the copy-post-from-pre callback, and
  `legacy_params` (every version < 7 jumps to the scene-referred default, `agx.c:276-298`). `dynamic_range_scaling`
  is stored in `Params` but, like the source, only used on those paths — it never reaches `commit_data`.
- **`base_primaries = 0` (export profile) has no fixture.** The port models it as the Rec2020 fallback, which is
  what `_agx_get_base_profile` (`agx.c:401-481`) does when no export profile is configured, but the
  "export profile configured and valid" branch is unexercised. All four named bases do have a pixel fixture, via
  the `synthetic__base-1..5` sweep (Work / Rec2020 / Display P3 / Adobe RGB / sRGB, 20 pixels each).
- **Only Rec.2020 and Rec.709 pipe work profiles are modelled.** Both are the only `type_work` values the s4
  captures used; a different work profile would need its captured `matrix_in_transposed` / primaries added to the
  table.
- **`synthetic__singular-outbound` cannot be closed** without a darktable build that initialises
  `rendering_to_base_transposed`; the undefined output is an oracle property. If P4-04 is ever re-captured with
  that local zero-initialised (or with `need_concave_shoulder`-style failure reporting), the fixture becomes
  comparable and should be moved out of `UNDEFINED_RGB`.
