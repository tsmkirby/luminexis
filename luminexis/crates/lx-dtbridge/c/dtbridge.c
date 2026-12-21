/* SPDX-License-Identifier: GPL-3.0-or-later
   LUMINEXIS lx-dtbridge shim. Same ABI as spike S6, pinned to darktable
   20891f6c6fa7be995e5bf9dff9d1ee5062051773. The render API is not
   thread-safe. The process-swap table is; see dtb_swap_process. */
#define DTB_BUILD
#include "dtbridge.h"

#include <malloc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "common/darktable.h"
#include "common/exif.h"
#include "common/film.h"
#include "common/image.h"
#include "common/image_cache.h"
#include "common/introspection.h"
#include "common/iop_order.h"
#include "common/mipmap_cache.h"
#include "develop/pixelpipe_hb.h"
#include <math.h>
#include "develop/develop.h"
#include "develop/imageop.h"
#include "develop/imageop_math.h"
#include "imageio/imageio_common.h"
#include "imageio/imageio_module.h"

static int g_inited = 0;
static char g_err[768];
static char g_datadir[PATH_MAX];
static char g_moduledir[PATH_MAX];
static char g_configdir[PATH_MAX];
static char g_cachedir[PATH_MAX];

static dt_develop_t g_dev;
static int32_t g_dev_id = 0;
static int g_dev_open = 0;

typedef struct preview_t
{
  int built;
  dt_dev_pixelpipe_t pipe;
  dt_mipmap_buffer_t mbuf;
} preview_t;

static preview_t g_prev;
static int g_prev_want = 0;
static int32_t g_prev_id = 0, g_prev_w = 0, g_prev_h = 0;
static int64_t g_prev_rev = -1;

static void prev_teardown(void)
{
  if(!g_prev.built) return;
  dt_dev_pixelpipe_cleanup(&g_prev.pipe);
  dt_mipmap_cache_release(&g_prev.mbuf);
  g_prev.built = 0;
}

static void swap_ensure(void);

static int fail(const char *msg)
{
  snprintf(g_err, sizeof g_err, "%s", msg);
  return -1;
}

const char *dtb_last_error(void)
{
  return g_err;
}

static void dev_close(void)
{
  if(!g_dev_open) return;
  prev_teardown();
  dt_dev_write_history(&g_dev);
  dt_dev_cleanup(&g_dev);
  g_dev_open = 0;
  g_dev_id = 0;
}

static int ensure_dev(int32_t id)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  if(g_dev_open && g_dev_id == id) return 0;
  dev_close();
  dt_dev_init(&g_dev, FALSE);
  dt_dev_load_image(&g_dev, id);
  if(!dt_is_valid_imgid(g_dev.image_storage.id))
  {
    dt_dev_cleanup(&g_dev);
    return fail("develop load failed");
  }
  g_dev_open = 1;
  g_dev_id = id;
  return 0;
}

static int derive_moduledir(const char *datadir)
{
  /* install/share/darktable -> install/lib/darktable */
  gchar *parent = g_path_get_dirname(datadir);
  gchar *prefix = g_path_get_dirname(parent);
  gchar *mod = g_build_filename(prefix, "lib", "darktable", NULL);
  g_strlcpy(g_moduledir, mod, sizeof g_moduledir);
  g_free(mod);
  g_free(prefix);
  g_free(parent);
  if(!g_file_test(g_moduledir, G_FILE_TEST_IS_DIR))
  {
    snprintf(g_err, sizeof g_err, "moduledir missing: %s", g_moduledir);
    return -1;
  }
  return 0;
}

int dtb_init(const char *datadir, const char *configdir, const char *cachedir)
{
  swap_ensure();
  g_err[0] = 0;
  if(g_inited) return fail("dtb_init called twice");
  if(!datadir || !configdir || !cachedir) return fail("dtb_init: null path");
  if(!g_file_test(datadir, G_FILE_TEST_IS_DIR))
  {
    snprintf(g_err, sizeof g_err, "datadir missing: %s", datadir);
    return -1;
  }
  g_strlcpy(g_datadir, datadir, sizeof g_datadir);
  g_strlcpy(g_configdir, configdir, sizeof g_configdir);
  g_strlcpy(g_cachedir, cachedir, sizeof g_cachedir);
  if(derive_moduledir(g_datadir)) return -1;

  static char *args[20];
  int n = 0;
  args[n++] = "dtbridge";
  args[n++] = "--datadir"; args[n++] = g_datadir;
  args[n++] = "--moduledir"; args[n++] = g_moduledir;
  args[n++] = "--configdir"; args[n++] = g_configdir;
  args[n++] = "--cachedir"; args[n++] = g_cachedir;
  args[n++] = "--library"; args[n++] = ":memory:";
  args[n++] = "--conf"; args[n++] = "write_sidecar_files=never";
  args[n++] = "--conf"; args[n++] = "opencl=FALSE";
  args[n++] = "--disable-opencl";
  if(dt_init(n, args, FALSE, FALSE, NULL))
    return fail("dt_init failed");
  g_inited = 1;
  fprintf(stderr, "[dtbridge] datadir=%s\n[dtbridge] moduledir=%s\n", g_datadir, g_moduledir);
  return 0;
}

void dtb_shutdown(void)
{
  if(!g_inited) return;
  dev_close();
  g_prev_want = 0;
  dt_cleanup();
  g_inited = 0;
}

int dtb_load(const char *path)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!path || !g_file_test(path, G_FILE_TEST_EXISTS))
  {
    snprintf(g_err, sizeof g_err, "raw missing: %s", path ? path : "(null)");
    return -1;
  }
  gchar *dir = g_path_get_dirname(path);
  dt_film_t film;
  dt_filmid_t fid = dt_film_new(&film, dir);
  g_free(dir);
  if(fid <= 0)
  {
    snprintf(g_err, sizeof g_err, "dt_film_new failed for %s", path);
    return -1;
  }
  dt_imgid_t id = dt_image_import(fid, path, TRUE, FALSE);
  if(!dt_is_valid_imgid(id))
  {
    snprintf(g_err, sizeof g_err, "import failed: %s", path);
    return -1;
  }
  return (int)id;
}

int dtb_apply_xmp(int32_t id, const char *xmp_path)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  if(!xmp_path || !g_file_test(xmp_path, G_FILE_TEST_EXISTS))
  {
    snprintf(g_err, sizeof g_err, "xmp missing: %s", xmp_path ? xmp_path : "(null)");
    return -1;
  }
  /* Drop a cached develop so the next param edit reloads the XMP history. */
  if(g_dev_open && g_dev_id == id) dev_close();
  dt_image_t *im = dt_image_cache_get(id, 'w');
  if(!im) return fail("image cache miss");
  gboolean bad = dt_exif_xmp_read(im, xmp_path, FALSE);
  dt_image_cache_write_release(im, DT_IMAGE_CACHE_RELAXED);
  if(bad)
  {
    snprintf(g_err, sizeof g_err, "xmp read failed: %s", xmp_path);
    return -1;
  }
  return 0;
}

static dt_dev_history_item_t *active_hist(const char *op, int *count)
{
  dt_dev_history_item_t *last = NULL;
  dt_dev_history_item_t *last_on = NULL;
  int n = 0;
  int i = 0;
  for(GList *l = g_dev.history; l && i < g_dev.history_end; l = g_list_next(l), i++)
  {
    dt_dev_history_item_t *h = l->data;
    if(!h || strcmp(h->op_name, op) != 0) continue;
    n++;
    last = h;
    if(h->enabled) last_on = h;
  }
  if(count) *count = n;
  return last_on ? last_on : last;
}

static dt_introspection_field_t *find_field(dt_iop_module_t *mod, const char *name)
{
  if(mod->get_f)
  {
    dt_introspection_field_t *f = mod->get_f(name);
    if(f) return f;
  }
  if(!mod->get_introspection_linear) return NULL;
  dt_introspection_field_t *i = mod->get_introspection_linear();
  if(!i) return NULL;
  for(; i->header.type != DT_INTROSPECTION_TYPE_NONE; i++)
  {
    if(i->header.type == DT_INTROSPECTION_TYPE_STRUCT) continue;
    if(i->header.field_name && !g_ascii_strcasecmp(i->header.field_name, name)) return i;
    if(i->header.description && i->header.description[0]
       && !g_ascii_strcasecmp(i->header.description, name))
      return i;
  }
  return NULL;
}

static void *field_ptr(dt_iop_module_t *mod, void *params, const dt_introspection_field_t *f)
{
  if(mod->get_p && f->header.field_name)
  {
    void *p = mod->get_p(params, f->header.field_name);
    if(p) return p;
  }
  return (uint8_t *)params + f->header.offset;
}

static int store_number(void *p, const dt_introspection_field_t *f, double value)
{
  switch(f->header.type)
  {
    case DT_INTROSPECTION_TYPE_FLOAT:
      *(float *)p = (float)value;
      return 0;
    case DT_INTROSPECTION_TYPE_DOUBLE:
      *(double *)p = value;
      return 0;
    case DT_INTROSPECTION_TYPE_INT:
    case DT_INTROSPECTION_TYPE_ENUM:
    case DT_INTROSPECTION_TYPE_BOOL:
      if(f->header.size == sizeof(int)) *(int *)p = (int)value;
      else if(f->header.size == 1) *(uint8_t *)p = (uint8_t)(value != 0.0);
      else return -1;
      return 0;
    default:
      return -1;
  }
}

static int load_number(const void *p, const dt_introspection_field_t *f, double *out)
{
  switch(f->header.type)
  {
    case DT_INTROSPECTION_TYPE_FLOAT: *out = *(const float *)p; return 0;
    case DT_INTROSPECTION_TYPE_DOUBLE: *out = *(const double *)p; return 0;
    case DT_INTROSPECTION_TYPE_INT:
    case DT_INTROSPECTION_TYPE_ENUM:
    case DT_INTROSPECTION_TYPE_BOOL:
      if(f->header.size == sizeof(int)) *out = *(const int *)p;
      else if(f->header.size == 1) *out = *(const uint8_t *)p;
      else return -1;
      return 0;
    default:
      return -1;
  }
}

static int touch_param(int32_t id, const char *module, const char *field,
                        int write, double value, double *out)
{
  if(!module || !field) return fail("null module or field");
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *h = active_hist(module, &count);
  if(!h || !h->module)
  {
    snprintf(g_err, sizeof g_err, "module not in history: %s", module);
    return -1;
  }
  dt_introspection_field_t *f = find_field(h->module, field);
  if(!f)
  {
    snprintf(g_err, sizeof g_err, "unknown field %s.%s", module, field);
    return -1;
  }
  void *slot = field_ptr(h->module, h->params, f);
  if(write)
  {
    if(store_number(slot, f, value))
    {
      snprintf(g_err, sizeof g_err, "field %s.%s is not numeric", module, field);
      return -1;
    }
    if(h->module->params && h->module->params != h->params)
    {
      void *mirror = field_ptr(h->module, h->module->params, f);
      store_number(mirror, f, value);
    }
    dt_dev_write_history(&g_dev);
    if(out) *out = value;
  }
  else
  {
    if(!out) return fail("null out_value");
    if(load_number(slot, f, out))
    {
      snprintf(g_err, sizeof g_err, "field %s.%s is not numeric", module, field);
      return -1;
    }
  }
  return 0;
}

int dtb_set_param(int32_t id, const char *module, const char *field, double value)
{
  return touch_param(id, module, field, 1, value, NULL);
}

int dtb_get_param(int32_t id, const char *module, const char *field, double *out_value)
{
  return touch_param(id, module, field, 0, 0.0, out_value);
}

int dtb_set_enabled(int32_t id, const char *module, int enabled)
{
  if(!module) return fail("null module");
  if(ensure_dev(id)) return -1;
  int n = 0;
  int i = 0;
  for(GList *l = g_dev.history; l && i < g_dev.history_end; l = g_list_next(l), i++)
  {
    dt_dev_history_item_t *h = l->data;
    if(!h || strcmp(h->op_name, module) != 0) continue;
    h->enabled = enabled ? TRUE : FALSE;
    if(h->module) h->module->enabled = h->enabled;
    n++;
  }
  if(!n)
  {
    snprintf(g_err, sizeof g_err, "module not in history: %s", module);
    return -1;
  }
  dt_dev_write_history(&g_dev);
  return 0;
}

/* P2-03: append a module that is not yet in the history, with its default
   params, enabled. The develop already holds every iop (g_dev.iop, sorted by
   iop_order), so the pipe position is the module's own iop_order; the history
   item is created by darktable's own dt_dev_add_history_item_ext (no GUI path).
   If the module already has a history item this is a no-op (returns 0). */
int dtb_add_module(int32_t id, const char *module)
{
  if(!module || !module[0]) return fail("null module");
  if(ensure_dev(id)) return -1;
  int count = 0;
  if(active_hist(module, &count) && count > 0) return 0;
  dt_iop_module_t *m = NULL;
  for(GList *l = g_dev.iop; l; l = g_list_next(l))
  {
    dt_iop_module_t *c = l->data;
    if(!strcmp(c->op, module) && c->multi_priority == 0) { m = c; break; }
  }
  if(!m)
  {
    snprintf(g_err, sizeof g_err, "unknown module: %s", module);
    return -1;
  }
  if(m->default_params && m->params && m->params_size > 0)
    memcpy(m->params, m->default_params, m->params_size);
  dt_dev_add_history_item_ext(&g_dev, m, TRUE, TRUE);
  dt_dev_write_history(&g_dev);
  return 0;
}

int dtb_history(int32_t id, char *buf, size_t buflen)
{
  if(!buf || buflen < 2) return fail("history buffer too small");
  buf[0] = 0;
  if(ensure_dev(id)) return -1;
  size_t used = 0;
  int i = 0;
  for(GList *l = g_dev.history; l && i < g_dev.history_end; l = g_list_next(l), i++)
  {
    dt_dev_history_item_t *h = l->data;
    char line[160];
    snprintf(line, sizeof line, "%d\t%d\t%s\n", i, (h && h->enabled) ? 1 : 0,
             (h && h->op_name[0]) ? h->op_name : "?");
    size_t n = strlen(line);
    if(used + n + 1 >= buflen) break;
    memcpy(buf + used, line, n + 1);
    used += n;
  }
  return 0;
}

typedef struct render_ctx_t
{
  float *out;
  size_t cap;
  int w, h;
  int err;
  size_t nbytes;
} render_ctx_t;

static render_ctx_t g_ctx;

static const char *f_name(void) { return "dtbridge"; }
static void f_noop(dt_imageio_module_format_t *s) { (void)s; }
static size_t f_params_size(dt_imageio_module_format_t *s)
{
  (void)s;
  return sizeof(dt_imageio_module_data_t);
}
static void *f_get_params(dt_imageio_module_format_t *s)
{
  (void)s;
  return calloc(1, sizeof(dt_imageio_module_data_t));
}
static void f_free_params(dt_imageio_module_format_t *s, dt_imageio_module_data_t *d)
{
  (void)s;
  free(d);
}
static int f_set_params(dt_imageio_module_format_t *s, const void *p, const int n)
{
  (void)s; (void)p; (void)n;
  return 0;
}
static const char *f_mime(dt_imageio_module_data_t *d) { (void)d; return "application/x-raw"; }
static const char *f_ext(dt_imageio_module_data_t *d) { (void)d; return "f32"; }
static int f_bpp(dt_imageio_module_data_t *d) { (void)d; return 32; }
static int f_levels(dt_imageio_module_data_t *d) { (void)d; return IMAGEIO_RGB | IMAGEIO_FLOAT; }
static int f_flags(dt_imageio_module_data_t *d) { (void)d; return FORMAT_FLAGS_NO_TMPFILE; }
static int f_write(dt_imageio_module_data_t *d, const char *fn, const void *in,
                   dt_colorspaces_color_profile_type_t ot, const char *of, void *exif, int el,
                   dt_imgid_t id, int n, int t, struct dt_dev_pixelpipe_t *p, const gboolean em)
{
  (void)fn; (void)ot; (void)of; (void)exif; (void)el; (void)id; (void)n; (void)t; (void)p; (void)em;
  g_ctx.w = d->width;
  g_ctx.h = d->height;
  g_ctx.nbytes = sizeof(float) * 4u * (size_t)d->width * (size_t)d->height;
  if(!g_ctx.out || g_ctx.cap < g_ctx.nbytes)
  {
    g_ctx.err = 2;
    return 1;
  }
  memcpy(g_ctx.out, in, g_ctx.nbytes);
  g_ctx.err = 0;
  return 0;
}

/* The engine serializes renders. This flag only changes dispatch while the
   dedicated export pipe is running, leaving Develop's demosaic hook installed. */
static gboolean g_exact_export;
extern float dtb_export_highlight_bias(const char *path, float native_bias);

static int render_filter(int32_t id, int32_t max_w, int32_t max_h, const char *filter,
                         gboolean high_quality, gboolean upscale, double scale,
                         float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  if(!out_w || !out_h) return fail("null dimension out-params");
  *out_w = 0;
  *out_h = 0;
  /* Flush param edits so this export reads them. Keep the develop cached. */
  if(g_dev_open && g_dev_id == id) dt_dev_write_history(&g_dev);

  g_ctx.out = out_ptr;
  g_ctx.cap = out_len;
  g_ctx.w = g_ctx.h = 0;
  g_ctx.err = 1;
  g_ctx.nbytes = 0;

  dt_imageio_module_format_t fmt;
  memset(&fmt, 0, sizeof fmt);
  fmt.name = f_name;
  fmt.gui_cleanup = f_noop;
  fmt.gui_reset = f_noop;
  fmt.init = f_noop;
  fmt.cleanup = f_noop;
  fmt.params_size = f_params_size;
  fmt.get_params = f_get_params;
  fmt.free_params = f_free_params;
  fmt.set_params = f_set_params;
  fmt.mime = f_mime;
  fmt.extension = f_ext;
  fmt.bpp = f_bpp;
  fmt.levels = f_levels;
  fmt.flags = f_flags;
  fmt.write_image = f_write;

  dt_imageio_module_data_t *fd = fmt.get_params(&fmt);
  fd->max_width = max_w > 0 ? max_w : 0;
  fd->max_height = max_h > 0 ? max_h : 0;

  dt_export_metadata_t md;
  md.flags = dt_lib_export_metadata_default_flags();
  md.list = NULL;

  const char *use_filter = (filter && filter[0]) ? filter : NULL;
  gboolean bad = dt_imageio_export_with_flags(
      id, "dtbridge.f32", &fmt, fd,
      TRUE,   /* ignore_exif */
      FALSE,  /* display_byteorder */
      high_quality,
      upscale,
      scale > 0.0, /* is_scaling */
      scale > 0.0 ? scale : 1.0,
      FALSE,  /* thumbnail_export */
      use_filter,
      FALSE,  /* copy_metadata */
      FALSE,  /* export_masks */
      DT_COLORSPACE_LIN_REC2020,
      NULL,
      DT_INTENT_RELATIVE_COLORIMETRIC,
      NULL, NULL,
      1, 1,
      &md,
      -1);
  fmt.free_params(&fmt, fd);

  *out_w = g_ctx.w;
  *out_h = g_ctx.h;
  if(g_ctx.err == 2)
  {
    snprintf(g_err, sizeof g_err, "buffer too small: need %zu bytes for %dx%d",
             g_ctx.nbytes, g_ctx.w, g_ctx.h);
    return -2;
  }
  if(bad || g_ctx.err != 0 || g_ctx.w <= 0 || g_ctx.h <= 0)
  {
    snprintf(g_err, sizeof g_err, "export failed (dt=%d ctx=%d %dx%d)",
             bad ? 1 : 0, g_ctx.err, g_ctx.w, g_ctx.h);
    return -1;
  }
  return 0;
}

int dtb_render_filter(int32_t id, int32_t max_w, int32_t max_h, const char *filter,
                      float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h)
{
  return render_filter(id, max_w, max_h, filter, max_w <= 0 && max_h <= 0,
                       FALSE, 0.0, out_ptr, out_len, out_w, out_h);
}

static void set_highlight_bias(int32_t id, float bias)
{
  dt_image_t *image = dt_image_cache_get(id, 'w');
  if(image)
  {
    image->exif_highlight_preservation = bias;
    dt_image_cache_write_release(image, DT_IMAGE_CACHE_RELAXED);
  }
}

int dtb_render_export(int32_t id, int32_t max_w, int32_t max_h, int32_t upscale, double scale,
                      float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  // CPU reductions, including highlight reconstruction, can depend on the
  // number of workers. Use the reference team size for every export.
  const int previous_threads = omp_get_max_threads();
  omp_set_num_threads(MIN(8, dt_get_num_threads()));
  // Decode first. The initial mipmap load refreshes the camera metadata.
  dt_mipmap_buffer_t raw;
  dt_mipmap_cache_get(&raw, id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
  dt_mipmap_cache_release(&raw);
  const dt_image_t *image = dt_image_cache_get(id, 'r');
  const float native_bias = image ? image->exif_highlight_preservation : 0.0f;
  const gboolean needs_compatibility = image
      && (g_ascii_strcasecmp(image->camera_maker, "Fujifilm") == 0
          || g_ascii_strcasecmp(image->camera_maker, "Pentax") == 0
          || g_ascii_strcasecmp(image->camera_maker, "Ricoh") == 0);
  if(image) dt_image_cache_read_release(image);
  float export_bias = native_bias;
  if(needs_compatibility)
  {
    char path[PATH_MAX] = { 0 };
    gboolean from_cache = FALSE;
    dt_image_full_path(id, path, sizeof(path), &from_cache);
    export_bias = dtb_export_highlight_bias(path, native_bias);
  }
  if(export_bias != native_bias) set_highlight_bias(id, export_bias);
  g_exact_export = TRUE;
  const int result = render_filter(id, max_w, max_h, NULL, TRUE, upscale != 0,
                                   scale, out_ptr, out_len, out_w, out_h);
  g_exact_export = FALSE;
  if(export_bias != native_bias) set_highlight_bias(id, native_bias);
  omp_set_num_threads(previous_threads);
  return result;
}

/* ---- P2-05: persistent, cached preview pipe -------------------------------
   One export-type pixelpipe is kept alive on the cached g_dev. Unlike
   dt_imageio_export_with_flags (fresh develop + pipe with a 2-line cache per
   call) the pipe here has a real cache (hash per module), so after a history
   edit only the modules from the first changed one onward are recomputed.
   Everything else mirrors the non-high-quality export path: same pipe type,
   levels, ICC, finalscale disabled, process_no_gamma, early downscale. */
static int prev_build(void)
{
  if(ensure_dev(g_prev_id)) return -1;
  if(g_prev.built) return 0;
  dt_dev_write_history(&g_dev);
  dt_mipmap_cache_get(&g_prev.mbuf, g_prev_id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
  if(!g_prev.mbuf.buf || !g_prev.mbuf.width || !g_prev.mbuf.height)
  {
    dt_mipmap_cache_release(&g_prev.mbuf);
    return fail("preview: raw buffer unavailable");
  }
  dt_dev_pixelpipe_t *pipe = &g_prev.pipe;
  memset(pipe, 0, sizeof *pipe);
  const gboolean ok = dt_dev_pixelpipe_init_cached(pipe, 0, 40, 4);
  pipe->type = DT_DEV_PIXELPIPE_EXPORT;
  pipe->levels = IMAGEIO_RGB | IMAGEIO_FLOAT;
  pipe->store_all_raster_masks = FALSE;
  if(!ok)
  {
    dt_dev_pixelpipe_cleanup(pipe);
    dt_mipmap_cache_release(&g_prev.mbuf);
    return fail("preview: pipe allocation failed");
  }
  dt_ioppr_resync_modules_order(&g_dev);
  dt_dev_pixelpipe_set_icc(pipe, DT_COLORSPACE_LIN_REC2020, NULL, DT_INTENT_RELATIVE_COLORIMETRIC);
  dt_dev_pixelpipe_set_input(pipe, &g_dev, (float *)g_prev.mbuf.buf, g_prev.mbuf.width,
                             g_prev.mbuf.height, g_prev.mbuf.iscale);
  dt_dev_pixelpipe_create_nodes(pipe, &g_dev);
  dt_dev_pixelpipe_synch_all(pipe, &g_dev);
  g_prev.built = 1;
  return 0;
}

int dtb_preview_open(int32_t id, int32_t max_w, int32_t max_h)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  if(max_w <= 0 || max_h <= 0) return fail("preview needs a positive size");
  if(g_prev_want && g_prev_id != id) { prev_teardown(); g_prev_want = 0; }
  if(g_prev.built && (g_prev_w != max_w || g_prev_h != max_h)) prev_teardown();
  g_prev_id = id;
  g_prev_w = max_w;
  g_prev_h = max_h;
  g_prev_rev = -1;
  g_prev_want = 1;
  return prev_build();
}

int dtb_preview_close(int32_t id)
{
  if(!g_prev_want || g_prev_id != id) return 0;
  prev_teardown();
  g_prev_want = 0;
  return 0;
}

/* Rebuilds the pipe first if the develop was recycled in the meantime. */
int dtb_preview_render(int32_t id, float *out_ptr, size_t out_len,
                       int32_t *out_w, int32_t *out_h, int64_t revision)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!g_prev_want || g_prev_id != id) return fail("preview is not open for this image");
  if(!out_w || !out_h) return fail("null dimension out-params");
  *out_w = *out_h = 0;
  if(prev_build()) return -1;
  dt_dev_pixelpipe_t *pipe = &g_prev.pipe;

  /* history -> pipe pieces; unchanged pieces keep their hash, so the cache hits */
  dt_dev_pixelpipe_synch_all(pipe, &g_dev);
  dt_dev_pixelpipe_get_dimensions(pipe, &g_dev, pipe->iwidth, pipe->iheight,
                                  &pipe->processed_width, &pipe->processed_height);

  const int width = g_prev_w, height = g_prev_h;
  const double max_scale = 1.0;
  double sx = fmin((double)width / (double)pipe->processed_width, max_scale);
  double sy = fmin((double)height / (double)pipe->processed_height, max_scale);
  double scale = fmin(sx, sy);
  float origin[2] = { 0.0f, 0.0f };
  if(dt_dev_distort_backtransform_plus(&g_dev, pipe, 0.0, DT_DEV_TRANSFORM_DIR_ALL, origin, 1))
  {
    sx = fmin((double)width / (double)pipe->processed_width, max_scale);
    sy = fmin((double)height / (double)pipe->processed_height, max_scale);
    scale = fmin(sx, sy);
  }
  const int pw = floor(scale * pipe->processed_width);
  const int ph = floor(scale * pipe->processed_height);
  if(pw < 1 || ph < 1) return fail("preview: empty output size");
  const size_t nbytes = sizeof(float) * 4u * (size_t)pw * (size_t)ph;
  *out_w = pw;
  *out_h = ph;
  if(!out_ptr || out_len < nbytes)
  {
    snprintf(g_err, sizeof g_err, "buffer too small: need %zu bytes for %dx%d", nbytes, pw, ph);
    return -2;
  }

  dt_dev_pixelpipe_iop_t *finalscale = NULL;
  for(const GList *nodes = g_list_last(pipe->nodes); nodes; nodes = g_list_previous(nodes))
  {
    dt_dev_pixelpipe_iop_t *node = nodes->data;
    if(dt_iop_module_is_finalscale(node->module)) { finalscale = node; break; }
  }
  if(finalscale) finalscale->enabled = FALSE;
  const gboolean err = dt_dev_pixelpipe_process_no_gamma(pipe, &g_dev, 0, 0, pw, ph, (float)scale);
  if(finalscale) finalscale->enabled = TRUE;
  if(err || !pipe->backbuf) return fail("preview: pipe processing failed");
  memcpy(out_ptr, pipe->backbuf, nbytes);
  g_prev_rev = revision;
  return 0;
}

int dtb_preview_stats(int32_t id, int64_t *hits, int64_t *tests, int64_t *runs, int64_t *revision)
{
  if(!g_prev.built || g_prev_id != id) return fail("preview is not built for this image");
  if(hits) *hits = g_prev.pipe.cache.hits;
  if(tests) *tests = g_prev.pipe.cache.tests;
  if(runs) *runs = g_prev.pipe.runs;
  if(revision) *revision = g_prev_rev;
  return 0;
}

int dtb_preview_source_size(int32_t id, int32_t *width, int32_t *height)
{
  if(!g_prev.built || g_prev_id != id) return -1;
  *width = g_prev.mbuf.width;
  *height = g_prev.mbuf.height;
  return 0;
}

/* Debug aid: darktable's own per-module pipe trace on stderr. */
void dtb_trace_pipe(int on)
{
  if(on) darktable.unmuted |= DT_DEBUG_PIPE;
  else darktable.unmuted &= ~DT_DEBUG_PIPE;
}

int dtb_render(int32_t id, int32_t max_w, int32_t max_h,
               float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h)
{
  return dtb_render_filter(id, max_w, max_h, NULL, out_ptr, out_len, out_w, out_h);
}

/* ---- P3-01: live process swap ------------------------------------------------
   One table, one lock. Workers (or the pipe thread) take the reader lock for
   the duration of the callback, so unswap's writer lock waits until no call
   is in flight and the user pointer can be dropped. No other mutable globals.

   OpenCL is forced off per piece, which is the mechanism darktable documents
   on the flag itself (pixelpipe_hb.h:70 "set this to FALSE in commit_params
   to temporarily disable the use of process_cl"):
     imageop.c:2188-2191 sets piece->process_cl_ready = TRUE when process_cl
     is non-NULL, then imageop.c:2214 calls commit_params, which may overwrite
     the flag. pixelpipe_hb.c:2180-2183 enters the OpenCL path only when
     module->process_cl && piece->process_cl_ready.
   The wrapped commit_params clears the flag after the module's own commit.
   dtb_init also passes --disable-opencl; the flag is what keeps a swapped
   module on the CPU if that global switch is later removed.

   Instances copy function pointers at load (module_api.h:67-70, and
   process_plain explicitly at imageop.c:398). The SO is patched so later
   instances are born swapped, and every live instance is patched too.
   default_process (imageop.c:188-189) and tiling (tiling.c:762, which calls
   module->process == default_process) both land on process_plain. */
#define DTB_SWAP_SLOTS 32
#define DTB_OP_LEN 20

typedef void (*dtb_plain_fn)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_iop_t *,
                             const void *const, void *const,
                             const dt_iop_roi_t *const, const dt_iop_roi_t *const);
typedef void (*dtb_commit_fn)(struct dt_iop_module_t *, dt_iop_params_t *,
                              struct dt_dev_pixelpipe_t *, struct dt_dev_pixelpipe_iop_t *);

typedef struct dtb_swap_slot
{
  int used;
  char op[DTB_OP_LEN];
  dtb_process_fn fn;
  void *user;
  dtb_plain_fn orig_plain;
  dtb_commit_fn orig_commit;
} dtb_swap_slot;

typedef struct dtb_swap_table
{
  GRWLock lock;
  gsize once;
  dtb_swap_slot slot[DTB_SWAP_SLOTS];
} dtb_swap_table;

static dtb_swap_table g_swap;

static void swap_ensure(void)
{
  if(g_once_init_enter(&g_swap.once))
  {
    g_rw_lock_init(&g_swap.lock);
    g_once_init_leave(&g_swap.once, 1);
  }
}

static dtb_swap_slot *slot_by_op(const char *op)
{
  for(int i = 0; i < DTB_SWAP_SLOTS; i++)
    if(g_swap.slot[i].used && strcmp(g_swap.slot[i].op, op) == 0)
      return &g_swap.slot[i];
  return NULL;
}

static dtb_swap_slot *slot_free(void)
{
  for(int i = 0; i < DTB_SWAP_SLOTS; i++)
    if(!g_swap.slot[i].used) return &g_swap.slot[i];
  return NULL;
}

static void dtb_swapped_commit(struct dt_iop_module_t *self, dt_iop_params_t *params,
                               struct dt_dev_pixelpipe_t *pipe, struct dt_dev_pixelpipe_iop_t *piece);
static void dtb_swapped_process(struct dt_iop_module_t *self, struct dt_dev_pixelpipe_iop_t *piece,
                                const void *const ivoid, void *const ovoid,
                                const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);

static dt_iop_module_so_t *find_so(const char *op)
{
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(so && strcmp(so->op, op) == 0) return so;
  }
  return NULL;
}

static void retarget_instance(dt_iop_module_t *m, const dtb_swap_slot *slot, int install)
{
  if(!m) return;
  if(install)
  {
    if(m->process_plain == slot->orig_plain) m->process_plain = dtb_swapped_process;
    if(m->commit_params == slot->orig_commit) m->commit_params = dtb_swapped_commit;
  }
  else
  {
    if(m->process_plain == dtb_swapped_process) m->process_plain = slot->orig_plain;
    if(m->commit_params == dtb_swapped_commit) m->commit_params = slot->orig_commit;
  }
}

static void retarget_so(dt_iop_module_so_t *so, dtb_swap_slot *slot, int install)
{
  if(!so) return;
  if(install)
  {
    slot->orig_plain = so->process_plain;
    slot->orig_commit = so->commit_params;
    so->process_plain = dtb_swapped_process;
    so->commit_params = dtb_swapped_commit;
  }
  else
  {
    if(so->process_plain == dtb_swapped_process) so->process_plain = slot->orig_plain;
    if(so->commit_params == dtb_swapped_commit) so->commit_params = slot->orig_commit;
  }
}

static void flush_pipe(dt_dev_pixelpipe_t *pipe, const char *op, int install, const dtb_swap_slot *slot)
{
  if(!pipe) return;
  for(GList *n = pipe->nodes; n; n = g_list_next(n))
  {
    dt_dev_pixelpipe_iop_t *piece = n->data;
    if(!piece || !piece->module || strcmp(piece->module->op, op) != 0) continue;
    retarget_instance(piece->module, slot, install);
#ifdef HAVE_OPENCL
    if(install) piece->process_cl_ready = FALSE;
    else piece->process_cl_ready = piece->module->process_cl != NULL;
#else
    piece->process_cl_ready = FALSE;
#endif
  }
  /* Downstream lines were produced by the previous process. Drop them all. */
  dt_dev_pixelpipe_cache_flush(pipe);
}

static void retarget_live(const dtb_swap_slot *slot, int install)
{
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(!so || strcmp(so->op, slot->op) != 0) continue;
    if(install)
    {
      so->process_plain = dtb_swapped_process;
      so->commit_params = dtb_swapped_commit;
    }
    else
    {
      if(so->process_plain == dtb_swapped_process) so->process_plain = slot->orig_plain;
      if(so->commit_params == dtb_swapped_commit) so->commit_params = slot->orig_commit;
    }
  }
  if(g_dev_open)
  {
    for(GList *l = g_dev.iop; l; l = g_list_next(l))
    {
      dt_iop_module_t *m = l->data;
      if(m && strcmp(m->op, slot->op) == 0) retarget_instance(m, slot, install);
    }
    int i = 0;
    for(GList *l = g_dev.history; l && i < g_dev.history_end; l = g_list_next(l), i++)
    {
      dt_dev_history_item_t *h = l->data;
      if(h && h->module && strcmp(h->module->op, slot->op) == 0)
        retarget_instance(h->module, slot, install);
    }
    if(g_dev.preview_pipe) flush_pipe(g_dev.preview_pipe, slot->op, install, slot);
  }
  if(g_prev.built) flush_pipe(&g_prev.pipe, slot->op, install, slot);
}

static void dtb_swapped_commit(struct dt_iop_module_t *self, dt_iop_params_t *params,
                               struct dt_dev_pixelpipe_t *pipe, struct dt_dev_pixelpipe_iop_t *piece)
{
  g_rw_lock_reader_lock(&g_swap.lock);
  dtb_swap_slot *slot = (self && self->op[0]) ? slot_by_op(self->op) : NULL;
  dtb_commit_fn orig = slot ? slot->orig_commit : NULL;
  if(orig) orig(self, params, pipe, piece);
  /* Cleared after the module commit, which is after imageop.c sets it TRUE. */
  if(piece) piece->process_cl_ready = FALSE;
  g_rw_lock_reader_unlock(&g_swap.lock);
}

static void call_plain(dtb_plain_fn orig, struct dt_iop_module_t *self, struct dt_dev_pixelpipe_iop_t *piece,
                       const void *const ivoid, void *const ovoid,
                       const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out)
{
  if(orig) orig(self, piece, ivoid, ovoid, roi_in, roi_out);
}

static void dtb_swapped_process(struct dt_iop_module_t *self, struct dt_dev_pixelpipe_iop_t *piece,
                                const void *const ivoid, void *const ovoid,
                                const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out)
{
  g_rw_lock_reader_lock(&g_swap.lock);
  dtb_swap_slot *slot = (self && self->op[0]) ? slot_by_op(self->op) : NULL;
  if(!slot || !slot->fn || !piece || !roi_in || !roi_out
     || (g_exact_export && strcmp(slot->op, "demosaic") == 0))
  {
    dtb_plain_fn orig = slot ? slot->orig_plain : NULL;
    g_rw_lock_reader_unlock(&g_swap.lock);
    call_plain(orig, self, piece, ivoid, ovoid, roi_in, roi_out);
    return;
  }
  /* Float pipes only. Any other depth keeps the stock CPU process. */
  if(piece->bpc != 0 && piece->bpc != 32)
  {
    dtb_plain_fn orig = slot->orig_plain;
    g_rw_lock_reader_unlock(&g_swap.lock);
    call_plain(orig, self, piece, ivoid, ovoid, roi_in, roi_out);
    return;
  }
  const int need_in = roi_in->width > 0 && roi_in->height > 0;
  const int need_out = roi_out->width > 0 && roi_out->height > 0;
  if((need_in && !ivoid) || (need_out && !ovoid))
  {
    dtb_plain_fn orig = slot->orig_plain;
    g_rw_lock_reader_unlock(&g_swap.lock);
    call_plain(orig, self, piece, ivoid, ovoid, roi_in, roi_out);
    return;
  }
  dtb_roi in_roi, out_roi;
  in_roi.x = roi_in->x;
  in_roi.y = roi_in->y;
  in_roi.width = roi_in->width;
  in_roi.height = roi_in->height;
  in_roi.scale = roi_in->scale;
  out_roi.x = roi_out->x;
  out_roi.y = roi_out->y;
  out_roi.width = roi_out->width;
  out_roi.height = roi_out->height;
  out_roi.scale = roi_out->scale;
  if(strcmp(self->op, "demosaic") == 0)
  {
    /* Pinned demosaic.c dt_iop_demosaic_data_t. The selected method is
       committed by darktable from the image's actual filter descriptor. */
    struct demosaic_data {
      int32_t green_eq, color_smoothing;
      uint32_t method;
      int32_t lmmse_refine;
      float median_thrs;
      double cam_to_rgb[3][4];
      float dual_thrs, cs_radius, cs_thrs, cs_boost;
      int32_t cs_iter;
      float cs_center;
      int32_t cs_enabled;
    };
    struct {
      int32_t method;
      uint8_t cfa[6][6];
      int32_t pure_fdc;
      float dual_threshold;
      float white_balance[3];
      int32_t scaled;
    } payload;
    struct demosaic_data d;
    int done = 0;
    if(piece->filters == 9u && piece->data && _msize(piece->data) >= sizeof(d)
       && roi_in->width >= 24 && roi_in->height >= 24
       && dt_pipe_no_mask_display(piece->pipe) && !self->dev->gui_attached)
    {
      memcpy(&d, piece->data, sizeof(d));
      const int basic = d.method >= 1024 && d.method <= 1026;
      const int fdc = d.method == 1028;
      const int dual = d.method == 3074;
      if((basic || ((fdc || dual) && dt_pipe_is_export(piece->pipe) && !dt_pipe_is_fast(piece->pipe)))
         && !d.cs_enabled && !d.color_smoothing)
      {
        const int direct = roi_out->width == roi_in->width && roi_out->height == roi_in->height
                           && fabsf(roi_out->scale - roi_in->scale) < 1e-8f;
        float *full = direct ? ovoid : dt_alloc_align_float((size_t)roi_in->width * roi_in->height * 4);
        if(full)
        {
          payload.method = d.method;
          memcpy(payload.cfa, piece->xtrans, sizeof(payload.cfa));
          payload.pure_fdc = fdc && (int)self->dev->image_storage.exif_iso
            > dt_conf_get_int("plugins/darkroom/demosaic/fdc_xover_iso");
          payload.dual_threshold = d.dual_thrs;
          payload.scaled = !direct;
          for(int c = 0; c < 3; ++c)
            payload.white_balance[c] = piece->pipe->dsc.temperature.enabled
              ? piece->pipe->dsc.temperature.coeffs[c] : 1.0f;
          done = slot->fn(ivoid, full, &in_roi, &in_roi, piece->iscale, -1, &payload, sizeof(payload),
                          piece->pipe->dsc.processed_maximum, slot->user) == 0;
          if(done)
          {
            dt_dev_clear_scharr_mask(piece->pipe);
            if(piece->pipe->want_detail_mask) dt_dev_write_scharr_mask(piece, full, roi_in, TRUE);
            if(!direct) dt_iop_clip_and_zoom_roi(ovoid, full, roi_out, roi_in);
          }
          if(!direct) dt_free_align(full);
        }
      }
    }
    if(!done) call_plain(slot->orig_plain, self, piece, ivoid, ovoid, roi_in, roi_out);
    g_rw_lock_reader_unlock(&g_swap.lock);
    return;
  }
  size_t data_size = 0;
  if(piece->data) data_size = (size_t)_msize(piece->data);
  const int32_t declined = slot->fn((const float *)ivoid, (float *)ovoid, &in_roi, &out_roi, piece->iscale,
                                    (int32_t)piece->colors, piece->data, data_size,
                                    piece->pipe->dsc.processed_maximum, slot->user);
  if(declined == 2 && roi_in->width == roi_out->width && roi_in->height == roi_out->height && need_out)
  {
    const size_t count = (size_t)roi_in->width * roi_in->height * piece->colors;
    float *graded = dt_alloc_align_float(count);
    if(graded)
    {
      memcpy(graded, ovoid, count * sizeof(float));
      call_plain(slot->orig_plain, self, piece, graded, ovoid, roi_in, roi_out);
      dt_free_align(graded);
    }
    else call_plain(slot->orig_plain, self, piece, ivoid, ovoid, roi_in, roi_out);
  }
  else if(declined) call_plain(slot->orig_plain, self, piece, ivoid, ovoid, roi_in, roi_out);
  g_rw_lock_reader_unlock(&g_swap.lock);
}

static int swap_process(const char *op, dtb_process_fn fn, void *user)
{
  swap_ensure();
  if(!g_inited) return fail("dtb_init has not been called");
  if(!op || !op[0] || !fn) return fail("dtb_swap_process: null op or callback");
  if(strlen(op) >= DTB_OP_LEN) return fail("dtb_swap_process: op name too long");

  g_rw_lock_writer_lock(&g_swap.lock);
  dtb_swap_slot *slot = slot_by_op(op);
  if(slot)
  {
    slot->fn = fn;
    slot->user = user;
    /* The callback changed. Cached module output was produced by the old one. */
    retarget_live(slot, 1);
    g_rw_lock_writer_unlock(&g_swap.lock);
    return 0;
  }
  dt_iop_module_so_t *so = find_so(op);
  if(!so || !so->process_plain)
  {
    g_rw_lock_writer_unlock(&g_swap.lock);
    snprintf(g_err, sizeof g_err, "module so not found: %s", op);
    return -1;
  }
  if(so->process_plain == dtb_swapped_process)
  {
    g_rw_lock_writer_unlock(&g_swap.lock);
    return fail("process_plain already swapped");
  }
  slot = slot_free();
  if(!slot)
  {
    g_rw_lock_writer_unlock(&g_swap.lock);
    return fail("swap table full");
  }
  memset(slot, 0, sizeof *slot);
  g_strlcpy(slot->op, op, sizeof slot->op);
  slot->fn = fn;
  slot->user = user;
  slot->used = 1;
  retarget_so(so, slot, 1);
  retarget_live(slot, 1);
  g_rw_lock_writer_unlock(&g_swap.lock);
  fprintf(stderr, "[dtbridge] swap %s\n", op);
  return 0;
}

int dtb_swap_process(const char *op, dtb_process_fn fn, void *user)
{
  if(op && strcmp(op, "demosaic") == 0) return fail("use dtb_swap_xtrans for mosaic input");
  return swap_process(op, fn, user);
}

int dtb_swap_xtrans(const char *op, dtb_process_fn fn, void *user)
{
  if(!op || strcmp(op, "demosaic") != 0) return fail("dtb_swap_xtrans requires demosaic");
  return swap_process(op, fn, user);
}

int dtb_unswap_process(const char *op)
{
  swap_ensure();
  if(!op || !op[0]) return fail("dtb_unswap_process: null op");
  g_rw_lock_writer_lock(&g_swap.lock);
  dtb_swap_slot *slot = slot_by_op(op);
  if(!slot)
  {
    g_rw_lock_writer_unlock(&g_swap.lock);
    return 0;
  }
  char name[DTB_OP_LEN];
  memcpy(name, slot->op, sizeof name);
  retarget_live(slot, 0);
  memset(slot, 0, sizeof *slot);
  g_rw_lock_writer_unlock(&g_swap.lock);
  fprintf(stderr, "[dtbridge] unswap %s\n", name);
  return 0;
}
