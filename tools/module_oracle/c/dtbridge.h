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

DTB_API void dtb_shutdown(void);
DTB_API const char *dtb_last_error(void);

#ifdef __cplusplus
}
#endif

#endif
