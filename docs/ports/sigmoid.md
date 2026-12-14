# darktable 5.6.2 sigmoid source dossier

Source: `spikes/s4_dt_build/src/src/iop/sigmoid.c` (982 LOC); helpers in `common/custom_primaries.c` (94), `common/colorspaces.c`, `common/iop_profile.c`, `common/matrices.c`, `common/dttypes.h`, `data/kernels/sigmoid.cl`. Paths relative to `spikes/s4_dt_build/src/src/` unless noted. Introspection version **3** (`sigmoid.c:34`). Dossier only; no Rust.

## Riskiest porting hazards (10 lines)

1. `commit_params` (`:318-392`) derives `film_power`, `film_fog`, `paper_exposure` from f32 FINITE-DIFFERENCE slopes with `delta = 1e-6f` around 0.1845 (f32 ulp there is 1.5e-8, so each slope has ~0.6 percent resolution per ulp of `powf`). Any `powf` last-bit difference between the C runtime and Rust's libm moves `film_power` by up to ~1 percent and shifts the whole curve. Port the formulas exactly AND pin the `powf` implementation (or dump `dt_iop_sigmoid_data_t` as an intermediate oracle).
2. Release darktable is `-O3 -ffast-math -fno-finite-math-only` (`src/CMakeLists.txt:722`), so contraction (FMA), reassociation and `powf`/`expf` vectorised variants depend on `MARCH` and CPU. The oracle is not bit-reproducible across machines; fix a reference machine and record the build flags with every fixture.
3. Work-profile data is the LCMS-built, Bradford-D50, s15.16 matrix (Y row [0.279037, 0.675339, 0.045609]). Per-channel mode uses `matrix_in_transposed`/`matrix_out_transposed` only when `base_primaries != work profile` (pointer comparison!), and ALWAYS uses profile `primaries[3][2]`/`whitepoint[2]` derived from the ICC colorant/white tags via darktable's own `cmsCIEXYZ_to_xy` (`common/colorspaces.c:2532-2540`: the double XYZ is narrowed to f32 FIRST, then `dt_D50_XYZ_to_xyY` divides in f32). A textbook D65 Rec.2020 matrix or D65 primaries is wrong.
4. `base_primaries == WORK_PROFILE` (default) vs `REC2020` give identity `pipe_to_base` only if the profile list returns the same pointer; otherwise a numerically non-identity `mat3SSEinv` round trip is applied. Mirror the pointer-identity logic, not "matrices are equal".
5. Matrices are stored TRANSPOSED and padded 4x4, multiplied with `dt_colormatrix_mul(dst, m1, m2)` (f32 accumulators, `j` order 0..2), applied with `dt_apply_transposed_color_matrix` (`out[r] = m[0][r]*in[0] + m[1][r]*in[1] + m[2][r]*in[2]`). The left-to-right operand order of every product encodes a different application order; get it wrong and the module silently becomes a different transform.
6. `mat3SSEinv` returns 1 and leaves `dst` UNWRITTEN when `|det| < 1e-7` (`common/matrices.c:23-50`); callers ignore the return value (`sigmoid.c:421, 466`). Extreme insets (0.99) or degenerate rotation can reach this. Treat as undefined, avoid in fixtures, and decide a Rust policy explicitly.
7. Two completely different kernels (per-channel with hue/energy preservation and primaries; RGB ratio with hyperbolic gamut compression). RGB ratio ignores inset/rotation/base primaries entirely and is the only one that uses `black_target`.
8. `_generalized_loglogistic_sigmoid` clamps negatives to 0 and replaces NaN with `magnitude`; `+Inf` input yields `film_response = inf`, `inf/inf = NaN`, therefore output = `white_target` (an intentional white clip). NaN in -> `fmaxf(NaN,0)=0` -> the black output; handle `fmaxf` NaN semantics exactly.
9. `_pixel_channel_order` tie-breaking (7 cases, strict vs non-strict compares) and the two-branch `_preserve_hue_and_energy` are discontinuous; fixtures with exactly equal channels, `r==g>b`, etc. are required.
10. Auto-apply: preset "scene-referred default" is created ONLY when conf `plugins/darkroom/workflow == "scene-referred (sigmoid)"` (`:227-246`), with defaults from introspection (contrast 1.5, skew 0, 100 percent white target, 0.0152 percent black). OpenCL kernels use `pow`/`isnan` OpenCL builtins (not bit-exact with the CPU) and take transposed-then-re-transposed matrices (`:~797-812`); the CPU path is the oracle.

## 1. Call graph and LOC (processing path)

| Function | Lines (LOC) | Kind |
|---|---|---|
| `commit_params()` | `sigmoid.c:318-392` (75) | pure maths into `piece->data`; does NOT read the work profile |
| `_generalized_loglogistic_sigmoid()` | `:300-316` (17) | pure f32 (called 4x in `commit_params`, per-pixel in process) |
| `process()` | `:764-780` (17) | dispatch on `color_processing` |
| `process_loglogistic_per_channel()` | `:703-761` (59) | pipe state (reads pipe work profile, adds base profile to `dev->allprofile_info`), per-pixel loop |
| `_calculate_adjusted_primaries()` | `:394-468` (75) | builds three 4x4 matrices once per `process` call (not cached in `piece->data`) |
| `_get_base_profile()` / `_get_base_profile_type()` | `:484-493` (10) / `:470-482` (13) | profile-list lookup/creation |
| `_desaturate_negative_values()` | `:495-506` (12) | pure |
| `_pixel_channel_order()` | `:513-564` (52) | pure |
| `_preserve_hue_and_energy()` | `:658-701` (44) | pure |
| `process_loglogistic_rgb_ratio()` | `:566-656` (91) | pure per-pixel |
| `dt_rotate_and_scale_primary()` | `common/custom_primaries.c:76-94` (19) + helpers `_determinant` (:23-29), `_intersect_line_segments` (:31-48), `_find_distance_to_edge` (:50-74) | pure f32 |
| `dt_make_transposed_matrices_from_primaries_and_whitepoint()` | `common/colorspaces.c:2577-2603` (27) + `_sanitizeY` (:2561-2575) | pure f32 |
| `dt_colormatrix_mul()` | `common/dttypes.h:205-217` (13) | pure f32 |
| `dt_apply_transposed_color_matrix()` | `common/colorspaces_inline_conversions.h:121-127` (7) | pure f32 |
| `mat3SSEinv()` | `common/matrices.c:23-50` (28) | pure f32, `float det` |
| `dt_ioppr_add_profile_info_to_list()` / `_ioppr_generate_profile_info()` | `common/iop_profile.c:803-826` / `:667-768` | builds profile info incl. `primaries`/`whitepoint` (`:721-722`) |
| `dt_colorspaces_get_primaries_and_whitepoint_from_profile()` | `common/colorspaces.c:2542-2559` (18) | LCMS tags -> `cmsCIEXYZ_to_xy` |
| `_colorspaces_get_matrix_from_profile()` | `common/colorspaces.c:108-232` (125) | matrix_in/out from colorants (+`mat3SSEinv` for out) |
| `min3f()` | `common/dttypes.h:271-274` | `fminf(fminf(a[0],a[1]),a[2])` |
| `process_cl()` and kernels | `sigmoid.c:785-838`; `data/kernels/sigmoid.cl` | OpenCL only |

`process_loglogistic_per_channel` per-pixel order (`:727-760`):
1. `dt_apply_transposed_color_matrix(pix_in, pipe_to_base, pix_in_base)`
2. `_desaturate_negative_values(pix_in_base, pix_in_strict_positive)`
3. `dt_apply_transposed_color_matrix(pix_in_strict_positive, base_to_rendering, rendering_RGB)`
4. `per_channel[c] = _generalized_loglogistic_sigmoid(rendering_RGB[c], white_target, paper_exp, film_fog, contrast_power, skew_power)`, with `for_each_channel` = 4 iterations (`DT_PIXEL_SIMD_CHANNELS`, `common/dttypes.h:69-72`; the 4th slot is garbage and is overwritten)
5. `_pixel_channel_order(rendering_RGB, &order)`; `_preserve_hue_and_energy(rendering_RGB, per_channel, per_channel_hue_corrected, order, hue_preservation)`
6. `dt_apply_transposed_color_matrix(per_channel_hue_corrected, rendering_to_pipe, pix_out)`; `pix_out[3] = pix_in[3]`.

## 2. Data

### Params (`sigmoid.c:57-72`), version 3
| Field | Type | Default | Min | Max |
|---|---|---|---|---|
| `middle_grey_contrast` | float | 1.5 | 0.1 | 10.0 |
| `contrast_skewness` | float | 0.0 | -1.0 | 1.0 |
| `display_white_target` | float | 100.0 | 20.0 | 1600.0 |
| `display_black_target` | float | 0.0152 | 0.0 | 15.0 |
| `color_processing` | `dt_iop_sigmoid_methods_type_t` (int) | `DT_SIGMOID_METHOD_PER_CHANNEL` | | |
| `hue_preservation` | float | 100.0 | 0.0 | 100.0 |
| `red_inset` | float | 0.0 | 0.0 | 0.99 |
| `red_rotation` | float | 0.0 | -0.4 | 0.4 (radians) |
| `green_inset`, `green_rotation`, `blue_inset`, `blue_rotation` | float | 0.0 | as red | as red |
| `purity` | float | 0.0 | 0.0 | 1.0 |
| `base_primaries` | `dt_iop_sigmoid_base_primaries_t` (int) | `DT_SIGMOID_WORK_PROFILE` | | |

`sizeof` = 15 x 4 = 60 bytes. Field order in memory exactly as listed in the table (white target and black target precede `color_processing`).

### legacy_params (`:75-142`), v1 and v2 to v3
`memcpy` of the v1 (6 fields) or v2 (13 fields) prefix into a `calloc`'d v3 struct. All added fields are 0 (inset 0, rotation 0, purity 0, `base_primaries = DT_SIGMOID_WORK_PROFILE = 0`). Note this means v1/v2 history gets `purity = 0` (default 0) and inset 0: no behavioural change.

### Data struct `dt_iop_sigmoid_data_t` (`:160-173`)
```c
float white_target; float black_target; float paper_exposure; float film_fog; float film_power; float paper_power;
dt_iop_sigmoid_methods_type_t color_processing; float hue_preservation; float inset[3]; float rotation[3];
float purity; dt_iop_sigmoid_base_primaries_t base_primaries;
```
`init_pipe` (`:859-862`) `calloc`s it. No LUTs, no stored matrices (they are rebuilt in every `process`).

## 3. Enums and constants (from source)
- `MIDDLE_GREY 0.1845f` (`:37`).
- `dt_iop_sigmoid_methods_type_t`: `DT_SIGMOID_METHOD_PER_CHANNEL = 0`, `DT_SIGMOID_METHOD_RGB_RATIO = 1`.
- `dt_iop_sigmoid_base_primaries_t`: `DT_SIGMOID_WORK_PROFILE = 0`, `DT_SIGMOID_REC2020 = 1`, `DT_SIGMOID_DISPLAY_P3 = 2`, `DT_SIGMOID_ADOBE_RGB = 3`, `DT_SIGMOID_SRGB = 4`.
- `_get_base_profile_type` (`:470-482`): SRGB -> `DT_COLORSPACE_SRGB`; DISPLAY_P3 -> `DT_COLORSPACE_DISPLAY_P3`; ADOBE_RGB -> `DT_COLORSPACE_ADOBERGB`; anything else (incl. REC2020) -> `DT_COLORSPACE_LIN_REC2020`. Profile looked up with filename `""` and intent `DT_INTENT_RELATIVE_COLORIMETRIC`.
- Literals: `delta = 1e-6f`; `ref_magnitude = 1.0f`; `ref_paper_power = 1.0f`; `ref_film_fog = 0.0f`; `temp_film_power = 1.0f`; `epsilon = 1e-6` in `rgb_ratio` (double literal narrowed to `const float`); `luma > 1e-9` (double comparison).
- `NORM_MIN`, `LUT_ELEM` are NOT used by this module.
- Presets (`init_presets`, `:227-292`): "neutral gray" (contrast 1.22, skew 0.65, hue 100), "ACES 100-nit like" (1.6, -0.2, hue 0), "Reinhard" (1.0, 0.0, RGB_RATIO), "smooth" (1.5, -0.2, PER_CHANNEL, hue 0, insets 0.1/0.1/0.15, rotations `deg2radf(2)`, `deg2radf(-1)`, `deg2radf(-3)`, purity 0, base REC2020). All share white 100, black 0.0152.
- Profile primaries source (iop_profile): `profile_info->grey = 0.1842f` default (unused here).

## 4. Numerics (all f32 unless noted)

### The sigmoid (`:300-316`)
```c
const float clamped_value = fmaxf(value, 0.0f);
const float film_response = powf(film_fog + clamped_value, film_power);
const float paper_response = magnitude * powf(film_response / (paper_exp + film_response), paper_power);
return dt_isnan(paper_response) ? magnitude : paper_response;
```
Operation order exactly as written (note the stable form; the pole form is only in the comment). `dt_isnan` = `isnan` (compiled with `-fno-finite-math-only`, `common/math.h:~96-102` keeps it live).

### commit_params (`:318-392`), order
1. `ref_film_power = middle_grey_contrast`; `ref_paper_exposure = powf(0.0f + MIDDLE_GREY, ref_film_power) * ((1.0f / MIDDLE_GREY) - 1.0f)`.
2. `ref_slope = (S(MG+delta, 1, ref_paper_exposure, 0, ref_film_power, 1) - S(MG-delta, ...)) / 2.0f / delta` (two divisions, left to right).
3. `paper_power = powf(5.0f, -contrast_skewness)`.
4. `temp_white_target = 0.01f * display_white_target`; `temp_white_grey_relation = powf(temp_white_target / MG, 1.0f / paper_power) - 1.0f`; `temp_paper_exposure = powf(MG, 1.0f) * temp_white_grey_relation`; `temp_slope` same finite difference with (magnitude = temp_white_target, film power 1, paper power = paper_power).
5. `film_power = ref_slope / temp_slope`.
6. `white_target = 0.01f * display_white_target`; `black_target = 0.01f * display_black_target`.
7. `white_grey_relation = powf(white_target / MG, 1.0f / paper_power) - 1.0f`; `white_black_relation = powf(black_target / white_target, -1.0f / paper_power) - 1.0f`.
8. `film_fog = MG * powf(wgr, 1/film_power) / (powf(wbr, 1/film_power) - powf(wgr, 1/film_power))` (note `1.0f / film_power` computed per call, three times).
9. `paper_exposure = powf(film_fog + MG, film_power) * white_grey_relation`.
10. `hue_preservation = fminf(fmaxf(0.01f * hue_preservation, 0.0f), 1.0f)`; copy purity, insets, rotations, base_primaries, color_processing.
Edge cases: `display_black_target == 0` gives `white_black_relation = powf(0, negative) - 1 = inf`, `powf(inf, 1/film_power) = inf` and `film_fog = MG*x / (inf - x) = 0`. So black 0 yields `film_fog = 0` through inf arithmetic (needs Inf-faithful `powf`, and `-fno-finite-math-only` is what makes this legal). `contrast 1.0` etc. fine.

### Per-channel matrices (`_calculate_adjusted_primaries`, `:394-468`)
- `pipe_work_profile != base_profile` (pointer compare): `dt_colormatrix_mul(pipe_to_base, pipe->matrix_in_transposed, base->matrix_out_transposed)`; `mat3SSEinv(base_to_pipe, pipe_to_base)`. Else both are identity (diagonal `i == j && i < 3` = 1, all else 0 including the 4th diagonal).
- For each `i` in 0..2: `dt_rotate_and_scale_primary(base, 1.f - inset[i], rotation[i], i, custom_primaries[i])`; `dt_make_transposed_matrices_from_primaries_and_whitepoint(custom_primaries, base->whitepoint, custom_to_XYZ)`; `base_to_rendering = mul(custom_to_XYZ, base->matrix_out_transposed)`.
- Second pass with `scaling = 1.f - purity * inset[i]` (same rotation): `tmp = mul(custom_to_XYZ, base->matrix_out_transposed)`; `rendering_to_base = mat3SSEinv(tmp)`; `rendering_to_pipe = mul(rendering_to_base, base_to_pipe)`.
- Application-order semantics (because `out = M^T in` and stored `mul(X,Y)` applies `X^T` first, then `Y^T`): `pipe_to_base`: pipe RGB -> XYZ D50 -> base RGB. `base_to_rendering`: reinterpret base RGB as custom-primaries RGB -> XYZ D50 -> base RGB (the inset+rotation matrix). `rendering_to_pipe`: inverse of the purity-restored inset, then base -> pipe.
- `dt_rotate_and_scale_primary` (`common/custom_primaries.c`): `dx = prim[i][0]-white[0]`, `dy = prim[i][1]-white[1]`, `angle = atan2f(dy,dx) + rotation`, `cos_angle = cosf(angle)`, `sin_angle = sinf(angle)`, `distance_to_edge = _find_distance_to_edge(profile, cos, sin)` (min over the three triangle edges of `_intersect_line_segments`; `FLT_MAX` for parallel/backward; denominator exactly 0 test), `new = white + scaling * distance_to_edge * (cos, sin)` with product order `scaling * distance_to_edge * cos_angle`.
- `_intersect_line_segments` returns `t` as the ray parameter along the (white, white+(cos,sin)) ray (t >= 0 test), NOT checking the segment parameter u in [0,1]: the three edge lines are treated as infinite lines; the min over positive t picks the nearest edge crossing.
- `dt_make_transposed_matrices_from_primaries_and_whitepoint` (`colorspaces.c:2577`): rows `[x/y, 1, (1-x-y)/y]` with `y = _sanitizeY(y)` (clamps to +-FLT_EPSILON within, to avoid /0); `mat3SSEinv`; `scale = apply_transposed(XYZ_white, inverse)`; `RGB_to_XYZ_transposed[i][j] = scale[i] * primaries_matrix[i][j]`. Whitepoint XYZ uses `whitepoint[0]/y, 1, (1-x-y)/y` with `y=_sanitizeY(whitepoint[1])`.
- `mat3SSEinv` (`common/matrices.c`): `float det`, `epsilon = 1e-7f`, `invDet = 1.f/det`; cofactor expressions exactly as in the source (`A(3,3)*A(2,2) - A(3,2)*A(2,3)` etc.); padded 4th row/column ignored and not written.

### Per-pixel details
- `_desaturate_negative_values` (`:495-506`): `pixel_average = fmaxf((r+g+b)/3.0f, 0.0f)`; `min_value = min3f(pix)`; `saturation_factor = min_value < 0 ? -pixel_average / (min_value - pixel_average) : 1.0f`; `out[c] = avg + factor * (in[c] - avg)` for all 4 channels. Division sign: min<0 and avg>=0 so denominator < 0.
- `_pixel_channel_order` (`:513-564`) 7 cases: (r>=g: (g>b -> max r, mid g, min b); (b>r -> max b, mid r, min g); (b>g -> max r, mid b, min g); else r=g=b-ish -> max 0, mid 1, min 2); (g>r: (r>=b -> max g, mid r, min b); (b>g -> max b, mid g, min r); else max g, mid b, min r)). Compare order matters for ties; copy verbatim.
- `_preserve_hue_and_energy` (`:658-701`) : `chroma = in[max]-in[min]`; `midscale = chroma != 0.f ? (in[mid]-in[min])/chroma : 0.f`; `full_hue_correction = pc[min] + (pc[max]-pc[min]) * midscale`; `naive_hue_mid = (1-hp)*pc[mid] + hp*full`; `per_channel_energy = pc[0]+pc[1]+pc[2]`; `naive_hue_energy = pc[min] + naive_hue_mid + pc[max]` (this sum order: min, mid, max); `blend_factor = (in[min]+in[mid]) != 0 ? 2*in[min]/(in[min]+in[mid]) : 0`; `energy_target = blend*per_channel_energy + (1-blend)*naive_hue_energy`; branch `naive_hue_mid <= pc[mid]` computes `corrected_mid` with `(1-hp)*pc[mid] + hp*(midscale*pc[max] + (1-midscale)*(energy_target - pc[max]))` over `1 + hp*(1-midscale)`, writes `min = energy_target - pc[max] - corrected_mid`; else the mirror form. The input to the order and midscale is `rendering_RGB` (post-inset, pre-curve), not the original pixel.
- `rgb_ratio` (`:566-656`): `luma = (r+g+b)/3.0f` on the desaturated pixel; `mapped_luma = S(luma, white_target, ...)`; if `luma > 1e-9` scale all channels by `mapped_luma/luma` else set all to `mapped_luma`; then `epsilon = 1e-6`; `display_border_vs_chroma_white = (white_target - mapped_luma) / (pixel_max - mapped_luma + epsilon)`; `..._black = (black_target - mapped_luma) / (pixel_min - mapped_luma - epsilon)`; `min` of the two via `fminf`; `chroma_vs_mapping_border = (mapped_luma - pixel_min) / (mapped_luma + epsilon)`; `pixel_chroma_adjustment = 1/(cvmb * dbvc + epsilon)`; `hyperbolic_chroma = 2*cvmb / (1 - cvmb*cvmb + epsilon) * pca`; `hyperbolic_z = sqrtf(hc*hc + 1)`; `chroma_factor = hc / (1 + hz) * dbvc`; `out = mapped_luma + chroma_factor * (pre_out - mapped_luma)`; alpha copied. Uses `npixels = roi_in->width * roi_in->height`.
- Integer ops: none (all float; loops `k += 4`).
- Lookups/LUTs: none. No interpolation.

## 5. Environment
- `default_colorspace` = `IOP_CS_RGB`; description "linear, RGB, scene-referred" in, out "linear, RGB, display-referred" (the output is NOT gamma-encoded here; `colorout` and the output profile apply the OETF later). Pipeline position (`common/iop_order.c`: `v50_order` starts at `:298`, `sigmoid` entry `{45.3f}` at `:377`): AFTER `colorin` (28.0) and `colorbalancergb` (41.5), `basecurve` (44.0), `filmic` (45.0), BEFORE `agx` (45.5) and `colorout` (70.0). Therefore it operates in the pipe WORK profile (default linear Rec.2020), per `dt_ioppr_get_pipe_work_profile_info(piece->pipe)`.
- Work profile = `DT_COLORSPACE_LIN_REC2020` built with `cmsCreateRGBProfile(D65xyY = {0.31271, 0.32902, 1.0}, Rec2020 {0.708,0.292; 0.170,0.797; 0.131,0.046}, gamma 1.0)` (`common/colorspaces.c:677-688`, `:64-68`, `common/colorspaces.h:38`), wrapped by `_create_lcms_profile` (`:285-340`, `v2 = TRUE` so profile version 2.4). LCMS adapts colorants to D50 with Bradford and writes them as s15.16. `matrix_in` = colorants (rows X, Y, Z; columns R, G, B), floats cast from the double s15.16 values; `matrix_out = mat3SSEinv(matrix_in)` in f32 (`colorspaces.c:~165-180`, `mat3SSEinv(matrix_tmp, tmp)`); `*_transposed` = `transpose_3xSSE`. `lutsize = 0` (`iop_profile.c:813`), linear TRC, so `nonlinearlut = 0`.
  - Independent re-derivation attempted for this dossier (Python, LCMS algorithm re-implemented in f64: build RGB->XYZ D65, Bradford to D50 = {0.9642, 1.0, 0.8249}, floor(x*65536+0.5)/65536) gave Y row [0.279037476, 0.675354004, 0.045608521], row X [0.673477173, 0.165679932, 0.125045776], row Z [-0.001937866, 0.029983521, 0.796844482]. The Y row is within 1.5e-5 of the project reference [0.279037, 0.675339, 0.045609] on G (so an independent re-derivation is NOT exact). Do not hand-derive: dump the actual `matrix_in`, `matrix_out`, `primaries`, `whitepoint` from a darktable run (profile struct) or by calling lcms2 `cmsCreateRGBProfile` with the same inputs and reading the tags.
  - `primaries[i]` = `cmsCIEXYZ_to_xy` of each colorant tag; `whitepoint` = `cmsCIEXYZ_to_xy` of the media white point tag (D50 as written by LCMS), via `dt_colorspaces_get_primaries_and_whitepoint_from_profile` (`colorspaces.c:2542-2559`) at `iop_profile.c:721`. (`cmsCIEXYZ_to_xy` is darktable's own function: XYZ narrowed to f32, `dt_D50_XYZ_to_xyY` (`colorspaces_inline_conversions.h:259-268`) clamps XYZ to >= 0, `sum = X+Y+Z` in f32, `x = X/sum`, `y = Y/sum`, fallback `D50xyY` if sum <= 0.)
  - The same pattern applies to sRGB, Display P3, Adobe RGB base profiles (LCMS-built, their own colorants adapted to D50).
- Other work profiles (user selects e.g. sRGB or file ICC): `primaries`, `whitepoint`, matrices change; matrix-only profiles required (`dt_is_valid_colormatrix`).
- Tiling: `flags()` = `IOP_FLAGS_INCLUDE_IN_STYLES | IOP_FLAGS_SUPPORTS_BLENDING` (`:210-213`): no tiling, no ROI expansion; pointwise, so no scale/ROI dependence between preview and export, except that preview and full pipes each have their own `piece->data` (the comment at `:766`).
- Blend: supports mask blending; preset blend colourspace `DEVELOP_BLEND_CS_RGB_SCENE`.

## 6. Hazards
- NaN/Inf: negatives are sanitised (clamp to zero; desaturation toward grey average); NaN pixel -> `fmaxf(NaN, 0) = 0` in the sigmoid but `_desaturate_negative_values` propagates NaN (`fmaxf` of NaN keeps the other arg for avg; `min3f` with NaN uses `fminf` semantics). Fixture-gate NaN/Inf inputs separately and expect implementation-defined behaviour under `-ffast-math`.
- No caches in `piece->data` except the commit result; matrices rebuilt and `dt_ioppr_add_profile_info_to_list` may append to `dev->allprofile_info` (a side effect on shared state).
- `base_primaries` change does not alter `piece->data` between commits (matrices depend on the work profile at process time, which can change without a commit).
- `black_target` is only used in `rgb_ratio`; in per-channel mode black target influences only via `film_fog`.
- OpenCL (`process_cl`, `:785-838`): matrices are transposed back to row-major constant buffers; kernels `sigmoid_loglogistic_per_channel` / `rgb_ratio` in `data/kernels/sigmoid.cl` use `pow` (relaxed precision) and vector `float4` math, `_desaturate_negative_values` vectorised, and they read the alpha via `Areadpixel`. Use only as a cross-check.
- `-ffast-math` allows reassociation of the three-term channel sums (e.g. `(r+g+b)/3.0f`) in vectorised loops; the oracle may differ in the last bit between builds.

## 7. Oracle plan
Preferred oracle: a small C harness (or `darktable-cli` + debug dump) that links the module's `commit_params` and `process` and dumps (a) `dt_iop_sigmoid_data_t` and (b) the three matrices and (c) per-pixel output for a synthetic float RGB buffer, with the pipe work profile set to the LCMS-built linear Rec.2020. Fallback: `darktable-cli` 32-bit float TIFF exports of a linear-input scene with a minimal XMP history, accepting colorout/gamma in the chain.

Fixture cases (each branch):
1. Defaults (contrast 1.5, skew 0, white 100, black 0.0152, per-channel, hue 100, no insets). Grey ramp 0.0001..16 stops, plus saturated primaries and secondaries.
2. Curve sweep: contrast {0.7, 1.0, 1.22, 1.5, 1.6, 3, 10}; skew {-1, -0.65, 0, 0.65, 1}; white {20, 50, 100, 1600}; black {0, 0.0152, 1, 15}. Check `film_power`, `film_fog`, `paper_exposure`, `paper_power` first (from the data struct), then pixel outputs.
3. `color_processing = RGB_RATIO` with the same sweeps (+ pixels with luma 0, luma 1e-10, 1e-9, mapped values near white target).
4. Hue preservation {0, 25, 50, 100} with pixels covering all 7 channel orderings plus ties (r=g=b, r=g>b, r>g=b, g=b>r, r=b>g, ...).
5. Negative / out-of-gamut inputs: (-0.1, 0.5, 0.2), (-1, -1, -1), (-0.05, 0, 0), HDR values 1e3, 1e6, +Inf, NaN.
6. Primaries: base in {work (Rec.2020), Rec2020, P3, AdobeRGB, sRGB}; inset {0, 0.1, 0.5, 0.99}; rotation {-0.4, -0.1, 0.1, 0.4}; purity {0, 0.5, 1}; the "smooth" preset; and work profile = linear Rec.2020 vs sRGB (so `pipe != base` pointer branch is exercised, and the equal-pointer identity branch).
7. Presets: neutral gray, ACES 100-nit like, Reinhard, smooth.
8. Legacy params: v1 and v2 blobs.
9. Tiny/large buffers (1x1, 1xN) for loop boundaries; no ROI dependence expected, so one preview-scaled run (pipe scale 0.25) for confirmation.

Tolerance guidance (set by measured sensitivity, never loosened to pass):
- `commit_params` outputs: because `film_power` is a ratio of finite-difference slopes with ~0.6 percent resolution per `powf` ulp, treat `powf` agreement as the first gate. If Rust `powf` is bit-identical to the harness C runtime, require exact f32 equality of all six data fields; otherwise record the observed relative spread and set the pixel tolerance from it (expect up to ~1e-2 relative on `film_power`, which is an unacceptable pixel tolerance: fix the `powf`, do not widen it).
- Pixel output vs the same-machine harness: <= 4 ulp of f32 for non-pathological pixels; the per-channel path has two `powf` + one division per channel, so 2-4 ulp from libm differences is the floor.
- End-to-end vs darktable-cli: one output quantum (16-bit: 1.5e-5; 8-bit: 3.9e-3) plus the slope of `colorout` there.

## Sol review (2026-12-14)

**Verdict: approve with corrections.**

1. **The s4 build changes the finite-difference evaluation itself.** The source uses f32 `powf` at the four curve evaluations in commit and writes each slope as `difference / 2.0f / delta`. The generated Release command includes `-O3 -ffast-math -fno-finite-math-only -fopenmp -mtune=generic` with no module-specific architecture or FMA switch. In the s4 object, `commit_params` calls `expf` at relocations `0x1593, 0x15b1, 0x15f0, 0x1628` for the three constant-base reference powers and the constant-base paper power. It also folds the evaluations with exponent 1, reuses reciprocals and changes the scheduled scaling of the slope differences. The NaN checks survive as float-bit tests. Matching the source-level `powf` alone cannot reproduce this oracle. Use the committed bit patterns in `ports/fixtures/sigmoid/commit_data_sweep.json` before diagnosing pixel errors, and measure the difference before setting a tolerance. The quoted 0.6% and 1% are estimates, with no bound near a very small temporary difference. See `iop/sigmoid.c:300–379`, `common/math.h:99–102`, `spikes/s4_dt_build/build/build.ninja:13512–13517`, and `spikes/s4_dt_build/build/lib/darktable/plugins/CMakeFiles/sigmoid.dir/introspection_sigmoid.c.obj` (`objdump -dr -M intel --disassemble=commit_params`).
2. **Correct the layouts and legacy copy.** Version 3 params are 14 four-byte fields (56 bytes). Data is 64 bytes, with six leading floats, the enum at offset 24, hue preservation at 28, inset at 32, rotation at 44, purity at 56 and the base enum at 60. The fixture commit hex agrees. V1 copies 24 bytes and zeroes the added fields. V2 copies 52 bytes, preserving each inset, rotation and purity, and zeroes only `base_primaries`. Commit stores the color method, clamped hue fraction, purity, insets, rotations and base enum in that order after the curve parameters. Both enum sets agree with the dossier. See `iop/sigmoid.c:34–73,75–158,160–174,381–392,859–862`.
3. **Use the in-memory ICC values and exact profile lookup.** WORK returns the pipe pointer directly. Named profiles look up type and filename, with intent used on cache creation only. Explicit REC2020 normally reuses the existing linear Rec.2020 work entry with empty filename even when the requested intent differs. The profile enums for sRGB, Adobe, linear Rec.2020 and Display P3 are 1, 2, 4 and 26. In-memory `cmsCreateRGBProfile` colorants flow directly from `cmsReadTag` through a float cast, with no serialization or s15.16 rounding step in this path. The captured Rec.2020 Y row is `[0.27904055, 0.6753473, 0.0456121]` in `ports/fixtures/work_profile_rec2020.json:4`. The profile allocates 65536-entry TRC storage through the default-size sentinel, and the captured linear profile has `nonlinearlut = 0`. Neither sigmoid kernel evaluates those TRCs. See `iop/sigmoid.c:415–442,470–492,722–725`, `common/colorspaces.c:138–155,185–191,285–305,677–688,2532–2558`, `common/colorspaces.h:60,81–106`, and `common/iop_profile.c:631–650,701–722,783–825,873–897`.
4. **Preserve both primary passes and their failure semantics.** The first pass uses `1.f - inset` and the second uses `1.f - purity * inset`, both with the selected rotation. `_sanitizeY` feeds both the Z numerator and the denominator. The primaries-builder's inverse is zero-initialized, so failure there produces zero scale for finite white XYZ. The two inverses in the sigmoid caller have uninitialized destinations and the return values are ignored. The strict `fabsf(det) < 1e-7f` test leaves destinations untouched on failure, while a NaN determinant can proceed through the cofactor divisions. The source establishes the threshold without establishing which legal inset/rotation combinations hit it. The RGB-only matrix helper sums across three inputs. The fourth output is scratch in the four-iteration build, and any unwritten padding read while computing it has no RGB dependency. A three-channel Rust calculation plus explicit alpha copy captures the intended output. See `iop/sigmoid.c:415–468,727–760`, `common/colorspaces.c:2561–2602`, `common/custom_primaries.c:23–94`, `common/matrices.c:23–51`, `common/dttypes.h:68–72,205–217`, and `common/colorspaces_inline_conversions.h:121–128`.
5. **Trace clamp and nonfinite cases through the selected path.** The scalar sigmoid's `fmaxf(value, 0.f)` and NaN-result-to-white condition are separate operations. A nonfinite RGB sample can already affect averages, the matrix products, or channel ordering before reaching this helper. In RGB-ratio mode the spatial mean is used after desaturation. Its strict CPU luma test compares the promoted float to double `1e-9`. In particular `1e-9f` compares below the double threshold, while its next higher float compares above it. The GPU threshold is explicitly `1e-9f` and the GPU ratio extrema come from nested `fmin/fmax` rather than CPU ordering. There is no final RGB clamp in either CPU kernel. Both copy alpha. Black target affects both curves through fog and paper exposure, and the ratio path additionally uses it directly for gamut compression. The only explicit commit clamp is hue preservation. With black zero and a valid positive film power the Inf denominator gives zero fog. Try joint contrast, skew, white and black endpoints because the temporary slope and the fog denominator have no zero/nonfinite guard. See `iop/sigmoid.c:300–392,495–504,513–654,658–701,703–782` and `data/kernels/sigmoid.cl:83–130,194–222,247–296`.
6. **Retain the hue correction's channel order and arithmetic.** Test ties after conversion into rendering primaries, since even zero inset/rotation goes through the constructed rendering matrices. For the upper branch with `m = midscale`, `h = hue_preservation` and `p` the curve output, the expression is `((1-h)*p[mid] + h*(p[min]*(1-m) + m*(energy_target-p[min]))) / (1+h*m)`. The max is then `energy_target - p[min] - corrected_mid`, with min kept. The lower branch instead keeps max and uses the source's strict ordering of additions and subtractions. See `iop/sigmoid.c:513–564,658–701,735–759`.
7. **Correct the pipeline and alternate path notes.** The raw default table puts sigmoid after basecurve and the old `filmic` entry, then AgX and `filmicrgb` (46.0), then colorout. The description lists non-linear RGB for the operation and linear display-referred RGB as its output. The auto-preset uses `FOR_RAW | FOR_MATRIX`. CPU dispatch selects ratio for any enum other than per-channel, and only the per-channel CPU branch resolves profiles. The OpenCL wrapper builds and uploads matrices before either kernel dispatch. Device fast-relaxed math is selected by `opencl_fast` (`common/opencl.c:957,1040–1046`, `common/opencl.h:75–76`). Both CPU loops use `roi_in` dimensions, four slots per pixel, no neighborhood or scale term, and no channel-format check. For the call graph, the cited `_desaturate_negative_values` body is 495–504, `process_loglogistic_rgb_ratio` is 566–654 and `process` ends at 782. See `iop/sigmoid.c:200–246,495–504,566–654,703–837`, `common/iop_order.c:337,371–379,406`, and `develop/imageop.c:3910–3925`.

### Missing fixture cases

The 36 pixel JSONs cover both modes, representative curve settings, hue 0/50/100, four presets, WORK/REC2020/sRGB/P3 bases, purity 0 and 0.5, and a smaller export. The 56-case commit sweep covers white 20 and black 15 individually, black zero and many contrast/skew pairs. The sampled Nikon g10/g11 output files match bitwise. g12/g13 exercise different-base conversion under the same Rec.2020 work profile.

- Add contrast 0.1 and joint extreme contrast/skew/white/black cases to the bit-pattern sweep. Add matching pixel cases for both modes, including RGB-ratio luma around the strict threshold and near the gamut poles.
- Add synthetic signed RGB, zero, HDR, NaN and infinities, distinct alpha, all channel orderings and ties, and cases on both sides of the hue-energy branch. Use helper inputs or dump rendering RGB to verify the exact tie cases. Add 1×1 and thin ROIs.
- Add Adobe RGB, a non-Rec.2020 work profile, matrix dumps for the same-pointer and different-pointer cases, and inset/rotation/purity endpoints including purity 1. Probe singularity with an explicit degenerate-profile helper case.
- Add v1 and v2 history blobs, with nonzero v2 inset, rotation and purity to prove their retention.
