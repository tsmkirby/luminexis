# P1-03 result: per-module oracle fixtures

Status: done. 48 fixture cases (colorbalancergb 9 x 2 images, rgbcurve 15 x 2 images) exported to `ports/fixtures/<module>/`, 147 files, 256 MB. Every case was rendered twice per tap and the repeat difference is exactly 0 (bit-repeatable). Corpus and fixture hashes are unchanged. No window was opened, no git command was run, `luminexis/` and `spikes/` were not touched.

## Tool

`tools/module_oracle/` (standalone crate, depends on `spikes/s6_dt_bridge` by path for the Rust FFI). One change was needed to the shim, so the crate carries a patched copy in `tools/module_oracle/c/dtbridge.c`, built by `tools/module_oracle/build.sh` (MSYS2 UCRT64) to `tools/module_oracle/bin/dtbridge.dll`. The patch makes `dtb_set_param`/`dtb_get_param` accept indexed names such as `curve_nodes[2][7].x`, because darktable's generated `get_f`/`get_p` only know index 0 of an array. Run: `cargo run --release` in that folder (PATH needs `%USERPROFILE%\.cargo\bin`). The S6 spike DLL is unchanged. Modules not in the stock history (colorbalancergb, rgbcurve) are added by applying a one-item XMP with a zeroed params blob, then every field is set explicitly per case and read back (asserted equal as f32).

## Tap semantics

`dtb_render_filter(..., "pre:<op>")` calls `dt_dev_pixelpipe_disable_after(op)`: modules after `<op>` are disabled, `<op>` itself is kept. So:
- `output(M)` = `pre:M` with M enabled (M included).
- `input(M)` = `pre:M` with M disabled (= the output of the module before M).

Proof with exposure (ev +1, black 0, both compensations off, 512x341, 523,776 RGB samples per image): max |pre:exposure(on) - 2 * pre:exposure(off)| = 0 on both images. Because colorout and gamma are disabled after the tap, no display or output conversion is applied: the buffer is in the pipe working space.

Working space: colorin `type_work` reads back 4 = `DT_COLORSPACE_LIN_REC2020` (linear Rec.2020, scene-referred). In iop order v5.0 colorbalancergb is at 41.5 and rgbcurve at 42.0, after colorin (28) and exposure (21), before sigmoid (45.3) and colorout (70). Buffers are unbounded float (values above 1 occur). Alpha is 0 in both input and output (alpha difference 0 in every case). Size at `Fit(512, 512)`: 512x341 for both images (3:2 aspect); the early-downscale preview path is used, not the full-resolution pipe.

Images: `leica_m10` (copy of `leica_m10.dng`, SHA-256 `26be5e06dfb53a2938dab3ca8f06024533a9c0dd0c652938f39eb48bc325f95e`) and `nikon_z6_2` (Nikon Z 6_2 NEF, 36,988,625 bytes, SHA-256 `1b67d15817dbd4143a1f1089e2f09e319a2a2327c124e2643284509dd7621030`). Both hashes are identical before and after the run. Note: the corpus files were renamed from `(3:2).NEF` (an NTFS stream) to `(3x2).NEF` by someone else while I was working; I used the `(3x2)` name, content hash unchanged. The tool reads the originals and writes only copies under `tools/module_oracle/work/`.

## Format

`<image>__<case>.in.f32`, `.out.f32` (raw little-endian f32, w*h*4 = 2,793,472 bytes), and `.json` with `module`, `module_version`, `image`, `case`, `w`, `h`, `tap`, `working_profile`, `working_profile_enum`, and `params` (every introspected field by darktable name, f32 values as read back). READMEs in each module folder list the enums.

## Sensitivity and repeatability

Columns: max and mean of |out - in| over RGB; repeat in / repeat out = max abs difference between two renders of the same tap (0 means bit-identical); alpha max diff.

| module | image | case | size | max abs(out-in) | mean abs(out-in) | repeat in | repeat out | alpha diff |
|---|---|---|---|---:|---:|---:|---:|---:|
| colorbalancergb | leica_m10 | c1_defaults | 512x341 | 5.898e-2 | 1.144e-5 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | leica_m10 | c2_vibrance_p0.5 | 512x341 | 6.148e-1 | 2.503e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | leica_m10 | c3_saturation_global_p0.3 | 512x341 | 3.162e-1 | 1.807e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | leica_m10 | c4_chroma_global_m0.3 | 512x341 | 4.591e-1 | 2.060e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | leica_m10 | c5_shadows_lift_h200_c0.2 | 512x341 | 6.438e-2 | 1.984e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | leica_m10 | c6_highlights_gain_h40_c0.2 | 512x341 | 1.723e0 | 1.696e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | leica_m10 | c7_contrast_p0.2 | 512x341 | 2.919e0 | 1.709e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | leica_m10 | c8_combined | 512x341 | 1.865e1 | 5.359e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | leica_m10 | c9_saturation_formula0_sat_p0.3 | 512x341 | 8.484e-1 | 5.056e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | r1_default_identity | 512x341 | 2.167e-4 | 1.495e-5 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | r2_s_curve_linked | 512x341 | 1.719e0 | 1.331e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | r3_red_lift_independent | 512x341 | 1.108e0 | 4.818e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | r4_clipping_curve_linked | 512x341 | 3.322e0 | 4.792e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | r5_s_curve_compensate_middle_grey | 512x341 | 1.725e0 | 1.211e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | r6_s_curve_catmull_rom | 512x341 | 1.801e0 | 1.388e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | r7_s_curve_cubic_spline | 512x341 | 1.719e0 | 1.331e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | r8_red_lift_independent_compensate_mg | 512x341 | 5.046e-1 | 2.511e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | p0_preserve_none_s_curve | 512x341 | 1.832e0 | 1.368e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | p1_preserve_luminance_s_curve | 512x341 | 1.719e0 | 1.331e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | p2_preserve_max_s_curve | 512x341 | 1.832e0 | 1.331e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | p3_preserve_average_s_curve | 512x341 | 1.699e0 | 1.383e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | p4_preserve_sum_s_curve | 512x341 | 2.570e0 | 1.643e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | p5_preserve_norm_s_curve | 512x341 | 2.203e0 | 1.340e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | leica_m10 | p6_preserve_power_s_curve | 512x341 | 1.723e0 | 1.362e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c1_defaults | 512x341 | 1.270e-2 | 4.392e-6 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c2_vibrance_p0.5 | 512x341 | 4.080e-1 | 6.034e-3 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c3_saturation_global_p0.3 | 512x341 | 1.758e-1 | 3.728e-3 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c4_chroma_global_m0.3 | 512x341 | 3.091e-1 | 4.401e-3 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c5_shadows_lift_h200_c0.2 | 512x341 | 1.077e-1 | 3.092e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c6_highlights_gain_h40_c0.2 | 512x341 | 1.934e0 | 6.469e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c7_contrast_p0.2 | 512x341 | 3.130e0 | 5.562e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c8_combined | 512x341 | 2.113e1 | 1.919e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| colorbalancergb | nikon_z6_2 | c9_saturation_formula0_sat_p0.3 | 512x341 | 2.812e-1 | 7.190e-3 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | r1_default_identity | 512x341 | 3.342e-4 | 9.240e-6 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | r2_s_curve_linked | 512x341 | 1.859e0 | 6.856e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | r3_red_lift_independent | 512x341 | 1.186e0 | 2.915e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | r4_clipping_curve_linked | 512x341 | 3.369e0 | 3.342e-1 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | r5_s_curve_compensate_middle_grey | 512x341 | 1.865e0 | 4.700e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | r6_s_curve_catmull_rom | 512x341 | 1.945e0 | 7.396e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | r7_s_curve_cubic_spline | 512x341 | 1.859e0 | 6.856e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | r8_red_lift_independent_compensate_mg | 512x341 | 5.416e-1 | 2.615e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | p0_preserve_none_s_curve | 512x341 | 1.951e0 | 6.878e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | p1_preserve_luminance_s_curve | 512x341 | 1.859e0 | 6.856e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | p2_preserve_max_s_curve | 512x341 | 1.951e0 | 6.941e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | p3_preserve_average_s_curve | 512x341 | 1.851e0 | 6.883e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | p4_preserve_sum_s_curve | 512x341 | 2.724e0 | 6.717e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | p5_preserve_norm_s_curve | 512x341 | 2.353e0 | 7.031e-2 | 0.0e0 | 0.0e0 | 0.0e0 |
| rgbcurve | nikon_z6_2 | p6_preserve_power_s_curve | 512x341 | 1.863e0 | 6.887e-2 | 0.0e0 | 0.0e0 | 0.0e0 |

## Notes for honest tolerances

- Two renders of the same tap are bit-identical, so any tolerance is purely about port accuracy, not oracle noise.
- Default colorbalancergb (c1) and identity rgbcurve (r1) are not exact identities: max change 5.9e-2 / 1.3e-2 (c1, leica / z6_2) from gamut handling on out-of-gamut samples (mean only 1e-5 / 4e-6), and 2.2e-4 / 3.3e-4 for rgbcurve r1 (LUT approximation). A port that returned its input would pass a loose test on these; compare max and mean, not only mean.
- Changes reach 1.9e1 (colorbalancergb c8) on unbounded highlight samples, so use a relative-plus-absolute tolerance for those, and report max and mean separately. I did not choose tolerances; the port should start strict (about 1e-5 absolute on typical values) and the port agents must justify any loosening.
- Hash check and tap proof logs: `tools/module_oracle/work/hashes.txt`, `tapnotes.txt`.
- Not covered: masks/blending (blend params are disabled in these fixtures), full-resolution buffers, and tiled processing.
