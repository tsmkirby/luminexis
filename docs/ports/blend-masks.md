# P4-96 darktable blend and masks port

Source and oracle are the 5.6.2 build at `spikes/s4_dt_build`. In worktrees where the ignored directories are absent, use the existing sibling `C:/Dev/LUMINEXIS/spikes/s4_dt_build` as a read-only source and oracle. The headings below give the port order. The function inventory at the end records the processing implementation files as well as geometry editor functions to review for stored-form construction and migration.

## API and ownership

`lx-blend` is independent of module instantiation, metadata, the UI and the darktable bridge. Module instances supply their input and processed output, sample layout, blend settings, and registered ROI. A combined mask is an immutable plane when borrowed by a blend operator. A layer can publish one plane and have multiple module instances reference it. External masks such as GreyCard and AI masks enter as registered planes. Cache keys must identify the publishing module or layer instance, mask ID, ROI/scale, and render generation. The pipeline will own cache storage, transform traversal, and invalidation. Keep precomputed weights separate from the per-consumer opacity so reusing a plane does not apply the producer's opacity a second time; when reproducing an explicit darktable raster reference, expose the producer's exact stored plane and apply the consumer rules.

`lx_ai::Mask::plane` borrows an AI mask at the producer ROI. A layer can
pass it and its drawn and parametric planes to `lx_blend::compose_mask`.
Every component must share the output origin, dimensions and scale.
Composition starts at zero coverage and applies Add, Subtract or Intersect
in the layer's declared order, using the same formulas as `lx-mask`.
The returned plane borrows caller-owned weights and can be used by the
existing blend operators. The caller applies per-consumer opacity separately.

## Phases

- [x] 1. RAW row operators and prepared weights. Translate the selector including the low byte, reverse flag, legacy aliases and fallback, signed zero and bounded versus unbounded normal. Validate contained ROI and single-channel layout at the Rust boundary. Capture the exported row and mask entry points from the shipped DLL, with snapped blend weights, finite HDR inputs, endpoints, branch boundaries, ROI offsets, row tails, reverse, and mask display. Verify one and eight workers. Keep OpenCL RAW4's four-lane behavior separate from RAW CPU's one-lane behavior. Delivered the CPU row/mask entry points and the OpenCL RAW, RAW4 and RAW-mask twins. See the [result](../tasks/P4-96-result.md) for the verified domains and outstanding project-wide gates.
- [ ] 2. Lab, display RGB and scene RGB. Translate row function selectors, display requests, channel packing and normalization, display HSL/HSV and Lab/LCh conversions, and scene arithmetic with its exposure-derived blend parameter. Capture signed Lab and HDR scene values, all modes including aliases/fallback, input and output variants, zero denominators, powers and reverse. Trace referenced inline conversions in common/colorspaces_inline_conversions.h, math.h and iop_profile.h before implementing each group. CPU blend selectors and profile-free previews now match the fixtures at one and eight workers. Profile-backed RGB previews now match linear and nonlinear matrix fixtures. WGSL remains open.
- [ ] 3. Parametric ranges. Implement blend defaults and six prepared coefficients per channel, then the Lab, display and scene per-pixel channel and conditional helpers. Include input/output selectors, channel boosts, signed Lab A/B offset, all open and closed endpoints, complemented channel flags, per-mask inclusive/exclusive neutral values, cancellation and invert. Capture one channel at a time, in both polarities, around each of the four points, then with active channels mixed. Work profiles must use the exact pipeline matrix, LUT and unbounded extrapolation. Adapt the scene JzCzhz matrix to D65 only for mask evaluation. Range preparation, Lab evaluation and CPU scene/display RGB channels are verified. Packed profile-backed previews, nonlinear curves and scene matrix-less masks have dedicated CPU captures. WGSL remains open.
- [ ] 4. Drawn geometry and grouping. Trace each form's function table and geometry prep before full-area and ROI rasterization. Keep normalized form coordinates, image dimensions, minimum dimension scaling, sampled path/brush borders and falloff, and integer bounding boxes in their C operations. Render children in their declared order with the group state flags and child opacity. Capture both raster entry points at several scales, negative origins, tile edges, rotated/degenerate geometry, outside coverage, overlaps, order sensitivity and inversion. Circle, ellipse, gradient and full-area/ROI group operators have CPU fixture gates. Path and brush have initial one-worker reference captures only. The object form is an integration boundary for a supplied segmentation plane, with its registration and resampling covered here and model execution in the later AI task.
- [ ] 5. Pipeline registration and raster reuse. Port CPU blend orchestration, including ROI compatibility, drawn/default/raster selection, missing raster fallback, display variants, and publication/readback. Trace develop.c forward/back transforms and pixelpipe_hb.c raster/detail transport through each enabled distortion from producer to consumer. Supply distortion hooks for native stages. Exercise disabled nodes, crop/flip and resampling, multi-instance ordering, hidden blend conditions, and store/invalidation across renders.
- [ ] 6. Refinement. Preserve details source stage, WB normalization, Scharr and threshold/sigmoid, guide-specific placement and downsampling, eps and radius rounding, post-op order, Gaussian blur, and the rational mask tone curve. Capture intermediate planes independently before exercising the chain. Use the single-thread shipped result for any nondeterministic reference.
- [ ] 7. Versioned parameters. Translate all blend versions from dt_develop_blend_legacy_params, its version-specific length rules, mode migrations, default initialization and raster flag fixes. Drawn forms have their own legacy data conversion in masks.c. Keep the native settings representation independent of C ABI layout. Compare converted fields against the DLL with byte-pattern input records, then compare rendered output.
- [ ] 8. WGSL. Translate blendop.cl entry points and the dependencies in colorspace.h, guided_filter.cl, gaussian.cl, and blurs.cl. Drawn geometry's reference is the CPU producer used by darktable's OpenCL orchestrator; retain that path until a GPU producer can match it. Validate stage by stage and as a resident chain. Require bit equality or maximum absolute error 1e-5, with exercised fallback and branch behavior and no CPU round trip for registered GPU planes.
- [ ] 9. Speed. Measure shipped CPU at one and eight threads, shipped OpenCL and native CPU/WGSL on the same buffers and operations. Record device, ROI, modes, warm-up, medians and resident versus host-visible costs. Tune only after parity. The final gate is the best shipped path including OpenCL. Fused RAW Normal meets the matched eight-blend throughput benchmark. Single-blend latency remains open.

## Source contracts

- develop/blend.h:39–207 defines version 14, colorspace tags 0–4, mode byte 0x00–0x29, reverse bit 31, mask flags, combine flags, channel aliases, feather guide and the parameter record. Defaults come from blend.c:41–63: mask disabled, none until initialized for a module, normal 0x18, blend parameter 0, opacity 100 percent, normal/exclusive, zero range flags, zero refinement controls, input guide after blur, feather version 1, four points [0,0,1,1] per channel, zero boosts except scene Jz/Cz (−6.64385619), no raster source. The record has 64 f32 range values and 16 f32 boosts. Module blend colorspace, history conversion and availability are distinct from the operator.
- blend.c:161–217 prepares four f32 thresholds and two f32 reciprocal slopes. The minimum slope denominator is 0.001 and unbounded endpoints become ±FLT_MAX after computing slopes. Raw blend mask uses normalized percentage and complement before multiplication. The raw output offsets are signed ROI differences; each row uses input width and separate tight output/mask width. RAW display requests zero output.
- blend.c:219–248 initializes a masking-only profile. blend.c:251–443 defines the details and post-op policy. CPU and OpenCL stage branches have to be exercised independently. The pipeline transforms mask data at the producer stage's actual scale and registration before a later module consumes it.
- CPU C expressions are f32 unless explicit doubles or unsuffixed literals promote operations. Compiler regrouping is observable. The shipped RAW object uses -O3, -ffast-math and -mtune=generic plus the file pragma. Use disassembly and vector/scalar oracle cases to resolve any associativity differences. GPU contraction and approximate functions require direct comparison. Include signed zeros in bit checks and exercise both sides of clamp and compare boundaries. Non-finite values need a separate characterization because of the finite-math pragma.
- ROI group operations dispatch in group.c:679–697. Union and Sum are separate operations there. Full-area Sum uses Union. Difference and Exclusion have distinct overlap rules. Child order, missing ROI forms and state flag precedence are observable.
- Refinement activation in blend.c:305?356 is based on feather/blur radius greater than 0.1, at least three channels for feather, contrast/brightness magnitude at least 0.01, and opacity greater than 1e-4 for tone. Guide radius uses integer truncation after adding 0.5; RGB feather versions use (guide weight, square-root epsilon) of (100, 1) or (10, 0.5). Lab uses (1, 1).
- Tiling must honor tiling_callback_blendop and the guide overlap. A cropped render can differ from a full render when omitted neighborhoods influence an edge. Capture identical upstream ROI/scale and make overlap explicit in tests.
- Gate order follows PORTING.md. A complete phase requires independent source-dossier review and recorded CPU bit patterns, one/eight worker checks, and applicable GPU and speed evidence. This file tracks partial coverage while those gates are open.

## RGB mask and profile source trace

- The RGB mask entry points in `blends/blendif_rgb_hsl.c:55–367` and `blends/blendif_rgb_jzczhz.c:55–393` process cropped input rows before output rows. Gray, R, G and B are separate factors. The perceptual channels form a three-factor group. The RGB selector is `0x77ff` (blend.h:174), including input slots 8–10 and output slots 12–14 for the perceptual channels. Inclusive mode complements the polarity bits before testing cancellation. Unconditional and canceled paths bypass profile setup. Scene masks also return the form unchanged if the current profile is absent.
- `blend.c:219–248` copies the selected profile and builds a mask-local Bradford D50-to-D65 matrix from its input matrix. Luminance still uses the original D50 Y row. Scene previews and masks select the current pipe profile by module order (`iop_profile.c:1025–1047`). Display selects the work profile by colorin settings (`iop_profile.c:828–869`). The Rust boundary takes the already selected profile.
- `iop_profile.h:264–361` linearly interpolates the input LUT after clamping its scaled index, uses the final segment at the upper endpoint, and evaluates the power fit from 1.0 up. A negative first LUT entry bypasses the curve. Only gray and scene Jz/Cz/hz use the input curves. Display H/S/L uses raw RGB samples. Scene Jz/Cz/hz follows `colorspaces_inline_conversions.h:849–902` with f32 matrix arithmetic and PQ powers, then hypot and wrapped atan2. Matrix-less scene masks call LCMS for Lab, then convert Lab to XYZ D50 and adapt to D65. Profile-free scene previews feed RGB directly to the XYZ conversion.
- The conditional path enables SSE FTZ (`imageop.h:660–676`). GIMPLE shows that inclusive/inverted multiplies opacity by the conditional factor before the complemented form. The capture plan covers cropped synthetic rows, signed zero, subnormals, HDR, individual and mixed channels and polarities, profile absence, linear matrix data, and nonlinear LUTs plus extrapolation. The gate compares shipped output bits at 1 and 8 workers.

## Drawn rasterization and group source trace

- `masks/circle.c:1037–1167` computes the full-area bounding box from a transformed circumference. It truncates the origin and the extent separately. The full-area fill backtransforms every pixel. `circle.c:1170–1385` instead samples an eightfold-symmetric outline, bounds the padded grid, and backtransforms only the grid samples. The grid step truncates `(10 * scale + 2) / 3` clamped to 1–4. Circle coordinates are normalized by axis, while radius and feather use the minimum input dimension. Both fills square a clamped linear ramp of squared distance. The ROI interpolation in the GCC dump combines each pair of horizontal terms before applying the vertical weights and reciprocal grid area.
- `masks/ellipse.c:1410–1493,1495–1556,1601–1953` shares the circle grid shape and interpolation but projects a normalized direction onto the rotated inner and outer ellipses before applying the squared falloff. Full area swaps the axes and subtracts 90 degrees if the second normalized radius is larger. ROI preserves axis order. The full outline uses an f32 perimeter estimate and includes four control points. The ROI outline uses a double-precision pi with a 360-point cap. ROI leaves pixels outside its padded grid alone.
- `masks/gradient.c:1064–1425` transforms the input corners for the full bounds and uses a fixed grid step of eight. The ROI path samples the whole registered region with the circle grid step. Both inverse-transform the grid, rotate around the normalized anchor and subtract curvature times squared tangent displacement. The linked build uses `hypotf` for the diagonal and erff for the sigmoidal LUT. The linear and sigmoid LUTs have symmetric endpoints and the lookup uses two signed C integer casts, including the truncation toward zero on a negative index. GIMPLE groups the signed interpolation complement as `(1 - index) + bin0`. In the shipped ROI object, the sigmoid LUT uses DIVSS for scale divided by compression at 0x109d. The linear LUT multiplies the two separate reciprocal factors.
- Circle, ellipse and gradient use `BACK_INCL` through `develop.c:3015–3085,3712–3740`. Forward point traversal is in pipeline order, backward traversal is reversed. The selected modules are enabled, have data and a callback, and have order at or before the blend module. The rasterizer accepts this pair of point transforms, with ROI scale applied before the inverse callback. The capture uses an empty pipeline, synthetic translation and rotation callbacks, and the actual shipped flip module through that traversal.
- `masks/group.c:484–731` renders registered child ROIs in order, clears the scratch buffer for each child, and ignores missing forms or failed child renders. It applies child inversion before opacity, then dispatches Union, Intersection, Difference, Sum, Exclusion or Copy in that precedence. It honors the declared operator even on the first rendered child. The full-area path at `group.c:259–477` constructs the union of the child bounds, expands an inverted child to the module input extent, uses Union for Sum, and clears the whole destination on Copy or non-overlapping Intersection. The C allocation is uninitialized and missing full-area children leave metadata unset, so full-area fixtures use only available child planes and start with Copy. The Rust API starts with zeros and the caller supplies successfully rendered children.
- `masks/path.c:3194,3626` and `masks/brush.c:2908,3036` have full-area and ROI oracle captures for curved and pressure-varying fixtures. The one-worker outputs reproduce on rerun. On the shipped eight-worker run the ROI planes differ in scattered path and brush samples, so their one-worker outputs are the portable reference for subsequent rasterizer work.

## Part 5 stroke rasterization from sampled geometry

- Brush rasterization consumes parallel arrays of center, border and hardness/density pairs after the point transform in `brush.c:693–1117`. Skip the first three pairs per knot. Bounds in `brush.c:2756–2811` cover both coordinate arrays, with four pixels of extent padding and a two-pixel origin offset, both truncated after the float expression. Full area uses a double square root on the integer squared length, truncates center and border before subtracting the origin, and multiplies density by a double complement of a float quotient. ROI scales and shifts the float samples before truncation, rejects segments whose endpoints lie on the same outside side, and accumulates float position and density using per-step increments. Full area spreads left and up. ROI spreads in the sign of travel and uses negative for a zero increment.
- Path rasterization consumes the paired arrays and border skip indices from `path.c:1299–1636`. The first three pairs per knot are metadata. `-FLT_MAX` in the border X lane identifies a skip. A second sentinel ends the outline walk for bounds, while the falloff connects skipped centers to the previous border or to the designated resume index. Full area toggles integer crossings per row and handles Y gaps and extrema explicitly. ROI separately tests center and border coverage, clips the polygon outline to the tile, rounds each X crossing to nearest with ties upward, and walks the resulting edge flags left to right. ROI falloff rounds the center X to nearest and Y upward, truncating the border. See `path.c:3030–3970`.
- Compare the raster-only stage using the shipped outline fixtures and raster fixtures from the same forms. The brush payload comes from a separate oracle process calling the shipped sampler by its symbol-derived RVA. Keep the brush and path raster loops serial when they update a shared destination. The eight-worker Rust invocation must reproduce the one-worker oracle.

## RAW numerical evidence

The shipped x86-64 RAW object distinguishes four-lane groups, a two-lane remainder and the final scalar pixel. The row length determines that partition even inside a worker band. In `blendif_raw.c.obj`, multiply at 0x0930 factors the input out of the sum. Average at 0x0b70 halves the weight before multiplying it by the sum. Overlay and hard light multiply the two clamped samples before doubling on their lower branch. Linear light at 0x29d0 subtracts one from the first sample before adding twice the second. The two-lane tails of the relevant bounded operators reverse the clamp's MAXPS operand order and can preserve negative zero.

Vivid light at 0x25a0 uses RCPPS with Newton correction in the vector bodies (0x268e, 0x26a3, 0x27e2, 0x2843) and DIVSS in the scalar tail (0x2983, 0x29b0). The correction is `(r + r) - (denominator * r) * r`. The Rust port imports the existing RCD table through a source module for stable Intel results on other CPUs. Two-lane vivid light can return 1.0 for a positive subnormal divisor because MAXPS carries the intermediate NaN into MINPS. The signed-zero and subnormal fixture grid checks these cases. The blend and mask point operations have no shared reductions.

OpenCL RAW and RAW4 use the bounded operands for Difference, and their Vivid Light terminal branch uses the clamped input when the clamped second sample is one. Their color-only cases can return the input directly. The WGSL operators follow these OpenCL branches. Both layouts sample the same single-channel prepared mask, and RAW4 broadcasts the weight across its four independently blended channels. Conversion and mask display routing belong to the CPU/OpenCL orchestration phases.

## Color CPU and Lab parametric evidence

The color fixture driver calls the shipped scene RGB, display RGB and Lab entry points with four floats per pixel, a cropped output ROI and a separate tightly packed weight plane. Each row uses the low mode byte, reverse swaps input and processed colors, and the mask occupies the fourth lane. An earlier mask display copies that lane from the unmodified input. The 11 fixture shapes exercise signed Lab, signed zero, subnormal inputs and masks, HDR, channel-only selectors, fallback, and the three scene blend parameters 0, −2.5 and +1.75 EV. The profile-free preview fixtures verify the input and output variants, per-channel boost and inherited mask display.

- Scene RGB rows come from `blendif_rgb_jzczhz.c:396–765, 998–1078`. The in-place forward luminance and red-channel loops use a four-pixel body up to `(width - 1) & !3` where the row is at least five pixels wide. Reverse uses the scalar path. At 0xbb40 in the shipped object, packed luminance uses a distinct red norm sum, the SSE reciprocal-square-root estimate and one correction, then an SSE reciprocal with a Newton step. The first scalar tail divides the weighted norm and uses a different square sum. The scalar chromaticity path multiplies by a shared exact reciprocal. The table in `rsqrt_table.rs` was extracted on the i9-13900K and checked against SSE over all 16,777,216 mantissas across the two exponent parities.
- Display RGB rows come from `blendif_rgb_hsl.c:370–1083, 1281–1360`. For the HSL modes, clamp the RGB inputs before conversion. HSV value and color use the HDR input. The shipped object interpolates the HSL min-plus-max sums for Lightness and halves the result. The Hue-only operator adds one before the final sum and remainder. HSV color weights saturation before multiplying by sine and cosine. Vivid Light scales the numerator by one half along the aliased row path. The inline Hue/HSL/HSV conversions are in `common/colorspaces_inline_conversions.h:614–756`.
- Lab rows come from `blendif_lab.c:329–1266, 1409–1520`. Scale by 0.01 for L and by 1/128 for a/b, then rescale after the row operator. Difference2 uses the corrected RCPPS at 0x110d in the shipped object for all three normalized differences. The luminance-driven modes use the clamped L result in the chroma numerator before division. Multiplication keeps the signed zero of that intermediate separately from the stored L. Lab/LCh conversion uses `common/colorspaces_inline_conversions.h:782–803`.
- Channel display uses the RGB/HSL, RGB/JzCzhz and Lab/LCh variants in `blendif_rgb_hsl.c:1085–1271`, `blendif_rgb_jzczhz.c:768–989` and `blendif_lab.c:1270–1400`. Profile-free gray uses the packed green-plus-blue grouping and a distinct last scalar sum. Packed display HSL saturation uses a Newton-corrected reciprocal. Scene profile-free JzCzhz treats the supplied channels as XYZ D65 as in the shipped fallback. Lab renders the gray preview through Rec.709 to XYZ D50 and then Lab, preserving the mask alpha. The profile-backed variants still require fixtures with matrix, LUT and unbounded coefficients.
- `blend.c:99–140, 161–217` defines the range defaults and six coefficients. Inactive channels have an open span and zero slopes. Active Lab a/b ranges center the stored thresholds at 0.5, scale with the exposure boost, compute both slopes, then extend open endpoints. `blendif_lab.c:61–324` combines L, a, b, LCh C and h from the input and output with the shifted channel flags. The shipped object multiplies the incoming weight by the chroma factor before applying the hue factor. In the inclusive/inverted final loop it multiplies opacity by the conditional mask before the complement of the form. The Lab evaluator and coefficient defaults pass the synthetic fixtures. RGB parametric evaluation requires the stage profile, including the scene profile-presence guard.

## Function inventory

The checklist rows identify definitions by start line and span in the pinned source. Processing entries require a port or a documented adapter. Editor and lifecycle helpers need review for on-disk form semantics, then remain outside the engine if they only serve GTK, interaction, or darktable-owned state.

### `src/develop/blend.c`

- [ ] `_blend_default_module_blend_colorspace` at 65 (27 lines)
- [ ] `dt_develop_blend_default_module_blend_colorspace` at 93 (5 lines)
- [ ] `_blend_init_blendif_boost_parameters` at 99 (20 lines)
- [ ] `dt_develop_blend_init_blend_parameters` at 120 (7 lines)
- [ ] `dt_develop_blend_init_blendif_parameters` at 128 (13 lines)
- [ ] `dt_develop_blend_colorspace` at 142 (18 lines)
- [ ] `dt_develop_blendif_process_parameters` at 161 (56 lines)
- [ ] `dt_develop_blendif_init_masking_profile` at 219 (31 lines)
- [ ] `_detail_mask_threshold` at 251 (6 lines)
- [ ] `_refine_with_detail_mask` at 258 (46 lines)
- [ ] `_get_post_operations` at 305 (52 lines)
- [ ] `_get_required_w` at 358 (4 lines)
- [ ] `_get_guide_weight` at 367 (9 lines)
- [ ] `_get_feathering_eps` at 377 (7 lines)
- [ ] `_develop_blend_process_feather` at 385 (20 lines)
- [ ] `_develop_blend_process_mask_tone_curve` at 407 (36 lines)
- [ ] `_develop_blend_colorspace_to_str` at 444 (12 lines)
- [ ] `dt_develop_blend_process` at 458 (313 lines)
- [ ] `_refine_with_detail_mask_cl` at 773 (85 lines)
- [ ] `_blend_process_cl_exchange` at 859 (6 lines)
- [ ] `dt_develop_blend_process_cl` at 867 (507 lines)
- [ ] `dt_develop_blend_init_cl_global` at 1377 (42 lines)
- [ ] `dt_develop_blend_free_cl_global` at 1421 (23 lines)
- [ ] `dt_develop_blend_version` at 1446 (4 lines)
- [ ] `tiling_callback_blendop` at 1456 (50 lines)
- [ ] `_develop_blend_params_is_all_zero` at 1509 (9 lines)
- [ ] `_blend_legacy_blend_mode` at 1519 (25 lines)
- [ ] `_fix_masks_combine` at 1545 (27 lines)
- [ ] `_fix_raster_blend` at 1573 (12 lines)
- [ ] `dt_develop_blend_legacy_params` at 1587 (576 lines)
- [ ] `dt_develop_blend_legacy_params_from_so` at 2164 (30 lines)

### `src/develop/blends/blendif_lab.c`

- [ ] `_CLAMP` at 49 (4 lines)
- [ ] `_CLAMP_XYZ` at 55 (4 lines)
- [ ] `_blendif_compute_factor` at 61 (32 lines)
- [ ] `_blendif_lab_l` at 95 (11 lines)
- [ ] `_blendif_lab_a` at 108 (11 lines)
- [ ] `_blendif_lab_b` at 121 (11 lines)
- [ ] `_blendif_lch` at 134 (17 lines)
- [ ] `_blendif_combine_channels` at 153 (37 lines)
- [ ] `dt_develop_blendif_lab_make_mask` at 191 (135 lines)
- [ ] `_blend_Lab_scale` at 329 (6 lines)
- [ ] `_blend_Lab_rescale` at 337 (6 lines)
- [ ] `_blend_normal_bounded` at 346 (24 lines)
- [ ] `_blend_normal_unbounded` at 372 (24 lines)
- [ ] `_blend_lighten` at 398 (27 lines)
- [ ] `_blend_darken` at 427 (27 lines)
- [ ] `_blend_multiply` at 456 (26 lines)
- [ ] `_blend_average` at 484 (24 lines)
- [ ] `_blend_add` at 510 (24 lines)
- [ ] `_blend_subtract` at 536 (25 lines)
- [ ] `_blend_difference` at 563 (29 lines)
- [ ] `_blend_difference2` at 594 (28 lines)
- [ ] `_blend_screen` at 624 (34 lines)
- [ ] `_blend_overlay` at 660 (38 lines)
- [ ] `_blend_softlight` at 700 (37 lines)
- [ ] `_blend_hardlight` at 739 (38 lines)
- [ ] `_blend_vividlight` at 779 (38 lines)
- [ ] `_blend_linearlight` at 819 (34 lines)
- [ ] `_blend_pinlight` at 855 (37 lines)
- [ ] `_blend_lightness` at 894 (26 lines)
- [ ] `_blend_chromaticity` at 922 (32 lines)
- [ ] `_blend_hue` at 956 (35 lines)
- [ ] `_blend_color` at 993 (36 lines)
- [ ] `_blend_coloradjust` at 1031 (36 lines)
- [ ] `_blend_Lab_lightness` at 1069 (24 lines)
- [ ] `_blend_Lab_a` at 1095 (24 lines)
- [ ] `_blend_Lab_b` at 1121 (24 lines)
- [ ] `_blend_Lab_color` at 1148 (24 lines)
- [ ] `_choose_blend_func` at 1174 (93 lines)
- [ ] `_display_channel_value` at 1270 (7 lines)
- [ ] `_display_channel` at 1279 (121 lines)
- [ ] `_copy_mask` at 1403 (5 lines)
- [ ] `dt_develop_blendif_lab_blend` at 1409 (112 lines)

### `src/develop/blends/blendif_raw.c`

- [x] `dt_develop_blendif_raw_make_mask` at 40 (30 lines)
- [x] `_blend_normal_bounded` at 73 (12 lines)
- [x] `_blend_normal_unbounded` at 87 (12 lines)
- [x] `_blend_lighten` at 101 (12 lines)
- [x] `_blend_darken` at 115 (12 lines)
- [x] `_blend_multiply` at 129 (12 lines)
- [x] `_blend_average` at 143 (12 lines)
- [x] `_blend_add` at 157 (12 lines)
- [x] `_blend_subtract` at 171 (12 lines)
- [x] `_blend_difference` at 185 (12 lines)
- [x] `_blend_screen` at 199 (14 lines)
- [x] `_blend_overlay` at 215 (17 lines)
- [x] `_blend_softlight` at 234 (17 lines)
- [x] `_blend_hardlight` at 253 (17 lines)
- [x] `_blend_vividlight` at 272 (19 lines)
- [x] `_blend_linearlight` at 293 (15 lines)
- [x] `_blend_pinlight` at 310 (17 lines)
- [x] `_choose_blend_func` at 329 (63 lines)
- [x] `dt_develop_blendif_raw_blend` at 394 (54 lines)

### `src/develop/blends/blendif_rgb_hsl.c`

- [ ] `_CLAMP_XYZ` at 48 (5 lines)
- [ ] `_blendif_compute_factor` at 55 (32 lines)
- [x] `_blendif_gray` at 89 (15 lines)
- [x] `_blendif_gray_fb` at 106 (12 lines)
- [x] `_blendif_rgb_red` at 120 (11 lines)
- [x] `_blendif_rgb_green` at 133 (11 lines)
- [x] `_blendif_rgb_blue` at 146 (11 lines)
- [x] `_blendif_hsl` at 159 (16 lines)
- [ ] `_blendif_combine_channels` at 177 (54 lines)
- [x] `dt_develop_blendif_rgb_hsl_make_mask` at 232 (135 lines)
- [ ] `_blend_normal_bounded` at 370 (16 lines)
- [ ] `_blend_normal_unbounded` at 388 (16 lines)
- [ ] `_blend_lighten` at 406 (16 lines)
- [ ] `_blend_darken` at 424 (16 lines)
- [ ] `_blend_multiply` at 442 (16 lines)
- [ ] `_blend_average` at 460 (16 lines)
- [ ] `_blend_add` at 478 (16 lines)
- [ ] `_blend_subtract` at 496 (16 lines)
- [ ] `_blend_difference` at 514 (16 lines)
- [ ] `_blend_screen` at 532 (18 lines)
- [ ] `_blend_overlay` at 552 (23 lines)
- [ ] `_blend_softlight` at 577 (23 lines)
- [ ] `_blend_hardlight` at 602 (23 lines)
- [ ] `_blend_vividlight` at 627 (23 lines)
- [ ] `_blend_linearlight` at 652 (19 lines)
- [ ] `_blend_pinlight` at 673 (23 lines)
- [ ] `_blend_lightness` at 698 (31 lines)
- [ ] `_blend_chromaticity` at 731 (31 lines)
- [ ] `_blend_hue` at 764 (34 lines)
- [ ] `_blend_color` at 800 (35 lines)
- [ ] `_blend_coloradjust` at 837 (35 lines)
- [ ] `_blend_HSV_value` at 874 (25 lines)
- [ ] `_blend_HSV_color` at 901 (35 lines)
- [ ] `_blend_RGB_R` at 938 (15 lines)
- [ ] `_blend_RGB_G` at 955 (15 lines)
- [ ] `_blend_RGB_B` at 972 (15 lines)
- [ ] `_choose_blend_func` at 989 (93 lines)
- [x] `_rgb_luminance` at 1085 (12 lines)
- [ ] `_display_channel` at 1099 (173 lines)
- [ ] `_copy_mask` at 1275 (5 lines)
- [ ] `dt_develop_blendif_rgb_hsl_blend` at 1281 (80 lines)

### `src/develop/blends/blendif_rgb_jzczhz.c`

- [ ] `_blendif_compute_factor` at 48 (32 lines)
- [x] `_blendif_gray` at 82 (15 lines)
- [x] `_blendif_rgb_red` at 99 (11 lines)
- [x] `_blendif_rgb_green` at 112 (11 lines)
- [x] `_blendif_rgb_blue` at 125 (11 lines)
- [x] `_blendif_jzczhz` at 138 (28 lines)
- [x] `_blendif_jzczhz_lab` at 168 (28 lines)
- [ ] `_blendif_combine_channels` at 198 (57 lines)
- [x] `dt_develop_blendif_rgb_jzczhz_make_mask` at 256 (137 lines)
- [ ] `_blend_normal` at 396 (17 lines)
- [ ] `_blend_multiply` at 415 (17 lines)
- [ ] `_blend_add` at 434 (17 lines)
- [ ] `_blend_subtract` at 453 (17 lines)
- [ ] `_blend_subtract_inverse` at 472 (17 lines)
- [ ] `_blend_difference` at 491 (17 lines)
- [ ] `_blend_divide` at 510 (17 lines)
- [ ] `_blend_divide_inverse` at 529 (17 lines)
- [ ] `_blend_average` at 548 (17 lines)
- [ ] `_blend_geometric_mean` at 567 (17 lines)
- [ ] `_blend_harmonic_mean` at 586 (19 lines)
- [ ] `_blend_chromaticity` at 607 (19 lines)
- [ ] `_blend_luminance` at 628 (19 lines)
- [ ] `_blend_RGB_R` at 649 (16 lines)
- [ ] `_blend_RGB_G` at 667 (16 lines)
- [ ] `_blend_RGB_B` at 685 (16 lines)
- [ ] `_choose_blend_func` at 703 (62 lines)
- [x] `_rgb_luminance` at 768 (12 lines)
- [x] `_rgb_to_JzCzhz` at 782 (23 lines)
- [ ] `_display_channel` at 808 (181 lines)
- [ ] `_copy_mask` at 992 (5 lines)
- [ ] `dt_develop_blendif_rgb_jzczhz_blend` at 998 (81 lines)

### `src/develop/masks/brush.c`

- [ ] `_nb_ctrl_point` at 48 (4 lines)
- [ ] `_brush_point_line_distance2` at 55 (73 lines)
- [ ] `_brush_ramer_douglas_peucker` at 131 (60 lines)
- [ ] `_brush_get_XY` at 193 (20 lines)
- [ ] `_brush_border_get_XY` at 216 (39 lines)
- [ ] `_brush_ctrl2_to_feather` at 258 (19 lines)
- [ ] `_brush_feather_to_ctrl` at 280 (25 lines)
- [ ] `_brush_catmull_to_bezier` at 307 (18 lines)
- [ ] `_brush_init_ctrl_points` at 328 (83 lines)
- [ ] `_brush_points_recurs_border_gaps` at 416 (60 lines)
- [ ] `_brush_points_recurs_border_small_gaps` at 481 (51 lines)
- [ ] `_brush_points_stamp` at 536 (37 lines)
- [ ] `_brush_points_recurs` at 577 (101 lines)
- [ ] `_brush_cyclic_cursor` at 682 (7 lines)
- [ ] `_brush_get_pts_border` at 693 (424 lines)
- [ ] `_brush_get_distance` at 1119 (132 lines)
- [ ] `_brush_get_points_border` at 1252 (15 lines)
- [ ] `_brush_get_position_in_segment` at 1272 (37 lines)
- [ ] `_brush_events_mouse_scrolled` at 1310 (152 lines)
- [ ] `_brush_events_button_pressed` at 1463 (332 lines)
- [ ] `_brush_events_button_released` at 1796 (342 lines)
- [ ] `_brush_events_mouse_moved` at 2139 (282 lines)
- [ ] `_brush_events_post_expose` at 2422 (333 lines)
- [ ] `_brush_bounding_box_raw` at 2756 (38 lines)
- [ ] `_brush_bounding_box` at 2795 (17 lines)
- [ ] `_get_area` at 2813 (30 lines)
- [ ] `_brush_get_source_area` at 2844 (10 lines)
- [ ] `_brush_get_area` at 2855 (10 lines)
- [ ] `_brush_falloff` at 2867 (40 lines)
- [ ] `_brush_get_mask` at 2908 (75 lines)
- [ ] `_brush_falloff_roi` at 2985 (48 lines)
- [ ] `_brush_get_mask_roi` at 3036 (100 lines)
- [ ] `_brush_setup_mouse_actions` at 3137 (11 lines)
- [ ] `_brush_sanitize_config` at 3149 (4 lines)
- [ ] `_brush_set_form_name` at 3154 (5 lines)
- [ ] `_brush_set_hint_message` at 3160 (15 lines)
- [ ] `_brush_duplicate_points` at 3176 (13 lines)
- [ ] `_brush_initial_source_pos` at 3190 (8 lines)
- [ ] `_brush_modify_property` at 3199 (92 lines)

### `src/develop/masks/circle.c`

- [ ] `_nb_ctrl_point` at 32 (4 lines)
- [ ] `_circle_get_distance` at 37 (72 lines)
- [ ] `_circle_events_mouse_scrolled` at 110 (93 lines)
- [ ] `_circle_events_button_pressed` at 204 (183 lines)
- [ ] `_circle_events_button_released` at 388 (121 lines)
- [ ] `_circle_events_mouse_moved` at 510 (139 lines)
- [ ] `_circle_draw_lines` at 650 (19 lines)
- [ ] `_points_to_transform` at 670 (33 lines)
- [ ] `_circle_get_points_source` at 704 (61 lines)
- [ ] `_circle_get_points` at 766 (27 lines)
- [ ] `_circle_events_post_expose` at 794 (140 lines)
- [ ] `_bounding_box` at 935 (22 lines)
- [ ] `_circle_get_points_border` at 958 (42 lines)
- [ ] `_circle_get_source_area` at 1001 (35 lines)
- [x] `_circle_get_area` at 1037 (33 lines)
- [x] `_circle_get_mask` at 1071 (97 lines)
- [x] `_circle_get_mask_roi` at 1170 (218 lines)
- [ ] `_circle_setup_mouse_actions` at 1389 (11 lines)
- [ ] `_circle_sanitize_config` at 1401 (5 lines)
- [ ] `_circle_set_form_name` at 1407 (5 lines)
- [ ] `_circle_set_hint_message` at 1413 (11 lines)
- [ ] `_circle_duplicate_points` at 1425 (13 lines)
- [ ] `_circle_modify_property` at 1439 (53 lines)
- [ ] `_circle_initial_source_pos` at 1493 (10 lines)

### `src/develop/masks/detail.c`

- [ ] `dt_masks_calc_scharr_mask` at 107 (48 lines)
- [ ] `_calcBlendFactor` at 156 (7 lines)
- [ ] `dt_masks_calc_detail_blend` at 164 (16 lines)
- [ ] `dt_masks_calc_detail_mask` at 181 (25 lines)

### `src/develop/masks/ellipse.c`

- [ ] `_nb_ctrl_point` at 30 (4 lines)
- [ ] `_ellipse_point_transform` at 35 (17 lines)
- [ ] `_ellipse_cross_test` at 54 (40 lines)
- [ ] `_ellipse_point_in_polygon` at 95 (14 lines)
- [ ] `_ellipse_get_distance` at 110 (75 lines)
- [ ] `_ellipse_draw_shape` at 186 (32 lines)
- [ ] `_points_to_transform` at 219 (72 lines)
- [ ] `_ellipse_get_points_source` at 292 (62 lines)
- [ ] `_ellipse_get_points` at 355 (25 lines)
- [ ] `_ellipse_get_points_border` at 381 (41 lines)
- [ ] `_ellipse_events_mouse_scrolled` at 423 (135 lines)
- [ ] `_ellipse_events_button_pressed` at 559 (196 lines)
- [ ] `_ellipse_events_button_released` at 756 (217 lines)
- [ ] `_ellipse_events_mouse_moved` at 974 (242 lines)
- [ ] `_ellipse_events_post_expose` at 1217 (188 lines)
- [ ] `_bounding_box` at 1406 (22 lines)
- [x] `_fill_mask` at 1429 (65 lines)
- [x] `_ellipse_points_to_transform` at 1495 (62 lines)
- [ ] `_ellipse_get_source_area` at 1558 (42 lines)
- [x] `_ellipse_get_area` at 1601 (41 lines)
- [x] `_ellipse_get_mask` at 1643 (103 lines)
- [x] `_ellipse_get_mask_roi` at 1747 (202 lines)
- [ ] `_ellipse_setup_mouse_actions` at 1950 (23 lines)
- [ ] `_ellipse_set_form_name` at 1974 (5 lines)
- [ ] `_ellipse_duplicate_points` at 1980 (13 lines)
- [ ] `_ellipse_initial_source_pos` at 1994 (11 lines)
- [ ] `_ellipse_set_hint_message` at 2006 (19 lines)
- [ ] `_ellipse_sanitize_config` at 2026 (35 lines)
- [ ] `_ellipse_modify_property` at 2062 (77 lines)

### `src/develop/masks/gradient.c`

- [ ] `_nb_ctrl_point` at 30 (4 lines)
- [ ] `_gradient_get_distance` at 36 (72 lines)
- [ ] `_gradient_events_mouse_scrolled` at 110 (81 lines)
- [ ] `_gradient_events_button_pressed` at 192 (65 lines)
- [ ] `_gradient_init_values` at 258 (70 lines)
- [ ] `_gradient_events_button_released` at 329 (202 lines)
- [ ] `_gradient_events_mouse_moved` at 532 (137 lines)
- [ ] `_gradient_is_canonical` at 671 (12 lines)
- [ ] `_gradient_get_points` at 684 (96 lines)
- [ ] `_gradient_get_pts_border` at 781 (99 lines)
- [ ] `_gradient_draw_lines` at 881 (53 lines)
- [ ] `_gradient_draw_arrow` at 935 (36 lines)
- [ ] `_gradient_events_post_expose` at 972 (65 lines)
- [ ] `_gradient_get_points_border` at 1038 (25 lines)
- [x] `_gradient_get_area` at 1064 (36 lines)
- [x] `dt_gradient_lookup` at 1102 (7 lines)
- [x] `_gradient_get_mask` at 1110 (156 lines)
- [x] `_gradient_get_mask_roi` at 1268 (145 lines)
- [ ] `_gradient_setup_mouse_actions` at 1414 (15 lines)
- [ ] `_gradient_sanitize_config` at 1430 (5 lines)
- [ ] `_gradient_set_form_name` at 1436 (5 lines)
- [ ] `_gradient_set_hint_message` at 1442 (18 lines)
- [ ] `_gradient_duplicate_points` at 1461 (13 lines)
- [ ] `_gradient_modify_property` at 1475 (66 lines)

### `src/develop/masks/group.c`

- [ ] `_group_events_mouse_scrolled` at 26 (21 lines)
- [ ] `_group_events_button_pressed` at 48 (59 lines)
- [ ] `_group_events_button_released` at 108 (21 lines)
- [ ] `_is_handling_form` at 130 (12 lines)
- [ ] `_group_events_mouse_moved` at 143 (99 lines)
- [ ] `dt_group_events_post_expose` at 243 (16 lines)
- [x] `_inverse_mask` at 260 (44 lines)
- [x] `_group_get_mask` at 305 (178 lines)
- [x] `_combine_masks_union` at 484 (25 lines)
- [x] `_combine_masks_intersect` at 510 (25 lines)
- [x] `both_positive` at 537 (5 lines)
- [x] `_combine_masks_difference` at 543 (25 lines)
- [x] `_combine_masks_sum` at 569 (25 lines)
- [x] `_combine_masks_exclusion` at 595 (32 lines)
- [x] `_group_get_mask_roi` at 628 (106 lines)
- [ ] `dt_masks_group_render_roi` at 735 (16 lines)
- [ ] `_group_setup_mouse_actions` at 752 (24 lines)
- [ ] `_group_duplicate_points` at 777 (16 lines)

### `src/develop/masks/masks.c`

- [ ] `dt_masks_dup_masks_form` at 30 (30 lines)
- [ ] `_dup_masks_form_cb` at 61 (8 lines)
- [ ] `dt_masks_dup_forms_deep` at 71 (5 lines)
- [ ] `_get_opacity` at 77 (26 lines)
- [ ] `_get_all_types_in_group` at 104 (18 lines)
- [ ] `dt_masks_mouse_actions` at 123 (18 lines)
- [ ] `_set_hinter_message` at 142 (31 lines)
- [ ] `dt_masks_init_form_gui` at 174 (8 lines)
- [ ] `dt_masks_gui_form_create` at 183 (27 lines)
- [ ] `dt_masks_form_gui_points_free` at 211 (11 lines)
- [ ] `dt_masks_gui_form_remove` at 223 (19 lines)
- [ ] `dt_masks_gui_form_test_create` at 243 (36 lines)
- [ ] `_check_id` at 280 (15 lines)
- [ ] `_set_group_name_from_module` at 296 (7 lines)
- [ ] `_group_create` at 304 (11 lines)
- [ ] `_group_from_module` at 316 (5 lines)
- [ ] `dt_masks_register_forms` at 322 (13 lines)
- [ ] `dt_masks_gui_form_save_creation` at 336 (83 lines)
- [ ] `dt_masks_form_duplicate` at 420 (26 lines)
- [ ] `dt_masks_get_points_border` at 447 (17 lines)
- [ ] `dt_masks_get_area` at 465 (13 lines)
- [ ] `dt_masks_get_source_area` at 479 (19 lines)
- [ ] `dt_masks_version` at 499 (4 lines)
- [ ] `dt_masks_legacy_params_v1_to_v2` at 504 (99 lines)
- [ ] `dt_masks_legacy_params_v2_to_v3_transform` at 604 (19 lines)
- [ ] `dt_masks_legacy_params_v2_to_v3` at 643 (77 lines)
- [ ] `dt_masks_legacy_params_v3_to_v4` at 721 (25 lines)
- [ ] `dt_masks_legacy_params_v4_to_v5` at 748 (24 lines)
- [ ] `dt_masks_legacy_params_v5_to_v6` at 773 (24 lines)
- [ ] `dt_masks_legacy_params` at 799 (46 lines)
- [ ] `dt_masks_create` at 848 (31 lines)
- [ ] `dt_masks_create_ext` at 880 (11 lines)
- [ ] `dt_masks_replace_current_forms` at 892 (13 lines)
- [ ] `dt_masks_get_from_id_ext` at 906 (9 lines)
- [ ] `dt_masks_get_from_id` at 916 (4 lines)
- [ ] `dt_masks_read_masks_history` at 921 (121 lines)
- [ ] `dt_masks_write_masks_history_item` at 1043 (40 lines)
- [ ] `dt_masks_free_form` at 1084 (7 lines)
- [ ] `dt_masks_events_mouse_leave` at 1092 (18 lines)
- [ ] `dt_masks_events_mouse_enter` at 1111 (4 lines)
- [ ] `dt_masks_events_mouse_moved` at 1117 (46 lines)
- [ ] `dt_masks_events_button_released` at 1164 (26 lines)
- [ ] `dt_masks_events_button_pressed` at 1191 (40 lines)
- [ ] `dt_masks_scroll_over_mask` at 1232 (16 lines)
- [ ] `dt_masks_events_mouse_scrolled` at 1249 (39 lines)
- [ ] `dt_masks_events_post_expose` at 1290 (35 lines)
- [ ] `dt_masks_clear_form_gui` at 1326 (39 lines)
- [ ] `dt_masks_change_form_gui` at 1366 (20 lines)
- [ ] `dt_masks_reset_form_gui` at 1387 (16 lines)
- [ ] `dt_masks_reset_show_masks_icons` at 1404 (25 lines)
- [ ] `dt_masks_get_edit_mode` at 1430 (6 lines)
- [ ] `dt_masks_is_restricted_mode` at 1437 (4 lines)
- [ ] `dt_masks_set_edit_mode` at 1442 (33 lines)
- [ ] `dt_masks_set_edit_mode_single_form` at 1476 (32 lines)
- [ ] `dt_masks_iop_edit_toggle_callback` at 1509 (17 lines)
- [ ] `_menu_no_masks` at 1527 (14 lines)
- [ ] `_menu_add_shape` at 1542 (11 lines)
- [ ] `_menu_add_exist` at 1554 (21 lines)
- [ ] `dt_masks_group_update_name` at 1576 (10 lines)
- [ ] `dt_masks_iop_use_same_as` at 1587 (35 lines)
- [ ] `dt_masks_iop_combo_populate` at 1623 (100 lines)
- [ ] `dt_masks_iop_value_changed_callback` at 1724 (74 lines)
- [ ] `dt_masks_iop_update` at 1799 (7 lines)
- [ ] `dt_masks_form_remove` at 1807 (107 lines)
- [ ] `dt_masks_form_change_opacity` at 1915 (30 lines)
- [ ] `dt_masks_form_move` at 1946 (34 lines)
- [ ] `_find_in_group` at 1981 (18 lines)
- [ ] `dt_masks_group_add_form` at 2000 (23 lines)
- [ ] `dt_masks_group_ungroup` at 2024 (30 lines)
- [ ] `dt_masks_group_hash` at 2055 (30 lines)
- [ ] `_cleanup_unused_recurs` at 2088 (28 lines)
- [ ] `_masks_cleanup_unused` at 2118 (63 lines)
- [ ] `dt_masks_cleanup_unused_from_list` at 2186 (22 lines)
- [ ] `dt_masks_cleanup_unused` at 2209 (32 lines)
- [ ] `dt_masks_point_in_form_exact` at 2242 (43 lines)
- [ ] `dt_masks_point_in_form_near` at 2286 (56 lines)
- [ ] `dt_masks_drag_factor` at 2343 (29 lines)
- [ ] `dt_masks_change_size` at 2373 (12 lines)
- [ ] `dt_masks_change_rotation` at 2386 (19 lines)
- [ ] `dt_masks_select_form` at 2407 (32 lines)
- [ ] `dt_masks_draw_clone_source_pos` at 2441 (27 lines)
- [ ] `dt_masks_set_source_pos_initial_state` at 2471 (21 lines)
- [ ] `dt_masks_set_source_pos_initial_value` at 2494 (69 lines)
- [ ] `dt_masks_calculate_source_pos_value` at 2565 (91 lines)
- [ ] `dt_masks_draw_anchor` at 2657 (21 lines)
- [ ] `dt_masks_draw_ctrl` at 2679 (18 lines)
- [ ] `dt_masks_draw_arrow` at 2698 (51 lines)
- [ ] `dt_masks_stroke_arrow` at 2750 (25 lines)
- [ ] `dt_masks_closest_point` at 2776 (26 lines)
- [ ] `dt_masks_line_stroke` at 2803 (55 lines)

### `src/develop/masks/object.c`

- [ ] `_get_data` at 102 (4 lines)
- [ ] `_compute_distort_hash` at 110 (15 lines)
- [ ] `_on_view_changed` at 126 (31 lines)
- [ ] `_free_preview_forms` at 159 (10 lines)
- [ ] `_destroy_data` at 172 (36 lines)
- [ ] `_deferred_cleanup` at 210 (9 lines)
- [ ] `_free_data` at 220 (16 lines)
- [ ] `_encode_thread_func` at 249 (176 lines)
- [ ] `_keep_seed_component` at 430 (92 lines)
- [ ] `_mask_iou` at 523 (16 lines)
- [ ] `_find_peak_point` at 542 (58 lines)
- [ ] `_compute_bbox` at 603 (35 lines)
- [ ] `_run_decoder` at 639 (148 lines)
- [ ] `_update_preview` at 790 (44 lines)
- [ ] `_save_raster_mask` at 837 (97 lines)
- [ ] `_finalize_mask` at 1093 (28 lines)
- [ ] `_object_events_mouse_scrolled` at 1124 (53 lines)
- [ ] `_clear_selection` at 1179 (25 lines)
- [ ] `_object_events_button_pressed` at 1205 (134 lines)
- [ ] `_object_events_button_released` at 1340 (59 lines)
- [ ] `_object_events_mouse_moved` at 1400 (35 lines)
- [ ] `_modifier_poll` at 1437 (6 lines)
- [ ] `_object_events_post_expose` at 1444 (347 lines)
- [ ] `_object_set_form_name` at 1837 (5 lines)
- [ ] `_object_set_hint_message` at 1843 (31 lines)
- [ ] `_object_modify_property` at 1875 (84 lines)
- [ ] `dt_masks_object_available` at 1984 (11 lines)

### `src/develop/masks/path.c`

- [ ] `_path_get_XY` at 53 (20 lines)
- [ ] `_path_border_get_XY` at 94 (65 lines)
- [ ] `angle_2d` at 172 (4 lines)
- [ ] `_get_ctrl_angle` at 196 (13 lines)
- [ ] `_set_ctrl_angle` at 224 (34 lines)
- [ ] `_get_ctrl_scale` at 273 (16 lines)
- [ ] `_set_ctrl_scale` at 304 (35 lines)
- [ ] `_set_ctrl_symmetric` at 352 (19 lines)
- [ ] `_update_bezier_ctrl_points` at 387 (58 lines)
- [ ] `_path_catmull_to_bezier` at 448 (18 lines)
- [ ] `_path_init_ctrl_points` at 469 (51 lines)
- [ ] `_path_is_clockwise` at 521 (22 lines)
- [ ] `_path_fill_gaps` at 545 (58 lines)
- [ ] `_path_points_fill_border_gaps` at 619 (80 lines)
- [ ] `_smoothstep` at 701 (4 lines)
- [ ] `_path_points_recurs` at 708 (66 lines)
- [ ] `_dist_squared_2d` at 777 (4 lines)
- [ ] `_border_index_wrap_around` at 785 (4 lines)
- [ ] `_border_index_order` at 793 (4 lines)
- [ ] `_find_closer_point` at 814 (26 lines)
- [ ] `_optimize_intersection_points` at 860 (83 lines)
- [ ] `_check_cutable` at 962 (39 lines)
- [ ] `_nb_wctrl_points` at 1006 (4 lines)
- [ ] `_path_find_self_intersection` at 1022 (274 lines)
- [ ] `_path_get_pts_border` at 1299 (338 lines)
- [ ] `_path_get_distance` at 1639 (125 lines)
- [ ] `_path_get_points_border` at 1765 (15 lines)
- [ ] `_path_events_mouse_scrolled` at 1781 (151 lines)
- [ ] `_path_events_button_pressed` at 1933 (454 lines)
- [ ] `_path_events_button_released` at 2388 (143 lines)
- [ ] `_path_events_mouse_moved` at 2532 (306 lines)
- [ ] `_path_events_post_expose` at 2839 (200 lines)
- [ ] `_path_bounding_box_raw` at 3040 (46 lines)
- [ ] `_path_bounding_box` at 3087 (19 lines)
- [ ] `_get_area` at 3107 (33 lines)
- [ ] `_path_get_source_area` at 3141 (10 lines)
- [ ] `_path_get_area` at 3152 (10 lines)
- [ ] `_path_falloff` at 3164 (29 lines)
- [ ] `_path_get_mask` at 3194 (234 lines)
- [ ] `_path_crop_to_roi` at 3432 (156 lines)
- [ ] `_path_falloff_roi` at 3590 (33 lines)
- [ ] `_path_get_mask_roi` at 3626 (344 lines)
- [ ] `_path_setup_mouse_actions` at 3971 (25 lines)
- [ ] `_path_sanitize_config` at 3997 (4 lines)
- [ ] `_path_set_form_name` at 4002 (5 lines)
- [ ] `_path_set_hint_message` at 4008 (38 lines)
- [ ] `_path_duplicate_points` at 4047 (13 lines)
- [ ] `_path_initial_source_pos` at 4061 (8 lines)
- [ ] `_path_modify_property` at 4070 (86 lines)

### `src/common/guided_filter.c`

- [ ] `_new_color_image` at 58 (4 lines)
- [ ] `_free_color_image` at 64 (5 lines)
- [ ] `_get_color_pixel` at 71 (4 lines)
- [ ] `_guided_filter_tiling` at 86 (155 lines)
- [ ] `guided_filter` at 242 (31 lines)
- [ ] `dt_guided_filter_init_cl_global` at 276 (14 lines)
- [ ] `dt_guided_filter_free_cl_global` at 292 (14 lines)
- [ ] `_cl_split_rgb` at 308 (14 lines)
- [ ] `_cl_box_mean` at 324 (17 lines)
- [ ] `_cl_covariances` at 343 (18 lines)
- [ ] `_cl_variances` at 363 (21 lines)
- [ ] `_cl_update_covariance` at 386 (16 lines)
- [ ] `_cl_solve` at 404 (32 lines)
- [ ] `_cl_generate_result` at 438 (22 lines)
- [ ] `_guided_filter_cl_impl` at 462 (194 lines)
- [ ] `_guided_filter_cl_fallback` at 657 (38 lines)
- [ ] `guided_filter_cl` at 696 (23 lines)

### `src/common/gaussian.c`

- [ ] `_compute_gauss_params` at 29 (60 lines)
- [ ] `_calc_9x9_gauss_coeffs` at 90 (36 lines)
- [ ] `dt_gaussian_memory_use` at 127 (6 lines)
- [ ] `dt_gaussian_memory_use_cl` at 135 (6 lines)
- [ ] `dt_gaussian_singlebuffer_size` at 143 (12 lines)
- [ ] `dt_gaussian_init` at 157 (40 lines)
- [ ] `dt_gaussian_blur` at 199 (153 lines)
- [ ] `dt_gaussian_blur_4c` at 353 (150 lines)
- [ ] `dt_gaussian_free` at 504 (8 lines)
- [ ] `_fast_9x9_kernel_1` at 514 (72 lines)
- [ ] `_fast_9x9_kernel_2` at 589 (79 lines)
- [ ] `_fast_9x9_kernel_4` at 670 (79 lines)
- [ ] `dt_gaussian_fast_blur` at 750 (25 lines)
- [ ] `dt_gaussian_init_cl_global` at 777 (14 lines)
- [ ] `dt_gaussian_free_cl` at 792 (13 lines)
- [ ] `dt_gaussian_init_cl` at 806 (76 lines)
- [ ] `dt_gaussian_blur_cl` at 884 (96 lines)
- [ ] `dt_gaussian_blur_cl_buffer` at 981 (87 lines)
- [ ] `dt_gaussian_fast_blur_cl_buffer` at 1069 (43 lines)
- [ ] `dt_gaussian_free_cl_global` at 1113 (13 lines)

### `data/kernels/blendop.cl`

- [ ] `blendif_factor_Lab` at 174 (71 lines)
- [ ] `blendif_factor_rgb_hsl` at 247 (85 lines)
- [ ] `rgb_to_JzCzhz` at 334 (12 lines)
- [ ] `blendif_factor_rgb_jzczhz` at 347 (77 lines)
- [ ] `blendop_mask_Lab` at 426 (21 lines)
- [x] `blendop_mask_RAW` at 448 (15 lines)
- [ ] `blendop_mask_rgb_hsl` at 464 (23 lines)
- [ ] `blendop_mask_rgb_jzczhz` at 488 (23 lines)
- [ ] `blendop_Lab` at 513 (286 lines)
- [x] `blendop_RAW` at 802 (145 lines)
- [x] `blendop_RAW4` at 948 (146 lines)
- [ ] `blendop_rgb_hsl` at 1096 (213 lines)
- [ ] `blendop_rgb_jzczhz` at 1310 (113 lines)
- [ ] `blendop_mask_tone_curve` at 1425 (35 lines)
- [ ] `blendop_set_mask` at 1462 (10 lines)
- [ ] `blendop_display_channel` at 1474 (198 lines)
- [ ] `calcBlendFactor` at 1673 (7 lines)
- [ ] `calc_Y0_mask` at 1681 (14 lines)
- [ ] `calc_scharr_mask` at 1696 (13 lines)
- [ ] `calc_detail_blend` at 1710 (11 lines)

### `data/kernels/guided_filter.cl`

- [ ] `guided_filter_split_rgb_image` at 22 (19 lines)
- [ ] `guided_filter_box_mean_x` at 43 (59 lines)
- [ ] `guided_filter_box_mean_y` at 104 (59 lines)
- [ ] `guided_filter_covariances` at 164 (22 lines)
- [ ] `guided_filter_variances` at 188 (25 lines)
- [ ] `guided_filter_update_covariance` at 215 (17 lines)
- [ ] `guided_filter_solve` at 234 (65 lines)
- [ ] `guided_filter_generate_result` at 301 (25 lines)

### `data/kernels/gaussian.cl`

- [ ] `gaussian_transpose_4c` at 27 (24 lines)
- [ ] `gaussian_transpose_2c` at 52 (24 lines)
- [ ] `gaussian_transpose_1c` at 78 (24 lines)
- [ ] `gaussian_column_4c` at 104 (59 lines)
- [ ] `gaussian_column_2c` at 164 (59 lines)
- [ ] `gaussian_column_1c` at 224 (60 lines)
- [ ] `gaussian_kernel_9x9` at 285 (148 lines)

### `data/kernels/blurs.cl`

- [ ] `convolve` at 23 (28 lines)
- [ ] `convolve_sparse` at 56 (26 lines)
- [ ] `restore_alpha` at 85 (15 lines)

### `src/develop/blend_gui.c`

- [ ] `_get_boost_factor` at 373 (7 lines)
- [ ] `_blendif_scale` at 381 (52 lines)
- [ ] `_blendif_scale_print_ab` at 501 (8 lines)
- [ ] `_blendif_scale_print_hue` at 510 (7 lines)
- [ ] `_blendif_scale_print_default` at 518 (8 lines)
- [ ] `_blendif_clean_output_channels` at 541 (42 lines)
- [ ] `_log10_scale_callback` at 946 (22 lines)
- [ ] `_magnifier_scale_callback` at 970 (31 lines)
- [ ] `_blendop_blendif_boost_factor_callback` at 1283 (38 lines)
- [ ] `blend_color_picker_apply` at 1757 (154 lines)
- [ ] `_blendif_show_output_channels` at 1983 (11 lines)
- [ ] `_blendif_hide_output_channels` at 1995 (19 lines)
- [ ] `_blendop_blendif_channel_mask_view` at 2116 (28 lines)

### `src/develop/develop.c`

- [ ] `_dev_distort_transform_locked` at 3015 (71 lines)
- [ ] `dt_dev_distort_transform` at 3696 (7 lines)
- [ ] `dt_dev_distort_backtransform` at 3704 (7 lines)
- [ ] `dt_dev_distort_transform_plus` at 3712 (13 lines)
- [ ] `dt_dev_distort_backtransform_plus` at 3727 (13 lines)

### `src/develop/pixelpipe_hb.c`

- [ ] `_ensure_distort_buf` at 3406 (11 lines)
- [ ] `_free_distort_bufs` at 3418 (9 lines)
- [ ] `_detail_mask_cache_hash` at 3430 (10 lines)
- [ ] `_raster_mask_cache_hash` at 3442 (11 lines)
- [ ] `_update_raster_mask_cache` at 3481 (24 lines)
- [ ] `_distort_piece_roi` at 3514 (14 lines)
- [ ] `dt_dev_get_raster_mask` at 3547 (249 lines)
- [ ] `dt_dev_distort_detail_mask` at 3912 (161 lines)

### `src/develop/imageop.c`

- [ ] `dt_iop_advertise_rastermask` at 1891 (23 lines)
- [ ] `dt_iop_commit_blend_params` at 1923 (61 lines)
- [ ] `dt_iop_is_raster_mask_used` at 3590 (13 lines)
- [ ] `dt_iop_piece_is_raster_mask_used` at 3604 (16 lines)
- [ ] `dt_iop_piece_set_raster` at 3621 (18 lines)
- [ ] `dt_iop_piece_clear_raster` at 3640 (10 lines)

## Part 4 geometry and raster transport source trace

- `develop.c:3015–3085` walks the enabled pieces with committed data in forward order for forward points and reverse order for backward points. Drawn forms use the inclusive prefix ending at the blend piece’s order. BASIC pipe tag filtering is evaluated before calling a hook. darktable ignores the individual point-hook return value, including the lens no-correction case.
- `pixelpipe_hb.c:3513–3789` finds the exact publishing instance strictly before the consumer. Disabled or nonpublishing sources and absent IDs return no plane. Transformation starts after the producer and includes the consumer. Each active hook receives its own actual processed input and output ROI. A non-geometric active piece may pass through an identical ROI, while an ROI change without a hook fails. The final extent must match the consumer’s output. Store transformed planes at geometric boundaries and reuse them only for the same source and render registration.
- `blend.c:488–499,545–587,735–757` normalizes and clips consumer opacity, complements the stored raster sample before applying this opacity when inverted, and fills with zero if the reference is unavailable. The published plane already contains the producer’s opacity and refinements. Existing module ports provide the point and mask callbacks for `lens`, `flip`, `crop` and `rotatepixels`. Flip’s point extent and crop’s point buffer ROI differ from the processed tile extent. Rotatepixels takes separate buffer and input scale for points and clears its output mask plane.
- The composition gate uses an ordered synthetic pipe with disabled pieces, a geometric consumer, a downstream second consumer, an unhandled ROI change, and duplicate module types with distinct instance IDs. It compares the composition to shipped point and transport traversal and each finite plane bit pattern at one and eight workers.

## Part 4 CPU refinement source trace

- `blend.c:251–303,305–441,545–715` applies the optional registered detail plane before parametric mask evaluation for drawn masks and after opacity for raster masks. Uniform blends bypass the post-operations. Feathering uses the cropped input or the module output as its guide. Blur applies order-zero `dt_gaussian_blur` with bounds [0,1] and sigma `radius * output.scale / iscale`. Tone is last. The blend object’s tone loop uses a hoisted reciprocal of opacity and associates the brightness offset as `brightness - 1` before adding the scaled mask. The ±1 brightness branches use the 16-ULP mask cutoffs.
- `common/gaussian.c:29–87,199–351` implements vertical and then horizontal recursive passes. Each pass initializes both directions from its clamped endpoint, stores the forward result, and adds the backward result. The shipped coefficient and lane-zero associations used in the toneequal port apply to the same Gaussian object. The exponent is the linked C `expf`.
- `masks/detail.c:94–207` builds the Scharr plane from packed camera RGB, undoing temperature gains when raw mode is active, then taking the square root of the clipped channel mean. The Scharr stencil replicates the first and last interior gradients onto the outer border. In the shipped object the four diagonal neighbors are paired by axis, and the magnitude calls `hypotf`. A signed details level selects the threshold and complement. The pointwise sigmoid truncates the affine float-to-integer exponential approximation and the result is blurred with the sigma-two 9×9 kernel. Its opposite-edge border is zero-padded with no renormalization.
- `common/guided_filter.c:86–276` uses tiles of at least 512, with three window radii of overlap rounded to 16. It packs 4 mean and 9 covariance channels and performs separable Kahan box means before solving a 3×3 system. It box-filters the four coefficients again and clips the final result. The CPU path does not downsample the guide.
- The capture driver runs single-channel recursive blur, three guide weights and radii, Scharr with and without WB normalization, detail sigmoid plus blur, and the shipped blend dispatcher’s final stored raster plane. Sources are synthetic and exercise thin borders, cropped scale, an internal guide tile edge, both signs of brightness, opacity cutoffs, raster inversion and missing references.

The Part 4 registration gate covers shipped flip/crop/rotatepixels traversal plus active embedded Sony lens correction followed by flip. The native adapters matched 96 coordinate values and 20,727 raster samples per worker count. The refinement gate matched 84 planes and 531,783 samples per worker count. In the shipped guided filter, the four-channel horizontal box filter pairs initial samples before the final one or two seed values and combines the two sliding terms as `sum + (new - old)`. The nine-channel horizontal scan subtracts then adds. The vertical packed passes subtract then add. The scalar tail uses the combined update and divides at the borders. Projection groups green and blue first in the packed bodies and red and green first in a single scalar tail sample. These orderings follow optimized GIMPLE and were checked against an instrumented build whose projected planes matched the installed DLL.

The `path-outline` and `brush-outline` modes capture the shipped control and sampled coordinate planes. The path capture sets two unwritten border metadata words per knot to zero to stabilize serialization. Both outline captures agree at one and eight workers, while ROI raster samples depend on worker count. See the [P4-96 results](../tasks/P4-96-result.md) for the commands and counts.

## Part 5 resident GPU masks and exposure layers

- Lab component selection follows `blendif_lab.c` and `blendop.cl:175–238,427–446` with prepared six-value coefficient slots, cropped input registration and the CPU input-before-output evaluation order. Masks remain single-channel storage buffers between dispatches. Use the existing Lab mask fixtures, including canceled ranges, polarity and signed Lab samples, to check maximum absolute error against the shipped CPU output.
- Tone follows `blendop.cl:1426–1463` and the CPU policy in `blend.c`: the dispatch uses global opacity, brightness and a host-prepared contrast exponential, which are dispatch constants. Exact brightness endpoints use an opacity threshold in mask space. Check the stage against the saved shipped tone fixtures.
- Scene Normal uses `blendif_rgb_jzczhz.c` and the corresponding OpenCL normal branch. Unbounded scene channels mix with the prepared coverage, reverse swaps the two color operands, and inherited alpha reads the unmodified input. Color buffers carry explicit pitches so a resident stage can consume padded native rows.

- The GPU circle uses the ROI grid from `circle.c:1170?1385` with identity point traversal. Each pixel evaluates four surrounding grid samples and interpolates them using integer grid offsets. A subpixel circle with no outline samples produces a zero plane. The fixture driver checks the existing identity-transform circle captures at all seven ROIs.
- The Lab hue path retains the input signs and evaluates subnormal pairs via their integer mantissas. The Vulkan built-in angle gave a different weight for a finite subnormal pair. The replacement reduces the ratio to the tangent of pi/8 and evaluates an odd polynomial before restoring quadrant and hue wrapping.
- The shipped full-area stroke objects hoist reciprocal length before multiplying each position by the step index. The brush also hoists reciprocal soft length and converts its float ramp ratio to double for the complement and density product. Brush ROI keeps per-axis division and incremental positions and density. The path ROI falloff uses integer squared length converted to float, while full area squares float deltas. The stripped sampler inputs to the Rust gates preserve border skip references and the brush payload.
- Native exposure layers run at the post-flip, pre-crop exposure checkpoint. Each local exposure computes its edited sample and Normal blend immediately, so the next instance reads the previous instance's blended image. An uploaded coverage plane or a resident identity-circle plane is shared by all instances in that layer. Configure new planes for changed registration. The synthetic Bayer test checks both sources through the native display render and pre-mixer checkpoint.

## Part 6 history source trace

- `common/exif.cc:3834–3933,4717–4769` reads and writes the RDF sequence of mask rows. Each row contains a history number, form ID/type/version, name, point count, packed points and source coordinates. `masks/masks.c:921–1041` associates those rows with a history entry and restores the latest active forms snapshot. `develop.c:1639–1656` selects the last nonempty snapshot before the cursor. Snapshots replace the entire form list. They are not merged by form ID across time.
- `develop/masks.h:30–50,143–206` defines version 6 and the packed point layouts. On the shipped Windows ABI the point sizes are circle 16, ellipse 28, gradient 28, group 16, path 36 and brush 44 bytes. Coordinates are normalized floats. Brush pressure is baked into the stored size, density or hardness fields during editing (`brush.c:1834–1898`); the raster sampler does not read a separate pressure value.
- `develop/blend.h:179–217` and `control/settings.h:40` define the 420-byte version 14 blend record and its 20-byte raster source operation. `develop/blend.c:519–668,739–749` selects uniform, raster or drawn/parametric preparation, then post-processes nonuniform masks and publishes the exact prepared mask as raster ID 0. A missing raster starts at zero even when inverted. Missing drawn forms use the drawn polarity to select the constant; a parametric-only mask uses inclusive-zero or exclusive-one. Details multiply a drawn form before parametric evaluation, or the raster after consumer opacity and inversion.
- `masks/brush.c:193–255,416–681,682–1117` samples stored controls in both directions. Width and height scale the cubic, while the minimum input dimension scales the side-specific radii. A double-precision smoothstep interpolates radius and double-precision linear interpolation carries the two pressure-adjusted float payloads. Recursion stops when both endpoints truncate to the same center and border pixel, or the parameter interval drops below the float constant 0.0001. The next recursive interval starts with the last evaluated point and corrected border. Endpoint caps, size changes, hardness/density stamps and short gap arcs add samples in order. The shipped layout advances the stamp buffer by one fewer pair than the C write loop, so the extra pair is outside its logical output. The GCC dump groups the cubic and its derivative into two pairs and uses linked hypotf. Compare all sample lanes, then full and ROI planes, against the shipped single-worker sampler.
- `common/gaussian.c:806–974` prepares order-zero Young–van Vliet coefficients, runs the one-channel recurrence vertically then horizontally and transposes to make the second pass contiguous. `data/kernels/gaussian.cl:225–281` clamps each source sample to the mask range and initializes the feedback state from the end samples. The WGSL port scans registered packed planes in those same two directions. Compare the stage and the blur-to-tone chain against existing CPU captures and compare blur against the shipped OpenCL entry point separately.
- `masks/path.c:53–156,521–774,1299–1515` samples the stored closed cubic and a side-specific offset border. The cubic is f32 with paired sums. The derivative and normalization are f64, with a finite difference when the tangent vanishes. Radius easing starts with an f32 product then uses f64 for the remaining operations. Signed radii follow the winding of the normalized corners. Endpoint arc samples retain their index ranges for intersection removal. `path.c:776–1296,1570–1608` walks integer border positions starting at the rightmost point, searches the current and two neighboring pixels for previous visits, excludes extrema unless enough of the cut comes from a filled arc, and adjusts cut endpoints by neighboring distances. Wrapped cuts become an initial skip and a terminal marker after point transformation. Compare every center and surviving border lane, every marker, and both raster outputs against the shipped path captures.
- `data/kernels/blendop.cl:1311–1424` describes the Scene RGB OpenCL selector. It dispatches on the low byte and swaps operands for bit 31. Exposure is converted to a linear multiplier before the kernel. Euclidean norms and division denominators use the C clamp floors. For mask display the OpenCL kernel takes alpha from its first operand, after any swap. The existing CPU-reference Normal entry point retains original-source alpha. Compare the new entry point to the shipped OpenCL kernel across the selector byte, at multiple exposures and both operand/alpha settings.
- `blendif_rgb_hsl.c:55–367` computes display RGB gray through the work profile's input LUTs and matrix Y row, with a coefficient fallback when the profile is absent. The other six input factors use raw RGB or HSL and the corresponding output factors use the processed pixel. Texture-free WGSL uses the same integer LUT indices and power extrapolation as the Rust CPU adapter. Existing no-profile, matrix and matrix-plus-LUT captures exercise all channels, polarities and the cropped registration.
- `blendif_rgb_jzczhz.c:55–393` uses the original Y row for gray and the D65-adapted matrix for Jz/Cz/hz. See `common/colorspaces_inline_conversions.h:849–902` for the PQ constants and component conversion, including the zero floor on the PQ input and on Jz. A missing profile bypasses active, non-canceling conditional evaluation. Matrix-less ICC conversion requires a different path. The existing matrix, nonlinear LUT and missing-profile CPU captures cover the matrix WGSL path.


## Part 8 resident GPU stages

- The Lab selector is `data/kernels/blendop.cl:514–799`. Its Lab/LCh conversion in `colorspace.h:55–77` uses chroma magnitude and atan2 normalized to turns, then sine and cosine for reconstruction. The exported NVIDIA OpenCL PTX uses separated products in the selector, explicit fused operations inside the trigonometric approximations, and dynamic `div.full.f32` for lightness division and hue ratio reduction. On sm_89 the dynamic division lowers to a reciprocal approximation and multiplication. Vulkan uses filmic's `NoContraction` path for the selector arithmetic. The device-reciprocal discrepancy remains measurable at the unscaled Lab output.
- The circle and ellipse ROI shaders share the outline bounds and backtransformed grids with their CPU producers. The GPU applies squared circle/ellipse falloff and horizontally grouped bilinear interpolation. Circle clears pixels outside its grid, while ellipse preserves the supplied background. Gradient retains the backtransformed grid and exact host-prepared ramp LUT. The path and brush shaders take geometry or radial segments derived from the sampled outline in stage coordinates. Path uses crossed-edge parity before radial max stamping. Brush accumulates positions and soft opacity with each step and stamps up to three pixels in the direction of travel. Positive f32 coverage can use integer atomic max because the matching bit patterns have the same order.
- `develop/blend.c` selects input or output guide and computes the integer radius before calling `common/guided_filter.c:696–715`. `data/kernels/guided_filter.cl:22–325` clamps guide samples to an upper bound of 100, forms moments at ROI resolution, computes clipped separable means using compensated accumulation, solves the regularized RGB covariance system above the determinant threshold, averages the solved coefficients, then projects and clamps the mask. The resident port uses two caller-owned scratch buffers, ping-pongs the statistics, and overwrites the mask after the neighbourhood reads complete. A cropped guide is addressed by its stride and offset.
- `ColorMaskKernels::color_mask_blend` evaluates Lab or RGB coverage in the same invocation that applies the blend selector. It consumes the same registered form and optional RGB profile as the standalone coverage kernels. Spatial refinement and raster publication require a materialized plane. See the [part 8 results](../tasks/P4-96-result.md) for counts, residuals and latency.
