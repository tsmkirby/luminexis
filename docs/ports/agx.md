# darktable 5.6.2 AgX source dossier

Sources are relative to `spikes/s4_dt_build/src`. C paths omit the leading `src/`. LOC counts include the complete indicated span. AgX takes scene-linear four-channel pipe RGB and returns display-linear pipe RGB (`iop/agx.c:53–79`). The raw order places it at 45.5 before Filmic rgb and colorout (`common/iop_order.c:374–379,406`). It supports style and mask blending with scene-RGB preset blend settings. Colorout applies the output transfer later.

## Params and migration

History version **7**, 144 bytes, four-byte alignment, little-endian on s4. AgX base enum values are export 0, work 1, linear Rec.2020 2, Display P3 3, Adobe RGB 4, sRGB 5 (`iop/agx.c:87–155`). Each enum and gboolean occupies four bytes. The following are introspection defaults. Scene-referred defaults replace the primary settings with the Blender-like values below.

| Byte | Field | C type | Default | Range |
|---:|---|---|---:|---|
| 0 | `look_lift` | float | 0 | -1 to 1 |
| 4 | `look_slope` | float | 1 | 0 to 10 |
| 8 | `look_brightness` | float | 1 | 0 to 100 |
| 12 | `look_saturation` | float | 1 | 0 to 10 |
| 16 | `look_original_hue_mix_ratio` | float | 0.6 | 0 to 1 |
| 20 | `range_black_relative_ev` | float | -10 | -20 to -0.1 |
| 24 | `range_white_relative_ev` | float | 6.5 | 0.1 to 20 |
| 28 | `dynamic_range_scaling` | float | 0.1 | -0.5 to 2 |
| 32 | `curve_pivot_x` | float | 0.606060606061 | 0 to 1 |
| 36 | `curve_pivot_y_linear_output` | float | 0.18 | 0 to 1 |
| 40 | `curve_contrast_around_pivot` | float | 3 | 0.1 to 10 |
| 44 | `curve_linear_ratio_below_pivot` | float | 0 | 0 to 1 |
| 48 | `curve_linear_ratio_above_pivot` | float | 0 | 0 to 1 |
| 52 | `curve_toe_power` | float | 1.5 | 0 to 10 |
| 56 | `curve_shoulder_power` | float | 3.3 | 0 to 10 |
| 60 | `curve_gamma` | float | 2.2 | 0.01 to 100 |
| 64 | `auto_gamma` | gboolean | false | See enum or boolean |
| 68 | `curve_target_display_black_ratio` | float | 0 | 0 to 0.15 |
| 72 | `curve_target_display_white_ratio` | float | 1 | 0.2 to 1 |
| 76 | `base_primaries` | enum | 2 | See enum or boolean |
| 80 | `disable_primaries_adjustments` | gboolean | false | See enum or boolean |
| 84 | `red_inset` | float | 0 | 0 to 0.99 |
| 88 | `red_rotation` | float | 0 | -0.5236 to 0.5236 |
| 92 | `green_inset` | float | 0 | 0 to 0.99 |
| 96 | `green_rotation` | float | 0 | -0.5236 to 0.5236 |
| 100 | `blue_inset` | float | 0 | 0 to 0.99 |
| 104 | `blue_rotation` | float | 0 | -0.5236 to 0.5236 |
| 108 | `master_outset_ratio` | float | 1 | 0 to 2 |
| 112 | `master_unrotation_ratio` | float | 1 | 0 to 2 |
| 116 | `red_outset` | float | 0 | 0 to 0.99 |
| 120 | `red_unrotation` | float | 0 | -0.5236 to 0.5236 |
| 124 | `green_outset` | float | 0 | 0 to 0.99 |
| 128 | `green_unrotation` | float | 0 | -0.5236 to 0.5236 |
| 132 | `blue_outset` | float | 0 | 0 to 0.99 |
| 136 | `blue_unrotation` | float | 0 | -0.5236 to 0.5236 |
| 140 | `completely_reverse_primaries` | gboolean | false | See enum or boolean |

`legacy_params` (276–298, 23 LOC) reads only the version. Every old version below 7 goes through zeroed v7 allocation → `_set_scene_referred_default_params` → current module version. The old blob is ignored. Versions 1 through 6 were unreleased. The snapshot provides no old struct declarations or sizes. The current struct's v5 comment on the final boolean establishes field provenance only. At version 7 and above the callback returns 1.

Committed data is 184 bytes by s4 DWARF. The 124-byte curve struct holds four log/gamma floats, pivot/black/toe fields (including the convex flag and fallback pair), slope/intercept, shoulder fields (including concave flag and fallback pair), and look lift/slope/power/saturation/hue plus two 32-bit flags in source declaration order. The 60-byte primary struct starts at 124 and stores base enum, two f32 RGB triples, two master floats, and two more RGB triples (204–272). The OpenCL argument uses only the 124-byte curve struct.

## Call graph

| Caller / callee | Source span (LOC) | Role |
|---|---|---|
| `commit_params` → `_calculate_tone_mapping_params`, `_get_primaries_params` | agx.c:2692–2703 (12), 837–958 (122), 960–1002 (43) | Per-piece derivation |
| Curve commit → `_set_log_mapping_params`, `_adjust_pivot` → `_calculate_pivot_y_at_gamma`, `_calculate_slope_gamma_compensation` | agx.c:803–809 (7), 782–801 (20), 773–780 (8), 811–835 (25) | Pure f32 range, pivot, derivative |
| Curve commit → `_scale`, `_calculate_slope_matching_power`, `_calculate_fallback_curve_coefficient` | agx.c:531–553 (23), 693–698 (6), 700–705 (6) | Pure endpoint and tangent math |
| `process` → format gate, profile lookup, matrices, per-pixel map | agx.c:1326–1414 (89), develop/imageop.c:3950–3989 (40) | Pipeline and RGB |
| `_agx_get_base_profile` → `_get_base_profile_type_from_enum` / export config / cache | agx.c:401–481 (81), 300–315 (16), common/iop_profile.c:803–826 (24), 1010–1013 (4), 1101–1151 (51) | Profile cache and state |
| `_create_matrices` → `dt_rotate_and_scale_primary` → edge distances, line intersections, determinant | agx.c:1222–1324 (103), common/custom_primaries.c:76–94 (19), 50–74 (25), 31–48 (18), 23–29 (7) | Pure xy geometry |
| Matrix build/apply → primaries builder, sanitizer, cofactor inverse, multiply/transpose/apply | common/colorspaces.c:2561–2602 (42), common/matrices.c:23–51 (29), common/dttypes.h:205–217 (13), 219–229 (11), common/colorspaces_inline_conversions.h:121–128 (8) | f32 matrix operations |
| Per pixel → `_compress_into_gamut`, `_agx_tone_mapping` | agx.c:707–771 (65), 1057–1101 (45) | Pointwise signed RGB |
| Tone mapping → `_apply_log_encoding`, `_apply_curve` → toe/shoulder fallbacks or scaled sigmoid or line | agx.c:679–690 (12), 594–618 (25), 575–582 (8), 584–592 (9), 563–571 (9), 556–560 (5), 502–507 (6) | Pure f32 |
| Tone mapping → look → slope/lift and rendering luminance, HSV circular blend | agx.c:652–677 (26), 640–649 (10), 483–489 (7), 621–638 (18), common/colorspaces_inline_conversions.h:721–744 (24), 747–753 (7), 614–628 (15), 631–680 (50) | Pure f32 |
| `process_cl` → shared matrix prep, transpose, constant uploads, kernel, cleanup | agx.c:2745–2836 (92), data/kernels/agx.cl:22–259 | GPU dispatch |

## Math and profile behavior

- Commit stores range as white minus black. Pivot x clamps to [1e-6, 1−1e-6]. Auto gamma uses `log2(raw_y)/log2(x)` when raw y is positive. It uses manual gamma otherwise. The raw y=1 boundary produces zero gamma. Pivot y uses the target-black/white-clamped linear y raised to reciprocal gamma. Slope is contrast × range/16.5 divided by the derivative ratio for gamma vs 2.2 at their corresponding pivots. Toe and shoulder power are floored at .01. Ratio sliders place transitions along the straight line in y, then transition x is clipped away from the domain endpoints and y recomputed.
- A segment switches to its power-law fallback when the secant to the limit exceeds the straight slope. Fallback power is slope × dx / dy and coefficient is dy / dx^power, with dy floored to epsilon. The sigmoid scale is `max(eps, actualRise^(-p)-projectedRise^(-p))^(-1/p)`, capped at 1e9, with rise terms per 538–549. The toe flips both axes for this calculation and negates the scale. At evaluation use toe for x < toe x, line through x <= shoulder x, shoulder above it. The scaled sigmoid uses `z/(1+z^p)^(1/p)`. Clip to gamma-encoded black and white before look processing. The regular curve has no LUT.
- Work returns the live pointer directly. Export resolves colorout history type/filename and checks its cached matrix. Named primaries use empty filenames and relative intent. Cache identity is type plus filename. Unavailable/matrixless selections fall back to linear Rec.2020. Only the CPU/GPU pixel's first conversion can be bypassed by pointer equality. Matrix creation still runs. ICC primaries/white come from float xy of live LCMS XYZ tags, with D50 adaptation. Use the in-memory tags without imposing serialized s15.16 rounding. Work→base is the work RGB→XYZ and base XYZ→RGB composition. Each adjusted primary follows the white-to-primary xy ray rotated by `atan2f + rotation`, intersecting the three edge lines and taking the smallest nonnegative distance. The intersection helper tests the forward ray parameter, with FLT_MAX for parallel or backward. Inbound scaling is `1-inset`. Outbound scaling is `1-master_outset_ratio*outset`, rotation is `master_unrotation_ratio*unrotation`. Reconstruct RGB→XYZ using adjusted xy and the same white, then convert to base RGB. The outbound adjustment is inverted and composed with base→pipe. Disable zeroes all adjustment triples and takes priority over complete reverse, which copies inbound triples to outbound and sets both masters to 1. Master × outset can yield zero or negative scale. The primaries builder floors tiny |y| to FLT_EPSILON with the original sign for negative y, and uses the sanitized y in both numerator and denominator of `(1-x-y)/y`. It builds `[x/y,1,(1-x-y)/y]` per primary and white, multiplies the white by the zero-initialized inverse of the primary matrix to get scales, and scales the three primary rows. AgX ignores the return on both external inversions where destinations start uninitialized. The f32 determinant test is strict `abs(det)<1e-7`. See `common/colorspaces.c:2542–2602`, `common/iop_profile.c:701–722,783–825`.
- Clamp all four input components to ±1e6, replacing NaN with zero. Base RGB gamut compression computes original and opponent luma with fixed weights (.2658180370250449, .59846986045365, .1357121025213052), adds max(−minRGB,0), recomputes compensated luminance, then scales by old compensated/new only if new exceeds old and 1e-6. This uses fixed weights in every base space. Apply inbound matrix, then log-encode each channel as clipped `(log2(max(1e-6,x/.18))-blackEV)/range`. Optional look applies slope/(1+lift), lift × that slope, positive-only power, and saturation around rendering-matrix Y. Look brightness below 1 maps to reciprocal sqrt of max(brightness,1e-6), otherwise reciprocal brightness. Lift −1 can divide by zero. Linearization is `powf(max(x,0), gamma)`. Hue restoration samples HSV after the inset and again after linearization, interpolates via `remainderf(delta,1)`, then wraps with floor. Apply outbound matrix and write sanitized input alpha. RGB has no final clamp.
- Most processing is f32 including trig, initial xy matrix recovery, HSV and curve powers. Picker's read-exposure white formula has an unsuffixed `0.8` so the white affine term and subsequent product promote to double before the CLAMPF boundary. Preserve float operation order and source extrema semantics, including signed zeros and NaN comparisons. `DT_FMA` expands to fused only with the compile-time fast-FMA macro (`common/darktable.h:297–301`).

## Pickers and defaults

`color_picker_apply` (2657–2690, 34 LOC) → black (1103–1117, 15), white (1119–1133, 15), both (1135–1156, 22), pivot-x (1203–1220, 18) or pivot-xy (1171–1200, 30), then `_update_pivot_x` (1021–1040, 20) and optional auto-gamma GUI refresh. Black takes min of picked minima, white max of picked maxima. EV is `log2(max(epsilon,norm)/.18)*(1+dynamic_range_scaling)`, with the corresponding hard parameter limits. Preserving the old absolute pivot EV when changing the range requires clamp and renormalization against the new range. Pivot pick uses work-profile matrix luma including optional TRCs (491–499, 9 LOC, `common/iop_profile.h:269–338`). Pivot-xy also samples the old curve at picked x and raises it to the **stored** gamma before writing linear y. The read-exposure callback (1158–1168, 11) → (1042–1055, 14) reads the exposure module's effective EV (`develop/develop.c:3387–3422`, 36 LOC) and applies affine black (−8 + .5 EV) and white (4 + .8 EV) plus picker scaling/clamps. Dynamic-range scaling acts during parameter generation. In direct GUI edits, first scale old endpoints by `1+(new-prev)/(prev+1)` and preserve old absolute pivot EV (`gui_changed`, 1754–1812). Editing either EV slider takes the other endpoint as fixed and also renormalizes the pivot. The copy-post-from-pre callback copies the per-channel post-curve fields from the pre-curve values and resets both masters to 1. It is distinct from the complete-reverse flag (2123–2140). Commit uses the stored endpoints and adjustment fields.

Defaults and presets are set at 317–398 and 2485–2654. Blender-like primaries use Rec.2020, inset (.29462451,.25861925,.14641371), rotation (.03540329,−.02108586,−.06305724), outset (.290776401758,.263155400753,.045810721815), matching unrotation angles, and masters (1,0). Scene default combines these with the standard curve. `_set_default_curve_and_look_params` derives default pivot x from the 16.5-stop range using float division. Blender base uses gamma 2.4 and toe/shoulder 1.5, and precompensates contrast so the effective reference is 2.4. Punchy adds brightness 1/(1.35²) and saturation 1.4. Unmodified uses zero triples with both masters 1 and Rec.2020. Smooth uses work primaries, insets (.1,.1,.15), angles (2,−1,−3) degrees converted to radians, corresponding outsets/unrotations and masters (0,1). Sigmoid-like default uses Blender primaries, hue 1, contrast/toe/shoulder (3.07,1.40,3.71). Sigmoid-like smooth uses smooth primaries, hue 0, and (2.98,1.61,3.02).

## ROI, OpenCL and compiler evidence

Both paths use input width and height. ROI mapping is generic identity (`develop/imageop.c:86–92`). The pointwise operator has no neighborhood, scale term or tiling flag. Profiles are resolved and composed on every run. OpenCL program 39 uploads four transposed-back matrices and passes the tone struct by value. The kernel mirrors stages, but uses `dtcl_pow/log2`, its float4/HSV helpers and `delta-rint(delta)` for hue. `RGB_2_HSV` takes R first, then G for equal maxima and uses the 1e-6 achromatic tests. CPU HSV→RGB computes C and m then picks a sextant using top, inc and dec. CL HSV→RGB uses p/q/t products and a separate near-zero saturation shortcut (`data/kernels/colorspace.h:247–318`). These can differ even if the hue blend agrees. The fourth lane is overwritten with sanitized alpha. Record the device's fast-math setting (`common/opencl.c:957,1040–1046`).

`build/build.ninja:13556–13561` under s4 records `-O3 -ffast-math -fno-finite-math-only -fopenmp -mtune=generic`. In `build/lib/darktable/plugins/CMakeFiles/agx.dir/introspection_agx.c.obj`, `objdump -dr -M intel` shows scalar `powf` and `log2f` relocations in curve compilation and the outlined pixel loop, and packed SSE `mulps/addps`. No fused multiply-add instructions or vector libm relocations were observed. Account for reassociation and reciprocal reuse independently of explicit FMA. The separate `build/bin/CMakeFiles/lib_darktable.dir/common/custom_primaries.c.obj` contains `atan2f` and combines the source's separate `cosf`/`sinf` into `sincosf`.

## Fixture capture contract

Use the matching Windows s4 binary and its packed, row-major, four-lane float32 module inputs and outputs. Commit once per resolved case. Every JSON object is one case. Start with the named `defaults` case's C fields, then overlay the case fields. Keys beginning with `$` are harness instructions. `$legacy` gives the original version and the complete old field values to pack in the dossier's byte order, with zero padding/reserved slots where stated. Call the actual history migration, dump its return code, size, version and bytes, then commit the migrated values if successful. `$preset` instead loads the registered darktable preset in English before applying overrides. Booleans serialize as 32-bit 0 or 1. Save meaningful committed fields, intermediates listed below, output RGB and lane 3 independently, backend, flags, device/driver, thread count, and ICC profile provenance. Default to both CPU and OpenCL, one CPU thread, non-fast full pipe, no GUI, masks or blending, linear Rec.2020 work profile and no output profile unless specified. Save raw f32 bit patterns, including signed zero. A profile name means the darktable in-memory profile for that name. See the Sigmoid Sol review for the in-memory ICC path and `ports/fixtures/work_profile_rec2020.json` for captured reference values. Record the live matrices, TRC flag and any TRC values used.

Default `$image` is `ramp`. Generate a 257 × 4 buffer with zero-based x and y, and let `v = f32(0.18 * 2^(-20 + x/8))` rounded from double. Rows 0–3 use RGB multipliers (1,1,1), (1,.25,.04), (.04,1,.25), (.25,.04,1), respectively, rounded to f32 after multiplication. Alpha is `((x+3*y)%9)/8`. Append no rows. For `$pixels`, instead use the listed RGBA values as a single row. Strings `NaN`, `+Inf`, `-Inf` encode IEEE special values. The default ROI pair is the entire buffer at origin, both scales and `piece->iscale` equal to 1, full buffer dimensions equal to image dimensions. `$roi` supplies overrides for both ROI scales and origin, piece scale, or full buffer dimensions. `$backend` overrides capture backend. Run diagnostic or fault cases in an isolated process and record status if output is undefined.


`$historyVersion` selects current-blob deserialization. Pad short fixed-size arrays and unused curve nodes with zeroes before packing. `$tiling` requests a scanline grid of the given core dimensions, starting at image origin, using the module callback's overlap clipped to the frame. Record actual expanded ROI coordinates and compare stitched core outputs to a single full-frame invocation. For numeric coordinates and timings use the raw module output before blend or colorout. Use effective settings from the captured commit for threshold probes.

Compare CPU first against repeat captures on the same build, starting with exact bits for the defined values. Measure cross-backend error per image and per branch before setting tolerances. Keep threshold, branch, alpha, and allocation behavior separate from arithmetic error.

Capture curve fields and branches, all four matrices, profile pointer equality, sanitized and rendering RGB, and output. Probe epsilon, transition and target values with one f32 adjacent sample each side of the branch where possible. Compare sanitized alpha directly.

## Ranked hazards

1. Profile identity, both noncommuting matrix passes, and singular inverse handling at extreme masters.
2. Auto gamma near zero, lift −1, and the secant threshold for power-law fallback.
3. D50 ICC xy derivation and fixed gamut-compressor weights across different base profiles.
4. HSV branch ties and shortest-path hue wrapping after gamut inset.
5. History reset and GUI-derived parameter mutations, including pivot preservation and stored gamma.
