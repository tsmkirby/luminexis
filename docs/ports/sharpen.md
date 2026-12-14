# darktable 5.6.2 sharpen source dossier

## Riskiest porting hazards (10 lines)

1. Radius is multiplied by 2.5 in `commit_params`, then scaled by `roi_in->scale / piece->iscale` and rounded upward for the integer support.
2. `MAXR` silently caps support at 12 even though the UI radius can reach 99.
3. CPU blur uses separable vertical-then-horizontal passes; changing pass order or summation order changes float results.
4. Gaussian weights and accumulators are `float`; preserve each single-precision operation and `expf`.
5. All four channels are blurred vertically, but only L is used for horizontal blur/sharpen; a and b are copied, and CPU interior alpha is not explicitly written.
6. The outer `rad` border is copied unchanged; there is no reflected or clamped convolution at image edges.
7. A tiny ROI with either dimension below `2*rad+1` becomes a complete identity copy.
8. ROI input is not expanded by a module `modify_roi_in`; correctness relies on tiling overlap and the passed ROI geometry.
9. CPU tile processing indexes rows using `roi_out->width`; test ROI sizes/offsets and fallback copy behavior carefully.
10. OpenCL has separate blur/mix kernels and device image reads; boundary fetches, float contraction, and the CPU alpha omission can diverge.

## Scope and source identity

Inspected the read-only source tree `spikes/s4_dt_build/src` (darktable 5.6.2 per task). This is a source dossier only; no Rust is written. `src/iop/sharpen.c` declares module introspection version **1** at line 39. The module does not define `modify_roi_in()`; generic `_iop_modify_roi_in()` in `src/develop/imageop.c:86-92` copies `roi_out` to `roi_in` unchanged. The pixel pipe calls it at `src/develop/pixelpipe_hb.c:2013-2016`.

## Processing call graph and LOC

LOC counts below are inclusive source line spans (including braces/comments); LOC means lines of code in those spans, not blank/comment-stripped counts.

| Entry/helper | Source lines; LOC | Role and reachable behavior |
|---|---:|---|
| `commit_params()` | `src/iop/sharpen.c:369-379`; 11 | Copies user parameters into per-piece state; radius becomes `2.5f * p->radius`. |
| generic `_iop_modify_roi_in()` | `src/develop/imageop.c:86-92`; 7 | Pipeline state/ROI: identity ROI mapping; no sharpen halo is requested here. Called by pipe at `src/develop/pixelpipe_hb.c:2013-2016`. |
| `tiling_callback()` | `src/iop/sharpen.c:235-248`; 14 | Pipeline state: computes support from input ROI scale; sets CPU factor 2.1, CL factor 3, maxbuf 1, zero overhead, overlap=`rad`, alignment 1. Flags allow tiling (`:78-81`). |
| `process()` | `src/iop/sharpen.c:250-367`; 118 | CPU processing. Checks 4-channel input; identity cases; obtains per-thread row buffer; constructs kernel; vertical convolution, horizontal convolution, thresholded unsharp mix, edge copies and cleanup. |
| `dt_iop_have_required_input_format()` | `src/develop/imageop.c:3950-3989`; 40 | Pipeline format check. On channel mismatch it copies available channels and reports unsupported input; otherwise allows processing. |
| `dt_iop_image_copy_by_size()` / `dt_iop_image_copy()` | `src/common/imagebuf.h:89-96`; 8 / `src/common/imagebuf.c:148-181`; 34 | Identity-path copy wrapper and implementation; copy is `memcpy` unless the OpenMP large-buffer path is selected. |
| `dt_iop_alloc_image_buffers()` | `src/common/imagebuf.c:28-140`; 113 | Allocates requested width-sized, per-thread scratch with padded stride; on failure frees partial allocations and sets module trouble. Sharpen asks for one-channel, output-width scratch (`:269-271`). |
| `dt_get_perthread` macro | `src/common/darktable.h:869-872`; 4 | Selects this OpenMP thread's aligned scratch region using padded size and `dt_get_thread_num()`. |
| `init_gaussian_kernel()` | `src/iop/sharpen.c:111-123`; 13 | Pure maths plus allocation: builds and normalizes symmetric 1-D weights. |
| `dt_iop_copy_image_roi()` | `src/common/imagebuf.c:188-240+` | Pipeline fallback on scratch/kernel allocation failure; copies by ROI offset where available and zero-fills unavailable output positions. Sharpen calls at `:273`, `:287`. |
| `process_cl()` (alternate path) | `src/iop/sharpen.c:126-232`; 107 | OpenCL path; makes the same support/kernel, runs horizontal blur, vertical blur, then mix kernels, with temporary device image and error cleanup. |
| `readsingle()`, `readpixel()` | `data/kernels/common.h:251-264`; 14 | OpenCL image read helpers use `sampleri`, which is nearest-filtered and clamp-to-edge (`common.h:23`). |
| `sharpen_hblur`, `sharpen_vblur`, `sharpen_mix` | `data/kernels/sharpen.cl:20-181`; 162 | OpenCL implementation: local-memory separable L blur, then thresholded detail mix. |

`default_colorspace()` at `sharpen.c:83-88` returns `IOP_CS_LAB`; `src/develop/format.c:42-48,78-88` supplies the default input and output colorspaces from this value. There is no sharpen-specific conversion. Pixel-pipe format negotiation/conversion occurs upstream/downstream of this module (`src/develop/pixelpipe_hb.c:1420-1421,2243-2244`); the module receives four float Lab channels in its normal format. It sharpens channel 0 (L) only. The blur's vertical pass computes all channels on CPU, but horizontal mix uses only blurred L; channels 1 and 2 are copied. Alpha handling in the CPU interior is a source-level hazard: only indices 0, 1, and 2 are assigned (`sharpen.c:357-359`), unlike border `copy_pixel` and OpenCL float4 writes.

## Parameters and per-piece data

| Struct/member | Type | Default | Introspection range |
|---|---|---:|---:|
| `dt_iop_sharpen_params_t.radius` (`sharpen.c:43-48`) | `float` | 2.0 | `$MIN: 0.0`, `$MAX: 99.0` |
| `dt_iop_sharpen_params_t.amount` | `float` | 0.5 | `$MIN: 0.0`, `$MAX: 2.0` |
| `dt_iop_sharpen_params_t.threshold` | `float` | 0.5 | `$MIN: 0.0`, `$MAX: 100.0` |

Module version is **1** (`DT_MODULE_INTROSPECTION(1, ...)`, line 39). There is no `legacy_params()` implementation in `sharpen.c`; no module-local legacy conversion is applied. `dt_iop_sharpen_data_t` (`:55-58`) contains three floats `radius`, `amount`, `threshold`. `commit_params()` stores `radius=2.5f*params.radius`, and copies amount and threshold without further clamp (`:369-379`). The GUI's radius soft maximum 8.0 (`:416-419`) is a display hint, not the introspection maximum 99.

`dt_iop_sharpen_global_data_t` (`:60-65`) stores three OpenCL kernel handles (horizontal blur, vertical blur, mix); `init_global()` maps them to `sharpen.cl` program 7 (`:392-400`). It is not per-piece processing data.

## Numerics and operation order

For CPU and OpenCL, integer support is

```text
rad = min(12, ceilf(data.radius * roi_in.scale / piece.iscale))
    = min(12, ceilf(2.5 * params.radius * roi_in.scale / piece.iscale))
wd = 2 * rad + 1
```

(`sharpen.c:138-139,257,240`). The effective Gaussian sigma is `params.radius * roi_in.scale / piece.iscale`: `sigma2 = (1.0f / (2.5 * 2.5)) * scaled_data_radius * scaled_data_radius` (`:281-282`). `roi_in->scale / piece->iscale` therefore makes support and blur narrower in preview when the pipe scale is lower; export at the full-resolution ratio uses the full parameter radius. `ceilf` means any positive scaled radius gives at least radius 1; radius 0 or zero pipe scale gives the identity path. Support clamps to 12, independent of the parameter maximum.

Kernel construction (`:111-123`): allocate aligned, zeroed float storage; for integer `l=-rad..rad`, assign `mat[l+rad] = expf(-l*l/(2.f*sigma2))`; accumulate `weight` as `float` in increasing l order; divide every coefficient by that float sum in increasing l order. The C expression uses `expf`, float constants and float storage/accumulator (the `2.5 * 2.5` literal subexpression is double before the surrounding float arithmetic). CPU allocates padded storage `4 * ceil(wd/4)` floats (`:277-283`); only `wd` coefficients are initialized/used. OpenCL allocates exactly `wd` floats (`:160-163`).

CPU order (`:293-363`): (1) copy top/bottom `rad` rows unchanged; (2) for each interior row, vertically convolve each pixel's four channels in ascending source-row order, adding `mat[k-start_row] * input` to a float accumulator (groups of four use `dt_aligned_pixel_t`, leftovers scalar); (3) copy left/right `rad` columns unchanged; (4) horizontally convolve the temporary row's L values in ascending x order, float sum; (5) `diff = input_L - blurred_L`; `absdiff=fabs(diff)`; if strictly `absdiff > threshold`, `detail=copysignf(MAX(absdiff-threshold,0.0f),diff)`, else zero; output L is `input_L + detail*amount`; copy a,b. There is no extra output clamp. Preserve order and scalar/vector grouping when establishing parity.

Edges are not convolved with partial kernels or extension: a complete border of `rad` pixels on all four sides is unchanged (`:295-303,340-362`; OpenCL mix condition at `sharpen.cl:161-168`). If `rad==0` or either output dimension is below `2*rad+1`, the whole image is copied unchanged (`sharpen.c:257-265`). Allocation failure also falls back to copy (scratch: `:269-274`; kernel: `:283-288`).

Threshold is a strict magnitude gate in Lab L units, with soft-threshold subtraction only after passing the gate. `MAX(absdiff-threshold,0)` is redundant for finite values under the gate but is present and must remain. Amount zero yields zero adjustment, though the blur and detail calculation still run. No NaN/Inf sanitization or explicit parameter clamps exist in the processing path. With NaN `diff`, comparison is false and detail becomes zero; NaN threshold similarly makes the comparison false; NaN amount only matters if detail is nonzero. Infinities may produce infinite intermediate/output values.

## ROI, tiling, and OpenCL hazards

The module defines no `modify_roi_in`; generic ROI mapping copies the output ROI exactly (`src/develop/imageop.c:86-92`). Tiling instead advertises overlap equal to `rad` (`sharpen.c:235-248`), so tile interiors must not be confused with the supplied overlap region. `process()` uses `roi_out->width/height` for loops and indexes `in` using that width (`:290-303`), while `roi_in` controls scale and scratch sizing; the generic copy fallback is ROI-offset aware (`src/common/imagebuf.c:188-240`). Verify tiled cases and ROI geometries against the real scheduler. Tile boundaries must be covered by overlap and only the valid tile output should be retained.

OpenCL uses the same radius calculation, kernel coefficients, strict threshold and outer-edge identity, but its order differs: horizontal blur to `dev_out`, vertical blur to `dev_tmp`, then mix original plus blurred to `dev_out` (`sharpen.c:201-224`). Each blur reads/writes float4 but convolves only `.x`; the other channels pass through. Local workgroup halos use `readsingle()` / `readpixel()` from `data/kernels/common.h:251-264`; their `sampleri` is nearest-filtered and clamp-to-edge (`common.h:23`), which supplies edge values for halo loads while the sharpen kernel itself leaves its outer `rad` border unchanged. CPU uses vertical then horizontal and explicitly omits alpha assignment in interior; OpenCL preserves the full `pixel` float4. Device compiler contraction/FMA and image read/write precision can create small numeric differences. OpenCL also copies to output on tiny images before kernel launch. There is no separate OpenCL-only threshold formula.

## Oracle plan

Capture darktable CPU output fixtures from the source build, with exact inputs, ROI dimensions/offsets/scales, `piece->iscale`, params, and output floats. Compare L and copied chroma/alpha separately. Cases must include:

1. **Default:** radius 2, amount .5, threshold .5; textured Lab image with sub- and supra-threshold detail plus edges.
2. **Large radius:** parameter radius 99 to exercise `MAXR=12` support clamp; include dimensions above 25 and a high-contrast impulse.
3. **Zero amount:** nonzero radius/threshold and high-detail input; confirms identity L aside from untouched border.
4. **High threshold:** threshold 100 with a range of positive/negative L details; confirms strict gate suppression.
5. **Scale coverage:** same fixture and params at `roi_in.scale/piece.iscale` values 1.0 and 0.5 (e.g. export and preview), plus a value producing fractional radius to exercise `ceilf`.
6. **Branch coverage:** radius zero, narrow width and narrow height separately (`< 2*rad+1`), border pixels, width not divisible by four (scalar tail), allocation fallback if injectable, NaN/Inf probes, and CPU vs OpenCL.

Expected sensitivity: algorithm is float throughout. First require bitwise identical CPU output for a matching compiler/vector path and same operation order; across compiler/architecture, use an absolute L tolerance initially bounded to a few float32 ULPs at the output magnitude (measure oracle residuals before accepting a numeric tolerance). Chroma and border copies should be bitwise exact; alpha interior requires an initialized-output fixture because the C source does not assign it. OpenCL tolerance must be measured separately and justified by device/compiler accumulation and image-format behavior; do not borrow the CPU tolerance without data. Fixture assertions should account for exact gate-boundary inputs (`absdiff == threshold`) to confirm strict `>` behavior.

## Opus review (2026-12-13): approved with corrections

Spot-checked `sharpen.c:41,111-123,138,240,257-265,278-284,340-379` against the claims above. All match, except:

1. **sigma2 is computed in double, then narrowed to float** (`:281-282`). `(1.0f / (2.5 * 2.5))` is a double, so the whole product is double. Each factor `data->radius * roi_in->scale / piece->iscale` is evaluated in float (left to right) and then promoted. Port: `let r = (d.radius * scale) / iscale; let sigma2 = ((1.0f64 / 6.25) * r as f64 * r as f64) as f32;`.
2. The kernel exponent is `expf(-l * l / (2.f * sigma2))`, where `-l * l` is an **int** product converted to float before the division.
3. `fabs(diff)` is the double `fabs`. It is exact for a float, so f32 `abs` is equivalent.
4. The support clamps to 12 but **sigma does not**. Radius 99 gives a truncated, renormalised wide kernel, not a 12-px-sigma one.
5. **Interior alpha is never written.** Fixtures compare channels 0–2 only, and the port must not rely on alpha.
6. The input is pipe Lab (L in 0–100 units). The threshold is in L units.

Tolerance: start from bitwise equality for channels 1–2 and the borders. For L, measure first, then decide; the expected floor is a few f32 ulps at L ≈ 50–100.
