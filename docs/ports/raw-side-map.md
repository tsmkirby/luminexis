# RAW-side source map: darktable 5.6.2 (P4-07 step 07a)

Status: DONE 2026-12-14 (Haiku, facts only). Read-only: no builds, no git, no edits to any source tree.
Source root: `C:\Dev\LUMINEXIS\spikes\s4_dt_build\src\src` (all paths below are relative to it unless absolute).
Task: `docs/tasks/P4-07-raw-side-breakdown.md` step 07a. Feeds 07b-07d (Luna, Sol) and 07e (Opus plan).

## Method and verification status
- LOC: `wc -l` on each file (section 1).
- Line numbers: read or grepped by hand, then spot-checked. Items marked **[read]** were read in the file. Items marked **[scan]** come from a regex scan of function definitions and call sites (`scratchpad/cg.py`, `cg2.py`). The scan can miss multi-line signatures and macros; treat scan-only items as unverified until 07b-07d confirm them.
- Call graph is 2 levels. Level 2 is expanded only for functions defined in the same module file. Level-2 callees in `common/` are listed as level 1 only.
- Struct sizes are computed by hand (section 4). Assumptions: `float`/`int`/`enum`/`gboolean` = 4 bytes, pointers = 8 bytes (LLP64 x64), `char` = 1, `double` = 8, `dt_colormatrix_t` = `float[4][4]` with `DT_ALIGNED_ARRAY` = 64-byte cacheline (`common/dttypes.h:48,56`, non-Apple). Not checked against a compiler.
- Not expanded: `hlreconstruct/segmentation.c` and `amaze.cc` internals (names only).

## 1. Files and LOC

| Module | Files (LOC via `wc -l`) |
|---|---|
| rawprepare | `iop/rawprepare.c` 945 |
| temperature | `iop/temperature.c` 2250 |
| highlights | `iop/highlights.c` 1355; `iop/hlreconstruct/`: inpaint.c 287, laplacian.c 916, lch.c 270, opposed.c 589, segbased.c 758, segmentation.c 664 (total 3484) |
| demosaic | `iop/demosaic.c` 1845 (includes the `demosaicing/*` files at lines 300-307); `iop/demosaicing/`: basics.c 599, capture.c 1145, dual.c 153, lmmse.c 590, passthrough.c 66, ppg.c 232, rcd.c 573, vng.c 543, xtrans.c 2060, amaze.cc 1354 (total 9360 with demosaic.c) |
| colorin | `iop/colorin.c` 2090 |
| common (shared by colorin) | `common/iop_profile.c` 1858; `common/colorspaces.c` (not counted, referenced below) |
| OpenCL kernels | `data/kernels/*.cl` (49 files); `programs.conf` maps the program number used in `dt_opencl_create_kernel` (e.g. basic.cl=2, demosaic_ppg.cl=0, demosaic_other.cl=14, demosaic_vng.cl=15, demosaic_markesteijn.cl=16, demosaic_rcd.cl=31, capture.cl=38, bspline.cl=35) |

## 2. Entry points (file:line)

| Module | name | flags | default_colorspace | legacy_params | init_pipe / cleanup_pipe | init_global / cleanup_global | reload_defaults | commit_params | process | process_cl | tiling_callback / modify_roi_* / distort_* |
|---|---|---|---|---|---|---|---|---|---|---|---|
| rawprepare | 94 | 104 | 115 | 122 | 742 / 747 | 779 / 792 | 753 | 680 | 322 | 451 | distort_transform 203, distort_backtransform 228, modify_roi_out 254, modify_roi_in 272, output_format 288; no tiling_callback |
| temperature | 239 | 260 | 265 | 121 | 730 / 737 | 1691 / 1702 | 1513 | 687 | 532 | 642 | none |
| highlights | 168 | 187 | 192 | 201 | 1104 / 1109 | 1050 / 1077 | 1203 | 1011 | 814 | 526 | distort_mask 326, modify_roi_out 342, modify_roi_in 356, tiling_callback 390 |
| demosaic | 309 | 328 | 333 | 340 | 1460 / 1465 | 1220 / 1295 | 1471 | 1357 | 641 | 906 | distort_mask 482, modify_roi_out 498, modify_roi_in 508, _tiling_requirements 522 (no tiling_callback) |
| colorin | 119 | 139 | 144 | 191 | 1579 / 1592 | 475 / 484 | 1686 | 1245 | 1184 | 630 | none (input_colorspace 151, output_colorspace 164) |

Other entries: rawprepare `description` 166, `init_presets` 176, `_compute_proper_crop` 195; temperature `legacy` see above, `gui_update` 1171, `gui_changed` 1735, `gui_init` 2064; highlights `process_clip` 707, `process_visualize` 759, `process_laplacian*` in hlreconstruct; demosaic `process_*` helpers see section 6, `input_colorspace` 468, `output_colorspace` 475; colorin `process_cmatrix` 1069, `process_cmatrix_fastpath` 900, `process_cmatrix_proper` 1026, `_process_cmatrix_bm` 753, `process_lcms2_bm` 1096, `process_lcms2_proper` 1136.

Dispatch facts **[read]**:
- colorin `process` 1184-1243: `d->type == DT_COLORSPACE_LAB` (1222) branch; else `dt_is_valid_colormatrix(d->cmatrix[0][0])` → `process_cmatrix` (1229); else lcms2 fallback: `process_lcms2_bm` (1236) if `blue_mapping`, else `process_lcms2_proper` (1240). So the matrix path is first and lcms2 is the fallback.
- colorin `process_cmatrix` 1069-1093: `blue_mapping` → `_process_cmatrix_bm`; else `!nonlinearlut` → `process_cmatrix_fastpath`; else `process_cmatrix_proper`.
- demosaic `process` 641-903: method selection 655-668; `dt_iop_clip_and_zoom_*` for zoomed-out path 701-707; RCD/PPG/AMaZE/LMMSE/VNG switch 865-876.
- highlights `process` 814-1009: `switch(dmode)` at line 911 (INPAINT 913, LCH 955, SEGMENTS 964, CLIP 975, LAPLACIAN 981, default 990 = OPPOSED).

## 3. Static call graph (2 levels)

Notation: `name(file:line)`. Level 2 is shown only for module-local functions. "ext" = external library or macro, location not traced.

### 3.1 rawprepare **[scan]**
- `process` 322 → `_compute_proper_crop`(195), `_adjust_xtrans_filters`(301), `dt_rawspeed_crop_dcraw_filters` (ext/not located), `dt_image_is_raw`(common/image.c:170), `dt_image_is_mono_sraw`(common/image.c:180), `dt_dev_write_scharr_mask`(develop/pixelpipe_hb.c:3810).
- `process_cl` 451 → `_compute_proper_crop`, `_adjust_xtrans_filters`, `dt_opencl_copy_host_to_device_constant`(common/opencl.c:3207), `dt_opencl_alloc_device`(opencl.c:3368), `dt_opencl_write_host_to_image`(opencl.c:2975), `dt_opencl_enqueue_kernel_2d`(opencl.c:2808), `dt_opencl_release_mem_object`(opencl.c:3299), `dt_image_is_raw`(image.c:170), `dt_image_is_mono_sraw`(image.c:180), `dt_dev_write_scharr_mask_cl`(develop/pixelpipe_hb.c:3841).
- `commit_params` 680 → `_check_gain_maps`(626), `_image_set_rawcrops`(582) → `dt_image_cache_get`(common/image_cache.c:245), `dt_image_cache_write_release`(image_cache.c:445); `dt_image_is_rawprepare_supported`(common/image.c:259); `_image_is_normalized`(569).
- `reload_defaults` 753 → `_check_gain_maps`, `dt_image_is_rawprepare_supported`(image.c:259), `_image_is_normalized`, `gtk_stack_set_visible_child_name` (ext).
- `modify_roi_in/out` and `distort_*`: `roundf` only (ext).
- `init_pipe` 742: `calloc` (ext).

### 3.2 temperature **[scan]**
- `process` 532 → `scaled_copy_4wide`(505), `_publish_chroma`(515), `for_four_channels` (macro).
- `process_cl` 642 → `dt_opencl_copy_host_to_device_constant`(opencl.c:3207), `_publish_chroma`(515), `dt_opencl_release_mem_object`(opencl.c:3299).
- `commit_params` 687 → `dt_pipe_is_preview`(develop/pixelpipe_hb.h:294), `dt_iop_set_module_trouble_message`(develop/imageop.c:1287).
- `reload_defaults` 1513 → `dt_is_scene_referred`(common/utility.c:1223), `dt_image_is_matrix_correction_supported`(common/image.c:253), `dt_image_monochrome_flags`(image.c:271), `dt_history_check_module_exists`(common/history.c:1475), `dt_wb_presets_count`(common/wb_presets.c:106), `dt_wb_preset`(wb_presets.c:111), `dt_image_is_raw`(image.c:170), `dt_colorspaces_conversion_matrices_xyz`(common/colorspaces.c:2350).
  - level 2 (local): `_find_coeffs` 1448 → `_calculate_bogus_daylight_wb` 1382, `_ignore_missing_wb` 201, `dt_isnormal`(common/math.h:114); `_prepare_matrices` 1412; `_mul2temp` 496 → `_XYZ_to_temperature` 406, `_mul2xyz` 472; `_generate_preset_combo` 745; `_gui_sliders_update` 1972.
- `init_pipe` 730: `malloc` (ext).
- No `modify_roi`, `tiling_callback`, or `distort_*`.

### 3.3 highlights **[scan + read of dispatch]**
- `process` 814 → `dt_iop_clip_and_zoom_roi`(develop/imageop_math.c:186), `dt_iop_copy_image_roi`(common/imagebuf.c:188), `dt_pipe_is_full`(pixelpipe_hb.h:274), `dt_pipe_is_fast`(pixelpipe_hb.h:270), `dt_pipe_is_thumb`(pixelpipe_hb.h:278), `dt_alloc_align_float`(common/darktable.h:614), `dt_iop_piece_is_raster_mask_used`(develop/imageop.c:3604), `dt_iop_piece_clear_raster`(imageop.c:3640), `dt_iop_piece_set_raster`(imageop.c:3621), `dt_mipmap_cache_get_matching_size`(common/mipmap_cache.c:1256), `dt_mipmap_cache_get_min_mip_from_pref`(mipmap_cache.c:1271), `dt_iop_get_processed_minimum/maximum`(develop/imageop_math.h:169/164), `dt_conf_get_string_const` (ext).
  - local: `process_clip` 707 (calls `fcol` imageop_math.h:211), `process_visualize` 759, `_provide_raster_mask` 463 → `dt_gaussian_fast_blur`(common/gaussian.c:750), `_process_opposed` (hlreconstruct/opposed.c:217), `_process_segmentation` (segbased.c:449), `process_lch_bayer` (lch.c:31), `process_lch_xtrans` (lch.c:132), `interpolate_color` (inpaint.c:177), `interpolate_color_xtrans` (inpaint.c:48), `process_laplacian_bayer` (laplacian.c:586).
- `process_cl` 526 → `dt_iop_clip_and_zoom_roi_cl`(imageop_math.c:210), `dt_opencl_enqueue_copy_image`(common/opencl.c:3025), `dt_opencl_copy_host_to_device_constant`(opencl.c:3207), `dt_opencl_copy_image_to_host`(opencl.c:2924), `dt_opencl_local_buffer_opt`(opencl.c:4248), `dt_pipe_is_full`, `dt_iop_piece_*raster*`, `dt_iop_get_processed_maximum`, `dt_opencl_release_mem_object`(opencl.c:3299); local: `process_opposed_cl` (opposed.c:413), `process_laplacian_bayer_cl` (laplacian.c:787), `_provide_raster_mask`.
- `tiling_callback` 390 → `dt_iop_piece_is_raster_mask_used`, `ceilf`/`log2f` (ext), `dt_get_num_threads`(common/darktable.h:783).
- `commit_params` 1011 → `dt_image_is_rawprepare_supported`(common/image.c:259), `dt_pipe_is_full`, `memcpy`.
- `reload_defaults` 1203 → `dt_image_is_monochrome`(common/image.c:175), `dt_image_is_rawprepare_supported`(image.c:259), `dt_bauhaus_combobox_add_introspection` (ext), `_set_quads` 1115.
- `distort_mask` 326 → `dt_interpolation_new`(common/interpolation.c:686), `dt_interpolation_resample_roi_mask`(interpolation.c:1558), `dt_iop_copy_image_roi`(imagebuf.c:188).

### 3.4 demosaic **[scan + read]**
- `process` 641 → `dt_dev_clear_scharr_mask`(develop/pixelpipe_hb.c:3797), `dt_pipe_is_fast`, `dt_pipe_is_preview`, `dt_pipe_is_full`, `dt_pipe_no_mask_display`(pixelpipe_hb.h:314), `_demosaic_full` 273 (→ `dt_image_is_mono_sraw`, `dt_pipe_is_thumb`, `_get_thumb_quality` 262), `dt_iop_clip_and_zoom_demosaic_passthrough_monochrome_f`(develop/imageop_math.c:597), `dt_iop_clip_and_zoom_demosaic_third_size_xtrans_f`(imageop_math.c:915), `dt_iop_clip_and_zoom_demosaic_half_size_f`(imageop_math.c:737), `dt_iop_get_processed_maximum/minimum`, `green_equilibration_favg` (basics.c:200), `green_equilibration_lavg` (basics.c:149), `demosaic_box3` (rcd.c:86), `dt_iop_image_alloc`(common/imagebuf.h:26), `dt_iop_image_copy`(imagebuf.c:148), `dt_iop_image_copy_by_size`(imagebuf.h:89), `dt_colorspaces_cygm_to_rgb`(common/colorspaces.c:2498), `dt_dev_write_scharr_mask`(pixelpipe_hb.c:3810), `dt_iop_clip_and_zoom_roi`(imageop_math.c:186), `dt_control_log` (ext).
  - demosaic kernels by method (level 1): `passthrough_monochrome` (passthrough.c:20), `passthrough_color` (passthrough.c:39), `xtrans_fdc_interpolate` (xtrans.c:518), `xtrans_markesteijn_interpolate` (xtrans.c:45), `vng_interpolate` (vng.c:171), `rcd_demosaic` (rcd.c:119), `lmmse_demosaic` (lmmse.c:120), `demosaic_ppg` (ppg.c:20), `amaze_demosaic` (amaze.cc:129; wrapper demosaic.c:292), `_capture_sharpen` (capture.c:867), `dual_demosaic` (dual.c:30), `color_smoothing` (basics.c:91).
- `process_cl` 906 → `dt_opencl_copy_host_to_device_constant`(opencl.c:3207), `dt_opencl_enqueue_kernel_2d_args`(ext macro), `dt_opencl_alloc_device`(opencl.c:3368), `dt_opencl_enqueue_copy_image`(opencl.c:3025), `dt_opencl_release_mem_object`(opencl.c:3299), `dt_iop_clip_and_zoom_roi_cl`(imageop_math.c:210), `dt_dev_write_scharr_mask_cl`(pixelpipe_hb.c:3841); local: `green_equilibration_cl` (basics.c:301), `demosaic_box3_cl` (basics.c:574), `process_default_cl` (basics.c:462), `process_rcd_cl` (rcd.c:400), `process_vng_cl` (vng.c:332), `process_markesteijn_cl` (xtrans.c:1632), `_capture_sharpen_cl` (capture.c:1015), `_capture_radius_cl` (capture.c:989), `color_smoothing_cl` (basics.c:240), `dual_demosaic_cl` (dual.c:90).
- `commit_params` 1357 → `dt_image_is_mono_sraw`(image.c:180), `dt_image_is_raw`(image.c:170), `dt_colorspaces_conversion_matrices_rgb`(common/colorspaces.c:2383), `powf` (ext), `dt_control_log`, `dt_print`.
- `init_global` 1220 → `dt_opencl_create_kernel`(common/opencl.c:2631), `dt_alloc_align_float`(darktable.h:614), `_calc_9x9_gauss_coeffs`(common/gaussian.c:90).
- `legacy_params` 340 → `malloc`, `memcpy` (ext).
- `reload_defaults` 1471 → `dt_image_is_monochrome`, `dt_image_is_mono_sraw`, `dt_image_is_raw`, `_get_variance_threshold` (capture.c:49).

### 3.5 colorin **[scan + read of dispatch]**
- `process` 1184 → `dt_iop_have_required_input_format`(develop/imageop.c:3950), `dt_image_is_matrix_correction_supported`(common/image.c:253), `dt_colorspaces_get_name`(common/colorspaces.c:1761), `dt_iop_image_copy_by_size`(common/imagebuf.h:89), `dt_is_valid_colormatrix`(common/dttypes.h:237); `process_cmatrix` 1069 → `process_cmatrix_fastpath` 900 → `_cmatrix_fastpath_simple` 824, `_cmatrix_fastpath_clipping` 854; `_process_cmatrix_bm` 753 → `_apply_blue_mapping` 731; `process_cmatrix_proper` 1026 → `_cmatrix_proper_simple` 943, `_cmatrix_proper_clipping` 975; `process_lcms2_bm` 1096 → `cmsDoTransform` (ext lcms2), `dt_vector_clip`(common/math.h:732); `process_lcms2_proper` 1136 → `dt_alloc_perthread_float`(darktable.h:851), `dt_vector_mul`(math.h:690), `dt_vector_clip`(math.h:732), `cmsDoTransform` (ext).
  - level 2 fastpath/proper also call `dt_get_num_threads`(darktable.h:783), `dt_cacheline_chunks`(common/dttypes.h:78), `dt_omploop_sfence` (ext macro).
- `process_cl` 630 → `dt_opencl_enqueue_copy_image`(opencl.c:3025), `dt_colorspaces_get_name`(colorspaces.c:1761), `dt_image_is_matrix_correction_supported`(image.c:253), `dt_opencl_copy_host_to_device_constant`(opencl.c:3207), `dt_opencl_copy_host_to_image`(opencl.c:3290), `dt_opencl_release_mem_object`(opencl.c:3299), `pack_3xSSE_to_3x3`(common/dttypes.h:184, scalar code, name only).
- `commit_params` 1245 → `dt_strlcpy_to_fixed`(common/utility.c:359), `dt_colorspaces_get_profile` (ext/not located), `dt_colorspaces_cleanup_profile`(colorspaces.c:1047), `cmsCreateTransform`/`cmsDeleteTransform` (ext lcms2), `dt_colorspaces_create_darktable_profile`(colorspaces.c:588), `dt_colorspaces_create_vendor_profile`(colorspaces.c:537), `dt_colorspaces_create_alternate_profile`(colorspaces.c:486), `dt_colorspaces_create_xyzimatrix_profile`(colorspaces.c:979), `dt_colorspaces_get_rgb_profile_from_mem`(colorspaces.c:1039), `dt_colorspaces_get_matrix_from_output_profile`(colorspaces.c:245), `dt_colorspaces_get_matrix_from_input_profile`(colorspaces.c:235), `dt_colormatrix_mul`(dttypes.h:205), `dt_image_cache_get`(image_cache.c:245), `dt_image_cache_read_release`(image_cache.c:289), `dt_iop_estimate_exp`(imageop_math.h:98), `dt_mark_colormatrix_invalid` (ext), `dt_pipe_is_image_final`(pixelpipe_hb.h:310), `dt_ioppr_set_pipe_work_profile_info`(common/iop_profile.c:873), `dt_ioppr_set_pipe_input_profile_info`(iop_profile.c:901), `dt_control_log`, `dt_print` (ext). Level 2 local: `lerp_lut` 587.
- `reload_defaults` 1686 → `dt_image_full_path`(common/image.c:408), `dt_image_cache_get`(image_cache.c:245), `dt_image_is_monochrome`(image.c:175), `dt_image_is_ldr`(image.c:143), `dt_image_is_hdr`(image.c:154), `dt_is_valid_colormatrix`(dttypes.h:237), `dt_image_is_matrix_correction_supported`(image.c:253), `dt_ioppr_get_location_tooltip`(common/iop_profile.c:1180), `dt_image_cache_write_release`(image_cache.c:445), `dt_imageio_{jpeg,tiff,png,avif,heif}_read_*` (ext, imageio/), `dt_colorspaces_cicp_to_type` (ext), `update_profile_list` 1919 (local); lcms2 `cmsOpenProfileFromMem`, `cmsGetProfileInfoASCII`, `cmsIsMatrixShaper`, `cmsIsCLUT` (ext).
- `init_pipe` 1579 → `malloc` (ext). `cleanup_pipe` 1592 → `dt_colorspaces_cleanup_profile`, `cmsDeleteTransform`, `free`.

## 4. Parameter and data structs

Sizes are computed (assumptions in the Method section). "$DEFAULT/$MIN/$MAX" from the introspection comments **[read]**. Fields without a default are set at runtime by `reload_defaults`.

### 4.1 rawprepare (`DT_MODULE_INTROSPECTION(2, ...)` at rawprepare.c:38)
`dt_iop_rawprepare_params_t` (rawprepare.c:46-55), **sizeof = 32**:

| Field | Type | Default | Min / Max |
|---|---|---|---|
| left, top, right, bottom | int32_t | runtime (image crop, reload_defaults 753-766) | 0 / UINT16_MAX |
| raw_black_level_separate[4] | uint16_t[4] | runtime (image black levels) | 0 / UINT16_MAX |
| raw_white_point | uint16_t | runtime (image white) | 0 / UINT16_MAX |
| flat_field | enum (int) FLAT_FIELD_OFF=0, EMBEDDED=1 | OFF | n/a |

`dt_iop_rawprepare_data_t` (rawprepare.c:65-82), **sizeof = 88**: int32 left/top/right/bottom (16); float sub[4] (16); float div[4] (16); struct {uint16 raw_black_level, raw_white_point} (4); gboolean apply_gainmaps (4); `dt_dng_gain_map_t *gainmaps[4]` (32). Global: 5 kernel ints (rawprepare.c:84-91).

### 4.2 temperature (`INTROSPECTION(4, ...)` at temperature.c:46)
`dt_iop_temperature_params_t` (temperature.c:68-75), **sizeof = 20**: float red, green, blue, various (each `$MIN 0.0 $MAX 8.0`, no default; set at runtime); int preset (no annotation).
`dt_iop_temperature_data_t` (101-105), **sizeof = 20**: float coeffs[4]; int preset.
Global (107-112): 3 kernel ints. Preset ids are `#define`s (temperature.c:59-...): `DT_IOP_TEMP_UNKNOWN -1`, `DT_IOP_TEMP_AS_SHOT 0`, `DT_IOP_TEMP_SPOT 1`, ... (the full list was not read).

### 4.3 highlights (`INTROSPECTION(4, ...)` at highlights.c:49)
`dt_iop_highlights_params_t` (highlights.c:104-122), **sizeof = 48** (12 x 4-byte fields):

| Field | Type | Default | Min / Max |
|---|---|---|---|
| mode | enum | DT_IOP_HIGHLIGHTS_OPPOSED (5) | n/a |
| blendL | float | 1.0 (unused) | n/a |
| blendC | float | 0.0 (unused) | n/a |
| strength | float | 0.0 | 0.0 / 1.0 |
| clip | float | 1.0 | 0.0 / 2.0 |
| noise_level | float | 0.00 | 0.0 / 0.5 |
| iterations | int | 30 | 1 / 256 |
| scales | enum dt_atrous_wavelets_scales_t | WAVELETS_7_SCALE (6) | n/a |
| candidating | float | 0.4 | 0.0 / 1.0 |
| combine | float | 2.0 | 0.0 / 8.0 |
| recovery | enum dt_recovery_mode_t | DT_RECOVERY_MODE_OFF (0) | n/a |
| solid_color | float | 0.0 | 0.0 / 1.0 |

`dt_iop_highlights_data_t` = typedef of the params struct (highlights.c:139), **sizeof = 48**. Global (141-165): 15+ kernel ints, no pointers.

### 4.4 demosaic (`INTROSPECTION(6, ...)` at demosaic.c:50)
`dt_iop_demosaic_params_t` (demosaic.c:143-157), **sizeof = 48** (12 x 4-byte fields):

| Field | Type | Default | Min / Max |
|---|---|---|---|
| green_eq | enum | DT_IOP_GREEN_EQ_NO (0) | n/a |
| median_thrs | float | 0.0 | 0.0 / 1.0 |
| color_smoothing | enum | DT_DEMOSAIC_SMOOTH_OFF (0) | n/a |
| demosaicing_method | enum | DT_IOP_DEMOSAIC_RCD (5) | n/a |
| lmmse_refine | enum | DT_LMMSE_REFINE_1 (1) | n/a |
| dual_thrs | float | 0.2 | 0.0 / 1.0 |
| cs_radius | float | 0.0 | 0.0 / 1.5 |
| cs_thrs | float | 0.40 | 0.0 / 1.0 |
| cs_boost | float | 0.0 | 0.0 / 1.5 |
| cs_iter | int | 8 | 1 / 25 |
| cs_center | float | 0.0 | 0.0 / 1.0 |
| cs_enabled | gboolean | FALSE | n/a |

`dt_iop_demosaic_data_t` (demosaic.c:245-260), **sizeof = 152**: green_eq (0), color_smoothing (4), demosaicing_method uint32 (8), lmmse_refine (12), median_thrs (16), pad to 24, `double CAM_to_RGB[3][4]` (24-120), dual_thrs (120), cs_radius (124), cs_thrs (128), cs_boost (132), cs_iter (136), cs_center (140), cs_enabled (144), pad to 152. Global (demosaic.c:186-243): about 85 kernel ints, `float *gauss_coeffs`. GUI data (159-184) not sized.

### 4.5 colorin (`INTROSPECTION(7, ...)` at colorin.c:59)
`dt_iop_colorin_params_t` (colorin.c:72-82), **sizeof = 1044**: type (enum, 0-4, default `DT_COLORSPACE_ENHANCED_MATRIX` = 12); char filename[512]; intent (enum, default `DT_INTENT_PERCEPTUAL` = 0); normalize (enum, default `DT_NORMALIZE_OFF` = 0; gamut clipping); gboolean blue_mapping (no default, runtime); type_work (enum, default `DT_COLORSPACE_LIN_REC2020` = 4); char filename_work[512].
`dt_iop_colorin_data_t` (colorin.c:97-116), **sizeof = 787,776 (approx.)**: gboolean clear_input (0); pointers input, nrgb, xform_cam_Lab, xform_cam_nrgb, xform_nrgb_Lab (8-48); **float lut[3][LUT_SAMPLES] = 3 x 65536 x 4 = 786,432 bytes** (colorin.c:57, 48-786480); dt_colormatrix_t cmatrix, nmatrix, lmatrix (64-byte aligned, 64 bytes each); float unbounded_coeffs[3][3]; gboolean blue_mapping, nonlinearlut; enums type, type_work; char filename[512], filename_work[512]; struct tail-padded to 64.
Global (colorin.c:91-95): 2 kernel ints.

### 4.6 Other structs
`dt_iop_rawprepare_gui_data_t`, `dt_iop_temperature_gui_data_t`, etc. are GUI-only and not sized.

## 5. legacy_params (version ranges)

| Module | Current | Function | Branch (old version → new_version) | Fall-through |
|---|---|---|---|---|
| rawprepare | 2 | 122-164 | v1 → 2 (140-161) | `return 1` 163 |
| temperature | 4 | 121-183 | v2 → 3 (145-164); v3 → 4 (167-180) | `return 1` 182 |
| highlights | 4 | 201-313 | v1 → 4 (228-254); v2 → 4 (256-282); v3 → 4 (284-309) | `return 1` 312 |
| demosaic | 6 | 340-466 | v2 → 4 (388-408); v3 → 4 (411-430); v4 → 5 (433-447); v5 → 6 (450-462) | `return 1` 465 |
| colorin | 7 | 191-473 | v1 (212-266), v2 (268-323), v3 (325-381), v4 (383-410), v5 (412-442), v6 (444-469): all → 7 | `return 1` 471 |

Notes: demosaic v2/v3 map to version 4 and then v4 → 5 → 6 on later calls. The highlights v1 branch also covers blendL/blendC (unused). colorin v1-v6 all convert straight to 7, each in its own typedef block.

## 6. Modes and algorithms

### 6.1 rawprepare
- `flat_field`: OFF = 0 (disabled), EMBEDDED = 1 (embedded GainMap) (rawprepare.c:40-44). EMBEDDED applies gain maps in `process` (rawprepare.c:~384-441, `d->apply_gainmaps`).
- Input paths inside `process` 322-448: raw mosaic uint16 (`TYPE_UINT16`), raw mosaic float unnormalized (`TYPE_FLOAT` with filters), and pre-downsampled float buffer (black/white scaling `(in - sub) / div`, `sub[c]`, `div[c]`, `commit_params` 680-740 sets `div = white - sub`).

### 6.2 temperature
- No algorithm switch. Branches in `process` 532-639: X-Trans (`filters == 9u`, line 533-; `FCNxtrans` coefficient lookup, sensels four at a time), 4-Bayer, and 2x2 Bayer. Coefficients come from `d->coeffs[4]` (temperature.c:103).
- Coefficient solve: `_find_coeffs` 1448 (with `_calculate_bogus_daylight_wb` 1382 and WB presets via `dt_wb_preset`). Matrices: `_prepare_matrices` 1412 → `dt_colorspaces_conversion_matrices_xyz`. Temp/tint via CIE XYZ blackbody/daylight SPD (`_spd_blackbody` 287, `_spd_daylight` 321, `_temperature_to_XYZ` 379).

### 6.3 highlights (`params.mode`, enum at highlights.c:55-65 for values; dispatch 911-993)

| Mode | Value | CPU function (file:line) | OpenCL (process_cl 526-704) |
|---|---|---|---|
| CLIP | 0 | `process_clip` highlights.c:707 | `highlights_1f_clip` (basic.cl:272) via highlights.c:649-666 (also the else-branch below); `highlights_4f_clip` (basic.cl:254) via highlights.c:597 |
| LCH | 1 | `process_lch_bayer` lch.c:31; `process_lch_xtrans` lch.c:132 | `highlights_1f_lch_bayer` (basic.cl:516; highlights.c:608); `highlights_1f_lch_xtrans` (basic.cl:600; highlights.c:613-636) |
| INPAINT ("reconstruct color") | 2 | `interpolate_color` inpaint.c:177 (Bayer), `interpolate_color_xtrans` inpaint.c:48 (X-Trans); dispatched at highlights.c:913-953 | **no branch**: falls into the else (CLIP) at highlights.c:649 **[read]** |
| LAPLACIAN ("guided laplacians") | 3 | `process_laplacian_bayer` laplacian.c:586 (highlights.c:981-989) | `process_laplacian_bayer_cl` laplacian.c:787 (highlights.c:642-647) |
| SEGMENTS ("segmentation based") | 4 | `_process_opposed` opposed.c:217 then `_process_segmentation` segbased.c:449 (highlights.c:964-974); segmentation in segmentation.c (`dt_segmentize_plane` 548, `dt_segments_combine` 585) | **no branch**: falls into CLIP at highlights.c:649 **[read]** |
| OPPOSED ("inpaint opposed", default) | 5 | `_process_opposed` opposed.c:217 (default case highlights.c:990-992); `_process_linear_opposed` opposed.c:83 | `process_opposed_cl` opposed.c:413 (highlights.c:601-603) |

- `dt_recovery_mode_t` (highlights.c:~80): OFF 0, SMALL 1, LARGE 2, SMALLF 3, LARGEF 4, ADAPT 5, ADAPTF 6 (`NUM_RECOVERY_MODES` 7). Where each is consumed was not traced.
- `dt_atrous_wavelets_scales_t`: WAVELETS_1..12 = 0..11 (2 px .. 4096 px); default index 6 (128 px).
- `highlights_clip_magics[6]` (highlights.c:~52) scales the UI clip per mode.
- Visualize/false-colour: `process_visualize` 759 (fcol 803) and CL `highlights_false_color` (basic.cl:296).

### 6.4 demosaic (`demosaicing_method` enum, demosaic.c:55-77; flags demosaic.c:52-53)

Flags: `DT_DEMOSAIC_XTRANS` = 1024 (demosaic.c:52), `DT_DEMOSAIC_DUAL` = 2048 (demosaic.c:53).

| Method | Value (with flags) | CPU function (file:line) | OpenCL (file:line) |
|---|---|---|---|
| PPG | 0 | `demosaic_ppg` ppg.c:20 | `process_default_cl` basics.c:462 → `ppg_demosaic_green` demosaic_ppg.cl:541, `ppg_demosaic_redblue` :650 |
| AMaZE | 1 | `amaze_demosaic` amaze.cc:129 (C++; wrapper demosaic.c:292) | **none**: `process_cl_ready = FALSE` (demosaic.c:1427-1428) |
| VNG4 | 2 | `vng_interpolate` vng.c:171 (`_vng_lininterpolate` vng.c:21) | `process_vng_cl` vng.c:332 (`vng_lin_interpolate` demosaic_vng.cl:22; `vng_interpolate` :141) |
| PASSTHROUGH_MONOCHROME | 3 | `passthrough_monochrome` passthrough.c:20 | `passthrough_monochrome` demosaic_other.cl:25; `clip_and_zoom_demosaic_passthrough_monochrome` :65 |
| PASSTHROUGH_COLOR ("photosite color, debug") | 4 | `passthrough_color` passthrough.c:39 | `passthrough_color` demosaic_other.cl:37 |
| **RCD** (default) | **5** | **`rcd_demosaic` rcd.c:119 (section 7)** | **`process_rcd_cl` rcd.c:400 (section 7)** |
| LMMSE | 6 | `lmmse_demosaic` lmmse.c:120 (gamma tables lmmse.c:70-118; refine enum 0-4) | **none**: `process_cl_ready = FALSE` (demosaic.c:1430-1431) |
| MONO | 7 | copy path (CL demosaic.c:1119-1122); CPU branch not traced | copy |
| RCD (dual) | 2053 (=2048\|5) | `rcd_demosaic` + `dual_demosaic` dual.c:30 | `process_rcd_cl` + `dual_demosaic_cl` dual.c:90 (uses `process_vng_cl` for the low-frequency pass, demosaic.c:1143) |
| AMaZE (dual) | 2049 (=2048\|1) | as AMaZE | **none** (demosaic.c:1433-1434) |
| X-Trans VNG | 1024 | `vng_interpolate` vng.c:171 with `xtrans` (demosaic.c:674, 855) | `process_vng_cl` vng.c:332; `clip_and_zoom_demosaic_third_size_xtrans` demosaic_vng.cl:311 |
| X-Trans Markesteijn 1-pass | 1025 | `xtrans_markesteijn_interpolate` xtrans.c:45 (passes=1) | `process_markesteijn_cl` xtrans.c:1632 (`markesteijn_*` in demosaic_markesteijn.cl) |
| X-Trans Markesteijn 3-pass | 1026 | same, passes=3 (demosaic.c:853) | same |
| X-Trans FDC ("frequency domain chroma") | 1028 | `xtrans_fdc_interpolate` xtrans.c:518 (demosaic.c:851) | **none** (demosaic.c:1435-1437) |
| X-Trans passthrough mono / color | 1027 / 1029 | not traced (see hazard H3) | not traced |
| Markesteijn 3-pass dual | 3074 (=2048\|1026) | as 3-pass + `dual_demosaic` | `process_markesteijn_cl` + `dual_demosaic_cl` |

- Sub-option enums: `dt_iop_demosaic_greeneq_t` NO 0, LOCAL 1, FULL 2, BOTH 3 (demosaic.c:116-122; implemented `green_equilibration_lavg` basics.c:149, `_favg` basics.c:200). `dt_iop_demosaic_smooth_t` OFF 0, 1..5 passes (demosaic.c:124-132; `color_smoothing` basics.c:91, `color_smoothing_cl` basics.c:240). `dt_iop_demosaic_lmmse_t` REFINE_0..4 (demosaic.c:134-141).
- Capture sharpen (`cs_*`): `_capture_radius` 758 / `_capture_noise` 800 / `_capture_sharpen` capture.c:867, CL `_capture_sharpen_cl` capture.c:1015; kernels in capture.cl (section 8).
- Tiny images: if `width < 16 || height < 16` the method is forced to VNG (demosaic.c:~668-674).

## 7. RCD (ratio-corrected demosaic), detailed

Files: `iop/demosaicing/rcd.c` (573 lines), included by `demosaic.c:304`. Origin comments: rcd.c:9-40 (Luis Sanz Rodriguez, GPL v3).

Constants (rcd.c:64-79; common/darktable.h:265):
- `DT_RCD_TILESIZE` = 112 (darktable.h:265).
- `RCD_BORDER` = 10 (rcd.c:68), `RCD_MARGIN` = 9 (rcd.c:69), `RCD_TILEVALID` = 112 - 20 = 92 (rcd.c:70).
- `eps` = 1e-5f (rcd.c:76), `epssq` = 1e-10f (rcd.c:77).
- Compiler pragmas: `#pragma GCC push_options` (rcd.c:64), `#pragma GCC optimize ("fp-contract=fast", "finite-math-only", "no-math-errno")` (rcd.c:65), `#pragma GCC pop_options` (rcd.c:396). GCC only (`#ifdef __GNUC__`); MSVC builds do not get these.

Entry points: `demosaic_box3` rcd.c:86 (3x3 mean per colour; used for the demosaic mask display); `rcd_demosaic` rcd.c:119; `process_rcd_cl` rcd.c:400.

### 7.1 CPU `rcd_demosaic` (rcd.c:119-393) **[read]**
- Border pre-pass: `demosaic_ppg(out, in, width, height, filters, 0.0f, RCD_BORDER)` at rcd.c:126 (returns early if `width < 2*RCD_BORDER || height < 2*RCD_BORDER`, rcd.c:127-128). So RCD's border values come from PPG.
- Parallel region: `DT_OMP_PRAGMA(parallel firstprivate(...))` rcd.c:135; per-thread scratch via `dt_calloc_align_float` (rcd.c:138, `VH_Dir`) and `dt_alloc_align_float` (rcd.c:139-144: `PQ_Dir`, `cfa`, `P_CDiff_Hpf`, `Q_CDiff_Hpf`, `rgb[3]`).
- Tile loop: `DT_OMP_PRAGMA(for schedule(simd:static) collapse(2))` rcd.c:149 over `num_vertical x num_horizontal` tiles (rcd.c:150-152). Tiles at the image edge are zeroed (`memset` rcd.c:167, 169).

| Step | Lines | What it does |
|---|---|---|
| 0 | 171-181 | Fill `cfa` and `rgb[c0]`/`rgb[c1]` from input with `_safe_in` (clamp >= 0, scale by `revscaler`) |
| 1.1 | 184-191 | Vertical and horizontal high-pass squares (`sqrf`) for the first rows |
| 1.2 | 193-219 | Directional discrimination: V0/V1/V2 rolling row buffers, `V_Stat`, `H_Stat` (`fmaxf(epssq, ...)`), `VH_Dir` |
| 2.1 | 221-231 | Low-pass filter (`lpf`) over R, G, B local samples |
| 3 | 233-265 | Green at R and B CFA positions: N/S/W/E gradients (`eps + fabsf(...)`), `interpolatef(CLIP(VH_Disc), H_Est, V_Est)` |
| 4.0 | 267-277 | P/Q diagonal high-pass (`P_CDiff_Hpf`, `Q_CDiff_Hpf`) |
| 4.1 | 278-287 | P/Q discrimination `P_Stat`, `Q_Stat` |
| 4.2 | 289-319 | R and B at B and R CFA positions: NW/NE/SW/SE gradients, `interpolatef(CLIP(PQ_Disc), Q_Est, P_Est)` |
| 4.3 | 321-366 | R and B at green CFA positions: N1/S1/W1/E1 and `interpolatef(CLIP(VH_Disc), ...)` |
| out | 367-382 | Outermost tiles use `RCD_MARGIN`; write `out[...] = scaler * fmaxf(0, rgb[c])` |
| free | 385-390 | `dt_free_align` for all scratch buffers |

Helpers: `interpolatef` (common/math.h:141), `sqrf` (math.h:135), `CLIP` (math.h:73, macro), `dt_calloc_align_float` (common/darktable.h:624), `dt_alloc_align_float` (darktable.h:614), `dt_free_align` (ext). Level 2: `_safe_in` 80 (local, `fmaxf` only).

Numerics: float32 throughout; `scaler` = `dt_iop_get_processed_maximum(piece)` passed from demosaic.c:1 `procmax` (demosaic.c:~868 `rcd_demosaic(..., procmax)`); `revscaler = 1/scaler` (rcd.c:~133). Tile valid region is `RCD_TILEVALID` = 92.

### 7.2 OpenCL `process_rcd_cl` (rcd.c:400-555) **[read]**
Programs: `rcd` = 31 (demosaic_rcd.cl), `ppg` = 0 (demosaic_ppg.cl) for the border kernels, created at demosaic.c:1226-1278.

| Order | Kernel | Host call (rcd.c) | .cl location |
|---|---|---|---|
| 1 | `border_interpolate` | 428 | demosaic_ppg.cl:759 |
| 2 | `ppg_demosaic_green` (local-mem) | 443 | demosaic_ppg.cl:541 |
| 3 | `ppg_demosaic_redblue` (local-mem) | 460 | demosaic_ppg.cl:650 |
| 4 | `rcd_populate` | 483 | demosaic_rcd.cl:22 |
| 5 | `rcd_step_1` (local-mem) | 501 | demosaic_rcd.cl:65 |
| 6 | `rcd_step_2` (width/2) | 507 | demosaic_rcd.cl:107 |
| 7 | `rcd_step_3` (width/2) | 512 | demosaic_rcd.cl:120 |
| 8 | `rcd_step_4_0` (width/2) | 517 | demosaic_rcd.cl:159 |
| 9 | `rcd_step_4_1` (width/2) | 522 | demosaic_rcd.cl:174 |
| 10 | `rcd_step_4_2` (width/2) | 527 | demosaic_rcd.cl:190 |
| 11 | `rcd_step_4_3` (width/2) | 532 | demosaic_rcd.cl:230 |
| 12 | `rcd_write_output` | 538 | demosaic_rcd.cl:39 |

Buffers: `cfa`, `VH_dir`, `PQ_dir`, `VP_diff`, `HQ_diff`, `rgb0..2` = 8 device buffers of `width*height*4` bytes (rcd.c:468-478). `scaler = 1/dt_iop_get_processed_maximum(piece)` (rcd.c:482); the output uses `dt_iop_get_processed_maximum` again (rcd.c:536). Local-buffer sizing: `dt_opencl_local_buffer_opt` (opencl.c:4248) at rcd.c:438, 455, 495.

CL readiness: RCD is `process_cl_ready = TRUE` by the default branch (demosaic.c:1439-1440). 4-Bayer images turn it off (demosaic.c:1446).

### 7.3 Tiling
- `_tiling_requirements` demosaic.c:522 sets tile memory; `dual` subtracts `psize * 5` (demosaic.c:553), capture adds (612). The RCD tile size (112) is independent of the pipeline tile size.

### 7.4 OMP and SIMD in RCD
- `rcd.c` OpenMP lines: 85 `DT_OMP_DECLARE_SIMD`, 93 `DT_OMP_FOR` (demosaic_box3), 118 `DT_OMP_DECLARE_SIMD`, 135 `DT_OMP_PRAGMA(parallel ...)`, 149 `DT_OMP_PRAGMA(for schedule(simd:static) collapse(2))`. 5 lines total.
- Intrinsics: none in rcd.c. Vectorisation is by `#pragma omp simd` and the `aligned` clauses.

## 8. OpenCL kernels by module (kernel name -> .cl file:line; host create line)

Host create-kernel call sites: demosaic.c:1226-1288 (ppg program 0, other 14, vng 15, markesteijn 16, rcd 31, capture 38); highlights.c:1052-1074 (basic.cl 2, bspline.cl 35); rawprepare.c:781-789 (basic.cl 2); temperature.c:1693-1699 (basic.cl 2); colorin.c:477-481 (basic.cl 2).

| Module | Kernel | .cl file:line |
|---|---|---|
| rawprepare | rawprepare_1f / _1f_gainmap / _1f_unnormalized / _1f_unnormalized_gainmap / _4f | basic.cl:33 / 53 / 95 / 115 / 157 |
| temperature | whitebalance_1f / whitebalance_1f_xtrans / whitebalance_4f | basic.cl:206 / 217 / 229 |
| highlights | highlights_1f_clip, highlights_4f_clip, highlights_1f_lch_bayer, highlights_1f_lch_xtrans | basic.cl:272, 254, 516, 600 |
| highlights | interpolate_and_mask, remosaic_and_replace, box_blur_5x5, guide_laplacians, diffuse_color | basic.cl:744, 878, 903, 983, 1165 |
| highlights | highlights_opposed, highlights_initmask, highlights_dilatemask, highlights_chroma, highlights_false_color | basic.cl:473, 358, 411, 431, 296 |
| highlights | interpolate_bilinear | basic.cl:927 |
| highlights (bspline.cl, program 35) | blur_2D_Bspline_horizontal, blur_2D_Bspline_vertical, wavelets_detail_level | bspline.cl:58, 27, 86 |
| colorin | colorin_unbound, colorin_clipping | basic.cl:1312, 1363 |
| demosaic (PPG) | ppg_demosaic_green, ppg_demosaic_redblue, pre_median, color_smoothing, border_interpolate, green_equilibration_lavg / favg_reduce_first / favg_reduce_second / favg_apply, clip_and_zoom_demosaic_half_size | demosaic_ppg.cl:541, 650, 250, 344, 759, 39, 127, 178, 216, 471 |
| demosaic (other) | passthrough_monochrome, passthrough_color, clip_and_zoom_demosaic_passthrough_monochrome | demosaic_other.cl:25, 37, 65 |
| demosaic (VNG) | vng_lin_interpolate, vng_interpolate, clip_and_zoom_demosaic_third_size_xtrans | demosaic_vng.cl:22, 141, 311 |
| demosaic (Markesteijn) | markesteijn_initial_copy 41, _green_minmax 62, _interpolate_green 153, _solitary_green 251, _recalculate_green 350, _red_and_blue 394, _interpolate_twoxtwo 467, _convert_yuv 559, _differentiate 583, _homo_threshold 646, _homo_set 671, _homo_sum 737, _homo_max 801, _homo_max_corr 827, _homo_quench 849, _zero 874, _accu 888, _final 912 | demosaic_markesteijn.cl (as listed) |
| demosaic (RCD) | rcd_populate 22, rcd_write_output 39, rcd_step_1 65, rcd_step_2 107, rcd_step_3 120, rcd_step_4_0 159, rcd_step_4_1 174, rcd_step_4_2 190, rcd_step_4_3 230, demosaic_box3 309, write_blended_dual 288 | demosaic_rcd.cl |
| demosaic (capture) | kernel_9x9_mul 25, kernel_9x9_div 97, prefill_clip_mask 170, prepare_blend 182, modify_blend 223, show_blend_mask 281, final_blend 269, capture_result 300 | capture.cl |

Note: the Markesteijn kernel list is from the grep of `markesteijn_*` names; `markesteijn_zero`'s entry is at demosaic_markesteijn.cl:874.

## 9. SSE/AVX intrinsics and OpenMP

| Scope | Intrinsics (live) | OpenMP (pragma lines) |
|---|---|---|
| rawprepare.c | 0 | 6 (e.g. 218, 243 `DT_OMP_FOR_SIMD(aligned(points:64) ...)`; 342, 365 `DT_OMP_FOR_SIMD(collapse(2))`) |
| temperature.c | 0 | 4 (504 `DT_OMP_DECLARE_SIMD`; 551, 589, 628 `DT_OMP_FOR()`) |
| highlights.c | 0 | 9 (486, 506, 723, 781 `DT_OMP_FOR()`) |
| demosaic.c | 0 | 0 directly (all demosaic pragmas live in the included files) |
| demosaicing/*.c, amaze.cc | 0 live (`ppg.c:223` is a comment `// _mm_sfence();`) | rcd 5; capture 17; vng 4; xtrans 2; lmmse 4; basics 6; ppg 3; passthrough 2; dual 2; amaze 2 |
| hlreconstruct/* | 0 | laplacian 4; lch 2; opposed 9 (e.g. opposed.c:124 `reduction( | : anyclipped)`); segbased 15 (127 `parallel for schedule(dynamic)`); segmentation 2; inpaint 0 |
| colorin.c | 0 | 5 (774 `DT_OMP_FOR(shared(...))`; 921, 1047, 1108 `DT_OMP_FOR()`) |
| common/iop_profile.c | 0 | 9 (149, 263 `DT_OMP_FOR()`; 387, 404 `DT_OMP_FOR(collapse(2))`) |

- OpenMP macros: `DT_OMP_PRAGMA`, `DT_OMP_SIMD`, `DT_OMP_DECLARE_SIMD`, `DT_OMP_FOR`, `DT_OMP_FOR_SIMD` (common/darktable.h:118-132). Non-OpenMP builds make them empty (darktable.h:125).
- Out-of-scope helpers that do use intrinsics (not in these modules): `common/math.h`, `common/sse.h`, `common/colorspaces_inline_conversions.h` (listed by grep; not traced to a call site in scope).
- `colorin.c` `pack_3xSSE_to_3x3` (dttypes.h:184) has an SSE name but scalar code.

## 10. Hazards noticed while reading (for 07d ranking; facts only)

- **H1 (highlights CL, read):** `highlights.c:601-649`: CL dispatch has explicit branches for OPPOSED, LCH, LAPLACIAN; INPAINT (2) and SEGMENTS (4) have no branch and fall into the CLIP else-branch (highlights.c:649). The CPU path has separate implementations for both (highlights.c:913-953, 964-974). So GPU and CPU results differ for these modes, unless `commit_params` or a gate prevents it (not checked).
- **H2 (demosaic CL, read):** AMaZE, LMMSE, AMaZE-dual and FDC are gated off the GPU by `process_cl_ready` (demosaic.c:1426-1437), so the CL switch at demosaic.c:1120-1131 never sees them. The `err = CL_SUCCESS` at demosaic.c:1101 is set before the branch chain, so an unexpected method would succeed silently. The gate is the only protection.
- **H3 (demosaic X-Trans passthrough, scan):** `passthru` (demosaic.c:716-717, 1007-1008) compares only with `DT_IOP_DEMOSAIC_PASSTHROUGH_MONOCHROME` and `_COLOR` (values 3 and 4). The X-Trans passthrough values 1027 and 1029 (demosaic.c:71-74) are not in that test. Whether commit_params maps them to 3/4 was not traced.
- **H4 (rcd):** border pre-pass uses PPG with `RCD_BORDER` = 10 (rcd.c:126). RCD's `#pragma GCC optimize` (rcd.c:65) is GCC-only; MSVC builds compile this code without `fp-contract=fast` and `finite-math-only`.
- **H5 (rawprepare):** `commit_params` divides by `div[i] = white - sub[i]` (rawprepare.c:~700-710) with no zero guard shown in the read lines.

## 07e facts

### (a) P1-02 decode matrix (`docs/tasks/P1-02-result.md`, read)
- rawler 0.8.0 decoded 9 of 10 test files. Failing: Nikon Z 8 "8bit compressed" (HighEfficency NEF, compression 13). darktable 5.6.2 also fails on that file (rawspeed parse error; LibRaw fallback limited to cr3/x3f in that build). The other Nikon files (D750, D780, D850, Z 5, Z 6II, Z f, Z 9), the Leica M10 DNG and the Canon R6 CR3 decode in both tools.
- Black and white levels agree between rawler and darktable on all 9 decoded files, except the Z 9 white level (rawler 15520, darktable 15892).
- WB coefficients agree (max abs difference 0.0 after G normalisation).
- Crops differ by policy: darktable crops a small vendor margin (Nikon mostly none, Canon 72,38 5496x3670; Leica 4,4 equals rawler). rawler's `crop_area` is 8-16 px per axis smaller on Nikons. Canon rawler crop 5472x3648 vs darktable 5496x3670.
- Corpus defect: 8 Nikon files are 0-byte stubs with data in alternate data streams (colon in names); extract with Python.

### (b) Where darktable gets camera matrices and white levels
| Item | Location | Size / note |
|---|---|---|
| Camera DB (ColorMatrix, Sensor black/white, Crop) | `external/rawspeed/data/cameras.xml` | 732,800 bytes; 1,391 `<Camera ` entries; copied to the install tree (`install/share/darktable/rawspeed/cameras.xml`, same size) |
| ColorMatrix parse | `external/rawspeed/src/librawspeed/metadata/Camera.cpp:356` (`parseColorMatrix`) | 12,581 bytes source |
| Sensor white/black parse | `Camera.cpp` (not line-traced); sample `cameras.xml:95` `<Sensor black="0" white="4095"/>` | |
| Hand-off to darktable | `src/imageio/imageio_rawspeed.cc:220` `img->raw_white_point = r->whitePoint.value_or((1U << 16)-1)`; `:272` `img->adobe_XYZ_to_CAM[k][i] = float(r->metadata.colorMatrix[idx])`; `:274` zeroed when missing; `:287-288` float-white special case | darktable's `adobe_XYZ_to_CAM` is what `demosaic.c:1449` and `temperature` `_prepare_matrices` use |
| Default white when unknown | `src/common/image.c:2231` `raw_white_point = 16384` | |
| LibRaw fallback (cr3/x3f in this build) | `src/imageio/imageio_libraw.c` (not traced) and `external/LibRaw/src/tables/colordata.cpp` | 100,731 bytes; `LibRaw::adobe_coeff` at colordata.cpp:24; callers `external/LibRaw/src/metadata/identify.cpp:1200-1202`, `hasselblad_model.cpp:562` |
| `src/external/adobe_coeff.c` | **does not exist** in this tree (grep for `adobe_coeff` in `src` found only LibRaw files) | |
| Stale-ness | darktable does not ship its own matrix table; matrices come from rawspeed's cameras.xml or LibRaw | |

### (c) Where GreyCard gets them
Crate: `C:\Dev\LUMINEXIS\spikes\s5_greycard\src\crates\greycard-core\src\decode` (`rawler_backend.rs` 299,706 bytes, `mod.rs` 45,086, `style.rs` 249,090, `focus.rs` 41,829, `buffers.rs` 26,327, `sparse.rs` 27,379, `rating.rs` 17,502, `pef.rs` 20,961).

| Item | File:line |
|---|---|
| Black level (from rawler) | `decode/rawler_backend.rs:1867-1871` (`let black = {...}`); `black_deltas` 1872 |
| White level (from rawler `whitelevel`) | `decode/rawler_backend.rs:1873` `white_pattern(&image.whitelevel.0, image.cpp)` |
| Levels struct built | `decode/rawler_backend.rs:1931-1936` (`Levels { black, white, black_deltas, saturation: None }`) |
| Canon CR3 saturation override | `decode/rawler_backend.rs:1168` `frame.levels.saturation = canon_saturation(...)`; `canon_saturation` at 2089 |
| Calibrations (matrices) | `decode/rawler_backend.rs:1876` `calibrations_of(&image)`; `calibrations_of` 2199-2228; XYZ-to-camera `xyz_to_camera` 2233-2260 (`AnalogBalance x CameraCalibration x ColorMatrix`) |
| Forward matrices | `rawler_backend.rs:1101` `with_forward_matrices`; `1392` `reads_forward_matrices`; `1470-1480` |
| As-shot WB | `rawler_backend.rs:1875` `as_shot_of`; `2145-2150`; `as_shot` 2301 |
| rawcolor use (solve only, no DB) | `crates/greycard-core/src/color.rs:9-10` (`rawcolor::cct::temp_tint_to_chromaticity`, `rawcolor::{...}`), `color.rs:481` `rawcolor::cat::adaptation_matrix`, `color.rs:507` `chromaticity_to_temp_tint`; `dcp.rs:33` `use rawcolor::{Calibration, CalibrationIlluminant, CameraProfile, Mat3}`; `color.rs:156-162` comment says `rawcolor::CameraProfile` is a separate crate |
| Where rawler's own matrix/white data live | rawler crate `=0.8.0` (cargo registry, not in this repo; **not traced**) | |

Gap noted for 07e: GreyCard reads white from rawler's `whitelevel`, which is the same source that gave Z 9 = 15520 (P1-02). darktable reads rawspeed's `whitePoint`. These two can disagree.

## Open items (unverified or not traced)
- Full preset list in temperature.c (`DT_IOP_TEMP_*`) and `_find_coeffs` numerics.
- `_tiling_requirements` (demosaic.c:522-640) internals and `distort_mask`/`modify_roi` bodies in demosaic.c, highlights.c, rawprepare.c.
- hlreconstruct/segmentation.c and amaze.cc internals; `_process_opposed` internals.
- Whether commit_params maps X-Trans passthrough values to 3/4 (H3).
- rawspeed `Camera.cpp` sensor black/white parse (line numbers not taken).
- rawler's camera DB location (cargo registry).
- Struct sizes are hand-computed, not compiled.
