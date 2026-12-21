/* SPDX-License-Identifier: GPL-3.0-or-later
   LUMINEXIS lx-dtbridge. Minimal C ABI over libdarktable (GPL-3.0-or-later).
   Pinned to darktable 5.6.2 commit 20891f6c6fa7be995e5bf9dff9d1ee5062051773.
   The render API is not thread-safe: the Rust engine is the only caller,
   on one thread. dt_init is a process-wide singleton.
   dtb_swap_process / dtb_unswap_process are the exception. Their table is
   guarded by a reader-writer lock, and the swapped callback runs on the
   thread darktable uses for that piece. The callback must not call dtb_*. */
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

/* High-quality CPU export. A positive scale overrides the bounding box. */
DTB_API int dtb_render_export(int32_t id, int32_t max_w, int32_t max_h, int32_t upscale, double scale,
                             float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h);

/* P2-03: append `module` to the history with default params, enabled, at its
   darktable iop_order position. No-op if it is already in the history. */
DTB_API int dtb_add_module(int32_t id, const char *module);

/* P2-05: persistent preview pipe bound to the cached develop of `id`, with a
   real per-module cache. Same output as dtb_render(id, max_w, max_h) (linear
   Rec.2020 RGBA f32, early downscale). Edits made through dtb_set_param /
   dtb_add_module / dtb_set_enabled are picked up by the next preview_render;
   only modules from the first changed one onward are recomputed. One image
   at a time holds a preview (the cached develop is single-image).
   `revision` is an opaque caller tag reported back by dtb_preview_stats. */
DTB_API int dtb_preview_open(int32_t id, int32_t max_w, int32_t max_h);
DTB_API int dtb_preview_render(int32_t id, float *out_ptr, size_t out_len,
                               int32_t *out_w, int32_t *out_h, int64_t revision);
DTB_API int dtb_preview_close(int32_t id);
DTB_API int dtb_preview_stats(int32_t id, int64_t *hits, int64_t *tests, int64_t *runs,
                              int64_t *revision);
/* Decoded source dimensions, when this image already has a preview pipe. */
DTB_API int dtb_preview_source_size(int32_t id, int32_t *width, int32_t *height);
DTB_API void dtb_trace_pipe(int on);

/* Writes "num\\tenabled\\top\\n" lines for the current history. */
DTB_API int dtb_history(int32_t id, char *buf, size_t buflen);

/* ROI passed to a swapped process. Same fields as darktable's dt_iop_roi_t. */
typedef struct dtb_roi
{
  int32_t x, y, width, height;
  float scale;
} dtb_roi;

/* Runs instead of the module's CPU process_plain.
   in_ptr / out_ptr are packed float buffers of roi_*->width * height * channels
   (channels is piece->colors). data is piece->data; data_size is the CRT
   allocation size (_msize), which is at least the struct and may be rounded
   up. pipe_state points at the pipe's dt_iop_buffer_dsc_t.processed_maximum
   (4 floats, never NULL) so an op can apply its own scaling to the pipe state,
   as the module's process does. user is the pointer passed to
   dtb_swap_process.
   Return 0 if out_ptr and the pipe state hold the result. Return 1 to run
   the original process on in_ptr. Return 2 to run the original process on
   the callback's output. This last mode requires matching float ROIs.
   Called with the swap table's reader lock held. Must not call dtb_*. */
typedef int32_t (*dtb_process_fn)(const float *in_ptr, float *out_ptr,
                                  const dtb_roi *roi_in, const dtb_roi *roi_out,
                                  float iscale, int32_t channels,
                                  const void *data, size_t data_size,
                                  float *pipe_state, void *user);

/* Replace op's CPU process_plain with fn. Forces that piece off OpenCL
   (process_cl_ready = FALSE after commit_params). A second call for the
   same op replaces fn and user; the previous user is not freed.
   Returns 0, or negative (see dtb_last_error). */
DTB_API int dtb_swap_process(const char *op, dtb_process_fn fn, void *user);

/* Swap only the full-size X-Trans reconstruction. The callback receives a
   one-channel input and four-channel output of the input ROI's size (channels
   sentinel -1). data is a native int32 method followed by the 36 CFA bytes
   in row-major order. The shim handles the output ROI and the detail mask. */
DTB_API int dtb_swap_xtrans(const char *op, dtb_process_fn fn, void *user);

/* Restore op's CPU process. Idempotent if op is not swapped. Returns 0,
   or negative. After it returns, fn will not be called again. */
DTB_API int dtb_unswap_process(const char *op);

DTB_API void dtb_shutdown(void);
DTB_API const char *dtb_last_error(void);

#ifdef __cplusplus
}
#endif

#endif
