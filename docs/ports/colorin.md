# colorin dossier (darktable 5.6.2)

Sources (read-only): `spikes/s4_dt_build/src/src/iop/colorin.c`, `common/iop_profile.c`. Matrix processing is the target port priority; ICC/lcms2 fallback is scoped here. Struct sizes are estimates on source-map x64 assumptions.

## Graph and dispatch

- `commit_params` (colorin.c:1245) resolves selected input and work profiles, builds conversion matrices/shaper LUTs and unbounded extrapolation coefficients, sets `blue_mapping` / `nonlinearlut`, and handles invalid profiles. `_resolve_work_profile` (151) replaces unsuitable work profile with linear Rec.2020. `common/iop_profile.c` owns profile selection/resolution and matrix/profile transforms (`dt_ioppr_get_*_profile_type`, `dt_ioppr_transform_image_colorspace*`; source-map functions at 1052+, 1199+, 1282+).
- `process` (1184): source profile Lab → Lab handling; valid input matrix → `process_cmatrix` (1069); invalid/missing matrix → lcms2 `process_lcms2_bm` if blue mapping, else `process_lcms2_proper` (1096/1136). Matrix path: blue mapping → `_process_cmatrix_bm` (753); else linear LUT → `process_cmatrix_fastpath` (900); nonlinear shaper → `process_cmatrix_proper` (1026). Each produces working RGB and retains the pipeline’s Lab output contract where relevant.
- `process_cl` (630) is an OpenCL conversion path for supported matrix/LUT configurations; global kernels are unbound/clipping (two IDs, colorin.c:91-95). Unsupported profile/transform states can use host fallback or mark CL unavailable. Verify which precise matrix subpaths are actually selected in s4 at runtime; CPU dispatch is authoritative from source.
- No geometric ROI or crop operation: each pixel is addressed through ROI width/height and processed pointwise. No tile callback. Input dimensions/origin must be preserved.

## Parameters and versions

Introspection v7 (colorin.c:59). `dt_iop_colorin_params_t` (72-82), estimated 1044 bytes: input profile enum, 512-byte filename, intent enum, normalize enum (`off`, sRGB, Adobe RGB compatible, linear Rec.709, linear Rec.2020), bool blue_mapping, work-profile enum and 512-byte filename. Defaults: enhanced matrix input, perceptual intent, normalization off, linear Rec.2020 work profile; blue mapping set by runtime/default/history. `legacy_params` (191-473) upgrades v1-v6 directly to v7; older filename fields can be 100 rather than 512 bytes and migration sets defaults (v1/v2 enable blue mapping). Pipe data (97-116) includes five profile/transform pointers, three 65536-float LUTs (786432 B), three aligned 4×4 matrices (source map estimates 64 B each), 3×3 extrapolation coefficients, flags/enums and filenames; estimate ~787776 B. Global data: two kernel IDs.

## Matrix numerics and GPU

Pixels, 3×3/4×4 matrix terms, LUT values and arithmetic are float. The fastpath applies a linear matrix without nonlinear shaper lookups. Proper path applies LUT/shaper then matrix. Blue mapping is a separate gamut mapping route with nonlinear operations and branch/threshold behavior; do not collapse it into fastpath. Normalization/clipping choices affect profile/LUT preparation. Matrix data and profile-derived LUTs are committed from higher-precision profile machinery; compare stored float coefficients as well as outputs.

OpenCL path uses kernels in `data/kernels/basic.cl` (program 2; confirm kernel names/selection in s4 capture). GPU arithmetic may fuse multiply-add or differ in LUT interpolation, clipping, and blue-map boundaries. Compiler lowering likely affects matrix dot products and interpolation; inspect s4 CPU DLL and device results. Do not promise CPU/GPU bit identity. Capture status/metadata with pixels.

## ICC fallback (brief scope)

When the profile has no usable matrix, CPU invokes lcms2 transforms prepared by commit; proper and blue-mapping fallbacks are separate. The data holds `cmsHPROFILE`/`cmsHTRANSFORM` handles and LUT approximations. `common/iop_profile.c` provides profile transforms and OpenCL ICC-profile parameter construction (`dt_ioppr_build_iccprofile_params_cl`, 1408). This fallback is later port scope; fixture one stable matrixless ICC input and record transform intent, profile identity, and fallback branch.

## Ranked hazards

1. Correct branch selection: Lab, matrix fastpath, matrix proper, matrix blue mapping, or lcms2 fallback.
2. Matrix orientation/order, input/work profile resolution, float coefficient precision and channel layout.
3. Blue mapping and proper path nonlinear behavior, clipping/normalization, LUT boundaries and extrapolation.
4. CPU compiler FMA/vector lowering and OpenCL differences at interpolation/gamut boundaries.
5. ICC profile identity, intent and lcms2 implementation when no matrix is available.
## Sol review (2026-12-14)

**Verdict: approve with corrections.**

1. **The immediate output is Lab.** `output_colorspace` declares Lab, the CPU matrix routines apply camera→XYZ→Lab and the lcms2 fallback creates Lab transforms. `type_work` selects downstream profile metadata. Keep `pre:colorin` as camera RGB, save immediate `post:colorin` in Lab, then take a separate working RGB tap after the pipe's Lab→RGB conversion with the linear Rec.2020 profile and before an RGB consumer modifies it. An explicit capture can use the pipe's own `dt_ioppr_transform_image_colorspace` and profile at this boundary. Lab input normally disables the module at commit, with the copy as a defensive process branch. See `colorin.c:151–168,793–899,1184–1243,1315–1324,1464–1502,1572–1576`, `common/iop_profile.c:288–301,1023–1039,1199–1254` and `develop/pixelpipe_hb.c:2559–2565`.
2. **CPU and CL partition dispatch differently.** CPU recognizes blue mapping only on a matrix-correction-supported image and prioritizes it over the nonlinear proper path. CL chooses `colorin_unbound` or `colorin_clipping` by `nrgb`; both handle the shaper and blue flag. CPU blue mapping saturates at sum Y=0.5; both CL kernels use 0.8. CPU matrix blue mapping reads the uncorrected input for its LUT/blue calculation, and lcms2 blue mapping has no late-correction argument. CL applies late WB before shaping and blue mapping. The CPU proper and fastpath use their correction input. In the s4 object the three OpenMP loops are fastpath at 0x840, proper at 0x12a0 and blue mapping at 0x2050, all with packed `mulps/addps` plus scalar operations. The installed `libcolorin.dll` also has packed `mulps/addps` with no FMA observed. Host selection is verified, and device traces remain capture work. See `colorin.c:630–718,731–801,943–1025,1069–1182`, `data/kernels/basic.cl:1312–1427` and s4 `build/build.ninja:10528–10533`.
3. **Force the proper path with darktable's built-in sRGB input profile** (`type=1`, `blue_mapping=false`, `normalize=0` initially). Its matrix and nonlinear TRC set `nonlinearlut` and select proper without an external asset. Embedded DNG camera matrices are linear shapers when resolved, so use Leica for matrix fastpath or record the actual standard-matrix fallback. Add sRGB with normalization enabled for proper plus clipping and repeat on a RAW-backed piece with blue mapping enabled. The existing `dtb_set_param` numeric path can select built-in type, and the direct path uses four-lane buffers and runs CPU; report the selected branch via committed state. See `common/colorspaces.h:80–81`, `common/colorspaces.c:108–173,403–435,979ff,1480–1486`, `colorin.c:1359–1391,1548–1570` and `tools/module_oracle/c/dtbridge.c:368–377,688–754`.
4. **Force lcms2 with a valid RGB input ICC that lacks a matrix shaper.** Use the generated ICC recipe in the fixture plan. An in-memory probe with the bundled s4 lcms2 serialized it to 300 bytes, reopened it, confirmed `cmsIsMatrixShaper=0`, and created a perceptual RGBA-f32→LabA-f32 transform. Sample [0.25,0.5,0.75,0.125] produced approximately [27.847164,-4.766692,4.811081,0]. Use a fixed ICC header creation time before pinning bytes. Register the file under the capture profile directory before startup and carry its filename through history or a string-field setter. The existing scalar plan setter alone cannot choose that filename. Verify `xform_cam_Lab` exists, matrix is invalid and CL readiness is false. A missing/broken profile can select linear Rec.709 and is a separate negative control. The full darktable capture is pending. See `common/colorspaces.c:108–125,2280–2313`, `colorin.c:1419–1435,1491–1545`, `tools/module_oracle/src/bin/plan.rs:439–478` and `tools/module_oracle/c/dtbridge.c:368–377`.

### Missing fixture cases

- Capture Lab and converted working RGB separately for each case. Add built-in sRGB proper and clipped proper, valid matrixless lcms2 with and without RAW-backed blue mapping, failed ICC resolution, CPU/CL blue thresholds at Y=0.5/0.8 and z=0.5, and late-D65 interactions with nonlinear and unbounded channels.
