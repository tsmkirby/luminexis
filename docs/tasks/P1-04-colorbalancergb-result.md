# P1-04 — colorbalancergb port result

CPU port of darktable 5.6.2 `colorbalancergb` (module version 5) into the std-only crate
`ports/lx-op-colorbalancergb`. `process` is the real per-pixel path (the earlier identity
scaffold is gone). The oracle was run against all 18 fixtures in
`ports/fixtures/colorbalancergb`. The 1e-5 max-abs tolerance was not loosened. It is not met.

`Params::default()` follows the introspection defaults, including `saturation_formula = 1`
(darktable UCS). The preset that starts on JzAzBz is not the module default.

## C functions ported

Source is `spikes/s4_dt_build/src/src/` (read-only). Line ranges are that tree.

| C function | File | Lines |
|---|---|---|
| `opacity_masks` | `iop/colorbalancergb.c` | 551–577 |
| `process` (pixel loop; mask-preview branch omitted) | `iop/colorbalancergb.c` | 579–944 |
| `commit_params` (numeric part; checkerboard colours omitted) | `iop/colorbalancergb.c` | 1087–1242 |
| `dt_apply_transposed_color_matrix` | `common/colorspaces_inline_conversions.h` | 121–128 |
| `dt_D65_XYZ_to_xyY`, `dt_xyY_to_XYZ` | same | 246–256, 272–279 |
| `dt_XYZ_2_JzAzBz` | same | 849–892 |
| `dt_JzAzBz_2_XYZ` | same | 912–974 |
| `XYZ_to_LMS`, `LMS_to_XYZ` | same | 1006–1015 |
| `gradingRGB_to_LMS`, `LMS_to_gradingRGB` | same | 1035–1044 |
| `LMS_to_Yrg`, `Yrg_to_LMS`, `Yrg_to_Ych`, `Ych_to_Yrg`, `make_Ych`, `Ych_to_gradingRGB` | same | 1052–1162 |
| `gamut_check_Yrg` | same | 1200–1234 |
| `Y_to_dt_UCS_L_star`, `dt_UCS_L_star_to_Y` | same | 1274–1283 |
| `xyY_to_dt_UCS_UV`, `dt_UCS_LUV_to_JCH`, `xyY_to_dt_UCS_JCH`, `dt_UCS_JCH_to_xyY` | same | 1286–1386 |
| `dt_UCS_JCH_to_HSB`, `dt_UCS_HSB_to_JCH`, `dt_UCS_JCH_to_HCB`, `dt_UCS_HCB_to_JCH` | same | 1389–1418 |
| `Delta_H`, `dt_UCS_22_build_gamut_LUT` | `common/darktable_ucs_22_helpers.h` | 8–109 |
| `lookup_gamut`, `soft_clip` | same | 132–163 |
| JzAzBz gamut LUT inside `commit_params` | `iop/colorbalancergb.c` | 1194–1235 |
| `dt_vector_log2`, `dt_vector_exp2`, `dt_vector_powf`, `dt_vector_clipneg`, `sqf` | `common/math.h` | 291, 530–664, 740–744 |
| `dt_fast_hypotf` (libm `hypotf` body) | `common/math.h` | 398–401 |
| `dt_colormatrix_mul`, `dt_colormatrix_transpose` | `common/dttypes.h` | 205–229 |
| CAT16 `XYZ_D50_to_D65_CAT16`, `XYZ_D65_to_D50_CAT16` | `common/chromatic_adaptation.h` | 375–383, 390–398 |

`process` builds the pipe matrices the same way as the C file: `matrix_in` then CAT16 D50?D65
then `XYZ_D65_to_LMS_2006`, and on the way out `matrix_out * XYZ_D65_to_D50_CAT16`. Hue rotation
uses the ?30° Yrg shift only for the grading hues (`CONVENTIONAL_DEG_TO_YRG_RAD`). The global
hue angle is `deg2radf` with no shift. `DT_PIXEL_SIMD_CHANNELS` is 4, so matrix apply writes
alpha 0. Fixtures are alpha 0 on both sides; alpha error is 0 everywhere.

`dt_vector_powf` is the degree-5 log2 / degree-4 exp2 polynomial, with SSE2 ties-to-even rounding,
not libm `powf`. The Horner steps use fused multiply-add, matching GCC `-ffast-math` contraction.
`powf(x, 1)` through that polynomial is not the identity (about 5e-5 at x = 1.87 and x = 3.66).
Both sides use it, so that error cancels when the polynomial matches.

Release flags on this darktable build are `-O3 -ffast-math -fno-finite-math-only -fopenmp`
(`src/CMakeLists.txt`). On that GCC, `-fno-finite-math-only` leaves `__FAST_MATH__` undefined, so
`dt_fast_hypotf` is libm `hypotf`. The plugin `process` disassembly calls `hypotf`. The port does
the same (`f32::hypot`).

## Rust size

No dependencies. Files under `ports/lx-op-colorbalancergb`:

| File | Lines |
|---|---|
| `src/lib.rs` | 426 |
| `src/color.rs` | 521 |
| `src/math.rs` | 217 |
| `tests/oracle.rs` | 235 |
| **crate total** | **1399** |

Public API: `process(input, w, h, &Params, &WorkProfile) -> Vec<f32>`, `commit_params`,
`opacity_masks`. Pixels are independent.

## Oracle

```
cargo test --release --manifest-path ports/lx-op-colorbalancergb/Cargo.toml --test oracle --offline -- --nocapture --test-threads=1
```

18 cases, 512×341, linear Rec.2020 (the JSON names the profile and does not embed matrices; the
test uses `WorkProfile::linear_rec2020()`, the LCMS D50 colorant matrix darktable stores, plus
`mat3SSEinv`). Tolerance remains max abs 1e-5. The test fails. Every case's maximum is above
1e-5. Means are far smaller. Alpha max is 0.

`n>1e-5` is the count of RGB samples (523776 per image) whose absolute error exceeds 1e-5.

| Case | max abs | mean RGB abs | n>1e-5 |
|---|---:|---:|---:|
| leica_m10 c1 defaults | 2.098e-5 | 4.086e-7 | 441 |
| leica_m10 c2 vibrance +0.5 | 2.170e-5 | 4.256e-7 | 572 |
| leica_m10 c3 saturation global +0.3 | 2.599e-5 | 4.997e-7 | 1106 |
| leica_m10 c4 chroma global ?0.3 | 1.884e-5 | 4.000e-7 | 402 |
| leica_m10 c5 shadows lift | 2.098e-5 | 3.959e-7 | 453 |
| leica_m10 c6 highlights gain | 2.682e-5 | 4.917e-7 | 966 |
| leica_m10 c7 contrast +0.2 | 4.625e-5 | 5.673e-7 | 2538 |
| leica_m10 c8 combined | 1.271e-4 | 1.242e-6 | 15304 |
| leica_m10 c9 JzAzBz, sat +0.3 | 6.328e-4 | 8.397e-6 | 120720 |
| nikon_z6_2 c1 defaults | 2.170e-5 | 1.768e-7 | 82 |
| nikon_z6_2 c2 vibrance +0.5 | 1.860e-5 | 1.871e-7 | 112 |
| nikon_z6_2 c3 saturation global +0.3 | 2.718e-5 | 2.162e-7 | 191 |
| nikon_z6_2 c4 chroma global ?0.3 | 1.788e-5 | 1.705e-7 | 80 |
| nikon_z6_2 c5 shadows lift | 2.170e-5 | 1.691e-7 | 79 |
| nikon_z6_2 c6 highlights gain | 2.223e-5 | 2.088e-7 | 231 |
| nikon_z6_2 c7 contrast +0.2 | 3.004e-5 | 2.146e-7 | 484 |
| nikon_z6_2 c8 combined | 1.259e-4 | 4.489e-7 | 3975 |
| nikon_z6_2 c9 JzAzBz, sat +0.3 | 6.859e-4 | 3.824e-6 | 48069 |

Worst UCS pixels are bright. leica c8's 1.27e-4 is on an output blue of about 2.70 next to a red
of about 17.3 (input around 3.08, 2.80, 2.53). Relative to that highlight, the error is about
7e-6. leica c1's 2.10e-5 is on an output around 3.23, relative about 6e-6.

Worst Jz pixel, leica c9 index 59932 (pixel 14983, channel R):

- input `[2.6281204, 2.590804, 2.3157015]`
- darktable `[2.6281471, 2.5799077, 2.2270586]`
- port `[2.6275144, 2.5805316, 2.2270029]`
- abs `[6.328e-4, 6.239e-4, 5.579e-5]`

R and G move in opposite directions; B stays within 5.6e-5. That is an Az (red–green opponent)
error, not a luminance error. The same pixel under c1 (UCS, default saturation) differs by at
most 1.91e-6. `saturation_formula` and `saturation_global` are read only inside the perceptual
branch, so both cases share the XYZ that enters it.

## Why the residual stays above 1e-5

The port and a standalone GCC `-O3 -ffast-math` transcription of `dt_XYZ_2_JzAzBz` agree to about
1e-8 on Az for this pixel's XYZ. Sampled libm values (`sinf`/`cosf` of 0.7, `expf(-1.3)`,
`powf(0.2, 0.6523997524738018)`) and the `dt_vector_powf` polynomial are bit-identical to UCRT
GCC `-O3 -ffast-math`. The installed `libcolorbalancergb.dll` `process` uses scalar `powf`,
`divss`/`divps` (a real divide, not `rcpps`), and `hypotf`. The Jz gamut LUT does not clip this
pixel: chroma/J is about 0.133 and the LUT limit is about 1.70, so `soft_clip` is the identity
and the LMS negativity test does not reduce chroma.

JzAzBz then amplifies a few ulps. The forward exponent is 134.034375 and Az is a difference of
large LMS values. On this pixel, adding 1e-4 to X before the Jz round trip moves the output XYZ
by about 4e-4. A separated f32 port and darktable's fully inlined `process` (one OpenMP simd
function, GCC contraction across the whole pixel) do not land on the same ulps. UCS on the same
pixel does not amplify, which is why c1 stays near 2e-6 there while c9 reaches 6e-4.

On the UCS cases the absolute error scales with highlight magnitude at a relative error of about
5e-6 to 1e-5, so contrast and the combined grade cross 1e-5 once channels exceed about 1, and
reach about 1.3e-4 where a channel is around 17. The mean stays 2e-7 to 1e-6, so the shared
front end (Rec.2020 matrices, CAT16, Yrg, grading, `dt_vector_powf`, UCS) is close. Replacing
`sqrt(x*x+y*y)` with `hypotf` moved the UCS maxima by about 1e-6 and left the worst Jz pixel
bit-identical, so the gap is not the hypotenuse.

## Not ported

- OpenCL `process_cl` and `data/kernels/extended.cl` `colorbalancergb`
- GTK: `gui_init` / `gui_update`, sliders, `color_picker_apply`, the paint helpers
- Mask preview (`mask_display`): the checkerboard branch in `process` (lines 908–936). The render
  path is the `else` branch, `dt_vector_clipneg` only
- Presets, `legacy_params`, and the GUI-only `pipe_RGB_to_Ych` / picker conversions
- `get_minimum_saturation`, `gamut_map_HSB`, and `D65_adapt_iccprofile` are not called by `process`
  (the HSB clip is inlined in the UCS branch)
