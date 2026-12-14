# P4-11 result — lx-op-colorequal: faithful Rust port of darktable 5.6.2 colorequal

Verdict: **Gate 1 passes. Gate 2 does not.** Tolerance stayed **0**. No test was loosened and none was deleted.

`cargo test --release --test oracle -- --nocapture` in `ports/lx-op-colorequal`:

- **Gate 1 (`commit_params`)**: 18/18 fixtures, **0 field diffs and 0 LUT diffs**.
- **Gate 2 (pixels)**: 18/18 fixtures fail on channels 0–2. Alpha is 0 ulp on every fixture. The port is single-threaded and scalar; this task does not optimise.

The oracle is the P1-08 capture in `ports/fixtures/colorequal/` (darktable 5.6.2 CPU `process`). The s4 flags, from `spikes/s4_dt_build/build/build.ninja` for `introspection_colorequal.c.obj`, are `-O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations -fopenmp -mtune=generic -std=c99`. That build is GCC 16.2.0 (MSYS2 UCRT64), baseline SSE2, no FMA. `libcolorequal.dll` imports UCRT `powf`, `expf`, `exp2f`, `sinf`, `cosf`, `tanf`, `atan2f`, `floorf`, `fmaxf`, `fminf`, `log2f`, and double `_hypot` / `exp`. It does not import `hypotf` or `sqrtf` (`sqrtf` is `sqrtss`).

## Gate 1

`commit_params` (`colorequal.c:1781-1847`) writes the scalars and three 512-entry LUTs. The scalars already matched the fixtures: `white_level = exp2f(p->white_level)`, feathering `powf(10, -5)` = `0x3727c5ac` and `powf(10, -6)` = `0x358637bd`, threshold `0x3d75c290` from `((5*t)*(5*t))*0.3 - 0.015`, and `max_brightness` via UCRT `fmaxf`. Gate 1 passes `profile = None`, so `lut_inited` stays 0 and the gamut LUT stays zero, which is the scratch-pipe dump.

The adjustment LUTs are `_periodic_RBF_interpolate` (`colorequal.c:1654-1708`) plus `pseudo_solve` (`iop/choleski.h:248-339`). A scalar Rust transcription of that math does not reproduce the fixture bits. `-ffast-math` rewrites the kernel (`expf(-l*l/c)` as a multiply by the reciprocal, `deg * M_PI_F / 180` as a multiply by the folded `M_PI_F/180` factor `0x3c8efa36`), and the OpenMP `parallel sections` inside `pseudo_solve` outline the normal equations. That outlining is load-bearing: the same C with the pragmas stubbed is 1 ulp off (`LUT_saturation[0]` `0x3f7fa302` instead of the fixture `0x3f7fa303`), and moving the solver into another translation unit moves it further. Constant-folding the node values does the same.

The port therefore compiles the real C, in one translation unit, with the s4 flags and real OpenMP (`src/gcc/commit_like.c`). Hue is converted with `deg2radf` inside that function, matching `_pack_hue` (`colorequal.c:1751-1764`). The object is linked with an MSVC import library for `libgomp-1.dll` (`src/gcc/gomp.def`), delay-loaded, and `commit_params` calls `SetDllDirectoryW` on `target/native-dll` before the first call (cargo puts the test exe under `target/release/build/.../out/`, not next to the DLL). Default `LUT_saturation[0]` is `0x3f7fa303`. The red-saturation-0.5 case is `0x3f803a1d`. Both match, and so does every other LUT entry in the 18 fixtures.

## Gate 2

`process` (`colorequal.c:953-1126`) is ported, including the in-place guided filter. Every shipped fixture is that aliasing path: Fit 512 is 512×341 and Fit 128 is 128×85, both with `roi_in` the same size as `roi_out`, so the full-resolution buffers are the downsampled ones (`colorequal.c:608-688`, `717-804`, `851-901`). The q08 label `scale0.25` is the capture's name; `param_size` in the fixture is 8 and the fit is 128. The resized path (a real downsample, scaling 2–4) is implemented and has no fixture.

`roi_scale` is not in the colorequal JSON. It is `fit_width / full_width`, the same value the sharpen fixtures store at `iscale = 1`: Leica Fit 512 is `0x3daf76eb` (`512/5976`). The work profile is linear Rec.2020 (`ports/fixtures/work_profile_rec2020.json`), stored as `static` bits so the address is stable. Gate 2 commits with `Some(&WORK_REC2020)`.

Pixels are not bit-exact. Alpha is. Worst channel is 2 except one filter case.

| fixture | nonzero RGB lanes | max abs | max ulp | worst |
|---|---:|---:|---:|---|
| leica q01 defaults filter | 337545 | 2.51e-8 | 216 | (93027, 2) |
| leica q02 defaults nofilter | 288561 | 2.70e-8 | 232 | (93027, 2) |
| leica q03 nofilter mixed nodes | 280585 | 8.94e-7 | 480 | (150923, 2) |
| leica q04 filter mixed nodes | 338500 | 2.18e-11 | 768 | (162092, 1) |
| leica q05 nofilter sat ×2 | 337664 | 1.88e-6 | 14221312 | (170710, 2) |
| leica q06 nofilter white 4, contrast 0.5 | 298161 | 6.85e-7 | 368 | (157569, 2) |
| leica q07 filter large radii | 358123 | 1.56e-6 | 420 | (154616, 2) |
| leica q08 filter fit 128 | 20324 | 1.52e-7 | 652 | (965, 2) |
| leica q09 nofilter hue shift | 293000 | 3.53e-7 | 379 | (128474, 2) |
| nikon q01 defaults filter | 293713 | 1.83e-8 | 1260 | (44777, 2) |
| nikon q02 defaults nofilter | 263012 | 6.62e-11 | 1164 | (51946, 2) |
| nikon q03 nofilter mixed nodes | 255010 | 2.74e-9 | 6016 | (4969, 2) |
| nikon q04 filter mixed nodes | 289608 | 4.14e-8 | 1424 | (2197, 2) |
| nikon q05 nofilter sat ×2 | 296550 | 1.47e-8 | 1032192 | (45853, 2) |
| nikon q06 nofilter white 4, contrast 0.5 | 273222 | 2.84e-8 | 1953 | (49351, 2) |
| nikon q07 filter large radii | 279773 | 4.44e-10 | 7808 | (13617, 2) |
| nikon q08 filter fit 128 | 18011 | 2.85e-9 | 784 | (28, 2) |
| nikon q09 nofilter hue shift | 265894 | 1.16e-8 | 1600 | (57040, 2) |

Fit 512 has 523776 RGB lanes (512×341×3). Fit 128 has 32640 (128×85×3). On Leica q02 the mismatches split as 57833 at 1 ulp, 154310 at 2–4, 67893 at 5–16, 8324 at 17–64, and 201 above 64. The error is spread across the image, not a few bad pixels. Nofilter fails as well as filter, so the guided filter is not the only source. q05's ulp count is a ~1e-6 value (`0x36350000` vs `0x355c0000`); the absolute error stays 1.9e-6.

### Why the pixels move

`process` runs three `DT_OMP_FOR` loops (`colorequal.c:1013-1089` and `:1104-1125`). Each loop is outlined, and the UCS functions (`colorspaces_inline_conversions.h:246-279` and `:1274-1428`, `darktable_ucs_22_helpers.h` `lookup_gamut` / `gamut_map_HSB`) are inlined into that outlined body under `-ffast-math`. The association is a property of that function in the colorequal translation unit. A same-flags GCC compile of the extracted loops, with the real OpenMP pragmas, matches some pixels and misses most of the image (on the order of 10^5 channels). Putting `printf` barriers inside the pixel function changes the bits again. The DLL's bits are the bits of `process` as compiled in `introspection_colorequal.c`, not the bits of the same expressions compiled anywhere else.

Three rewrites were recovered against that DLL for one default-nofilter pixel (Leica q02, index 57247) and are in the port. With them, that pixel's RGB matches the fixture (`0x3e75b8ee`, `0x3de4d1ed`, `0x3d6c391c`). They do not make the rest of the image match.

- **`scalar_product`** (`common/math.h:261-275`), the 3-term dot under `DT_OMP_SIMD reduction(+:acc)`. The even lanes are added first and the middle term last: `(t0 + t2) + t1`. For the probed pixel the sequential sum is `Y = 0x3e149667` and the paired sum is `Y = 0x3e149666`. `X` and `Z` of that pixel agree either way.
- **Colorfulness `M`** in `dt_UCS_JCH_to_xyY` (`colorspaces_inline_conversions.h:1357-1358`). The source is `powf(C * L_white / (scale * powf(L, exp)), inv)`. `-ffast-math` rewrites the argument as `((C * L_white) * (1/scale)) / powf(L, exp)`. On this pixel that is `M = 0x3c5eb320` rather than `0x3c5eb321`, and the 1 ulp travels through `cosf`/`sinf` into both UV channels.
- **`dt_xyY_to_XYZ`** (`colorspaces_inline_conversions.h:271-278`). `1 - x - y` is rewritten as `1 - (x + y)`. On this pixel that is the difference between `Z = 0x3d8691f6` and the fixture's `0x3d8691f5`.

`powf` / `expf` / `sinf` / `cosf` / `atan2f` / `tanf` / `exp2f` / `fmaxf` / `fminf` are the UCRT imports. `lookup_gamut` (`darktable_ucs_22_helpers.h:132-154`) calls double `floor` and `ceil`, then narrows. Scharr's magnitude goes through double `_hypot` (`math.h:405-412` is `sqrtf` under `__FAST_MATH__`; the colorequal object does not use that shortcut). `floorf` is a real import, so the AgX `cvttss2si` floor is the wrong lowering here.

The gamut LUT (`dt_UCS_22_build_gamut_LUT`) is an OpenMP reduction over `50 * 512` steps. The port accumulates in angle order, which is the one-thread reduction. A multi-thread `reduction(+:)` reassociates bins whose samples cross a chunk boundary. The probed pixel does not engage `soft_clip`. q05 does, and it has the fat tail.

`dt_gaussian_mean_blur` is not in `libcolorequal.dll`. It is imported from `libdarktable.dll`. The port reimplements the scalar recurrence. Filter fixtures fail inside the same ulp band as nofilter, so the Gaussian is not what separates the default cases; it is unproven against the DLL on its own.

## Cases the oracle does not define

Same treatment as AgX: the port does not invent a value where the C result is undefined.

- `work_profile == NULL` (`colorequal.c:1001`): `process` returns after the scratch allocation and does not write the output. The port returns `false` and does not write.
- `use_filter` with width or height below 3: the Scharr stencil reads off the saturation buffer. The port does not evaluate Scharr in that case.
- A downsample that rounds to an empty image (scaling 4 on a 3-pixel ROI) returns before the filter. That path has no fixture.
- Legacy params v1–v3 (`colorequal.c:369-424`): each conversion copies `sizeof(params) - sizeof(float)`, so `hue_shift` (the last float, byte 124 of the 128-byte v4 struct) is left uninitialised. v4 is what the fixtures are.
- The mask display branch (`colorequal.c:1128-1187`) is not ported. OpenCL is not ported. The out-of-memory passthrough in the C (`dt_iop_copy_image_roi`) is not implemented.

## Timing

Single-threaded. Stock is the official darktable 5.6.2 `darktable-cli` (same version as s4), `--disable-opencl`, `--threads 1`, OpenCL off, default colorequal v4 (`use_filter` on) appended to the auto history. The number is the `[dev_pixelpipe] ... processed 'colorequal'` line from `-d perf`, not the whole export. The raw is a copy of `spikes/s3_oracle/fixtures/leica_m10.dng`; nothing was written beside the original. The Nikon raw is not in that fixtures directory, so stock Nikon was not timed.

`--hq true` runs `colorequal` at full resolution and scales afterwards (`finalscale` is a 1:1 copy of 5976×3984 on the full export). `--hq false` runs the pipe at the export size, which is the Fit 1600 preview.

The Rust number is `cargo run --release --bin colorequal-time` with `OMP_NUM_THREADS=1`. The port has no rayon. The buffer is the Leica q02 fixture tiled to the target size, default params, guided filter on. Median of 5 runs at Fit 1600 and 3 at full resolution.

| image | size | stock colorequal | Rust `process` |
|---|---|---:|---:|
| Leica Fit 1600 (`--hq false`) | 1600×1069 | 0.584 s | 0.990 s |
| Leica full (`--hq true`, two exports) | 5976×3984 | 11.588 s, 11.710 s | 11.689 s |
| Nikon Fit 1600 | 1600×1066 | not measured | 0.937 s |
| Nikon full | 6064×4040 | not measured | 12.439 s |

The 209 ms p50 from P4-08b is the whole preview pipeline on several cores. One thread of stock `colorequal` at Fit 1600 is already 584 ms. The Rust port is about 1.7× that at the preview size and level with the single-thread C code at full resolution.

## Open items

- Gate 2 stays red until `process` is compiled in the same translation-unit context as `introspection_colorequal.c`, or the residual associations are pinned some other way that matches the DLL on every fixture. Do not raise the tolerance.
- The resized guided filter (scaling 2–4, odd sizes, tiny ROIs) is implemented and untested. Sol's review asked for those intermediates; the existing 18 fixtures are all the in-place aliasing path, and this task does not extend the capture.
- No OpenCL, no mask GUI, no legacy v1–v3 (`hue_shift` indeterminate there).
- The gamut LUT is the one-thread reduction. A multi-thread capture would reassociate it where `soft_clip` engages (q05 is the fixture that shows this).
- `dt_gaussian_mean_blur` is a scalar reimplementation of code that lives in `libdarktable.dll`.
- The LUT builder depends on a delay-loaded `libgomp-1.dll` and `libwinpthread-1.dll` (UCRT, copied to `target/native-dll` by `build.rs`).
- No rayon and no SIMD beyond what GCC already emitted in the LUT object. That is the next task, after the pixels match.
