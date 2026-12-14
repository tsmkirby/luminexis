/* SPDX-License-Identifier: GPL-3.0-or-later */
#define DTB_BUILD
#include "dtbridge.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "common/darktable.h"
#include "common/exif.h"
#include "common/film.h"
#include "common/image.h"
#include "common/image_cache.h"
#include "common/introspection.h"
#include "develop/develop.h"
#include "develop/imageop.h"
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

int dtb_render_filter(int32_t id, int32_t max_w, int32_t max_h, const char *filter,
                      float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  if(!out_w || !out_h) return fail("null dimension out-params");
  *out_w = 0;
  *out_h = 0;
  /* Flush param edits so this export reads them. Keep the develop cached. */
  if(g_dev_open && g_dev_id == id) dt_dev_write_history(&g_dev);

  const int full = (max_w <= 0 && max_h <= 0);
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
      full ? TRUE : FALSE, /* high_quality: full-res matches the S4 stub; preview downscales early */
      FALSE,  /* upscale */
      FALSE,  /* is_scaling */
      1.0,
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

int dtb_render(int32_t id, int32_t max_w, int32_t max_h,
               float *out_ptr, size_t out_len, int32_t *out_w, int32_t *out_h)
{
  return dtb_render_filter(id, max_w, max_h, NULL, out_ptr, out_len, out_w, out_h);
}
