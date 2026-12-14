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

DTB_API void dtb_shutdown(void);
DTB_API const char *dtb_last_error(void);

#ifdef __cplusplus
}
#endif

#endif
