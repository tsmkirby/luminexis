/* SPDX-License-Identifier: GPL-3.0-or-later */
/* Included only in the isolated P7-05 diagnostic shim. */
#include <inttypes.h>

extern float dtb_export_highlight_bias(const char *path, float native_bias);

__declspec(dllexport) float p705_export_highlight_bias(const char *path, float native_bias)
{
  return dtb_export_highlight_bias(path, native_bias);
}

typedef __typeof__(((dt_iop_module_so_t *)0)->process_plain) p705_process_fn;
typedef __typeof__(((dt_iop_module_so_t *)0)->commit_params) p705_commit_fn;

static struct
{
  dt_iop_module_so_t *so;
  p705_process_fn original;
  p705_commit_fn commit;
} p705_hooks[256];
static size_t p705_hook_count;
static const char *p705_phase;
static unsigned p705_attempt, p705_fit, p705_full;

static int p705_save(const char *size, unsigned index, const float *pixels, int width, int height)
{
  const char *folder = g_getenv("P705_FRAME_DIR");
  if(!folder) return 0;
  char *name = g_strdup_printf("%s/%s-%02u.f32", folder, size, index);
  GError *error = NULL;
  const size_t bytes = (size_t)width * height * 4 * sizeof(float);
  const gboolean ok = g_file_set_contents(name, (const char *)pixels, bytes, &error);
  if(!ok)
  {
    fprintf(stderr, "P705_FRAME_WRITE_ERROR\t%s\t%s\n", name, error->message);
    g_error_free(error);
  }
  g_free(name);
  return ok ? 0 : -1;
}

static char *p705_digest(const void *pixels, const dt_iop_roi_t *roi, const dt_iop_buffer_dsc_t *dsc)
{
  const size_t bytes = (size_t)roi->width * roi->height * dt_iop_buffer_dsc_to_bpp(dsc);
  return g_compute_checksum_for_data(G_CHECKSUM_SHA256, pixels, bytes);
}

static void p705_demosaic_lanes(const float *pixels, const dt_iop_roi_t *roi)
{
  GChecksum *hash = g_checksum_new(G_CHECKSUM_SHA256);
  float *rgb = g_new(float, (size_t)roi->width * 3);
  for(int y = 0; y < roi->height; ++y)
  {
    for(int x = 0; x < roi->width; ++x)
      memcpy(rgb + 3*x, pixels + 4*((size_t)y*roi->width+x), 3*sizeof(float));
    g_checksum_update(hash, (const guchar *)rgb, (size_t)roi->width*3*sizeof(float));
  }
  fprintf(stderr, "P705_RGB\t%s\t%u\t%s\n", p705_phase, p705_attempt, g_checksum_get_string(hash));
  g_free(rgb);
  g_checksum_free(hash);
}

static size_t p705_hook_index(dt_iop_module_t *self)
{
  size_t index = 0;
  while(index < p705_hook_count && p705_hooks[index].so != self->so) ++index;
  g_assert(index < p705_hook_count);
  return index;
}

typedef struct { int omp, dt; } p705_thread_state;

static p705_thread_state p705_enter_serial(void)
{
  const p705_thread_state previous = { omp_get_max_threads(), darktable.num_openmp_threads };
  omp_set_num_threads(1);
  darktable.num_openmp_threads = 1;
  return previous;
}

static void p705_restore_threads(p705_thread_state previous)
{
  darktable.num_openmp_threads = previous.dt;
  omp_set_num_threads(previous.omp);
}

static void p705_commit(dt_iop_module_t *self, dt_iop_params_t *params,
                        dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece)
{
  const p705_thread_state previous = p705_enter_serial();
  p705_hooks[p705_hook_index(self)].commit(self, params, pipe, piece);
  p705_restore_threads(previous);
}

static void p705_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                         const void *input, void *output,
                         const dt_iop_roi_t *roi_in, const dt_iop_roi_t *roi_out)
{
  const size_t index = p705_hook_index(self);
  const gboolean trace = p705_phase && g_getenv("P705_TRACE");
  const char *serial = g_getenv("P705_SERIAL_MODULE");
  const gboolean force_serial = serial && dt_str_commasubstring(serial, self->op);
  char *before = trace ? p705_digest(input, roi_in, &piece->dsc_in) : NULL;
  p705_thread_state previous;
  if(force_serial)
    previous = p705_enter_serial();
  if(p705_phase && g_getenv("P705_DETAIL") && !strcmp(self->op, "highlights"))
  {
    int mode;
    float clip;
    memcpy(&mode, piece->data, sizeof(mode));
    memcpy(&clip, (const char *)piece->data + 16, sizeof(clip));
    dt_dev_chroma_t *chroma = &self->dev->chroma;
    fprintf(stderr, "P705_HIGHLIGHTS\t%s\t%u\t%d\t%a\t%08x\t%d\t"
            "%a,%a,%a\t%a,%a,%a\t%a,%a,%a\n",
            p705_phase, p705_attempt, mode, clip, piece->filters, chroma->late_correction,
            chroma->as_shot[0], chroma->as_shot[1], chroma->as_shot[2],
            chroma->D65coeffs[0], chroma->D65coeffs[1], chroma->D65coeffs[2],
            piece->pipe->dsc.temperature.coeffs[0], piece->pipe->dsc.temperature.coeffs[1],
            piece->pipe->dsc.temperature.coeffs[2]);
  }
  p705_hooks[index].original(self, piece, input, output, roi_in, roi_out);
  if(force_serial)
    p705_restore_threads(previous);
  if(p705_phase && g_getenv("P705_DETAIL") && !strcmp(self->op, "demosaic")
     && piece->dsc_out.datatype == TYPE_FLOAT && piece->dsc_out.channels == 4)
    p705_demosaic_lanes(output, roi_out);
  if(trace)
  {
    char *after = p705_digest(output, roi_out, &piece->dsc_out);
    fprintf(stderr, "P705_STAGE\t%s\t%u\t%s\t%d\t%d,%d,%d,%d,%a\t%u\t%s\t%d,%d,%d,%d,%a\t%u\t%s\n",
            p705_phase, p705_attempt, self->op, self->multi_priority,
            roi_in->x, roi_in->y, roi_in->width, roi_in->height, roi_in->scale,
            piece->dsc_in.channels, before,
            roi_out->x, roi_out->y, roi_out->width, roi_out->height, roi_out->scale,
            piece->dsc_out.channels, after);
    g_free(before);
    g_free(after);
  }
}

static void p705_install_hooks(void)
{
  const char *serial = g_getenv("P705_SERIAL_MODULE");
  if(!g_getenv("P705_TRACE") && !g_getenv("P705_DETAIL") && !serial) return;
  p705_hook_count = 0;
  for(GList *item = darktable.iop; item; item = g_list_next(item))
  {
    dt_iop_module_so_t *so = item->data;
    if(!so->process_plain) continue;
    g_assert(p705_hook_count < G_N_ELEMENTS(p705_hooks));
    p705_hooks[p705_hook_count].so = so;
    p705_hooks[p705_hook_count].commit = so->commit_params;
    p705_hooks[p705_hook_count++].original = so->process_plain;
    so->process_plain = p705_process;
    if(so->commit_params && serial && dt_str_commasubstring(serial, so->op))
      so->commit_params = p705_commit;
  }
}
