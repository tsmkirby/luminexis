/* SPDX-License-Identifier: GPL-3.0-or-later
   LUMINEXIS spike S6. Minimal C ABI over libdarktable (GPL-3.0-or-later).
   The ABI is stable for this spike only; it is pinned to darktable 5.6.2
   commit 20891f6c6fa7be995e5bf9dff9d1ee5062051773. Not thread-safe.
   dt_init is a process-wide singleton. */
#ifndef DTBRIDGE_H
#define DTBRIDGE_H

#include <stddef.h>
#include <stdint.h>

#ifdef _WIN32
#  ifdef DTB_BUILD
#    define DTB_API __declspec(dllexport)
#  else
#    define DTB_API __declspec(dllimport)
#  endif
#else
#  define DTB_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* Returns 0 on success, negative on failure. Details: dtb_last_error(). */
DTB_API int dtb_init(const char *datadir, const char *configdir, const char *cachedir);

/* P4-22: as dtb_init, but `allow_opencl` selects whether darktable's OpenCL
   runtime is started at all. dtb_init() is exactly dtb_init_ex(..., 0); a plan
   case that asks for the OpenCL backend runs in its own process with 1, so the
   CPU oracle it is compared against is never touched by a GPU code path. */
DTB_API int dtb_init_ex(const char *datadir, const char *configdir, const char *cachedir,
                        int allow_opencl);

/* out[0] = runtime inited, out[1] = enabled, out[2] = device count,
   out[3] = the device the export pipe would take (-1 if none). No develop needed. */
DTB_API int dtb_opencl_state(float *out, int n);

/* Human-readable device identity for the fixture header: name / driver / flags.
   Writes at most n-1 bytes plus a NUL; returns the length written. */
DTB_API int dtb_opencl_device(int devid, char *buf, size_t n);

/* Imports a RAW (caller already copied it). Returns an image id > 0, or negative. */
DTB_API int dtb_load(const char *path);

DTB_API int dtb_apply_xmp(int32_t id, const char *xmp_path);

/* module/field via darktable introspection. "contrast" matches the sigmoid
   field whose description is "contrast" (middle_grey_contrast). value is
   stored as the field's numeric type (float / int / bool / enum). */
DTB_API int dtb_set_param(int32_t id, const char *module, const char *field, double value);
DTB_API int dtb_get_param(int32_t id, const char *module, const char *field, double *out_value);

/* Enable or disable every history item of this module. 0 = off. */
DTB_API int dtb_set_enabled(int32_t id, const char *module, int enabled);

/* Linear Rec.2020 RGBA f32 into out_ptr. out_len is the capacity in bytes.
   max_w or max_h <= 0 leaves that axis at the pipeline's native size.
   Full resolution (both <= 0) uses the high-quality export path.
   A requested downscale uses early resampling (preview).
   On success returns 0 and writes *out_w, *out_h. */
DTB_API int dtb_render(int32_t id, int32_t max_w, int32_t max_h,
                       float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h);

/* As dtb_render, with darktable's pipe filter: NULL, "pre:<op>" (drop modules
   after op, op itself still runs if enabled) or "post:<op>". Used to tap the
   buffer at a module boundary. */
DTB_API int dtb_render_filter(int32_t id, int32_t max_w, int32_t max_h, const char *filter,
                              float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h);

/* Writes "num\\tenabled\\top\\n" lines for the current history. */
DTB_API int dtb_add_module(int32_t id, const char *module);

DTB_API int dtb_history(int32_t id, char *buf, size_t buflen);

DTB_API int dtb_set_exif_bias(int32_t id, float bias, float hilite);
DTB_API int dtb_hook_process(const char *op);
DTB_API void dtb_process_info(float *out, int reset);
DTB_API int dtb_profile_info(int32_t id, int type, float *out, int n);
DTB_API int dtb_commit_dump(int32_t id, const char *module, uint8_t *out, int nbytes, float *extra, float *luts, int lut_n);

/* P4-04: run one module's CPU process() on a caller-supplied RGBA f32 buffer.
   The buffer is the module's whole ROI; `scale`/`iscale` are the roi_in.scale and
   piece->iscale a real pipe would present, `x`/`y` its origin. The work profile is
   colourin's `type_work` (the same profile the export pipe installs), so the module
   sees the same matrices as in `dtb_render_filter`. OpenCL is never used.
   `out_ptr` needs w*h*4 floats. Returns 0, or negative with dtb_last_error(). */
DTB_API int dtb_process_direct(int32_t id, const char *module, const float *in_ptr, int w, int h,
                               int x, int y, float scale, float iscale, int buf_w, int buf_h,
                               int work_profile_type, int out_profile_type, int fast_pipe,
                               float *out_ptr);

/* P4-04: module identity for the fixture header. out[0] = the introspection
   params_version (= the history version the dossier documents), out[1] = the
   params struct size in bytes. */
DTB_API int dtb_module_info(const char *module, float *out);

/* ---- P4-15: RAW-side capture ------------------------------------------------ */

/* The pipe's buffer descriptor at a module boundary, as the pipeline itself
   presents it. datatype: 0 = float, 1 = uint16. cst: 0 RAW, 1 LAB, 2 RGB. */
typedef struct dtb_desc_t
{
  int channels;
  int datatype;
  unsigned int filters;
  int cst;
  int width, height;
  float processed_maximum[4];
  float temperature_coeffs[4];
  int temperature_enabled;
  unsigned int raw_black_level;
  unsigned int raw_white_point;
  int dng_gain_maps;
  unsigned char xtrans[36];
} dtb_desc_t;

/* As dtb_render_filter, but the buffer is copied with the true bpp of the pipe's
   output format (a 1-channel uint16 mosaic is 2 bytes/pixel, not RGBA f32), and
   the descriptor is reported. `filter` is a "pre:<op>" tap as usual. */
DTB_API int dtb_render_raw(int32_t id, int32_t max_w, int32_t max_h, const char *filter,
                           void *out_ptr, size_t out_cap, dtb_desc_t *desc,
                           int32_t *out_w, int32_t *out_h, size_t *out_bytes);

/* The decoded full-resolution mipmap buffer (the pipe's input) and its format. */
DTB_API int dtb_raw_mipmap(int32_t id, void *out_ptr, size_t out_cap, dtb_desc_t *desc,
                           int32_t *out_w, int32_t *out_h, size_t *out_bytes);

/* How a caller-supplied buffer must be presented to a module's process(). */
typedef struct dtb_direct_in_t
{
  int w, h, x, y;
  float scale, iscale;
  int buf_w, buf_h;
  int work_profile, out_profile;
  int fast_pipe;
  int in_channels, in_datatype; /* 1/4, 0 = float, 1 = uint16 */
  unsigned int filters;
  unsigned char xtrans[36];
  float processed_maximum[4];
  float temperature_coeffs[4];
  int temperature_enabled;
  unsigned int raw_black_level;
  unsigned int raw_white_point;
  /* >= 0: reuse that saved identity (a "warm cache" repeat); < 0: a fresh one */
  int salt_slot;
  int in_cst; /* 0 RAW, 1 LAB, 2 RGB */
  int pipe;   /* 0 = full/export, 1 = preview, 2 = fast */
  /* 1: derive roi_in from the requested roi_out through the module's own
     modify_roi_in(), exactly as _dev_pixelpipe_process_rec does. 0: the caller
     supplies roi_in == roi_out. */
  int derive_roi;
  /* P4-22: install the work/input profile info a live pipe carries at this
     position (colorin's own commit_params on the scratch pipe). Needed by any
     module whose process() reads input_profile->matrix_out. */
  int derive_profiles;
  /* P4-22: run the module's process_cl() on the caller buffer instead of
     process(). No CPU fallback is hidden: if it cannot run, the call fails and
     the reason is reported. */
  int use_opencl;
} dtb_direct_in_t;

/* The P4-04 direct path with an explicit input descriptor, so mosaic (1-channel)
   buffers and the RAW-side pipe state (filters, xtrans, levels, WB) can be
   presented exactly as the real pipeline does. `out_desc`/`in_desc` may be null. */
DTB_API int dtb_process_direct_ex(int32_t id, const char *module, const void *in_ptr,
                                  const dtb_direct_in_t *cfg, void *out_ptr, size_t out_cap,
                                  dtb_desc_t *in_desc, dtb_desc_t *out_desc, int *roi_io);

/* As dtb_commit_dump, with the pipe descriptor and CFA the module's commit sees,
   plus piece->enabled and piece->process_cl_ready. */
DTB_API int dtb_commit_dump_ex(int32_t id, const char *module, uint8_t *out, int nbytes,
                               float *extra, const dtb_direct_in_t *cfg);

/* Is a file ICC profile resolvable by name right now? 0 = yes. */
DTB_API int dtb_profile_available(const char *filename);

/* Run the module's own reload_defaults() and report what it produced: the default
   params bytes (out_params/nbytes), the develop chroma (out_chroma, 13 doubles as
   dtb_chroma), and whether the module ends up default-enabled. This is the only
   oracle for temperature's WB fallback chain (_find_coeffs / _calculate_bogus_
   daylight_wb), which lives in reload_defaults and is static elsewhere. */
DTB_API int dtb_reload_defaults(int32_t id, const char *module, uint8_t *out_params, int nbytes,
                                double *out_chroma, int nchr, float *flags);

/* Override the camera matrices (colorin's STANDARD_MATRIX path reads
   adobe_XYZ_to_CAM, `embedded matrix` reads d65_color_matrix). n12/n9 < 0 keeps
   what the decoder found. */
DTB_API int dtb_set_cam_matrix(int32_t id, const float *adobe_xyz_to_cam12, int n12,
                               const float *d65_9, int n9);

/* Override EXIF ISO (demosaic's green equilibration threshold and capture noise). */
DTB_API int dtb_set_iso(int32_t id, float iso);

/* Build the plan's matrixless input ICC (a v2.1 scnr/RGB/Lab mft2 profile) with the
   bundled lcms2 and write it to `path`. Fixed creation time, so the bytes are
   reproducible. matrix_shaper_out is set to cmsIsMatrixShaper of the reopened file. */
DTB_API int dtb_write_matrixless_icc(const char *path, const char *desc, int *matrix_shaper_out,
                                     int *size_out);

/* Downscale a 1-channel mosaic exactly as the pipeline's mipmap code does
   (dt_iop_clip_and_zoom_mosaic_half_size[_f]), for scale-0.5 ROI captures. */
DTB_API int dtb_mosaic_half(int32_t id, const void *in, int in_w, int in_h, int in_datatype,
                            unsigned int filters, void *out, int out_w, int out_h);

/* Install `n` (0..4) synthetic DNG GainMaps in the image (variants 1..6 build the
   rejected metadata of the rawprepare plan; 0 is the accepted set). pts_h/pts_v
   are the map grid, values is n blocks of pts_h*pts_v floats. */
DTB_API int dtb_set_gainmaps(int32_t id, int n, int sensor_w, int sensor_h, int pts_h, int pts_v,
                             double spacing_h, double spacing_v, double origin_h, double origin_v,
                             const float *values, int variant);

/* Override the image's CFA (filters = 9 for X-Trans, else the packed dcraw filter)
   and X-Trans table, in the image cache and the open develop. */
DTB_API int dtb_set_filters(int32_t id, unsigned int filters, const unsigned char *xtrans36);

/* Override the raw WB coefficients and camera identity (preset/fallback probes). */
DTB_API int dtb_set_wb(int32_t id, double c0, double c1, double c2, double c3);
DTB_API int dtb_set_camera(int32_t id, const char *maker, const char *model);

/* Override the late-correction chroma state colorin reads. */
DTB_API int dtb_set_late(int32_t id, int late, const double *d65, const double *as_shot);

/* d->chroma after the last process: wb_coeffs[0..3], D65[0..3], as_shot[0..3],
   late_correction. n >= 13. */
DTB_API int dtb_chroma(int32_t id, double *out, int n);

/* Raw metadata for the JSON: filters, xtrans[36], black[4], white, wb_coeffs[4],
   d65_color_matrix[9], adobe_XYZ_to_CAM[12], width, height, p_width, p_height,
   gain_map_count, is_raw, is_rawprepare_supported, matrix_correction_supported.
   n >= 81. */
DTB_API int dtb_image_raw_info(int32_t id, float *out, int n);
DTB_API int dtb_image_strings(int32_t id, char *maker, size_t mn, char *model, size_t mdl, char *makermodel, size_t mmn);

/* The pipe's Lab -> work-profile RGB conversion at the colorin boundary. */
DTB_API int dtb_lab_to_working(int32_t id, const float *in, float *out, int w, int h,
                               int work_profile);

/* ---- P4-22: toneequal / channelmixerrgb ------------------------------------- */

/* As dtb_process_direct_ex, with two extras taken from the descriptor:
   cfg->derive_profiles installs on the scratch pipe the work and input profile
   info a live pipe carries at this module's position (by running colorin's own
   commit_params on it), so a module whose process() reads
   input_profile->matrix_out does not dereference NULL. cfg->use_opencl runs the
   module's process_cl() instead of process(): `cl_state` receives
   [devid, cl error, ran_on_gpu]; a case that asked for OpenCL never silently
   falls back to CPU — the function returns -3 and cl_state says why. */
DTB_API int dtb_process_direct_prof(int32_t id, const char *module, const void *in_ptr,
                                    const dtb_direct_in_t *cfg, void *out_ptr, size_t out_cap,
                                    dtb_desc_t *in_desc, dtb_desc_t *out_desc, int *roi_io,
                                    float *cl_state);

/* The work profile at this module's position, then colorin's input profile:
   [0..15] work.matrix_in, [16..31] work.matrix_out, [32] work.grey,
   [33] work.nonlinearlut, [34] work.lutsize, [35] work.type,
   [36..41] work.primaries, [45..46] work.whitepoint,
   [47..62] input.matrix_out, [63] input.type, [64] input matrix valid. n >= 65. */
DTB_API int dtb_pipe_profiles(int32_t id, const char *module, const dtb_direct_in_t *cfg,
                              float *out, int n);

/* Whole params blob, exactly the bytes commit_params will cast. Required for
   channelmixerrgb's float[4] arrays, which the per-field setter cannot address as
   one unit, and for a migrated legacy blob (whose bytes are the oracle). */
DTB_API int dtb_set_params_blob(int32_t id, const char *module, const uint8_t *bytes, int n);
DTB_API int dtb_get_params_blob(int32_t id, const char *module, uint8_t *out, int n);

/* The module's own legacy_params() on a packed little-endian blob, exactly as
   develop.c:2650 drives it. out_info = [return value, new version, new size,
   current history version]. On a non-zero return nothing is copied and out_info
   is the recorded outcome. */
DTB_API int dtb_legacy_params(const char *module, const uint8_t *old_bytes, int old_n,
                              int old_version, uint8_t *out, int out_cap, float *out_info);

/* The module's history version (introspection params_version). */
DTB_API int dtb_module_version(const char *module);

/* P4-22: fill dev->chroma from the temperature module's own commit_params, as a
   live pipe does before channelmixerrgb sees the image (temperature.c:704-726).
   `preset` is the temperature preset enum, or -1 to leave the module's own.
   Without this chroma.wb_coeffs is still the initialised 1.0, and
   channelmixerrgb's CAMERA path takes its no-op branch. */
DTB_API int dtb_chroma_from_temperature(int32_t id, int preset);

/* Rescan the color/in profile directory (so a newly written ICC is resolvable by
   filename through DT_COLORSPACE_FILE). */
DTB_API int dtb_rescan_profiles(void);

/* Set a string param field (colorin's filename / filename_work). */
DTB_API int dtb_set_param_str(int32_t id, const char *module, const char *field, const char *value);

/* ---- P4-34: flip / crop / gamma / finalscale / colorout --------------------- */

/* The pipe a capture presents. These modules branch on the pipe type
   (dt_pipe_is_export / is_thumb / is_basic / is_canvas / is_image), on
   `darktable.develop->late_scaling.enabled`, on pipe->mask_display and, for
   crop, on whether the module believes it has GUI focus. All of that is set
   from here so the module's own predicates decide, not the harness.
   `pipe_type` is the raw DT_DEV_PIXELPIPE_* bit set; -1 means
   DT_DEV_PIXELPIPE_FULL (0 is DT_DEV_PIXELPIPE_NONE and really is "no type"). */
typedef struct dtb_p434_t
{
  int pipe_type;
  int late_scaling;
  int mask_display;
  int focus;         /* emulate dev->gui_module == this module for the call */
  int derive_profiles;
  int derive_roi;    /* 1: modify_roi_in from roi_out, 2: modify_roi_out from roi_in */
  int use_opencl;
  int w, h, x, y;
  float scale, iscale;
  int buf_w, buf_h;      /* piece->buf_in / buf_out at scale 1 (the full frame) */
  int in_channels;       /* piece->colors and the input packing */
  int in_cst;            /* 0 RAW, 1 LAB, 2 RGB */
  int work_profile;      /* -1 = linear Rec.2020, -2 = no work profile */
  int out_profile;       /* -1 = none */
  int icc_type;          /* >= 0: the export override the pipe would carry */
  const char *icc_filename;
  int icc_intent;
  int cache_entries;     /* > 0: init a pixelpipe cache and seed the input line */
  int salt_slot;         /* >= 0: reuse a saved profile identity */
  int img_w, img_h;      /* > 0: override the image's processed dimensions */
  int stored_orientation;/* -9999 = leave; else the image orientation these modules read */
  /* Explicit input ROI. A module's process() receives a buffer sized to its
     roi_in, so a probe whose roi_in the callback derives is run in two steps:
     the ROI call reports what roi_in must be, then this states it and the buffer
     is allocated to match. ri_set 0 leaves the bridge deriving it (derive_roi). */
  int ri_set;
  int ri_x, ri_y, ri_w, ri_h;
  float ri_scale;
} dtb_p434_t;

/* ROI negotiation. mode 0: modify_roi_out(roi_in) then modify_roi_in() on the
   roi_out it produced (the order the pipe negotiates them in); 1: modify_roi_out
   only; 2: the cfg rectangle IS the roi_out, and only modify_roi_in runs.
   info[0..4] roi_in (x,y,w,h,scale bits), [5..9] roi_out, [10..14] the derived
   roi_in (mode 0/2), [15] piece enabled, [16] process_cl_ready, [17] pipe->type,
   [18] piece->colors, [19..20] piece->buf_in wh, [21..22] piece->buf_out wh. */
DTB_API int dtb_p434_roi(int32_t id, const char *module, const dtb_p434_t *cfg, int mode,
                         float *info, int ninfo);

/* The committed piece data (commit_params only, no ROI call), plus
   info[0] piece enabled, [1] process_cl_ready, [2] iop_order, [3] input cst,
   [4] output cst, [5] piece->colors, [6] dsc_out channels, [7] dsc_out datatype
   (0 float, 1 uint16), [8] dsc_out cst, [9] params_size, [10] process_tiling_ready.
   `nbytes` must be the module's piece size (0 for a module with no piece data, which
   is gamma). */
DTB_API int dtb_p434_commit(int32_t id, const char *module, const dtb_p434_t *cfg, uint8_t *out,
                            int nbytes, float *info, int ninfo);

/* distort_transform (dir 0) / distort_backtransform (dir 1) on `npoints` xy
   pairs in place. Returns 0 on success; info[0] = the callback's return value. */
DTB_API int dtb_p434_points(int32_t id, const char *module, const dtb_p434_t *cfg, float *xy,
                            int npoints, int dir, float *info, int ninfo);

/* process_plain (or process_cl when the case asks, and only then) on a caller
   buffer. Exactly one of out_f/out_b is used: out_b for gamma, 4 bytes per pixel
   with byte 3 prefilled by the caller as a canary, out_f otherwise.
   info[0..14] the roi_in / roi_out the module saw (the same three-rectangle block
   dtb_p434_roi reports), then [15] ran_on_gpu, [16] cl error, [17] device,
   [18] piece enabled, [19] 1 when a seeded cacheline was invalidated (gamma does
   that for any nonzero display flag), [20] output channels, [21..22] the actual
   input extent the module was handed, [23] whether OpenCL was requested. */
DTB_API int dtb_p434_process(int32_t id, const char *module, const dtb_p434_t *cfg,
                             const void *in_ptr, size_t in_cap, float *out_f, void *out_b,
                             size_t out_cap, float *info, int ninfo);

/* distort_mask (one-channel copy/resample), same ROI rules as process. */
DTB_API int dtb_p434_mask(int32_t id, const char *module, const dtb_p434_t *cfg, const float *in,
                          float *out, size_t out_cap, float *info, int ninfo);

/* tiling_callback for the rois in cfg: [0] factor, [1] factor_cl, [2] maxbuf,
   [3] maxbuf_cl, [4] overhead, [5] overlap, [6] align. */
DTB_API int dtb_p434_tiling(int32_t id, const char *module, const dtb_p434_t *cfg, float *info,
                            int ninfo);

/* colorout's committed piece, read with the documented layout: info[0] type,
   [1] mode, [2] has_xform, [3..18] cmatrix, [19..27] unbounded_coeffs,
   [28..30] lut[0][0] of each channel. luts receives 3*lut_n floats (channel
   major) when non-null. */
DTB_API int dtb_p434_piece_profile(int32_t id, const char *module, const dtb_p434_t *cfg,
                                   float *info, int ninfo, float *luts, int lut_n);

/* ICC bytes of the profile the commit resolved. which 0 = effective output
   profile (pipe->output_profile_info), 1 = export profile info, 2 = the params'
   requested profile. info[0] byte count, [1] cmsIsMatrixShaper, [2] cmsIsCLUT,
   [3] color-space signature, [4] PCS signature, [5] profile class, [6] type,
   [7] found, [8] params size, [9] filename non-empty, [10] the header date and
   ID fields were stamped with fixed values (lcms writes the wall clock there for
   an in-memory profile, which would otherwise make two cold captures differ). */
DTB_API int dtb_p434_profile_bytes(int32_t id, const char *module, const dtb_p434_t *cfg,
                                   int which, uint8_t *out, int cap, float *info, int ninfo);

/* The active history item's params verbatim, plus info[0] enabled, [1] count of
   items for this module, [2] the module's current version, [3] history_end. */
DTB_API int dtb_p434_history(int32_t id, const char *module, uint8_t *out, int cap, float *info,
                             int ninfo);

/* dt_image_orientation_to_flip_bits() for one EXIF code (0..9 and invalid). */
DTB_API int dtb_p434_exif_bits(int exif);

/* Set the image's stored orientation (the value flip's AUTO commit and crop's
   v2 repair read). Negative is written as-is, so -1 is reachable. */
DTB_API int dtb_p434_set_orientation(int32_t id, int value);
DTB_API int dtb_p434_get_orientation(int32_t id);

/* The processed dimensions and stored orientation at once, for the callbacks that
   read them without a cfg (both modules' legacy_params). p_w/p_h <= 0 keep the
   image's own; orient -9999 keeps the stored value. */
DTB_API int dtb_p434_set_image_geom(int32_t id, int p_w, int p_h, int orient);

/* The image's stored usercrop box (dt_image_t.usercrop, in the image's own
   [top, left, bottom, right] order), which crop's reload_defaults maps into its
   four edge fields. `box` is [top, left, bottom, right]; pass four values. */
DTB_API int dtb_p434_get_usercrop(int32_t id, float *box, int n);
DTB_API int dtb_p434_set_usercrop(int32_t id, const float *box, int n);

/* dtb_legacy_params with the choice develop.c makes: with_dev 1 hands the live
   module (self->dev valid), 0 hands NULL (the preset path), 2 bypasses the
   framework's version gate and asks the module directly (its own rejection answer
   for a version it never had).
   out_info: [0] return, [1] resulting version, [2] bytes copied, [3] the module's
   current version, [4] whether a live module was handed over, [5] the path taken:
   >=0 the number of chained steps, -1 same-version copy through, -2 future version
   (defaults installed, nothing converted), -3 a direct module probe. */
DTB_API int dtb_legacy_params_dev(const char *module, const uint8_t *old_bytes, int old_n,
                                  int old_version, int with_dev, uint8_t *out, int out_cap,
                                  float *out_info);

/* Set one configuration key. kind 0 = string, 1 = float, 2 = integer/bool. */
DTB_API int dtb_conf_set(const char *name, const char *value, double number, int kind);
DTB_API int dtb_conf_get(const char *name, char *buf, size_t n, double *number);

/* The global profile state colorout's commit reads: display (type, filename,
   intent), display2, softproof, and the global mode. Any index may be passed as
   -999 to leave that field alone. */
DTB_API int dtb_p434_color_profiles(int display_type, const char *display_name, int display_intent,
                                    int display2_type, const char *display2_name, int display2_intent,
                                    int softproof_type, const char *softproof_name, int softproof_intent,
                                    int mode);

/* Which interpolator DT_INTERPOLATION_USERPREF resolves to right now.
   out[0] id, out[1] half-width; name buffer gets the registered name. */
DTB_API int dtb_p434_interpolator(float *out, int n, char *name, size_t nn);

/* The module's introspection fields in declaration order, as
   "offset\tsize\ttype\tname\tdescription" lines. The harness uses this to
   confirm the params layout it packs rather than assuming one. */
DTB_API int dtb_p434_fields(const char *module, char *buf, size_t n);

typedef struct dtb_p460_t
{
  int w, h, x, y;
  float scale, iscale;
  int full_w, full_h, profile, opencl;
} dtb_p460_t;

DTB_API int dtb_p460_process(int32_t id, const char *module, const dtb_p460_t *cfg,
                            const float *in, float *out, size_t nbytes, const char *path);

/* develop.c's history-row decision for one row, driven through darktable's own
   dt_iop_legacy_params() (imageop.c:1364-1414, the same loop the file uses), then
   the two post-steps that file applies to the converted row:
   - the flip repair at 2688-2696 (a disabled row whose modversion was 1 gets the
     module defaults and is enabled),
   - the always-on rule at 2699-2701 (default_enabled + hide_enable_button forces
     the row enabled).
   `row_enabled` is the row's enabled flag as read from the sidecar; `modversion`
   the version the row carried. out_params receives the row's params after those
   steps. info: [0] enabled after, [1] the row survived, [2] a legacy conversion
   ran, [3] the flip repair fired, [4] the always-on rule fired, [5] the version
   the framework treats the row as. A sidecar is not synthesized here: the reader
   itself needs a complete darktable XMP (iop order list included), so the
   decisions that follow a successful read are reproduced instead, and P4-22's
   `$legacy` captures remain the oracle for the conversion step alone. */
DTB_API int dtb_p434_history_row(const char *module, const uint8_t *old_bytes, int old_n,
                                 int modversion, int row_enabled, uint8_t *out_params,
                                 int out_cap, float *info, int ninfo);

/* A synthetic v2 RGB matrix-shaper ICC with a chosen TRC per channel:
   0 = linear, 1 = gamma 2.2 parametric, 2 = sampled table (nonlinear but not a
   recognized parametric curve). This is what colorout's LUT-sentinel cases need
   (the mixed-TRC masks 001..111); the primaries are Rec.709 so the profile is
   also usable as a narrow-gamut proof target. Fixed creation time, so the bytes
   are reproducible. */
DTB_API int dtb_p434_write_matrix_shaper_icc(const char *path, const char *desc, int r, int g,
                                             int b, int narrow, int *size_out);

/* A synthetic v4 Lab-PCS profile with a BToA0 CLUT and no RGB colorants: an
   output-direction-only profile, which is what "matrixless RGB with BToA output
   LUT" means for colorout. intent_clut picks the tag (0 BToA0, 1 BToA1, ...);
   -1 writes only a perceptual CLUT. */
DTB_API int dtb_p434_write_clut_icc(const char *path, const char *desc, int intent_clut,
                                    int size_out_bits, int *size_out);

/* ---- P4-48: shadhi / bilat / atrous ---------------------------------------- */

/* Each module's committed piece, read with the offsets the source declares. P4-45's
   rule applies: the replicas carry _Static_asserts on every size and offset, so a
   drift in darktable's own layout is a compile error here rather than a fixture that
   read the wrong bytes.
   shadhi: out[0..10] order, radius, shadows, highlights, whitepoint, compress,
   shadows_ccorrect, highlights_ccorrect, flags (exact: small integers),
   low_approximation, shadhi_algo; [11] process_cl_ready, [12] process_tiling_ready.
   n >= 13. */
DTB_API int dtb_p448_shadhi_piece(int32_t id, const dtb_p434_t *cfg, float *out, int n);

/* bilat: out[0..4] mode, sigma_r, sigma_s, detail, midtone; [5] process_cl_ready,
   [6] process_tiling_ready. n >= 7. */
DTB_API int dtb_p448_bilat_piece(int32_t id, const dtb_p434_t *cfg, float *out, int n);

/* atrous: out[0] the octaves commit_params stored, [1] process_cl_ready,
   [2] process_tiling_ready; then for each of the five curves its spline type, anchor
   count, box (max_x, max_y) and the six (x, y) anchor pairs after the mix was applied
   in place (12 floats each, 60 total); then per curve its sample resolution, output
   resolution, a "has samples" flag and two reserved slots (5 each, 25 total).
   n >= 88. */
DTB_API int dtb_p448_atrous_piece(int32_t id, const dtb_p434_t *cfg, float *out, int n);

/* The module's own process() (CPU) or process_cl() on a caller buffer, with the ROI
   state a live pipe presents. `scale`/`iscale`/`buf_w`/`buf_h` are the three numbers
   these modules' sigma arithmetic reads. info[0] in channels, [1] in cst, [2] out
   channels, [3] out cst, [4..7] roi_in w/h and roi_out w/h. The OpenCL variant
   returns -3 with cl_state [devid, err, ran_on_gpu] when the device path did not
   run - never a silent CPU capture. */
DTB_API int dtb_p448_process(int32_t id, const char *module, const void *in_ptr, int w, int h,
                             float scale, float iscale, int buf_w, int buf_h, float *out_ptr,
                             size_t out_cap, float *info, int ninfo);
DTB_API int dtb_p448_process_cl(int32_t id, const char *module, const void *in_ptr, int w, int h,
                                float scale, float iscale, int buf_w, int buf_h, float *out_ptr,
                                size_t out_cap, float *cl_state, int ncl);

/* darktable's OpenMP thread count as dt_get_num_threads() reports it; a positive
   `nthreads` sets it first. The bilateral splat and the atrous residue loop both
   divide their work by it, so the plans' `threads` axis is driven through
   darktable's own variable. */
DTB_API int dtb_threads(int nthreads);

/* A module's history version and params size (out[0], out[1]). */
DTB_API int dtb_p448_params(const char *module, float *out, int n);

/* A built-in preset's params, read from darktable's own preset table (the one
   init_presets() populated at module load). `name` is the untranslated built-in
   name. info[0] found, [1] enabled, [2] op_version. Returns the params byte count. */
DTB_API int dtb_p448_preset(const char *module, const char *name, uint8_t *out_params,
                            int params_cap, float *info, int ninfo);

/* Every preset name registered for a module, newline separated (the harness asserts
   the built-in it was asked for is really there). */
DTB_API int dtb_p448_presets(const char *module, char *buf, size_t n);

DTB_API void dtb_shutdown(void);
DTB_API const char *dtb_last_error(void);

#ifdef __cplusplus
}
#endif

#endif
