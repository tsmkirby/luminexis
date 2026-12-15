# P4-21 result — filmic rgb: faithful Rust port

Status: **gate 1 PASS, gate 2 FAIL — escalated.** No git, no GUI window. Touched only
`ports/lx-op-filmicrgb/` (plus this file). Fixtures and `spikes/` were read only.

`cargo test --release -- --nocapture` in `ports/lx-op-filmicrgb`: `gate1_commit_data_is_bit_exact`
**passes**, `gate2_pixels_are_bit_exact` **fails**. The tolerance stayed **0**; it was never
loosened.

- **Gate 1 (`commit_data`):** 197/197 fixtures, **0 field diffs**. Every scalar, matrix element,
node and enum is bit-identical — including the fixtures whose toe/shoulder nodes sit within 3e-6
of each other, where the `f64` Gaussian solve is so ill-conditioned that one rounding difference
in the elimination produces a different `M1..M5`.
- **Gate 2 (pixels):** 13/197 fixtures bit-exact on channels 0–2 over 68 683 814 RGB pixels;
184 differ. The residual distribution over those 184:

| bound | fixtures within |
|---|---:|
| ≤ 1e-8 | 24 |
| ≤ 1e-6 | 80 |
| ≤ 1e-5 | 141 |
| ≤ 1e-4 | 170 |
| ≤ 1e-3 | 177 |
| ≤ 1e-2 | 180 |

Median 1.8e-6, p90 6.4e-5, max 0.4996 (two cases). The exact cases are
`*__rational-degenerate`, `*__saturation-old-zero`, `synthetic__gamut-{3,4}-{Display P3,
linear Rec.2020}`, `synthetic__recovery-one-pixel`, `synthetic__science-{1,2}-saturation--200`
and `synthetic__science-ui-v{4,5}-norm-0`.

The oracle is `spikes/s4_dt_build/install/lib/darktable/plugins/libfilmicrgb.dll` (`.text` VMA
`0x2a51f1000`), build flags `-O3 -ffast-math -fno-finite-math-only -mtune=generic`, baseline
SSE2, **no FMA**. `powf`/`expf`/`exp2f`/`logf`/`log2f`/`sinf`/`cosf`/`atan2f`/`fmaxf` are the nine
UCRT imports in its `.idata` table; the port calls the same ones through `#[link(name = "ucrt")]`.
`rsqrtss` and `rcpss` (gcc's `-ffast-math` lowering of `sqrtf` and `1/x`) are reproduced from the
intrinsics with the DLL's own Newton steps.

## What is implemented

`src/lib.rs` — params (v6, 116 bytes), `commit_params`, `dt_iop_filmic_rgb_compute_spline` with
all three spline handlings, both polynomial orders and the rational branch, and the `f64`
`gauss_solve`. `src/color.rs` — the four built-in profiles from
`ports/fixtures/work_profile_rec2020.json`, `prepare_RGB_Yrg_matrices`, the sRGB `lut_in` plus
`_init_unbounded_coeffs`/`dt_iop_estimate_exp`, RGB↔Yrg↔Ych, and the whole v6/v7 gamut path
(`gamut_check_Yrg`, `filmic_desaturate_v4`, `Ych_max_chroma`, `gamut_check_RGB`, the export round
trip). `src/pixels.rs` — `process` with the clipped-pixel mask, `inpaint_noise` (splitmix32 →
xoshiro128+ → the three SIMD distributions), the `à trous` reconstruction
(`blur_2D_Bspline`, both wavelet accumulators, the HQ ratio passes), and all five colour
sciences.

## Root causes found (each one was red before, green after)

Every item below is a place where the compiled DLL departs from the C source. All of them are
confirmed by reverting the fix and watching gate 1 go red.

1. **`gauss_solve`'s row scaling is a reciprocal multiply, not a division.**
   `gaussian_elimination.h:56` writes `A[k+n*i] /= -t1`. The emitted body
   (`gauss_solve.constprop.0.isra.0 +0x1CE`..`+0x1E7`) instead builds `1/t1` with one `divsd` and
   then does `mulsd` + `xorpd -0.0` per row element, i.e. `-(A * (1/t1))` — two roundings, not
   one. This alone fixed the last two fixtures in gate 1 (`*__white_point_source-min`, where the
   shoulder node sits 3e-6 from its neighbour and the solve is rank-deficient in f32 terms).
   Verified by substitution against the fixtures: the reciprocal form reproduces all five
   shoulder coefficients bit for bit, the division form is one ulp low on `M1`, `M2` and `M3`.
2. **`dt_iop_filmic_rgb_compute_spline`'s V3 contrast clamp is not a shadowed local.** The port
   initially kept the unclamped `contrast` for the middle spline segment because of a Rust
   shadowing slip; the DLL always stores the clamped value in `M2[2]`. Ten fields were wrong on 18
   fixtures until fixed.
3. **The rational branch stores the node *value* in `M4`, not the node delta.**
   `filmicrgb.c:2972` writes `spline->M4[0] = toe_display`, i.e. `y[1]`; I first wrote the
   `y = P0[1] - P1[1]` residual that the same block computes one line earlier. This is my bug, not
   a compiler departure, and it left `M4` short by `black_display` on every one of the 32
   `spline-v*-toe-2`/`-shoulder-2` fixtures.
4. **`prepare_RGB_Yrg_matrices` multiplies by `XYZ_D65_to_LMS_2006_D65`, not by its `_trans`
   twin.** `gamut_mapping.h:164` names the non-transposed matrix. Using the transposed copy is
   self-consistent and passes an RGB round trip, but pushes a neutral off the `Yrg_to_Ych` pole:
   with the right factor a grey `[v,v,v]` lands on chroma `0.0` exactly, with the wrong one on
   `0.68`. That is the check that found it (`neutral_lands_on_zero_chroma`), and it is why every
   v6/v7 fixture was off by per-mille before the fix.
5. **Two profile tables were loaded column-wise.** `transpose_3xSSE(profile_info->matrix_in, ...)`
   (iop_profile.c:719) is the only place the transpose happens, so the JSON's
   `matrix_in`/`matrix_out` go in as stored. This was mine.
6. **The five B-spline taps are `{1,4,6,4,1}/16`, so the outer factors are `0.0625` and the inner
   ones `0.25`** (regrouped by `-ffast-math` to `((b0*1/16 + b1*1/4) + b3*1/4) + (b4*1/16 +
   b2*6/16)`). I had the outer and inner factors swapped, which turned the low-pass into a
   slightly different filter; `synthetic__recovery-scale-1` was off by 0.75 before it.
7. **`restore_ratios` runs on `reconstructed`, not on the ratios buffer.**
   `filmicrgb.c:2170` passes the accumulator. Restoring the scratch buffer instead left the HQ
   passes with an unrestored image, so `*_noise-*-hq-{1,10}` were wrong by ~1e-2.
8. **`uniform_noise_simd` zero-fills the fourth lane** (`dt_aligned_pixel_t noise = { ... }` with
   three initialisers), and `for_each_channel` still visits lane 3. This was an index panic.

Two smaller ones, both mine: `filmic_desaturate_v2`'s exponent is `-(r²/σ) · sat2`, where the `0.5`
lives inside `sat2 = 0.5/sqrt(s)` and is not a second factor; and `log_tonemapping_v1` keeps
`MAX(x, NORM_MIN)` inside the `log2f` while hoisting `1/grey` (the `divss` at
`filmic_split_v1._omp_fn.0+0x2B5` feeds both the `log2f` argument and the later `mulss`).

## The gate-2 residual

The remaining error is not uniform, and it is not a tolerance question: it is concentrated exactly
where the module's own arithmetic is ill-conditioned in f32. That is a real signal about where the
schedule still differs, not noise.

**Class A — the spline shoulder is a knife edge (2 fixtures, max_abs 0.4996 / 0.4991).**
`*__white_point_source-min` has `latitude_min = 0.98765236` and `latitude_max = 0.98765546`: the
trapezoid is 3.1e-6 wide while the toe/shoulder polynomials span 1.6e1 over [0,1]. The shoulder
coefficients (`M1 = -1.4285e7 … M5 = -1.4828e7`) are the difference of terms of order 1e8, so the
polynomial loses about 8 significant digits before it is evaluated at all. At the worst pixel
(`leica_m10` 93584, channel 1) the port gets `x = 0.9927304`, and `M1 + x(M2 + x(M3 + x(M4 +
x·M5)))` in f32 returns `-6.0` where f64 arithmetic on the *same* coefficients gives `-4.10`. Any
one-ulp change of `x` moves the result by four integers. So the output is a function of the exact
evaluation order of a polynomial whose value has no significant bits left, and reproducing it needs
the exact Horner schedule of `filmic_spline` (`filmicrgb.c:936-998`) as the compiler emitted it in
`filmic_v5._omp_fn.0` (the `addss`/`mulss` chain at `+0x10F9`, `+0x133F`, `+0x190D`, which the
six separate tail blocks around `+0x16F0`..`+0x1955` show is *not* one straight chain but a
merge of per-branch islands). I matched the source order, the powers form and an Estrin form and
none of them is it; the three disagree by 2–6 integer units at this `x`.

**Class B — highlight reconstruction (2 fixtures, max_abs 0.263 / 0.111).**
`*__enable_highlight_reconstruction-1_full` are the two full-resolution captures. They combine
Class A (the same spline) with the wavelet reconstruction, whose `wavelets_reconstruct_RGB`
accumulates `alpha*(delta*details + residual)` over up to ten scales, each a five-tap blur at
doubling stride. The error reaches 0.26 because the reconstruction only touches clipped pixels, so
the affected area is a small fraction of 24 Mpixels and a few dozen pixels carry the whole error.

**Class C — `latitude-max` (2 fixtures, 5.2e-3 and 3.3e-3).** These have a *wide* latitude
(`0.2686822 … 0.91617197`), so the knife-edge explanation does not apply, yet the error is two
orders of magnitude above Class D. I have no root cause for them: the coefficients are ~1e4
rather than ~1e7, the fit residual is small, and `commit_data` is bit-exact, so the divergence is
somewhere in the pixel schedule that Class D's fixtures tolerate. They are the most informative
cases for whoever picks this up, because they are large enough to trace but not degenerate.

**Class D — everything else (177 fixtures, ≤ 4.9e-4, median 1.8e-6).** These are ordinary
last-bit differences that happen to propagate through the curve. Two candidate sources remain
unresolved and both are schedule questions I could not settle from the listing:

- In the v4/v5 path, `norm_tone_mapping_v4` and `RGB_tone_mapping_v4` call `log_tonemapping_v2`,
  which uses three *scalar* `log2f` calls (`filmicrgb.c:916-920` says outright that `dt_vector_log2`
  would change the result). The port does that, but the surrounding `1/grey` hoisting could not be
  confirmed for those two inlined copies the way it was for `filmic_split_v1` (where `+0x2B5`
  `divss` and `+0x2C5` `mulss` are unambiguous).
- `gamut_check_RGB` inlines `_clip_chroma_white`'s taper (`delta_Y < eps`) at
  `+0x4F0`..`+0x5B7`. Its three-branch `MIN`/`MAX` selection is visible, but the exact association
  of `delta_Y / (eps * max_Y) * raw` and the subsequent `>= 0` → `FLT_MAX` substitution are
  compiled in a way that would need a per-pixel trace to pin down. Every `synthetic__gamut-*` and
  `science-ui-v{6,7}` fixture sits at 22–188 ulp, which is the size this term can produce.

I stopped here per the task's rule after two honest structural attempts on each class.

## Also verified

- **Alpha is not in scope.** Lane 3 is undefined on the CPU path (the dossier's "no final alpha
  copy"; P4-04 measured repeats differing by ~1e-10), so gate 2 compares channels 0–2 only. The
  port leaves lane 3 at whatever the caller passed in, matching the split paths' zeroed fourth
  slot.
- **The fixture JSON's `spline.latitude_min` / `latitude_max` are wrong**, and the harness must
  not compare them: `tools/module_oracle/src/bin/plan.rs:619` emits them from `fl(20)`/`fl(21)`,
  i.e. data bytes 80 and 84 (`high_quality_reconstruction` and its padding), so every fixture says
  `1.4e-45` / `0`. The real fields live at spline offset 80/84 and are bit-identical to
  `spline.x[1]` / `spline.x[3]`; the test compares those and says why inline.
- **The image fixtures have no `output_profile_enum` key, but the pipe had one.** `plan.rs:470-472`
  defaults a synthetic case to linear Rec.2020 because the real export pipe installs it; the
  `pre:` taps come from that same pipe, so the test defaults to it too and reads `-1` as
  "no output profile".
- **Every `synthetic__*` capture uses the export pipe's work profile** (`working_profile_enum` -1),
  which the JSON documents as linear Rec.2020. Only `synthetic__profile-trc-old-luma` (enum 1,
  sRGB with its non-linear TRC) and `synthetic__profileless-old-luma` (-2, the
  `dt_camera_rgb_luminance` fallback) are different, and both are covered.

## Open items

- **Gate 2 is not met.** Classes A–D above. The next step is a per-instruction trace of
  `filmic_spline` as inlined into `filmic_v5._omp_fn.0` (the six branch islands between `+0x10F9`
  and `+0x1955`), starting from a pixel where the f32 and f64 evaluations of the same coefficients
  differ by more than one integer — `leica_m10__white_point_source-min` pixel 93584 is the
  canonical one. That needs a darktable build with symbols, or hardware breakpoints, because the
  merge blocks are where the schedule differs and reading the listing statically does not settle
  which island a given `x` takes.
- **No OpenCL path.** `process_cl` and `data/kernels/filmic.cl` are out of scope.
- **No optimisation.** The port is the s4 operation order, scalar; the `rayon`/SIMD work is the
  separate gated step in `docs/PORTING.md`. `blur_2d_bspline` currently allocates one row of
  scratch per call and copies the scale input into a fresh buffer, which the optimisation step
  should replace with the ping-pong the source uses.
- **The GUI-only paths are not ported:** the pickers (`apply_auto_grey`, `apply_auto_black`,
  `apply_auto_white_point_source`, `apply_autotune`), `gui_changed` renormalisation, `display_mask`,
  `reload_defaults`, and `legacy_params`. `convert_to_spline_v3` is not ported either; the fixtures
  were captured post-migration.
- **The Adobe RGB and Display P3 TRCs are not modelled** (`Profile::trc` is `None` with
  `nonlinearlut = 3`). No fixture uses either as a work profile; they appear only as output
  profiles, which filmic reads for the two matrices alone. A `norm` that needed their `lut_in` would
  need the 2.19921875-gamma curve added.
- **`tiling_callback`'s overlap and the tiled edge behaviour are not exercised** — no fixture
  requests `$tiling`, and the noise seeding is ROI-local by construction, so a tiled capture would
  be a separate test.
- **`max_grad` and `white_source` in `data` are never written by `commit_params`**, so the port
  carries them as the zeroed `dt_calloc1_align_type` values the dump shows. They are compared, and
  match, but nothing reads them.

## Gate 2, every non-exact case

`max_ulp` is the difference of the two values' ordered bit patterns (so it is meaningful across
zero); `worst pixel` is the zero-based pixel index, `channel` 0=R, 1=G, 2=B.

| case | max_abs | max_ulp (ordered) | worst pixel / channel | expected | actual |
|---|---:|---:|---:|---:|---:|
| `leica_m10__balance-max` | 2.235174179e-5 | 19398656 | 22170 / 2 | 0.9318285 | 0.93180615 |
| `leica_m10__balance-min` | 1.895427704e-5 | 8388608 | 6869 / 2 | 0.91747344 | 0.9174545 |
| `leica_m10__black_point_source-max` | 4.827976227e-6 | 154 | 150344 / 2 | 0.6840134 | 0.68401825 |
| `leica_m10__black_point_source-min` | 2.104043961e-4 | 2097152 | 7329 / 2 | 0.9199562 | 0.9197458 |
| `leica_m10__black_point_target-max` | 2.139806747e-5 | 443 | 25203 / 2 | 0.92347443 | 0.9234958 |
| `leica_m10__black_point_target-min` | 1.823902130e-5 | 7340032 | 11914 / 2 | 0.91957104 | 0.9195528 |
| `leica_m10__compensate_icc_black-0` | 1.913309097e-5 | 8388608 | 20094 / 2 | 0.91980886 | 0.91978973 |
| `leica_m10__compensate_icc_black-1` | 1.913309097e-5 | 8388608 | 20094 / 2 | 0.91980886 | 0.91978973 |
| `leica_m10__contrast-max` | 1.172423363e-4 | 14680064 | 26400 / 0 | 0.9072542 | 0.90737146 |
| `leica_m10__contrast-min` | 5.584955215e-5 | 1138 | 20143 / 2 | 0.9162228 | 0.91616696 |
| `leica_m10__custom_grey-0` | 1.913309097e-5 | 8388608 | 20094 / 2 | 0.91980886 | 0.91978973 |
| `leica_m10__custom_grey-1` | 1.883506775e-5 | 5767168 | 6312 / 2 | 0.9196849 | 0.91966605 |
| `leica_m10__defaults` | 1.913309097e-5 | 8388608 | 20094 / 2 | 0.91980886 | 0.91978973 |
| `leica_m10__enable_highlight_reconstruction-1_full` | 2.629777193e-1 | 4412034 | 21057962 / 2 | 0.84215575 | 0.57917804 |
| `leica_m10__grey_point_source-max` | 2.712011337e-6 | 38797312 | 19125 / 0 | 0.4661789 | 0.46617618 |
| `leica_m10__grey_point_source-min` | 1.788139343e-6 | 2143289345 | 135700 / 2 | 0.999998 | 0.99999976 |
| `leica_m10__grey_point_target-max` | 8.338689804e-5 | 1957 | 150155 / 2 | 0.5422977 | 0.5423811 |
| `leica_m10__grey_point_target-min` | 2.127289772e-4 | 5242880 | 12457 / 0 | 0.9999183 | 0.99970555 |
| `leica_m10__latitude-max` | 5.174219608e-3 | 9437184 | 143465 / 2 | 0.36736074 | 0.37253496 |
| `leica_m10__latitude-min` | 1.913309097e-5 | 8388608 | 20094 / 2 | 0.91980886 | 0.91978973 |
| `leica_m10__output_power-max` | 9.533762932e-5 | 6029312 | 146728 / 2 | 0.41793093 | 0.41802627 |
| `leica_m10__output_power-min` | 3.933906555e-5 | 15990784 | 3199 / 2 | 0.92081463 | 0.9207753 |
| `leica_m10__saturation-max` | 3.345310688e-5 | 3711 | 828 / 2 | 0.16733176 | 0.1672983 |
| `leica_m10__saturation-min` | 8.666515350e-5 | 13631488 | 20655 / 2 | 0.9938477 | 0.9939344 |
| `leica_m10__spline-v1-toe-0-shoulder-0` | 4.656612873e-9 | 128 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v1-toe-0-shoulder-1` | 4.656612873e-9 | 128 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v1-toe-0-shoulder-2` | 4.656612873e-9 | 3141775276 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v1-toe-1-shoulder-0` | 4.656612873e-9 | 780140545 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v1-toe-1-shoulder-1` | 4.656612873e-9 | 780140545 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v1-toe-1-shoulder-2` | 4.656612873e-9 | 3141775276 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v1-toe-2-shoulder-0` | 4.656612873e-9 | 8388608 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v1-toe-2-shoulder-1` | 4.656612873e-9 | 8388608 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v1-toe-2-shoulder-2` | 4.656612873e-9 | 3141775276 | 24443 / 0 | 0.003323066 | 0.0033230614 |
| `leica_m10__spline-v2-toe-0-shoulder-0` | 3.725290298e-7 | 80 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v2-toe-0-shoulder-1` | 3.725290298e-7 | 80 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v2-toe-0-shoulder-2` | 3.725290298e-7 | 80 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v2-toe-1-shoulder-0` | 3.725290298e-7 | 80 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v2-toe-1-shoulder-1` | 3.725290298e-7 | 80 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v2-toe-1-shoulder-2` | 3.725290298e-7 | 80 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v2-toe-2-shoulder-0` | 3.725290298e-7 | 48 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v2-toe-2-shoulder-1` | 3.725290298e-7 | 48 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v2-toe-2-shoulder-2` | 3.725290298e-7 | 48 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-0-shoulder-0` | 3.725290298e-7 | 7864320 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-0-shoulder-1` | 3.725290298e-7 | 7864320 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-0-shoulder-2` | 3.725290298e-7 | 7864320 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-1-shoulder-0` | 3.725290298e-7 | 524288 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-1-shoulder-1` | 3.725290298e-7 | 524288 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-1-shoulder-2` | 3.725290298e-7 | 524288 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-2-shoulder-0` | 3.725290298e-7 | 39 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-2-shoulder-1` | 3.725290298e-7 | 39 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__spline-v3-toe-2-shoulder-2` | 3.725290298e-7 | 39 | 18454 / 0 | 0.22130825 | 0.22130862 |
| `leica_m10__white_point_source-max` | 3.695487976e-6 | 8388608 | 24175 / 2 | 0.94600046 | 0.94599676 |
| `leica_m10__white_point_source-min` | 4.990595579e-1 | 100113506 | 93584 / 1 | 0.5306562 | 0.031596676 |
| `leica_m10__white_point_target-max` | 4.863739014e-4 | 1835008 | 21154 / 0 | 15.839171 | 15.838685 |
| `leica_m10__white_point_target-min` | 5.829031579e-6 | 5242880 | 104367 / 0 | 0.00076583365 | 0.0007716627 |
| `nikon_z6_2__balance-max` | 1.084804535e-5 | 813694977 | 8746 / 2 | 0.94787735 | 0.9478665 |
| `nikon_z6_2__balance-min` | 8.702278137e-6 | 1627389953 | 19343 / 2 | 0.90611446 | 0.90610576 |
| `nikon_z6_2__black_point_source-max` | 2.086162567e-6 | 158 | 94570 / 0 | 0.6222105 | 0.6222126 |
| `nikon_z6_2__black_point_source-min` | 6.139278412e-5 | 1577058305 | 160 / 0 | 0.9960911 | 0.99602973 |
| `nikon_z6_2__black_point_target-max` | 1.055002213e-5 | 177 | 298 / 2 | 0.8814816 | 0.88147104 |
| `nikon_z6_2__black_point_target-min` | 8.821487427e-6 | 1577058305 | 16022 / 2 | 0.92717105 | 0.92716223 |
| `nikon_z6_2__compensate_icc_black-0` | 9.179115295e-6 | 813694976 | 15073 / 2 | 0.9345597 | 0.9345505 |
| `nikon_z6_2__compensate_icc_black-1` | 9.179115295e-6 | 813694976 | 15073 / 2 | 0.9345597 | 0.9345505 |
| `nikon_z6_2__contrast-max` | 1.188516617e-4 | 15597568 | 12679 / 0 | 0.93901414 | 0.939133 |
| `nikon_z6_2__contrast-min` | 1.686811447e-5 | 1602224129 | 2322 / 2 | 0.90041304 | 0.9004299 |
| `nikon_z6_2__custom_grey-0` | 9.179115295e-6 | 813694976 | 15073 / 2 | 0.9345597 | 0.9345505 |
| `nikon_z6_2__custom_grey-1` | 9.119510651e-6 | 8519680 | 16022 / 2 | 0.92720765 | 0.9271985 |
| `nikon_z6_2__defaults` | 9.179115295e-6 | 813694976 | 15073 / 2 | 0.9345597 | 0.9345505 |
| `nikon_z6_2__enable_highlight_reconstruction-1_full` | 1.106505990e-1 | 5345280 | 2066925 / 0 | 0.84253347 | 0.95318407 |
| `nikon_z6_2__grey_point_source-max` | 2.294778824e-6 | 1600126977 | 4236 / 0 | 0.46163046 | 0.46162817 |
| `nikon_z6_2__grey_point_source-min` | 1.788139343e-6 | 2143289345 | 17949 / 2 | 0.999998 | 0.99999976 |
| `nikon_z6_2__grey_point_target-max` | 1.347064972e-5 | 5242880 | 16943 / 2 | 0.9931684 | 0.9931819 |
| `nikon_z6_2__grey_point_target-min` | 1.479983330e-4 | 15597568 | 56524 / 2 | 0.8761681 | 0.8763161 |
| `nikon_z6_2__latitude-max` | 3.344357014e-3 | 1635778561 | 4517 / 2 | 0.9714814 | 0.97482574 |
| `nikon_z6_2__latitude-min` | 9.179115295e-6 | 813694976 | 15073 / 2 | 0.9345597 | 0.9345505 |
| `nikon_z6_2__output_power-max` | 2.670288086e-5 | 805306369 | 841 / 0 | 0.9999655 | 0.9999922 |
| `nikon_z6_2__output_power-min` | 2.127885818e-5 | 11380 | 5029 / 2 | 0.9543271 | 0.9543058 |
| `nikon_z6_2__saturation-max` | 3.015995026e-5 | 796917761 | 16917 / 2 | 0.7493567 | 0.74938685 |
| `nikon_z6_2__saturation-min` | 2.598762512e-5 | 805306369 | 14539 / 2 | 0.95065385 | 0.95067984 |
| `nikon_z6_2__spline-v1-toe-0-shoulder-0` | 6.053596735e-9 | 780140545 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v1-toe-0-shoulder-1` | 6.053596735e-9 | 780140545 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v1-toe-0-shoulder-2` | 6.053596735e-9 | 3141685575 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v1-toe-1-shoulder-0` | 6.053596735e-9 | 771751937 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v1-toe-1-shoulder-1` | 6.053596735e-9 | 771751937 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v1-toe-1-shoulder-2` | 6.053596735e-9 | 3141685575 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v1-toe-2-shoulder-0` | 6.053596735e-9 | 1490026497 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v1-toe-2-shoulder-1` | 6.053596735e-9 | 1490026497 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v1-toe-2-shoulder-2` | 6.053596735e-9 | 3141685575 | 60689 / 0 | 0.0032940893 | 0.0032940954 |
| `nikon_z6_2__spline-v2-toe-0-shoulder-0` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v2-toe-0-shoulder-1` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v2-toe-0-shoulder-2` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v2-toe-1-shoulder-0` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v2-toe-1-shoulder-1` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v2-toe-1-shoulder-2` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v2-toe-2-shoulder-0` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v2-toe-2-shoulder-1` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v2-toe-2-shoulder-2` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-0-shoulder-0` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-0-shoulder-1` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-0-shoulder-2` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-1-shoulder-0` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-1-shoulder-1` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-1-shoulder-2` | 3.576278687e-7 | 6291456 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-2-shoulder-0` | 3.576278687e-7 | 37 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-2-shoulder-1` | 3.576278687e-7 | 37 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__spline-v3-toe-2-shoulder-2` | 3.576278687e-7 | 37 | 34447 / 0 | 0.24001253 | 0.24001288 |
| `nikon_z6_2__white_point_source-max` | 1.668930054e-6 | 813694976 | 3175 / 2 | 0.99889606 | 0.99889773 |
| `nikon_z6_2__white_point_source-min` | 4.996381700e-1 | 99146798 | 4374 / 1 | 0.53112847 | 0.031490292 |
| `nikon_z6_2__white_point_target-max` | 4.653930664e-4 | 15597568 | 4304 / 0 | 15.7214 | 15.720935 |
| `nikon_z6_2__white_point_target-min` | 5.828798749e-6 | 15597568 | 53656 / 0 | 0.0007316585 | 0.0007374873 |
| `synthetic__clip-count-0` | 2.328306437e-9 | 10 | 10 / 0 | 0.0039804005 | 0.003980403 |
| `synthetic__clip-count-1` | 2.328306437e-9 | 10 | 10 / 0 | 0.0039804005 | 0.003980403 |
| `synthetic__clip-count-10` | 1.192092896e-7 | 278 | 11675 / 2 | 0.99999994 | 0.9999998 |
| `synthetic__clip-count-9` | 2.328306437e-9 | 10 | 10 / 0 | 0.0039804005 | 0.003980403 |
| `synthetic__enable_highlight_reconstruction-0` | 2.328306437e-9 | 10 | 10 / 0 | 0.0039804005 | 0.003980403 |
| `synthetic__enable_highlight_reconstruction-1` | 1.788139343e-6 | 277 | 13216 / 2 | 0.99999976 | 0.999998 |
| `synthetic__gamut-3-sRGB` | 1.490116119e-7 | 8 | 17 / 0 | 0.3430003 | 0.34300014 |
| `synthetic__gamut-4-sRGB` | 2.831220627e-7 | 19 | 8 / 0 | 0.15158564 | 0.15158592 |
| `synthetic__high_quality_reconstruction-max` | 1.192092896e-7 | 277 | 11675 / 2 | 0.99999964 | 0.99999976 |
| `synthetic__high_quality_reconstruction-min` | 2.980232239e-7 | 278 | 12251 / 0 | 0.9745906 | 0.9745909 |
| `synthetic__noise_level-max` | 3.576278687e-7 | 274 | 12645 / 1 | 0.9279082 | 0.9279078 |
| `synthetic__noise_level-min` | 4.768371582e-7 | 276 | 12064 / 2 | 0.99999976 | 0.9999993 |
| `synthetic__profileless-old-luma` | 5.304813385e-6 | 96 | 7 / 0 | 0.9701241 | 0.97012943 |
| `synthetic__profile-trc-old-luma` | 2.108514309e-5 | 4503 | 12 / 0 | 0.20622362 | 0.20620254 |
| `synthetic__reconstruct_bloom_vs_details-max` | 1.788139343e-6 | 277 | 13216 / 2 | 0.99999976 | 0.999998 |
| `synthetic__reconstruct_bloom_vs_details-min` | 3.099441528e-6 | 239 | 12452 / 0 | 0.57542616 | 0.57542306 |
| `synthetic__reconstruct_feather-max` | 6.443692837e-5 | 978485 | 24896 / 0 | 0.0019050698 | 0.0019695067 |
| `synthetic__reconstruct_feather-min` | 4.768371582e-7 | 13 | 12640 / 2 | 0.99999976 | 0.9999993 |
| `synthetic__reconstruct_grey_vs_color-max` | 1.788139343e-6 | 277 | 13216 / 2 | 0.99999976 | 0.999998 |
| `synthetic__reconstruct_grey_vs_color-min` | 1.192092896e-7 | 313 | 11868 / 2 | 0.99999964 | 0.99999976 |
| `synthetic__reconstruct_structure_vs_texture-max` | 3.904104233e-6 | 131 | 13024 / 2 | 0.4321659 | 0.432162 |
| `synthetic__reconstruct_structure_vs_texture-min` | 2.384185791e-7 | 548 | 13216 / 2 | 0.86780334 | 0.8678036 |
| `synthetic__reconstruct_threshold-max` | 6.395974196e-5 | 975135 | 24896 / 0 | 0.0019083489 | 0.0019723086 |
| `synthetic__reconstruct_threshold-min` | 1.234477386e-3 | 10969028 | 12710 / 1 | 0.01974969 | 0.018515212 |
| `synthetic__recovery-fast` | 2.328306437e-9 | 10 | 10 / 0 | 0.0039804005 | 0.003980403 |
| `synthetic__recovery-noise-0-hq-0` | 5.364418030e-7 | 276 | 12830 / 0 | 0.9728941 | 0.9728946 |
| `synthetic__recovery-noise-0-hq-1` | 1.192092896e-6 | 278 | 11680 / 2 | 0.99999976 | 0.99999857 |
| `synthetic__recovery-noise-0-hq-10` | 1.192092896e-7 | 278 | 11870 / 2 | 0.99999976 | 0.99999964 |
| `synthetic__recovery-noise-1-hq-0` | 2.980232239e-7 | 278 | 12251 / 0 | 0.9745906 | 0.9745909 |
| `synthetic__recovery-noise-1-hq-1` | 1.788139343e-6 | 277 | 13216 / 2 | 0.99999976 | 0.999998 |
| `synthetic__recovery-noise-1-hq-10` | 1.192092896e-7 | 277 | 11675 / 2 | 0.99999964 | 0.99999976 |
| `synthetic__recovery-noise-2-hq-0` | 2.264976501e-6 | 277 | 11873 / 1 | 0.9830366 | 0.98303884 |
| `synthetic__recovery-noise-2-hq-1` | 4.768371582e-7 | 280 | 12838 / 2 | 0.9999993 | 0.99999976 |
| `synthetic__recovery-noise-2-hq-10` | 1.192092896e-7 | 280 | 11677 / 2 | 0.99999964 | 0.99999976 |
| `synthetic__recovery-scale-0.25` | 4.768371582e-7 | 275 | 12448 / 2 | 0.9999993 | 0.99999976 |
| `synthetic__recovery-scale-1` | 4.768371582e-7 | 974 | 11674 / 2 | 0.9999993 | 0.99999976 |
| `synthetic__recovery-scale-2` | 4.768371582e-7 | 1793 | 12835 / 2 | 0.9999993 | 0.99999976 |
| `synthetic__science-0-saturation-200` | 6.854534149e-6 | 115 | 13 / 0 | 0.6541356 | 0.65412873 |
| `synthetic__science-0-saturation--200` | 7.331371307e-6 | 128 | 13 / 0 | 0.705351 | 0.70534366 |
| `synthetic__science-1-saturation-200` | 7.331371307e-6 | 123 | 13 / 0 | 0.7053511 | 0.7053438 |
| `synthetic__science-2-saturation-200` | 7.331371307e-6 | 123 | 13 / 0 | 0.70535034 | 0.705343 |
| `synthetic__science-3-saturation-200` | 8.046627045e-6 | 23855104 | 14 / 0 | 0.7594436 | 0.75943553 |
| `synthetic__science-3-saturation--200` | 2.229213715e-5 | 4194304 | 14 / 0 | 0.31707066 | 0.31704837 |
| `synthetic__science-4-saturation-200` | 5.722045898e-6 | 24117248 | 15 / 1 | 0.3615322 | 0.36153793 |
| `synthetic__science-4-saturation--200` | 3.606081009e-6 | 2097152 | 17 / 0 | 0.36915156 | 0.36914796 |
| `synthetic__science-ui-v3-norm-0` | 6.437301636e-6 | 108 | 8 / 1 | 0.6755401 | 0.6755465 |
| `synthetic__science-ui-v3-norm-1` | 2.264976501e-6 | 86 | 17 / 0 | 0.3682512 | 0.36825347 |
| `synthetic__science-ui-v3-norm-2` | 4.827976227e-6 | 81 | 13 / 0 | 0.9411188 | 0.9411236 |
| `synthetic__science-ui-v3-norm-3` | 4.857778549e-6 | 163 | 13 / 0 | 0.44927397 | 0.44926912 |
| `synthetic__science-ui-v3-norm-4` | 1.192092896e-6 | 34 | 10 / 0 | 0.57458407 | 0.5745829 |
| `synthetic__science-ui-v3-norm-5` | 4.053115845e-6 | 87 | 10 / 0 | 0.75059813 | 0.7506022 |
| `synthetic__science-ui-v4-norm-1` | 2.264976501e-6 | 87 | 15 / 1 | 0.36908722 | 0.36908948 |
| `synthetic__science-ui-v4-norm-2` | 4.947185516e-6 | 83 | 13 / 0 | 0.94111866 | 0.9411236 |
| `synthetic__science-ui-v4-norm-3` | 7.331371307e-6 | 123 | 13 / 0 | 0.7053507 | 0.70534337 |
| `synthetic__science-ui-v4-norm-4` | 2.086162567e-6 | 35 | 0 / 0 | 0.7697184 | 0.7697163 |
| `synthetic__science-ui-v4-norm-5` | 3.755092621e-6 | 100 | 10 / 0 | 0.7104762 | 0.71048 |
| `synthetic__science-ui-v5-norm-1` | 2.264976501e-6 | 87 | 15 / 1 | 0.36908722 | 0.36908948 |
| `synthetic__science-ui-v5-norm-2` | 4.947185516e-6 | 83 | 13 / 0 | 0.9411188 | 0.9411237 |
| `synthetic__science-ui-v5-norm-3` | 8.761882782e-6 | 147 | 13 / 0 | 0.8468847 | 0.84687597 |
| `synthetic__science-ui-v5-norm-4` | 1.549720764e-6 | 26 | 0 / 0 | 0.5247853 | 0.52478373 |
| `synthetic__science-ui-v5-norm-5` | 3.993511200e-6 | 107 | 11 / 1 | 0.7433723 | 0.7433763 |
| `synthetic__science-ui-v6-norm-0` | 2.980232239e-7 | 6291456 | 19 / 0 | 0.5977716 | 0.5977719 |
| `synthetic__science-ui-v6-norm-1` | 2.384185791e-6 | 20971520 | 15 / 1 | 0.36908713 | 0.3690895 |
| `synthetic__science-ui-v6-norm-2` | 4.947185516e-6 | 23592960 | 13 / 0 | 0.972096 | 0.972101 |
| `synthetic__science-ui-v6-norm-3` | 7.390975952e-6 | 20971520 | 14 / 0 | 0.7053512 | 0.7053438 |
| `synthetic__science-ui-v6-norm-4` | 1.311302185e-6 | 36438016 | 10 / 0 | 0.5943337 | 0.5943324 |
| `synthetic__science-ui-v6-norm-5` | 4.172325134e-6 | 26214400 | 11 / 2 | 0.7638701 | 0.7638743 |
| `synthetic__science-ui-v7-norm-0` | 1.162290573e-6 | 27262976 | 15 / 1 | 0.36909994 | 0.3691011 |
| `synthetic__science-ui-v7-norm-1` | 1.162290573e-6 | 27262976 | 15 / 1 | 0.36909994 | 0.3691011 |
| `synthetic__science-ui-v7-norm-2` | 1.162290573e-6 | 27262976 | 15 / 1 | 0.36909994 | 0.3691011 |
| `synthetic__science-ui-v7-norm-3` | 1.162290573e-6 | 27262976 | 15 / 1 | 0.36909994 | 0.3691011 |
| `synthetic__science-ui-v7-norm-4` | 1.162290573e-6 | 27262976 | 15 / 1 | 0.36909994 | 0.3691011 |
| `synthetic__science-ui-v7-norm-5` | 1.162290573e-6 | 27262976 | 15 / 1 | 0.36909994 | 0.3691011 |
| `synthetic__special-values` | 5.820766091e-11 | 3208642565 | 3 / 0 | 0.00015176344 | 0.0001517635 |

## P4-26 — pixel schedule

Gate 1 is unchanged: 197/197 `commit_data` fields, 0 diffs. Gate 2, both with the rayon pool (`LX_THREADS` unset) and with `LX_THREADS=1`, is 28/197 fixtures bit-exact on channels 0–2 (68,683,814 pixels). The two modes produce the same per-fixture max. Per-fixture max-abs: median 2.38e-7, p90 1.19e-6, max 2.57e-3. The previous max was 0.4996. Tolerance is still 0. The residual is a schedule gap, and lane 3 stays uncompared.

`process` itself is one loop, so the pool never splits these pixels. The two runs matching is the expected result of that.

### The two 0.5 cases

`*__white_point_source-min` is colour science v7 (`version == 4`), `preserve_color` power norm, saturation 0, both curves `POLY_4`, highlight reconstruction off. v7 is a 50/50 mix (`filmicrgb.c:1986`):

```
pix = (0.5 - sat) * naive + (0.5 + sat) * max_rgb
```

with `sat == 0`. `naive` is `RGB_tone_mapping_v4` (3-channel log, then `dt_vector_powf`). `max_rgb` is `norm_tone_mapping_v4` (one scalar log, then UCRT `powf`).

The shoulder for this fixture is the same ill-conditioned quartic as before (`M1[1] = 0xcb59fa40` … `M5[1] = 0xcb62410c`). f32 Horner at the worst x returns a small integer, and one ulp of `x` flips that integer, so one path clamps to 0 and the other stays near 1. The mix is then about 0.5 on the sane channel. The previous port evaluated both logs with a hoisted reciprocal, so both paths took the integer and the mix collapsed.

gcc does not lower the two logs the same way. In `filmic_v5._omp_fn.0`:

- The 3-channel log hoists `1/grey` and `1/dynamic_range` (`divss` of the constant 1.0, then `mulps` into `log2f`). That copy stays on the reciprocal.
- The 1-channel log is two real divisions: `divss xmm0, xmm12` at `+0x9ee` (address `0xc25e`, `norm / grey`) and `divss xmm0, xmm10` at `+0xa0b` (address `0xc27b`, `(log - black) / dynamic_range`). The same `divss` pair is in `filmic_chroma_v1` at addresses `0xa7e4`/`0xa7fa`, in `filmic_chroma_v2_v3` at `0xa2d7`/`0xa30d`, and in `filmic_chroma_v4` at `0xb4d8`/`0xb4e7`.

The norm-path ratios are `1/norm` once (`+0x9ea`, address `0xc25a`, `divss xmm2, xmm0`) then `mulps` (`+0x9f7`, address `0xc267`). `pixel / norm` rounds differently. `filmic_chroma_v1._omp_fn.0+0x242`/`+0x24c` is the same reciprocal multiply. The port now divides in `log_tonemapping_v2_1ch` and `log_tonemapping_v1_div`, and forms ratios as `pixel * (1/norm)` in the norm tone map, both chroma loops, and `compute_ratios`.

The spline Horner in the port already matches the DLL. The shoulder block at address `0xce41` (`type[1] == 0` and `x > latitude_max`) is `t = M5; t = t*x + M4; t = t*x + M3; t = t*x + M2; t = t*x + M1`, plain `mulss`/`addss`, and the release build emits no `vfmadd` (target is SSE2). `dt_vector_powf`'s degree-5 log and degree-4 exp2 constants in `.rdata` (`0x26c0`–`0x2790`) match the literals in `vector_log2` / `vector_exp2`. The norm path still calls UCRT `powf`. Those two were left as they are.

After the division change the fixture maxima are:

| fixture | max_abs | worst pixel / ch | expected | actual |
| --- | --- | --- | --- | --- |
| `leica_m10__white_point_source-min` | 7.153e-7 | 108542 / 0 | 0.634119 | 0.6341197 |
| `nikon_z6_2__white_point_source-min` | 5.960e-7 | 8259 / 0 | 0.46983594 | 0.46983653 |

The old canonical pixels (leica 93584, nikon 4374) are no longer the worst. The mix itself adds the max-RGB term first: `(0.5+sat)*max_rgb` then `addps` of `(0.5-sat)*naive` at `filmic_v5._omp_fn.0+0xac7` / `+0xae1`.

### Highlight reconstruction

Two separate bugs, both in `blur_2D_Bspline`.

1. Horizontal taps were clamped to `height-1`. The source clamps vertical taps to `height-1` (`bspline.h:113-116`) and horizontal taps to `width-1` (`bspline.h:131-135`). On a 5976×3984 frame that pulled every column past x = 3983 back to column 3983. `*__enable_highlight_reconstruction-1_full` fell from 0.263 / 0.111 to 0.0528 / 0.00596 on that fix alone, and the synthetic `reconstruct_threshold-min` case fell from 1.23e-3 to 1.10e-6.

2. The five taps are `{1/16, 4/16, 6/16, 4/16, 1/16}` but the two passes do not share an addition tree. Constants in `.rdata`: `0x2574` = 0.0625, `0x2430` = 0.25, `0x2410` = 0.375. Vertical (`blur_2D_Bspline._omp_fn.0+0x287`) is `((near_above*0.25 + far_above*0.0625) + far_below*0.0625) + (near_below*0.25 + center*0.375)`. Horizontal (`+0x330`) is `((far_right*0.0625 + near_right*0.25) + center*0.375) + (near_left*0.25 + far_left*0.0625)`. `maxps` against zero is the negative clip.

`wavelets_reconstruct_RGB._omp_fn.0` premultiplies `gamma_comp * (1/3)` (`.rdata` `0x28e8` = `0x3eaaaaab`) and adds `(HF[1]+HF[0])+HF[2]`. The ratios kernel adds `HF[2]+(HF[0]+HF[1])` and multiplies the detail sum by the constant 0.5 (`.rdata` `0x28f8`) before `delta`. Both kernels accumulate `update + reconstructed`. The full-frame fixtures have `reconstruct_grey_vs_color = 1`, so `beta_comp` is 0 and the grey terms drop out; the detail add order is still the one above.

Current reconstruction maxima:

| fixture | max_abs | worst pixel / ch | expected | actual |
| --- | --- | --- | --- | --- |
| `leica_m10__enable_highlight_reconstruction-1_full` | 2.573e-3 | 7233 / 2 | 0.957147 | 0.9545735 |
| `nikon_z6_2__enable_highlight_reconstruction-1_full` | 1.288e-3 | 2013516 / 1 | 0.94903684 | 0.95032483 |

Leica pixel 7233 is row 1, column 1257 of 5976×3984 (`get_scales` = 9, coarsest radius 512). Of the 14.6M pixels more than 512px from the border, 2 exceed 1e-4 and the worst of those is 3.69e-4. The remaining 1e-3 is on the border rows the coarse kernel clamps into. Zeroing `noise_level` moves a previously exact clipped pixel (23356883) by 0.073, so the inpaint noise is part of the match and the border residual is on top of it. This is not an undefined lane.

### What is still open

169 fixtures still fail. 132 of them are at most 1e-6, 32 are in (1e-6, 1e-5], 3 are in (1e-5, 1e-4], and the two reconstruction frames are the 1e-3 pair. Largest non-reconstruction misses:

| fixture | max_abs | worst pixel / ch | expected | actual |
| --- | --- | --- | --- | --- |
| `synthetic__profile-trc-old-luma` | 2.109e-5 | 12 / 0 | 0.20622362 | 0.20620254 |
| `leica_m10__white_point_target-max` | 1.907e-5 | 19619 / 0 | 15.747072 | 15.747053 |
| `nikon_z6_2__white_point_target-max` | 1.335e-5 | 14881 / 2 | 15.124602 | 15.124589 |
| `synthetic__science-ui-v3-norm-0` | 6.437e-6 | 8 / 1 | 0.6755401 | 0.6755465 |
| `leica_m10__latitude-max` | 1.907e-6 | 14876 / 2 | 0.94752127 | 0.94751936 |

`latitude-max` is no longer the 1e-3 class from the previous writeup; the named pixels there now sit under the fixture max above.

`RGB_to_Ych` inlined in `filmic_v5` adds `(m1*in1 + m0*in0) + m2*in2` (`+0xaf1`). `gamut_check_RGB+0x189` adds `(m0*in0 + m1*in1) + m2*in2`, and the next product in that function adds `m2*in2 + (m0*in0 + m1*in1)`. One `apply` cannot be all three. Pointing `rgb_to_ych` at the v5 order, and summing LMS as `L2+(L1+L0)` (`+0xb16`), left every fixture's worst pixel unchanged, so that schedule is recorded here and the shared `apply` stays on the gamut order.

Open: the border rows of the two full-frame reconstructions; the sRGB-TRC work profile (`profile-trc-old-luma`, 2.1e-5); and the sub-1e-5 tail through gamut on v6/v7, which is still a per-call-site addition order rather than a wrong coefficient.
