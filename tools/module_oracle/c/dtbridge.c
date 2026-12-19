/* SPDX-License-Identifier: GPL-3.0-or-later */
#define DTB_BUILD
#include "dtbridge.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <glib/gstdio.h>

#include "common/darktable.h"
#include "common/exif.h"
#include "common/film.h"
#include "common/image.h"
#include "common/image_cache.h"
#include "common/introspection.h"
#include "develop/develop.h"
#include "develop/imageop.h"
#include "common/iop_profile.h"
#include "develop/pixelpipe.h"
#include "imageio/imageio_common.h"
#include "imageio/imageio_module.h"
#include "gui/draw.h"
#include <sqlite3.h>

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
  return dtb_init_ex(datadir, configdir, cachedir, 0);
}

/* P4-22: the OpenCL switch. dt_init() is a process-wide singleton and starts the
   runtime once, so an OpenCL capture has to be its own process; `allow_opencl`
   is the only thing that differs between the two. With it off the build still
   has HAVE_OPENCL, but dt_opencl_init() is handed exclude_opencl = TRUE, which
   is the same state P4-04/P4-15 captured in. */
int dtb_init_ex(const char *datadir, const char *configdir, const char *cachedir,
                int allow_opencl)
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

  static char *args[24];
  int n = 0;
  args[n++] = "dtbridge";
  args[n++] = "--datadir"; args[n++] = g_datadir;
  args[n++] = "--moduledir"; args[n++] = g_moduledir;
  args[n++] = "--configdir"; args[n++] = g_configdir;
  args[n++] = "--cachedir"; args[n++] = g_cachedir;
  args[n++] = "--library"; args[n++] = ":memory:";
  args[n++] = "--conf"; args[n++] = "write_sidecar_files=never";
  /* P4-22: opencl=FALSE and --disable-opencl are the P4-04/P4-15 state. An
     OpenCL-backend capture asks for the opposite: no --disable-opencl, and the
     preference on, so dt_opencl_init() probes the installed device. */
  args[n++] = "--conf"; args[n++] = allow_opencl ? "opencl=TRUE" : "opencl=FALSE";
  if(!allow_opencl) args[n++] = "--disable-opencl";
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

/* Drop a cached develop so the next param edit reloads the XMP history. */
int dtb_apply_xmp_ex(int32_t id, const char *xmp_path, int history_only)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  if(!xmp_path || !g_file_test(xmp_path, G_FILE_TEST_EXISTS))
  {
    snprintf(g_err, sizeof g_err, "xmp missing: %s", xmp_path ? xmp_path : "(null)");
    return -1;
  }
  if(g_dev_open && g_dev_id == id) dev_close();
  dt_image_t *im = dt_image_cache_get(id, 'w');
  if(!im) return fail("image cache miss");
  gboolean bad = dt_exif_xmp_read(im, xmp_path, history_only ? TRUE : FALSE);
  dt_image_cache_write_release(im, DT_IMAGE_CACHE_RELAXED);
  if(bad)
  {
    snprintf(g_err, sizeof g_err, "xmp read failed: %s", xmp_path);
    return -1;
  }
  return 0;
}

int dtb_apply_xmp(int32_t id, const char *xmp_path)
{
  return dtb_apply_xmp_ex(id, xmp_path, 0);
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

/* P1-03 patch: resolve "a[i][j].x" names. darktable's get_f/get_p only know index 0;
   zero every index, look up that field, then add idx * stride (stride = size of the
   sub-array reached by the prefix up to that bracket, indices zeroed). */
static int parse_indexed(const char *name, char *zeroed, size_t zn, int *idx, size_t *prefix_end, int max)
{
  int n = 0;
  size_t o = 0;
  for(const char *p = name; *p && o + 2 < zn;)
  {
    if(*p == '[')
    {
      if(n >= max) return -1;
      idx[n] = atoi(p + 1);
      while(*p && *p != ']') p++;
      if(*p == ']') p++;
      zeroed[o++] = '[';
      zeroed[o++] = '0';
      zeroed[o++] = ']';
      prefix_end[n] = o;
      n++;
    }
    else zeroed[o++] = *p++;
  }
  zeroed[o] = 0;
  return n;
}

static int resolve_indexed(dt_iop_module_t *mod, const char *name, dt_introspection_field_t **fout, size_t *off)
{
  char z[128];
  int idx[4];
  size_t pe[4];
  int n = parse_indexed(name, z, sizeof z, idx, pe, 4);
  if(n <= 0 || !mod->get_f) return -1;
  dt_introspection_field_t *f = mod->get_f(z);
  if(!f) return -1;
  size_t o = 0;
  for(int i = 0; i < n; i++)
  {
    char pre[128];
    memcpy(pre, z, pe[i]);
    pre[pe[i]] = 0;
    dt_introspection_field_t *pf = mod->get_f(pre);
    if(!pf) return -1;
    o += (size_t)idx[i] * pf->header.size;
  }
  *fout = f;
  *off = o;
  return 0;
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
    /* P4-15: the RAW-side modules declare their levels and enums as uint16_t /
       uint8_t / unsigned int (rawprepare.c:52-55, temperature.c:68), which the
       P1-03 setter rejected. Store by the field's own declared width, so a
       request the module's range does not admit is still visible as the clamp
       the commit performs rather than as a harness error. */
    case DT_INTROSPECTION_TYPE_USHORT:
      if(f->header.size != sizeof(unsigned short)) return -1;
      *(unsigned short *)p = (unsigned short)fmin(fmax(value, 0.0), 65535.0);
      return 0;
    case DT_INTROSPECTION_TYPE_UINT8:
      if(f->header.size != sizeof(uint8_t)) return -1;
      *(uint8_t *)p = (uint8_t)fmin(fmax(value, 0.0), 255.0);
      return 0;
    case DT_INTROSPECTION_TYPE_UINT:
      if(f->header.size != sizeof(unsigned int)) return -1;
      *(unsigned int *)p = (unsigned int)fmin(fmax(value, 0.0), (double)UINT_MAX);
      return 0;
    case DT_INTROSPECTION_TYPE_SHORT:
      if(f->header.size != sizeof(short)) return -1;
      *(short *)p = (short)fmin(fmax(value, (double)SHRT_MIN), (double)SHRT_MAX);
      return 0;
    case DT_INTROSPECTION_TYPE_INT8:
      if(f->header.size != sizeof(int8_t)) return -1;
      *(int8_t *)p = (int8_t)fmin(fmax(value, (double)INT8_MIN), (double)INT8_MAX);
      return 0;
    case DT_INTROSPECTION_TYPE_LONG:
      if(f->header.size != sizeof(long)) return -1;
      *(long *)p = (long)value;
      return 0;
    case DT_INTROSPECTION_TYPE_ULONG:
      if(f->header.size != sizeof(unsigned long)) return -1;
      *(unsigned long *)p = (unsigned long)fmax(value, 0.0);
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
    case DT_INTROSPECTION_TYPE_USHORT:
      if(f->header.size != sizeof(unsigned short)) return -1;
      *out = *(const unsigned short *)p;
      return 0;
    case DT_INTROSPECTION_TYPE_UINT8:
      if(f->header.size != sizeof(uint8_t)) return -1;
      *out = *(const uint8_t *)p;
      return 0;
    case DT_INTROSPECTION_TYPE_UINT:
      if(f->header.size != sizeof(unsigned int)) return -1;
      *out = *(const unsigned int *)p;
      return 0;
    case DT_INTROSPECTION_TYPE_SHORT:
      if(f->header.size != sizeof(short)) return -1;
      *out = *(const short *)p;
      return 0;
    case DT_INTROSPECTION_TYPE_INT8:
      if(f->header.size != sizeof(int8_t)) return -1;
      *out = *(const int8_t *)p;
      return 0;
    case DT_INTROSPECTION_TYPE_LONG:
      if(f->header.size != sizeof(long)) return -1;
      *out = *(const long *)p;
      return 0;
    case DT_INTROSPECTION_TYPE_ULONG:
      if(f->header.size != sizeof(unsigned long)) return -1;
      *out = *(const unsigned long *)p;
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
  dt_introspection_field_t *f = NULL;
  size_t extra = 0;
  if(strchr(field, '[')) { if(resolve_indexed(h->module, field, &f, &extra)) f = NULL; }
  else f = find_field(h->module, field);
  if(!f)
  {
    snprintf(g_err, sizeof g_err, "unknown field %s.%s", module, field);
    return -1;
  }
  void *slot = (uint8_t *)field_ptr(h->module, h->params, f) + extra;
  if(write)
  {
    if(store_number(slot, f, value))
    {
      snprintf(g_err, sizeof g_err, "field %s.%s is not numeric", module, field);
      return -1;
    }
    if(h->module->params && h->module->params != h->params)
    {
      void *mirror = (uint8_t *)field_ptr(h->module, h->module->params, f) + extra;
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


/* ---- P1-08 additions ---------------------------------------------------- */

/* Profile info (as darktable builds it for the pipe work profile list):
   out[0..15] matrix_in, [16..31] matrix_out, [32..47] matrix_in_transposed,
   [48..63] matrix_out_transposed, [64] nonlinearlut, [65] lutsize, [66] grey,
   [67..72] primaries rx,ry,gx,gy,bx,by, [73..74] whitepoint x,y. n >= 75.
   Needs an open develop (call dtb_set_param / dtb_load first for id). */
DTB_API int dtb_profile_info(int32_t id, int type, float *out, int n)
{
  if(n < 75) return fail("buffer too small");
  if(ensure_dev(id)) return -1;
  /* colorin registers the work profile with DT_INTENT_PERCEPTUAL */
  dt_iop_order_iccprofile_info_t *p
      = dt_ioppr_add_profile_info_to_list(&g_dev, (dt_colorspaces_color_profile_type_t)type, "", DT_INTENT_PERCEPTUAL);
  if(!p) return fail("profile not available");
  for(int i = 0; i < 4; i++)
    for(int j = 0; j < 4; j++)
    {
      out[i * 4 + j] = p->matrix_in[i][j];
      out[16 + i * 4 + j] = p->matrix_out[i][j];
      out[32 + i * 4 + j] = p->matrix_in_transposed[i][j];
      out[48 + i * 4 + j] = p->matrix_out_transposed[i][j];
    }
  out[64] = (float)p->nonlinearlut;
  out[65] = (float)p->lutsize;
  out[66] = p->grey;
  for(int i = 0; i < 3; i++) { out[67 + 2 * i] = p->primaries[i][0]; out[68 + 2 * i] = p->primaries[i][1]; }
  out[73] = p->whitepoint[0];
  out[74] = p->whitepoint[1];
  return 0;
}

/* Run the module's commit_params on the current active history params with a
   scratch piece, copy piece->data (nbytes) out. extra[0]=image exif_exposure_bias,
   extra[1]=exif_highlight_preservation, extra[2]=iop_order, extra[3]=input cs, extra[4]=output cs. */
DTB_API int dtb_commit_dump(int32_t id, const char *module, uint8_t *out, int nbytes, float *extra, float *luts, int lut_n)
{
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *h = active_hist(module, &count);
  if(!h || !h->module) return fail("module not in history");
  dt_iop_module_t *m = h->module;
  dt_dev_pixelpipe_t *pipe = calloc(1, sizeof(dt_dev_pixelpipe_t));
  dt_dev_pixelpipe_iop_t *piece = calloc(1, sizeof(dt_dev_pixelpipe_iop_t));
  piece->module = m;
  piece->pipe = pipe;
  piece->data = NULL;
  if(m->init_pipe) m->init_pipe(m, pipe, piece);
  if(!piece->data) { free(piece); free(pipe); return fail("no piece data"); }
  const int ok = (m->commit_params != NULL);
  if(ok) m->commit_params(m, h->params, pipe, piece);
  memcpy(out, piece->data, nbytes);
  if(luts && lut_n > 0)
  { /* colorequal-style data: first three members are float* LUTs */
    float **pp = (float **)piece->data;
    for(int k = 0; k < 3; k++) memcpy(luts + (size_t)k * lut_n, pp[k], sizeof(float) * lut_n);
  }
  if(extra)
  {
    extra[0] = g_dev.image_storage.exif_exposure_bias;
    extra[1] = g_dev.image_storage.exif_highlight_preservation;
    extra[2] = (float)m->iop_order;
    extra[3] = m->input_colorspace ? (float)m->input_colorspace(m, NULL, NULL) : -1.f;
    extra[4] = m->output_colorspace ? (float)m->output_colorspace(m, NULL, NULL) : -1.f;
  }
  if(m->cleanup_pipe) m->cleanup_pipe(m, pipe, piece);
  free(piece);
  free(pipe);
  return ok ? 0 : fail("no commit_params");
}

/* Test hook (P1-08): override the image's exif_exposure_bias / exif_highlight_preservation in the image cache
   (library DB of the private config dir only; the source file is never touched) and in the open develop. */
DTB_API int dtb_set_exif_bias(int32_t id, float bias, float hilite)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *img = dt_image_cache_get(id, 'w');
  if(!img) return fail("image cache get failed");
  img->exif_exposure_bias = bias;
  img->exif_highlight_preservation = hilite;
  dt_image_cache_write_release(img, DT_IMAGE_CACHE_RELAXED);
  g_dev.image_storage.exif_exposure_bias = bias;
  g_dev.image_storage.exif_highlight_preservation = hilite;
  return 0;
}

/* ---- P4-04: run one module's CPU process() on a caller-supplied buffer ---- */
/* The pipe/piece built here is the minimum a CPU process() reads: the work
   profile (colourin's type_work, which is what the export pipe installs),
   the optional output profile, the piece flags/colors and the two ROIs.
   piece->buf_in/out describe the whole buffer at scale 1, as in a real pipe. */
DTB_API int dtb_process_direct(int32_t id, const char *module, const float *in_ptr, int w, int h,
                               int x, int y, float scale, float iscale, int buf_w, int buf_h,
                               int work_profile_type, int out_profile_type, int fast_pipe,
                               float *out_ptr)
{
  if(!module || !in_ptr || !out_ptr) return fail("null buffer");
  if(w <= 0 || h <= 0) return fail("empty buffer");
  if(buf_w <= 0 || buf_h <= 0) return fail("empty full buffer");
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *hist = active_hist(module, &count);
  if(!hist || !hist->module) return fail("module not in history");
  dt_iop_module_t *m = hist->module;
  if(!m->process_plain) return fail("no process_plain");

  dt_dev_pixelpipe_t *pipe = calloc(1, sizeof(dt_dev_pixelpipe_t));
  dt_dev_pixelpipe_iop_t *piece = calloc(1, sizeof(dt_dev_pixelpipe_iop_t));
  pipe->type = DT_DEV_PIXELPIPE_FULL | (fast_pipe ? DT_DEV_PIXELPIPE_FAST : 0);
  /* work profile: -1 = the export pipe's own (colourin type_work), -2 = none at
     all (the dossier's profileless cases), >= 0 = that darktable profile. */
  if(work_profile_type >= 0)
    pipe->work_profile_info = dt_ioppr_add_profile_info_to_list(
        &g_dev, (dt_colorspaces_color_profile_type_t)work_profile_type, "", DT_INTENT_PERCEPTUAL);
  if(!pipe->work_profile_info && work_profile_type != -2)
  {
    dt_colorspaces_color_profile_type_t wt = DT_COLORSPACE_NONE;
    const char *wf = NULL;
    dt_ioppr_get_work_profile_type(&g_dev, &wt, &wf);
    if(wt != DT_COLORSPACE_NONE && wf)
      pipe->work_profile_info = dt_ioppr_add_profile_info_to_list(&g_dev, wt, wf, DT_INTENT_PERCEPTUAL);
  }
  if(!pipe->work_profile_info && work_profile_type != -2)
    pipe->work_profile_info =
        dt_ioppr_add_profile_info_to_list(&g_dev, DT_COLORSPACE_LIN_REC2020, "", DT_INTENT_PERCEPTUAL);
  if(!pipe->work_profile_info && work_profile_type != -2)
  {
    free(piece);
    free(pipe);
    return fail("no work profile");
  }
  if(out_profile_type >= 0)
    pipe->output_profile_info = dt_ioppr_add_profile_info_to_list(
        &g_dev, (dt_colorspaces_color_profile_type_t)out_profile_type, "", DT_INTENT_PERCEPTUAL);
  piece->module = m;
  piece->pipe = pipe;
  piece->enabled = TRUE;
  piece->colors = 4;
  piece->iscale = iscale;
  piece->iwidth = buf_w;
  piece->iheight = buf_h;
  piece->dsc_in.channels = piece->dsc_out.channels = 4;
  piece->buf_in.x = piece->buf_out.x = 0;
  piece->buf_in.y = piece->buf_out.y = 0;
  piece->buf_in.width = piece->buf_out.width = buf_w;
  piece->buf_in.height = piece->buf_out.height = buf_h;
  piece->buf_in.scale = piece->buf_out.scale = 1.0f;

  if(m->init_pipe) m->init_pipe(m, pipe, piece);
  if(!piece->data) { free(piece); free(pipe); return fail("no piece data"); }
  if(m->commit_params) m->commit_params(m, hist->params, pipe, piece);

  dt_iop_roi_t roi_in = { x, y, w, h, scale };
  dt_iop_roi_t roi_out = roi_in;
  m->process_plain(m, piece, in_ptr, out_ptr, &roi_in, &roi_out);

  if(m->cleanup_pipe) m->cleanup_pipe(m, pipe, piece);
  free(piece);
  free(pipe);
  return 0;
}

/* ================= P4-15: RAW-side capture ================= */

#include "common/colorspaces.h"
#include "common/dng_opcode.h"
#include "common/mipmap_cache.h"
#include "develop/imageop_math.h"
#include "develop/pixelpipe_hb.h"

/* A fresh live address per capture, stashed in the pipe's profile-info pointer,
   which is hashed into the piece hash. darktable's file-static render caches
   (opposed.c's img_opphash & co) can then never serve one case the previous
   case's chrominance. Never freed: the address has to stay unique. Slot >= 0
   reuses a saved address, which is how the dossier's warm-cache repeat is
   driven. */
static void *g_salt[256];
static int g_salt_n = 0;
static void *salt_for(int slot)
{
  if(slot < 0)
  {
    void *p = malloc(64);
    return p;
  }
  if(slot < 256 && g_salt[slot]) return g_salt[slot];
  void *p = malloc(64);
  if(slot < 256) g_salt[slot] = p;
  g_salt_n++;
  return p;
}

static void desc_from_dsc(const dt_iop_buffer_dsc_t *dsc, dtb_desc_t *d)
{
  memset(d, 0, sizeof *d);
  d->channels = dsc->channels;
  d->datatype = dsc->datatype == TYPE_UINT16 ? 1 : 0;
  d->filters = dsc->filters;
  d->cst = (int)dsc->cst;
  for(int i = 0; i < 4; i++)
  {
    d->processed_maximum[i] = dsc->processed_maximum[i];
    d->temperature_coeffs[i] = dsc->temperature.coeffs[i];
  }
  d->temperature_enabled = dsc->temperature.enabled;
  d->raw_black_level = dsc->rawprepare.raw_black_level;
  d->raw_white_point = dsc->rawprepare.raw_white_point;
  for(int j = 0; j < 6; j++)
    for(int i = 0; i < 6; i++) d->xtrans[j * 6 + i] = dsc->xtrans[j][i];
}

static void dsc_from_cfg(const dtb_direct_in_t *c, dt_iop_buffer_dsc_t *dsc)
{
  memset(dsc, 0, sizeof *dsc);
  dsc->channels = c->in_channels;
  dsc->datatype = c->in_datatype == 1 ? TYPE_UINT16 : TYPE_FLOAT;
  dsc->filters = c->filters;
  dsc->cst = (dt_iop_colorspace_type_t)c->in_cst;
  for(int i = 0; i < 4; i++)
  {
    dsc->processed_maximum[i] = c->processed_maximum[i];
    dsc->temperature.coeffs[i] = c->temperature_coeffs[i];
  }
  dsc->temperature.enabled = c->temperature_enabled;
  dsc->rawprepare.raw_black_level = (uint16_t)c->raw_black_level;
  dsc->rawprepare.raw_white_point = (uint16_t)c->raw_white_point;
  for(int j = 0; j < 6; j++)
    for(int i = 0; i < 6; i++) dsc->xtrans[j][i] = c->xtrans[j * 6 + i];
}

/* ---- raw taps with the true bpp of the pipe's own format ---- */
static struct
{
  void *out;
  size_t cap, bytes;
  int w, h, err;
  dtb_desc_t desc;
} g_raw;

static int fr_levels(dt_imageio_module_data_t *d) { (void)d; return IMAGEIO_RGB | IMAGEIO_FLOAT; }
static int fr_bpp(dt_imageio_module_data_t *d) { (void)d; return 8 * (int)sizeof(float); }
static int fr_write(dt_imageio_module_data_t *d, const char *fn, const void *in,
                    dt_colorspaces_color_profile_type_t ot, const char *of, void *exif, int el,
                    dt_imgid_t id, int n, int t, struct dt_dev_pixelpipe_t *p, const gboolean em)
{
  (void)fn; (void)ot; (void)of; (void)exif; (void)el; (void)id; (void)n; (void)t; (void)em;
  const dt_iop_buffer_dsc_t *dsc = (p && p->dsc.channels) ? &p->dsc : &p->image.buf_dsc;
  const size_t bpp = dt_iop_buffer_dsc_to_bpp(dsc);
  g_raw.w = d->width;
  g_raw.h = d->height;
  g_raw.bytes = bpp * (size_t)d->width * (size_t)d->height;
  if(!g_raw.out || g_raw.cap < g_raw.bytes)
  {
    g_raw.err = 2;
    return 1;
  }
  memcpy(g_raw.out, in, g_raw.bytes);
  desc_from_dsc(dsc, &g_raw.desc);
  g_raw.desc.width = d->width;
  g_raw.desc.height = d->height;
  g_raw.err = 0;
  return 0;
}

int dtb_render_raw(int32_t id, int32_t max_w, int32_t max_h, const char *filter,
                   void *out_ptr, size_t out_cap, dtb_desc_t *desc,
                   int32_t *out_w, int32_t *out_h, size_t *out_bytes)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  if(g_dev_open && g_dev_id == id) dt_dev_write_history(&g_dev);

  const int full = (max_w <= 0 && max_h <= 0);
  g_raw.out = out_ptr;
  g_raw.cap = out_cap;
  g_raw.w = g_raw.h = 0;
  g_raw.bytes = 0;
  g_raw.err = 1;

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
  fmt.bpp = fr_bpp;
  fmt.levels = fr_levels;
  fmt.flags = f_flags;
  fmt.write_image = fr_write;

  dt_imageio_module_data_t *fd = fmt.get_params(&fmt);
  fd->max_width = max_w > 0 ? max_w : 0;
  fd->max_height = max_h > 0 ? max_h : 0;
  dt_export_metadata_t md;
  md.flags = dt_lib_export_metadata_default_flags();
  md.list = NULL;

  const char *use_filter = (filter && filter[0]) ? filter : NULL;
  const gboolean bad = dt_imageio_export_with_flags(
      id, "dtbridge.raw", &fmt, fd, TRUE, FALSE, full ? TRUE : FALSE, FALSE, FALSE, 1.0, FALSE,
      use_filter, FALSE, FALSE, DT_COLORSPACE_LIN_REC2020, NULL, DT_INTENT_RELATIVE_COLORIMETRIC,
      NULL, NULL, 1, 1, &md, -1);
  fmt.free_params(&fmt, fd);

  if(out_w) *out_w = g_raw.w;
  if(out_h) *out_h = g_raw.h;
  if(out_bytes) *out_bytes = g_raw.bytes;
  if(desc) *desc = g_raw.desc;
  if(g_raw.err == 2)
  {
    snprintf(g_err, sizeof g_err, "raw tap buffer too small: need %zu bytes for %dx%d",
             g_raw.bytes, g_raw.w, g_raw.h);
    return -2;
  }
  if(bad || g_raw.err != 0 || g_raw.w <= 0)
  {
    snprintf(g_err, sizeof g_err, "raw tap failed (dt=%d ctx=%d %dx%d)", bad ? 1 : 0, g_raw.err,
             g_raw.w, g_raw.h);
    return -1;
  }
  return 0;
}

int dtb_raw_mipmap(int32_t id, void *out_ptr, size_t out_cap, dtb_desc_t *desc,
                   int32_t *out_w, int32_t *out_h, size_t *out_bytes)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  dt_mipmap_buffer_t buf;
  dt_mipmap_cache_get(&buf, id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
  int rc = 0;
  const dt_image_t *img = dt_image_cache_get(id, 'r');
  if(!buf.buf || !img)
    rc = fail("mipmap buffer unavailable");
  else
  {
    const dt_iop_buffer_dsc_t *dsc = &img->buf_dsc;
    const size_t bpp = dt_iop_buffer_dsc_to_bpp(dsc);
    const size_t n = bpp * (size_t)buf.width * (size_t)buf.height;
    if(out_cap < n) { rc = -2; snprintf(g_err, sizeof g_err, "mipmap needs %zu bytes", n); }
    else
    {
      memcpy(out_ptr, buf.buf, n);
      if(desc)
      {
        desc_from_dsc(dsc, desc);
        desc->width = buf.width;
        desc->height = buf.height;
      }
      if(out_w) *out_w = buf.width;
      if(out_h) *out_h = buf.height;
      if(out_bytes) *out_bytes = n;
    }
  }
  if(img) dt_image_cache_read_release(img);
  dt_mipmap_cache_release(&buf);
  return rc;
}

/* ---- direct process with an explicit input descriptor ---- */
/* P4-15: the RAW-side modules init_pipe() their piece data with a bare malloc
   (colorin.c:1583, temperature.c:734, highlights.c:1106, demosaic.c:1462) and only
   write some members in commit_params(). Every fixture hex-dumps that buffer, so
   the unvisited bytes would otherwise be whatever the allocator last held - which
   made two cold captures of the same case differ. Zeroing it first makes the dump
   a function of the case alone, and lets a field commit_params never touches show
   up as zero instead of as noise. rawprepare's own init_pipe uses calloc already. */
static void zero_piece_data(dt_dev_pixelpipe_iop_t *piece)
{
  size_t n = 0;
  if(piece->module && piece->module->so && piece->module->so->op)
  {
    const char *op = piece->module->so->op;
    if(!strcmp(op, "rawprepare")) n = 88;
    else if(!strcmp(op, "temperature")) n = 20;
    else if(!strcmp(op, "highlights")) n = 48;
    else if(!strcmp(op, "demosaic")) n = 152;
    else if(!strcmp(op, "colorin")) n = 787748;
  }
  if(n && piece->data) memset(piece->data, 0, n);
}

static int setup_direct(int32_t id, const char *module, const dtb_direct_in_t *cfg,
                        dt_dev_pixelpipe_t **pipe_out, dt_dev_pixelpipe_iop_t **piece_out,
                        dt_iop_module_t **mod_out)
{
  if(!module || !cfg) return fail("null argument");
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *hist = active_hist(module, &count);
  if(!hist || !hist->module) return fail("module not in history");
  dt_iop_module_t *m = hist->module;
  if(!m->process_plain) return fail("no process_plain");

  dt_dev_pixelpipe_t *pipe = calloc(1, sizeof(dt_dev_pixelpipe_t));
  dt_dev_pixelpipe_iop_t *piece = calloc(1, sizeof(dt_dev_pixelpipe_iop_t));
  pipe->type = cfg->pipe == 1 ? DT_DEV_PIXELPIPE_PREVIEW : DT_DEV_PIXELPIPE_FULL;
  if(cfg->fast_pipe || cfg->pipe == 2) pipe->type |= DT_DEV_PIXELPIPE_FAST;
  pipe->image = g_dev.image_storage;
  /* the modules' output_format/default_colorspace helpers consult the iop order
     list, so the scratch pipe gets the develop's own list. */
  pipe->iop_order_list = g_dev.iop_order_list;
  /* the piece hash includes these profile pointers, so a per-capture identity
     keeps darktable's file-static render caches from leaking across cases. */
  pipe->input_profile_info = salt_for(cfg->salt_slot);
  if(cfg->work_profile >= 0)
    pipe->work_profile_info = dt_ioppr_add_profile_info_to_list(
        &g_dev, (dt_colorspaces_color_profile_type_t)cfg->work_profile, "", DT_INTENT_PERCEPTUAL);
  if(!pipe->work_profile_info && cfg->work_profile != -2)
    pipe->work_profile_info =
        dt_ioppr_add_profile_info_to_list(&g_dev, DT_COLORSPACE_LIN_REC2020, "", DT_INTENT_PERCEPTUAL);
  if(cfg->out_profile >= 0)
    pipe->output_profile_info = dt_ioppr_add_profile_info_to_list(
        &g_dev, (dt_colorspaces_color_profile_type_t)cfg->out_profile, "", DT_INTENT_PERCEPTUAL);

  dt_iop_buffer_dsc_t dsc;
  dsc_from_cfg(cfg, &dsc);
  pipe->dsc = dsc;

  piece->module = m;
  piece->pipe = pipe;
  piece->enabled = TRUE;
  piece->colors = cfg->in_channels == 1 ? 1 : 4;
  piece->iscale = cfg->iscale;
  piece->iwidth = cfg->buf_w;
  piece->iheight = cfg->buf_h;
  piece->dsc_in = piece->dsc_out = dsc;
  piece->buf_in.x = piece->buf_out.x = 0;
  piece->buf_in.y = piece->buf_out.y = 0;
  piece->buf_in.width = piece->buf_out.width = cfg->buf_w;
  piece->buf_in.height = piece->buf_out.height = cfg->buf_h;
  piece->buf_in.scale = piece->buf_out.scale = 1.0f;

  if(m->init_pipe) m->init_pipe(m, pipe, piece);
  if(!piece->data)
  {
    free(piece);
    free(pipe);
    return fail("no piece data");
  }
  zero_piece_data(piece);
  if(m->commit_params) m->commit_params(m, hist->params, pipe, piece);
  /* the input descriptor must survive commit (rawprepare/highlights mutate pipe->dsc
     only in process()), so re-assert it before the CFA prep reads it. */
  pipe->dsc = dsc;
  piece->dsc_in = dsc;
  m->output_format(m, pipe, piece, &piece->dsc_out);
  *pipe_out = pipe;
  *piece_out = piece;
  *mod_out = m;
  return 0;
}

static void finish_direct(dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece,
                          dt_iop_module_t *m, dtb_desc_t *out_desc)
{
  if(out_desc) desc_from_dsc(&pipe->dsc, out_desc);
  if(m->cleanup_pipe) m->cleanup_pipe(m, pipe, piece);
  free(piece);
  free(pipe);
}

int dtb_process_direct_ex(int32_t id, const char *module, const void *in_ptr,
                          const dtb_direct_in_t *cfg, void *out_ptr, size_t out_cap,
                          dtb_desc_t *in_desc, dtb_desc_t *out_desc, int *roi_out_io)
{
  if(!in_ptr || !out_ptr) return fail("null buffer");
  if(cfg->w <= 0 || cfg->h <= 0) return fail("empty buffer");
  if(cfg->buf_w <= 0 || cfg->buf_h <= 0) return fail("empty full buffer");
  dt_dev_pixelpipe_t *pipe = NULL;
  dt_dev_pixelpipe_iop_t *piece = NULL;
  dt_iop_module_t *m = NULL;
  if(setup_direct(id, module, cfg, &pipe, &piece, &m)) return -1;
  const size_t out_ch = (size_t)piece->dsc_out.channels;
  const size_t need = (size_t)cfg->w * cfg->h * (out_ch ? out_ch : 1) * sizeof(float);
  if(out_cap < need)
  {
    finish_direct(pipe, piece, m, NULL);
    snprintf(g_err, sizeof g_err, "direct out too small: need %zu", need);
    return -2;
  }
  if(in_desc) desc_from_dsc(&piece->dsc_in, in_desc);
  dt_iop_roi_t roi_in = { cfg->x, cfg->y, cfg->w, cfg->h, cfg->scale };
  dt_iop_roi_t roi_out = roi_in;
  /* exactly what _dev_pixelpipe_process_rec does before a module runs:
     derive_roi 1 = modify_roi_in from the requested output,
     derive_roi 2 = modify_roi_out from the supplied input (a cropping module). */
  piece->buf_in.scale = cfg->scale;
  piece->buf_out.scale = cfg->scale;
  if(cfg->derive_roi == 1) m->modify_roi_in(m, piece, &roi_out, &roi_in);
  if(cfg->derive_roi == 2) m->modify_roi_out(m, piece, &roi_out, &roi_in);
  piece->processed_roi_in = roi_in;
  piece->processed_roi_out = roi_out;
  dt_dev_prepare_piece_cfa(piece, &roi_in);
  m->process_plain(m, piece, in_ptr, out_ptr, &roi_in, &roi_out);
  if(out_desc)
  {
    desc_from_dsc(&pipe->dsc, out_desc);
    out_desc->width = roi_out.width;
    out_desc->height = roi_out.height;
  }
  if(roi_out_io)
  {
    roi_out_io[0] = roi_in.x; roi_out_io[1] = roi_in.y;
    roi_out_io[2] = roi_in.width; roi_out_io[3] = roi_in.height;
    roi_out_io[4] = (int)*(int32_t *)&roi_in.scale;
    roi_out_io[5] = roi_out.x; roi_out_io[6] = roi_out.y;
    roi_out_io[7] = roi_out.width; roi_out_io[8] = roi_out.height;
    roi_out_io[9] = (int)*(int32_t *)&roi_out.scale;
  }
  finish_direct(pipe, piece, m, NULL);
  return 0;
}

int dtb_commit_dump_ex(int32_t id, const char *module, uint8_t *out, int nbytes, float *extra,
                       const dtb_direct_in_t *cfg)
{
  dt_dev_pixelpipe_t *pipe = NULL;
  dt_dev_pixelpipe_iop_t *piece = NULL;
  dt_iop_module_t *m = NULL;
  if(setup_direct(id, module, cfg, &pipe, &piece, &m)) return -1;
  /* P4-22: a live pipe runs modify_roi_in() after commit_params and before the
     module's process(); it is that call which stores toneequal's radius. With
     derive_roi set the dump therefore presents the piece exactly as process()
     would find it, instead of the calloc'd radius of 0 commit_params leaves. */
  if(cfg->derive_roi == 1 && m->modify_roi_in)
  {
    dt_iop_roi_t roi_out = { cfg->x, cfg->y, cfg->w, cfg->h, cfg->scale };
    dt_iop_roi_t roi_in = roi_out;
    piece->buf_in.scale = cfg->scale;
    piece->buf_out.scale = cfg->scale;
    m->modify_roi_in(m, piece, &roi_out, &roi_in);
  }
  memcpy(out, piece->data, nbytes);
  if(extra)
  {
    extra[0] = g_dev.image_storage.exif_exposure_bias;
    extra[1] = g_dev.image_storage.exif_highlight_preservation;
    extra[2] = (float)m->iop_order;
    extra[3] = m->input_colorspace ? (float)m->input_colorspace(m, pipe, piece) : -1.f;
    extra[4] = m->output_colorspace ? (float)m->output_colorspace(m, pipe, piece) : -1.f;
    extra[5] = piece->enabled ? 1.f : 0.f;
    extra[6] = piece->process_cl_ready ? 1.f : 0.f;
    extra[7] = (float)piece->colors;
  }
  finish_direct(pipe, piece, m, NULL);
  return 0;
}

/* ---- synthetic DNG gain maps ---- */
int dtb_set_gainmaps(int32_t id, int n, int sensor_w, int sensor_h, int pts_h, int pts_v,
                     double spacing_h, double spacing_v, double origin_h, double origin_v,
                     const float *values, int variant)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *image = dt_image_cache_get(id, 'w');
  if(!image) return fail("image cache miss");
  g_list_free_full(image->dng_gain_maps, g_free);
  image->dng_gain_maps = NULL;
  if(sensor_w > 0 && sensor_h > 0)
  {
    image->width = image->p_width = sensor_w;
    image->height = image->p_height = sensor_h;
    g_dev.image_storage.width = g_dev.image_storage.p_width = sensor_w;
    g_dev.image_storage.height = g_dev.image_storage.p_height = sensor_h;
  }
  const int phases[4][2] = { { 0, 0 }, { 0, 1 }, { 1, 0 }, { 1, 1 } };
  for(int f = 0; f < n; f++)
  {
    const size_t cnt = (size_t)pts_h * pts_v;
    dt_dng_gain_map_t *gm = g_malloc0(sizeof(dt_dng_gain_map_t) + cnt * sizeof(float));
    gm->top = phases[f][0];
    gm->left = phases[f][1];
    gm->bottom = sensor_h;
    gm->right = sensor_w;
    gm->plane = 0;
    gm->planes = 1;
    gm->row_pitch = 2;
    gm->col_pitch = 2;
    gm->map_points_v = pts_v;
    gm->map_points_h = pts_h;
    gm->map_spacing_v = spacing_v;
    gm->map_spacing_h = spacing_h;
    gm->map_origin_v = origin_v;
    gm->map_origin_h = origin_h;
    gm->map_planes = 1;
    for(size_t i = 0; i < cnt; i++) gm->map_gain[i] = values[(size_t)f * cnt + i];
    /* rejected-metadata variants, one field each */
    switch(variant)
    {
      case 2: gm->row_pitch = 1; break;                 /* wrong pitch */
      case 3: gm->right = sensor_w - 1; break;          /* wrong right edge */
      case 4: gm->map_spacing_h = spacing_h * 2.0; break; /* different spacing */
      case 5: gm->map_points_h = gm->map_points_v = 1; gm->map_spacing_h = 1.0;
              gm->map_spacing_v = 1.0; break;           /* 1x1 no-op grid */
      case 6: gm->top = gm->left = 0; break;            /* duplicate phase */
      default: break;
    }
    image->dng_gain_maps = g_list_append(image->dng_gain_maps, gm);
  }
  g_dev.image_storage.dng_gain_maps = image->dng_gain_maps;
  dt_image_cache_write_release(image, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

int dtb_set_filters(int32_t id, unsigned int filters, const unsigned char *xtrans36)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *image = dt_image_cache_get(id, 'w');
  if(!image) return fail("image cache miss");
  for(int k = 0; k < 2; k++)
  {
    dt_image_t *im = k == 0 ? image : &g_dev.image_storage;
    im->buf_dsc.filters = filters;
    if(xtrans36)
      for(int j = 0; j < 6; j++)
        for(int i = 0; i < 6; i++) im->buf_dsc.xtrans[j][i] = xtrans36[j * 6 + i];
    if(filters) im->flags |= DT_IMAGE_RAW;
  }
  dt_image_cache_write_release(image, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

int dtb_set_wb(int32_t id, double c0, double c1, double c2, double c3)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *image = dt_image_cache_get(id, 'w');
  if(!image) return fail("image cache miss");
  image->wb_coeffs[0] = (float)c0;
  image->wb_coeffs[1] = (float)c1;
  image->wb_coeffs[2] = (float)c2;
  image->wb_coeffs[3] = (float)c3;
  for(int i = 0; i < 4; i++) g_dev.image_storage.wb_coeffs[i] = image->wb_coeffs[i];
  dt_image_cache_write_release(image, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

int dtb_set_camera(int32_t id, const char *maker, const char *model)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *image = dt_image_cache_get(id, 'w');
  if(!image) return fail("image cache miss");
  g_strlcpy(image->camera_maker, maker ? maker : "", sizeof image->camera_maker);
  g_strlcpy(image->camera_model, model ? model : "", sizeof image->camera_model);
  g_snprintf(image->camera_makermodel, sizeof image->camera_makermodel, "%s %s",
             image->camera_maker, image->camera_model);
  memcpy(&g_dev.image_storage.camera_maker, image->camera_maker, sizeof image->camera_maker);
  memcpy(&g_dev.image_storage.camera_model, image->camera_model, sizeof image->camera_model);
  memcpy(&g_dev.image_storage.camera_makermodel, image->camera_makermodel,
         sizeof image->camera_makermodel);
  dt_image_cache_write_release(image, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

int dtb_set_late(int32_t id, int late, const double *d65, const double *as_shot)
{
  if(ensure_dev(id)) return -1;
  dt_dev_chroma_t *chr = &g_dev.chroma;
  chr->late_correction = late ? TRUE : FALSE;
  for(int k = 0; k < 4; k++)
  {
    if(d65) chr->D65coeffs[k] = d65[k];
    if(as_shot) chr->as_shot[k] = as_shot[k];
  }
  return 0;
}

int dtb_chroma(int32_t id, double *out, int n)
{
  if(n < 13) return fail("chroma buffer too small");
  if(ensure_dev(id)) return -1;
  dt_dev_chroma_t *chr = &g_dev.chroma;
  for(int k = 0; k < 4; k++)
  {
    out[k] = chr->wb_coeffs[k];
    out[4 + k] = chr->D65coeffs[k];
    out[8 + k] = chr->as_shot[k];
  }
  out[12] = chr->late_correction ? 1.0 : 0.0;
  return 0;
}

int dtb_image_raw_info(int32_t id, float *out, int n)
{
  if(n < 81) return fail("raw info buffer too small");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  const dt_image_t *im = dt_image_cache_get(id, 'r');
  if(!im) return fail("image cache miss");
  memset(out, 0, sizeof(float) * n);
  out[0] = (float)im->buf_dsc.filters;
  for(int j = 0; j < 6; j++)
    for(int i = 0; i < 6; i++) out[1 + j * 6 + i] = (float)im->buf_dsc.xtrans[j][i];
  for(int k = 0; k < 4; k++) out[37 + k] = (float)im->raw_black_level_separate[k];
  out[41] = (float)im->raw_white_point;
  for(int k = 0; k < 4; k++) out[42 + k] = im->wb_coeffs[k];
  for(int k = 0; k < 9; k++) out[46 + k] = im->d65_color_matrix[k];
  for(int k = 0; k < 12; k++) out[55 + k] = im->adobe_XYZ_to_CAM[k / 3][k % 3];
  out[67] = (float)im->width;
  out[68] = (float)im->height;
  out[69] = (float)im->p_width;
  out[70] = (float)im->p_height;
  out[71] = (float)g_list_length(im->dng_gain_maps);
  out[72] = dt_image_is_raw(im) ? 1.f : 0.f;
  out[73] = dt_image_is_rawprepare_supported(im) ? 1.f : 0.f;
  out[74] = dt_image_is_matrix_correction_supported(im) ? 1.f : 0.f;
  out[75] = (float)im->flags;
  out[76] = im->exif_iso;
  out[77] = (float)im->buf_dsc.channels;
  out[78] = im->buf_dsc.datatype == TYPE_UINT16 ? 1.f : 0.f;
  out[79] = (float)im->raw_black_level_separate[0];
  out[80] = 0.f;
  dt_image_cache_read_release(im);
  return 0;
}

int dtb_image_strings(int32_t id, char *maker, size_t mn, char *model, size_t mdl,
                      char *makermodel, size_t mmn)
{
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  const dt_image_t *im = dt_image_cache_get(id, 'r');
  if(!im) return fail("image cache miss");
  if(maker && mn) g_strlcpy(maker, im->camera_maker, mn);
  if(model && mdl) g_strlcpy(model, im->camera_model, mdl);
  if(makermodel && mmn) g_strlcpy(makermodel, im->camera_makermodel, mmn);
  dt_image_cache_read_release(im);
  return 0;
}

int dtb_lab_to_working(int32_t id, const float *in, float *out, int w, int h, int work_profile)
{
  if(ensure_dev(id)) return -1;
  const dt_iop_order_iccprofile_info_t *wp = dt_ioppr_add_profile_info_to_list(
      &g_dev, (dt_colorspaces_color_profile_type_t)work_profile, "", DT_INTENT_PERCEPTUAL);
  if(!wp) return fail("work profile unavailable");
  dt_iop_module_t *self = NULL;
  for(GList *l = g_dev.iop; l; l = g_list_next(l))
  {
    dt_iop_module_t *c = l->data;
    if(dt_iop_module_is(c, "colorin")) { self = c; break; }
  }
  if(!self) return fail("colorin not found");
  dt_iop_colorspace_type_t cst = IOP_CS_LAB;
  memcpy(out, in, sizeof(float) * 4 * (size_t)w * (size_t)h);
  dt_ioppr_transform_image_colorspace(self, out, out, w, h, IOP_CS_LAB, IOP_CS_RGB, &cst, wp);
  if(cst != IOP_CS_RGB) return fail("Lab->RGB conversion did not run");
  return 0;
}

/* Does a file-based ICC profile resolve by name? (0 = yes, negative = no.) */
int dtb_profile_available(const char *filename)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!filename) return fail("null filename");
  const dt_colorspaces_color_profile_t *p =
      dt_colorspaces_get_profile(DT_COLORSPACE_FILE, filename, DT_PROFILE_DIRECTION_IN);
  return p ? 0 : -1;
}

int dtb_reload_defaults(int32_t id, const char *module, uint8_t *out_params, int nbytes,
                        double *out_chroma, int nchr, float *flags)
{
  if(ensure_dev(id)) return -1;
  if(!module) return fail("null module");
  dt_iop_module_t *m = NULL;
  for(GList *l = g_dev.iop; l; l = g_list_next(l))
  {
    dt_iop_module_t *c = l->data;
    if(dt_iop_module_is(c, module)) { m = c; break; }
  }
  if(!m || !m->reload_defaults) return fail("module has no reload_defaults");
  if(m->params_size > (size_t)nbytes) return fail("params buffer too small");
  /* reload_defaults rewrites default_params; keep a copy so the library's own
     defaults survive the probe. */
  uint8_t *saved = malloc(m->params_size);
  memcpy(saved, m->default_params, m->params_size);
  m->reload_defaults(m);
  memcpy(out_params, m->default_params, m->params_size);
  memcpy(m->default_params, saved, m->params_size);
  free(saved);
  if(flags)
  {
    flags[0] = m->default_enabled ? 1.f : 0.f;
    flags[1] = m->hide_enable_button ? 1.f : 0.f;
  }
  if(out_chroma)
  {
    if(nchr < 13) return fail("chroma buffer too small");
    dt_dev_chroma_t *chr = &g_dev.chroma;
    for(int k = 0; k < 4; k++)
    {
      out_chroma[k] = chr->wb_coeffs[k];
      out_chroma[4 + k] = chr->D65coeffs[k];
      out_chroma[8 + k] = chr->as_shot[k];
    }
    out_chroma[12] = chr->late_correction ? 1.0 : 0.0;
  }
  return 0;
}

int dtb_set_cam_matrix(int32_t id, const float *a12, int n12, const float *d9, int n9)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *image = dt_image_cache_get(id, 'w');
  if(!image) return fail("image cache miss");
  if(a12 && n12 >= 12)
    for(int k = 0; k < 12; k++) image->adobe_XYZ_to_CAM[k / 3][k % 3] = a12[k];
  if(d9 && n9 >= 9)
    for(int k = 0; k < 9; k++) image->d65_color_matrix[k] = d9[k];
  for(int k = 0; k < 12; k++)
    g_dev.image_storage.adobe_XYZ_to_CAM[k / 3][k % 3] = image->adobe_XYZ_to_CAM[k / 3][k % 3];
  for(int k = 0; k < 9; k++) g_dev.image_storage.d65_color_matrix[k] = image->d65_color_matrix[k];
  dt_image_cache_write_release(image, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

int dtb_set_iso(int32_t id, float iso)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *image = dt_image_cache_get(id, 'w');
  if(!image) return fail("image cache miss");
  image->exif_iso = iso;
  g_dev.image_storage.exif_iso = iso;
  dt_image_cache_write_release(image, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

int dtb_write_matrixless_icc(const char *path, const char *desc, int *matrix_shaper_out,
                             int *size_out)
{
  /* the fixture plan's recipe: v2.1 scnr -> Lab, mft2 A2B0 on a 2x2x2 grid with
     identity tables, and no matrix/TRC pair, so cmsIsMatrixShaper() is FALSE */
  cmsHPROFILE h = cmsCreateProfilePlaceholder(NULL);
  if(!h) return fail("lcms2: no profile");
  cmsSetProfileVersion(h, 2.1);
  cmsSetDeviceClass(h, cmsSigInputClass);
  cmsSetColorSpace(h, cmsSigRgbData);
  cmsSetPCS(h, cmsSigLabData);
  cmsSetHeaderRenderingIntent(h, INTENT_PERCEPTUAL);
  {
    cmsMLU *mlu = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(mlu, "en", "US", desc ? desc : "LUMINEXIS P4-15 matrixless RGB");
    cmsWriteTag(h, cmsSigProfileDescriptionTag, mlu);
    cmsMLUfree(mlu);
    mlu = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(mlu, "en", "US", "CC0 / generated by tools/module_oracle");
    cmsWriteTag(h, cmsSigCopyrightTag, mlu);
    cmsMLUfree(mlu);
  }
  {
    cmsCIEXYZ wp = { 0.9642, 1.0, 0.8249 };
    cmsWriteTag(h, cmsSigMediaWhitePointTag, &wp);
  }
  /* lcms2 has no creation-time setter, so the ICC header date and profile ID are
     stamped after serialization below (reproducible bytes). */

  const int n = 2;
  cmsPipeline *pl = cmsPipelineAlloc(NULL, 3, 3);
  if(!pl)
  {
    cmsCloseProfile(h);
    return fail("lcms2: no pipeline");
  }
  cmsToneCurve *g = cmsBuildGamma(NULL, 1.0);
  cmsToneCurve *tabs[3] = { g, g, g };
  /* input tables: full range on each channel */
  if(!cmsPipelineInsertStage(pl, cmsAT_BEGIN, cmsStageAllocToneCurves(NULL, 3, tabs)))
  {
    cmsFreeToneCurve(g);
    cmsPipelineFree(pl);
    cmsCloseProfile(h);
    return fail("lcms2: input curves failed");
  }
  {
    const size_t grid = (size_t)n * n * n;
    cmsUInt16Number *tab = calloc(3 * grid, sizeof(cmsUInt16Number));
    size_t k = 0;
    for(int r = 0; r < n; r++)
      for(int gg = 0; gg < n; gg++)
        for(int b = 0; b < n; b++)
        {
          const int l = 8192 + 8192 * (r + gg + b);
          const int a = 32768 + 4096 * (r - gg);
          const int bb = 32768 + 4096 * (b - gg);
          tab[3 * k + 0] = (cmsUInt16Number)CLAMP(l, 0, 65535);
          tab[3 * k + 1] = (cmsUInt16Number)CLAMP(a, 0, 65535);
          tab[3 * k + 2] = (cmsUInt16Number)CLAMP(bb, 0, 65535);
          k++;
        }
    cmsStage *clut = cmsStageAllocCLut16bit(NULL, n, 3, 3, tab);
    free(tab);
    if(!clut || !cmsPipelineInsertStage(pl, cmsAT_END, clut))
    {
      cmsFreeToneCurve(g);
      cmsPipelineFree(pl);
      cmsCloseProfile(h);
      return fail("lcms2: CLUT stage failed");
    }
  }
  if(!cmsPipelineInsertStage(pl, cmsAT_END, cmsStageAllocToneCurves(NULL, 3, tabs)))
  {
    cmsFreeToneCurve(g);
    cmsPipelineFree(pl);
    cmsCloseProfile(h);
    return fail("lcms2: output curves failed");
  }
  cmsFreeToneCurve(g);
  const gboolean wrote = cmsWriteTag(h, cmsSigAToB0Tag, pl);
  cmsPipelineFree(pl);
  if(!wrote)
  {
    cmsCloseProfile(h);
    return fail("lcms2: cannot write A2B0");
  }

  cmsUInt32Number size = 0;
  if(!cmsSaveProfileToMem(h, NULL, &size) || size == 0)
  {
    cmsCloseProfile(h);
    return fail("lcms2: serialize size failed");
  }
  void *mem = malloc(size);
  if(!cmsSaveProfileToMem(h, mem, &size))
  {
    free(mem);
    cmsCloseProfile(h);
    return fail("lcms2: serialize failed");
  }
  cmsCloseProfile(h);

  /* reproducible bytes: stamp the header creation date and clear the profile ID */
  if(size >= 100)
  {
    uint8_t *b = mem;
    b[24] = 0x07; b[25] = 0xEA; /* 2026 */
    b[26] = 0x00; b[27] = 0x0C; /* December */
    b[28] = 0x00; b[29] = 0x0E; /* 14th */
    b[30] = b[31] = b[32] = b[33] = b[34] = b[35] = 0;
    memset(b + 84, 0, 16);
  }

  FILE *f = fopen(path, "wb");
  if(!f)
  {
    free(mem);
    return fail("cannot write ICC");
  }
  fwrite(mem, 1, size, f);
  fclose(f);

  /* reopen and report cmsIsMatrixShaper, as the review's probe did */
  cmsHPROFILE back = cmsOpenProfileFromMem(mem, size);
  int shaper = -1;
  if(back)
  {
    shaper = cmsIsMatrixShaper(back) ? 1 : 0;
    cmsCloseProfile(back);
  }
  free(mem);
  if(matrix_shaper_out) *matrix_shaper_out = shaper;
  if(size_out) *size_out = (int)size;
  return 0;
}

int dtb_mosaic_half(int32_t id, const void *in, int in_w, int in_h, int in_datatype,
                    unsigned int filters, void *out, int out_w, int out_h)
{
  (void)id;
  dt_iop_roi_t roi_in = { 0, 0, in_w, in_h, 1.0f };
  dt_iop_roi_t roi_out = { 0, 0, out_w, out_h, (float)out_w / (float)in_w };
  if(in_datatype == 1)
    dt_iop_clip_and_zoom_mosaic_half_size((uint16_t *)out, (const uint16_t *)in, &roi_out, &roi_in,
                                          out_w, in_w, filters);
  else
    dt_iop_clip_and_zoom_mosaic_half_size_f((float *)out, (const float *)in, &roi_out, &roi_in,
                                            out_w, in_w, filters);
  return 0;
}

int dtb_set_param_str(int32_t id, const char *module, const char *field, const char *value)
{
  if(!module || !field) return fail("null module or field");
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *h = active_hist(module, &count);
  if(!h || !h->module) return fail("module not in history");
  dt_introspection_field_t *f = find_field(h->module, field);
  if(!f) return fail("unknown field");
  /* char name[N] shows up as an ARRAY whose element type is CHAR */
  const gboolean is_chars =
      (f->header.type == DT_INTROSPECTION_TYPE_ARRAY && f->Array.type == DT_INTROSPECTION_TYPE_CHAR);
  if(f->header.type != DT_INTROSPECTION_TYPE_CHAR && !is_chars)
    return fail("not a char array field");
  for(int k = 0; k < 2; k++)
  {
    dt_iop_params_t *p = k == 0 ? h->params : h->module->params;
    if(!p) continue;
    char *slot = (char *)field_ptr(h->module, p, f);
    g_strlcpy(slot, value ? value : "", f->header.size);
  }
  dt_dev_write_history(&g_dev);
  return 0;
}

/* out[0] = introspection params_version (the module's history version),
   out[1] = params struct size in bytes. No develop needed. */
DTB_API int dtb_module_info(const char *module, float *out)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!module || !out) return fail("null argument");
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(!strcmp(so->op, module))
    {
      if(!so->get_introspection) return fail("module has no introspection");
      dt_introspection_t *in = so->get_introspection();
      if(!in) return fail("no introspection");
      out[0] = (float)in->params_version;
      out[1] = (float)in->size;
      return 0;
    }
  }
  snprintf(g_err, sizeof g_err, "unknown module: %s", module);
  return -1;
}

/* ---- P1-08 follow-up: record roi/iscale seen by a module's process inside the real export pipe ---- */
/* Up to 8 hooked modules: the wrapper dispatches on self->op so several modules
   can be instrumented in one process. */
#define DTB_HOOKS 8
static struct
{
  char op[32];
  void (*orig)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_iop_t *, const void *, void *,
               const dt_iop_roi_t *, const dt_iop_roi_t *);
} g_hooks[DTB_HOOKS];
static int g_nhooks = 0;static float g_pi_iscale, g_pi_in_scale, g_pi_out_scale;
static int g_pi_calls, g_pi_in_w, g_pi_in_h, g_pi_out_w, g_pi_out_h;
static void hook_process(struct dt_iop_module_t *self, struct dt_dev_pixelpipe_iop_t *piece, const void *i, void *o,
                         const dt_iop_roi_t *ri, const dt_iop_roi_t *ro)
{
  g_pi_iscale = piece->iscale;
  g_pi_in_scale = ri->scale;
  g_pi_out_scale = ro->scale;
  g_pi_in_w = ri->width; g_pi_in_h = ri->height; g_pi_out_w = ro->width; g_pi_out_h = ro->height;
  g_pi_calls++;
  for(int k = 0; k < g_nhooks; k++)
    if(self && !strcmp(g_hooks[k].op, self->op)) return g_hooks[k].orig(self, piece, i, o, ri, ro);
  dt_print(DT_DEBUG_ALWAYS, "[dtbridge] hook_process: unknown op '%s'", self ? self->op : "?");
}
DTB_API int dtb_hook_process(const char *op)
{
  if(!op) return fail("null module");
  for(int k = 0; k < g_nhooks; k++)
    if(!strcmp(g_hooks[k].op, op)) return 0; /* already hooked */
  if(g_nhooks >= DTB_HOOKS) return fail("too many hooked modules");
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(!strcmp(so->op, op) && so->process_plain)
    {
      g_strlcpy(g_hooks[g_nhooks].op, op, sizeof g_hooks[0].op);
      g_hooks[g_nhooks].orig = so->process_plain;
      g_nhooks++;
      so->process_plain = hook_process;
      return 0;
    }
  }
  return fail("module so not found");
}
/* out: iscale, roi_in.scale, roi_out.scale, calls, in_w, in_h, out_w, out_h */
DTB_API void dtb_process_info(float *out, int reset)
{
  out[0] = g_pi_iscale; out[1] = g_pi_in_scale; out[2] = g_pi_out_scale; out[3] = (float)g_pi_calls;
  out[4] = (float)g_pi_in_w; out[5] = (float)g_pi_in_h; out[6] = (float)g_pi_out_w; out[7] = (float)g_pi_out_h;
  if(reset) { g_pi_calls = 0; g_pi_iscale = g_pi_in_scale = g_pi_out_scale = 0; }
}

/* ================= P4-22: toneequal / channelmixerrgb support ================= */

#include "common/opencl.h"
#include "develop/pixelpipe_hb.h"
#include "common/imagebuf.h"
#include "common/interpolation.h"
#include "control/conf.h"
#include "common/calculator.h"
#include "develop/format.h"
#include "develop/tiling.h"

/* out[0] runtime inited, out[1] enabled, out[2] num_devs, out[3] locked export device. */
DTB_API int dtb_opencl_state(float *out, int n)
{
  if(n < 4) return fail("opencl state buffer too small");
  if(!g_inited) return fail("dtb_init has not been called");
  const dt_opencl_t *cl = darktable.opencl;
  out[0] = (cl && cl->inited) ? 1.f : 0.f;
  out[1] = (cl && cl->enabled) ? 1.f : 0.f;
  out[2] = (cl && cl->inited) ? (float)cl->num_devs : 0.f;
  out[3] = -1.f;
  if(cl && cl->inited && cl->enabled && cl->num_devs > 0)
  {
    /* what the export pipe would actually take, asked the same way it asks */
    const int dev = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
    out[3] = (float)dev;
    if(dev > DT_DEVICE_CPU) dt_opencl_unlock_device(dev);
  }
  return 0;
}

/* "name | platform | device_version | options" for the JSON header. */
DTB_API int dtb_opencl_device(int devid, char *buf, size_t n)
{
  if(!buf || n < 2) return fail("opencl device buffer too small");
  buf[0] = 0;
  if(!g_inited) return fail("dtb_init has not been called");
  const dt_opencl_t *cl = darktable.opencl;
  if(!cl || !cl->inited || devid <= DT_DEVICE_CPU || devid >= cl->num_devs)
  {
    snprintf(buf, n, "none");
    return 0;
  }
  snprintf(buf, n, "%s | %s | %s | %s",
           cl->dev[devid].fullname ? cl->dev[devid].fullname : "?",
           cl->dev[devid].platform ? cl->dev[devid].platform : "?",
           cl->dev[devid].device_version ? cl->dev[devid].device_version : "?",
           cl->dev[devid].options ? cl->dev[devid].options : "?");
  return (int)strlen(buf);
}

/* The work and input profile info a module at this pipe position really sees.
   colorin's own commit_params is what installs both on a live pipe
   (colorin.c:1573-1576), so the same call is made here on a scratch colorin piece
   for this pipe: the matrices then come from darktable, not from a copy. */
static void pipe_profiles_from_colorin(dt_dev_pixelpipe_t *pipe)
{
  int count = 0;
  dt_dev_history_item_t *hist = active_hist("colorin", &count);
  if(!hist || !hist->module || !hist->module->commit_params) return;
  dt_iop_module_t *cm = hist->module;
  dt_dev_pixelpipe_iop_t *piece = calloc(1, sizeof(dt_dev_pixelpipe_iop_t));
  piece->module = cm;
  piece->pipe = pipe;
  piece->enabled = TRUE;
  piece->colors = 4;
  piece->iscale = 1.0f;
  piece->iwidth = pipe->iwidth;
  piece->iheight = pipe->iheight;
  piece->dsc_in = pipe->dsc;
  if(cm->init_pipe) cm->init_pipe(cm, pipe, piece);
  if(piece->data && cm->commit_params) cm->commit_params(cm, hist->params, pipe, piece);
  if(cm->cleanup_pipe) cm->cleanup_pipe(cm, pipe, piece);
  free(piece);
}

/* P4-22: the same direct path as dtb_process_direct_ex, with one addition -
   `derive_profiles` makes the pipe carry the work AND input profile info a live
   pipe would carry at this position. channelmixerrgb's process() reads
   input_profile->matrix_out unconditionally (channelmixerrgb.c:2147), which a
   colourin-less scratch pipe does not have. cfg->pipe == 3 asks for the OpenCL
   backend: process_cl() is run on the same caller buffer instead of process().
   `cl_state` (may be null) receives [devid, err, ran_on_gpu]. */
DTB_API int dtb_process_direct_prof(int32_t id, const char *module, const void *in_ptr,
                                    const dtb_direct_in_t *cfg, void *out_ptr, size_t out_cap,
                                    dtb_desc_t *in_desc, dtb_desc_t *out_desc, int *roi_io,
                                    float *cl_state)
{
  if(!in_ptr || !out_ptr) return fail("null buffer");
  if(cfg->w <= 0 || cfg->h <= 0) return fail("empty buffer");
  if(cfg->buf_w <= 0 || cfg->buf_h <= 0) return fail("empty full buffer");
  dt_dev_pixelpipe_t *pipe = NULL;
  dt_dev_pixelpipe_iop_t *piece = NULL;
  dt_iop_module_t *m = NULL;
  if(setup_direct(id, module, cfg, &pipe, &piece, &m)) return -1;
  if(cfg->derive_profiles) pipe_profiles_from_colorin(pipe);
  const size_t out_ch = (size_t)piece->dsc_out.channels;
  const size_t need = (size_t)cfg->w * cfg->h * (out_ch ? out_ch : 1) * sizeof(float);
  if(out_cap < need)
  {
    finish_direct(pipe, piece, m, NULL);
    snprintf(g_err, sizeof g_err, "direct out too small: need %zu", need);
    return -2;
  }
  if(in_desc)
  {
    desc_from_dsc(&piece->dsc_in, in_desc);
    in_desc->width = cfg->w;
    in_desc->height = cfg->h;
  }
  dt_iop_roi_t roi_in = { cfg->x, cfg->y, cfg->w, cfg->h, cfg->scale };
  dt_iop_roi_t roi_out = roi_in;
  const int want_cl = cfg->use_opencl;
  if(!want_cl && cfg->derive_roi == 1) m->modify_roi_in(m, piece, &roi_out, &roi_in);
  if(!want_cl && cfg->derive_roi == 2) m->modify_roi_out(m, piece, &roi_out, &roi_in);
  piece->processed_roi_in = roi_in;
  piece->processed_roi_out = roi_out;
  dt_dev_prepare_piece_cfa(piece, &roi_in);

  int ran_gpu = 0;
  int clerr = 0;
  int devid = DT_DEVICE_CPU;
  if(want_cl)
  {
    /* the OpenCL backend: allocate device images, run the module's own
       process_cl(), read the output back. No CPU fallback is hidden here - if
       process_cl is absent or returns an error that is the recorded outcome. */
    /* DT_DEV_PIXELPIPE_EXPORT's priority list is the one a full-quality write
       takes, and it is the one branch of dt_opencl_lock_device() that does not
       dereference darktable.develop (unused in this bridge). */
    devid = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
    /* A live export calls this before allocating; without it the device's
       used_available is still 0 and every dt_opencl_alloc_device() returns NULL
       (which would look like CL_MEM_OBJECT_ALLOCATION_FAILURE and be reported as
       such, but would be a harness bug rather than an oracle fact). */
    if(devid > DT_DEVICE_CPU) dt_opencl_check_tuning(devid);
    const int bpp = (int)(out_ch ? out_ch : 1) * (int)sizeof(float);
    if(devid <= DT_DEVICE_CPU)
    {
      clerr = DT_OPENCL_NODEVICE;
    }
    else if(!m->process_cl)
    {
      clerr = DT_OPENCL_PROCESS_CL;
    }
    else
    {
      cl_mem din = dt_opencl_alloc_device(devid, roi_in.width, roi_in.height, bpp);
      cl_mem dout = dt_opencl_alloc_device(devid, roi_out.width, roi_out.height, bpp);
      if(!din || !dout)
        clerr = CL_MEM_OBJECT_ALLOCATION_FAILURE;
      else
      {
        clerr = dt_opencl_write_host_to_image(devid, in_ptr, din, roi_in.width, roi_in.height, bpp);
        if(clerr == CL_SUCCESS)
        {
          piece->pipe->devid = devid;
          clerr = m->process_cl(m, piece, din, dout, &roi_in, &roi_out);
        }
        if(clerr == CL_SUCCESS)
        {
          clerr = dt_opencl_copy_image_to_host(devid, out_ptr, dout, roi_out.width, roi_out.height, bpp);
          if(clerr == CL_SUCCESS) ran_gpu = 1;
        }
      }
      if(din) dt_opencl_release_mem_object(din);
      if(dout) dt_opencl_release_mem_object(dout);
    }
    dt_opencl_unlock_device(devid);
  }
  else
  {
    m->process_plain(m, piece, in_ptr, out_ptr, &roi_in, &roi_out);
  }

  if(out_desc)
  {
    desc_from_dsc(&pipe->dsc, out_desc);
    out_desc->width = roi_out.width;
    out_desc->height = roi_out.height;
  }
  if(roi_io)
  {
    roi_io[0] = roi_in.x; roi_io[1] = roi_in.y; roi_io[2] = roi_in.width; roi_io[3] = roi_in.height;
    roi_io[4] = (int)*(int32_t *)&roi_in.scale;
    roi_io[5] = roi_out.x; roi_io[6] = roi_out.y; roi_io[7] = roi_out.width; roi_io[8] = roi_out.height;
    roi_io[9] = (int)*(int32_t *)&roi_out.scale;
  }
  if(cl_state)
  {
    cl_state[0] = (float)devid;
    cl_state[1] = (float)clerr;
    cl_state[2] = (float)ran_gpu;
  }
  finish_direct(pipe, piece, m, NULL);
  if(want_cl && !ran_gpu)
  {
    snprintf(g_err, sizeof g_err,
             "process_cl did not run: device %d, cl error %d (%s)", devid, clerr,
             clerr == DT_OPENCL_NODEVICE ? "no device"
             : clerr == DT_OPENCL_PROCESS_CL ? "module has no process_cl"
             : clerr == CL_MEM_OBJECT_ALLOCATION_FAILURE ? "device allocation failed"
             : "kernel/queue error");
    return -3;
  }
  return 0;
}

/* The work/input profile matrices a live pipe presents at this module's position,
   as profile_info fields: [0..15] matrix_in, [16..31] matrix_out, [32] grey,
   [33] nonlinearlut, [34] lutsize, [35] type, [36..44] primaries, [45..46] wp. */
DTB_API int dtb_pipe_profiles(int32_t id, const char *module, const dtb_direct_in_t *cfg,
                              float *out, int n)
{
  if(n < 47) return fail("profile buffer too small");
  if(!module || !cfg) return fail("null argument");
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *hist = active_hist(module, &count);
  if(!hist || !hist->module) return fail("module not in history");
  dt_dev_pixelpipe_t *pipe = calloc(1, sizeof(dt_dev_pixelpipe_t));
  pipe->type = DT_DEV_PIXELPIPE_FULL;
  pipe->image = g_dev.image_storage;
  pipe->iop_order_list = g_dev.iop_order_list;
  pipe->iwidth = cfg->buf_w;
  pipe->iheight = cfg->buf_h;
  dsc_from_cfg(cfg, &pipe->dsc);
  pipe->work_profile_info = dt_ioppr_add_profile_info_to_list(
      &g_dev, DT_COLORSPACE_LIN_REC2020, "", DT_INTENT_PERCEPTUAL);
  pipe_profiles_from_colorin(pipe);
  memset(out, 0, sizeof(float) * n);
  const dt_iop_order_iccprofile_info_t *w = pipe->work_profile_info;
  const dt_iop_order_iccprofile_info_t *ip = pipe->input_profile_info;
  if(w)
  {
    for(int i = 0; i < 4; i++)
      for(int j = 0; j < 4; j++)
      {
        out[i * 4 + j] = w->matrix_in[i][j];
        out[16 + i * 4 + j] = w->matrix_out[i][j];
      }
    out[32] = w->grey;
    out[33] = (float)w->nonlinearlut;
    out[34] = (float)w->lutsize;
    out[35] = (float)w->type;
    for(int i = 0; i < 3; i++) { out[36 + 2 * i] = w->primaries[i][0]; out[37 + 2 * i] = w->primaries[i][1]; }
    out[45] = w->whitepoint[0];
    out[46] = w->whitepoint[1];
  }
  if(ip)
  {
    for(int i = 0; i < 4; i++)
      for(int j = 0; j < 4; j++) out[47 + i * 4 + j] = i < 3 && j < 3 ? ip->matrix_out[i][j] : 0.f;
    out[63] = (float)ip->type;
    out[64] = ip->matrix_out[0][0] == 0.f ? 0.f : 1.f;
  }
  free(pipe);
  return 0;
}

/* Install a raw params blob into the active history item's params *and* the
   module instance's own copy, then write the history - the same two places
   dtb_set_param touches (dtbridge.c touch_param). Needed for the array fields the
   introspection setter cannot address as a unit and for a migrated legacy blob,
   whose bytes are the oracle. */
DTB_API int dtb_set_params_blob(int32_t id, const char *module, const uint8_t *bytes, int n)
{
  if(!module || !bytes || n <= 0) return fail("null params");
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *h = active_hist(module, &count);
  if(!h || !h->module) return fail("module not in history");
  if(h->module->params_size != (int32_t)n)
  {
    snprintf(g_err, sizeof g_err, "%s params are %d bytes, blob is %d",
             module, (int)h->module->params_size, n);
    return -1;
  }
  memcpy(h->params, bytes, n);
  if(h->module->params && h->module->params != h->params) memcpy(h->module->params, bytes, n);
  dt_dev_write_history(&g_dev);
  return 0;
}

/* Read the active history item's params verbatim (the blob a commit will see). */
DTB_API int dtb_get_params_blob(int32_t id, const char *module, uint8_t *out, int n)
{
  if(!module || !out) return fail("null buffer");
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *h = active_hist(module, &count);
  if(!h || !h->module) return fail("module not in history");
  if(h->module->params_size != (int32_t)n) return fail("params size mismatch");
  memcpy(out, h->params, n);
  return 0;
}

/* The module's own legacy_params(), driven exactly as develop.c:2650 drives it,
   but on a packed little-endian blob the plan supplies. out_info:
   [0] return value, [1] new version, [2] new params size, [3] current version. */
DTB_API int dtb_legacy_params(const char *module, const uint8_t *old_bytes, int old_n,
                              int old_version, uint8_t *out, int out_cap, float *out_info)
{
  if(!module || !old_bytes || !out) return fail("null argument");
  if(!g_inited) return fail("dtb_init has not been called");
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(strcmp(so->op, module)) continue;
    if(!so->legacy_params) return fail("module has no legacy_params");
    /* legacy_params() may consult self->dev, so hand it the live instance when a
       develop is open and NULL only when there is none (both of these modules
       ignore it, but the call is then still the one develop.c makes). */
    dt_iop_module_t *live = NULL;
    if(g_dev_open)
    {
      for(GList *i = g_dev.iop; i; i = g_list_next(i))
      {
        dt_iop_module_t *c = i->data;
        if(!strcmp(c->op, module)) { live = c; break; }
      }
    }
    void *np = NULL;
    int32_t nsize = 0;
    int nver = -1;
    const int rc = so->legacy_params(live, old_bytes, old_version, &np, &nsize, &nver);
    if(out_info)
    {
      float cur[2] = {0.f, 0.f};
      dtb_module_info(module, cur);
      out_info[0] = (float)rc;
      out_info[1] = (float)nver;
      out_info[2] = (float)nsize;
      out_info[3] = cur[0];
    }
    if(rc != 0 || !np) return 0; /* the plan records the status; nothing to copy */
    if(nsize > out_cap)
    {
      free(np);
      snprintf(g_err, sizeof g_err, "legacy params need %d bytes, buffer is %d", (int)nsize, out_cap);
      return -1;
    }
    memcpy(out, np, nsize);
    free(np);
    return 0;
  }
  snprintf(g_err, sizeof g_err, "unknown module: %s", module);
  return -1;
}

/* The history version darktable reports for a module. For these iops the
   introspection params_version IS the history version (DT_MODULE_INTROSPECTION's
   first argument), which is what dtb_module_info already reads back. */
DTB_API int dtb_module_version(const char *module)
{
  float info[2] = {0.f, 0.f};
  if(dtb_module_info(module, info) != 0) return -1;
  return (int)info[0];
}

/* P4-22: fill dev->chroma from the temperature module's own commit_params, as a
   live pipe does before channelmixerrgb sees the image (temperature.c:704-726).
   Without it chroma.wb_coeffs is still the initialised 1.0 and channelmixerrgb's
   CAMERA path silently takes its no-op branch (channelmixerrgb.c:626-644), which
   would make the fixture claim a state the pipe never has. `preset` is the
   temperature preset enum, or -1 to leave the module's own. */
DTB_API int dtb_chroma_from_temperature(int32_t id, int preset)
{
  if(ensure_dev(id)) return -1;
  if(preset >= 0 && dtb_set_param(id, "temperature", "preset", (double)preset) != 0) return -1;
  int count = 0;
  dt_dev_history_item_t *hist = active_hist("temperature", &count);
  if(!hist || !hist->module) return fail("temperature not in history");
  dt_iop_module_t *tm = hist->module;
  dt_dev_pixelpipe_t *pipe = calloc(1, sizeof(dt_dev_pixelpipe_t));
  dt_dev_pixelpipe_iop_t *piece = calloc(1, sizeof(dt_dev_pixelpipe_iop_t));
  pipe->type = DT_DEV_PIXELPIPE_FULL;
  pipe->image = g_dev.image_storage;
  pipe->iop_order_list = g_dev.iop_order_list;
  /* temperature is a RAW module: its commit reads the mosaic descriptor, and the
     coefficients it publishes go to chroma, so only that descriptor matters. */
  dt_iop_buffer_dsc_t dsc;
  memset(&dsc, 0, sizeof dsc);
  dsc.channels = 1;
  dsc.datatype = TYPE_UINT16;
  dsc.cst = IOP_CS_RAW;
  dsc.filters = g_dev.image_storage.buf_dsc.filters;
  for(int i = 0; i < 4; i++) dsc.processed_maximum[i] = 1.0f;
  dsc.rawprepare.raw_white_point = 65535;
  pipe->dsc = piece->dsc_in = piece->dsc_out = dsc;
  piece->module = tm;
  piece->pipe = pipe;
  piece->enabled = TRUE;
  piece->colors = 1;
  piece->iscale = 1.0f;
  piece->iwidth = pipe->iwidth = 16;
  piece->iheight = pipe->iheight = 16;
  if(tm->init_pipe) tm->init_pipe(tm, pipe, piece);
  if(!piece->data)
  {
    free(piece);
    free(pipe);
    return fail("temperature: no piece data");
  }
  if(tm->commit_params) tm->commit_params(tm, hist->params, pipe, piece);
  /* temperature has no chroma-clearing cleanup_pipe, so the chroma state this
     commit wrote is left standing - which is the point: it is the state the next
     module would see. Its cleanup only frees the piece. */
  if(tm->cleanup_pipe) tm->cleanup_pipe(tm, pipe, piece);
  else free(piece->data);
  free(piece);
  free(pipe);
  return 0;
}
/* ================= P4-34: flip / crop / gamma / finalscale / colorout ======= */

/* One scratch pipe and piece per call, never reused, so no case can see another
   case's piece data or pipe flags. Everything a capture reads comes from the
   plan through dtb_p434_t, and every global this touches is restored in
   p434_finish(). The modules themselves decide: the harness never reimplements
   a pipe predicate, an alignment reduction or a clamp. */
typedef struct
{
  dt_dev_pixelpipe_t *pipe;
  dt_dev_pixelpipe_iop_t *piece;
  dt_iop_module_t *m;
  dt_dev_history_item_t *hist;
  dt_iop_module_t *saved_gui_module;
  gboolean saved_gui_attached;
  gboolean saved_late;
  int cache_inited;
  dt_iop_buffer_dsc_t in_dsc;
  gchar *icc_name;
} p434_t;

/* Build the pipe and piece a live pixelpipe would hand this module. */
static int p434_setup(int32_t id, const char *module, const dtb_p434_t *cfg, p434_t *c)
{
  memset(c, 0, sizeof *c);
  if(!cfg) return fail("null cfg");
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *hist = active_hist(module, &count);
  if(!hist || !hist->module) return fail("module not in history");
  dt_iop_module_t *m = hist->module;
  if(!m->process_plain) return fail("no process_plain");
  c->m = m;
  c->hist = hist;

  /* crop's commit clears its box when the module has GUI focus in a BASIC pipe;
     finalscale reads late_scaling. dt_iop_has_focus() also requires the develop to
     be GUI-attached, which this scratch develop is not, so that flag is raised for
     the call too - otherwise the focus branch would be unreachable and the plan's
     focus axis would silently measure the non-focus path in both cases. */
  c->saved_gui_module = g_dev.gui_module;
  c->saved_gui_attached = g_dev.gui_attached;
  if(cfg->focus)
  {
    g_dev.gui_module = m;
    g_dev.gui_attached = TRUE;
  }
  c->saved_late = darktable.develop->late_scaling.enabled;
  darktable.develop->late_scaling.enabled = cfg->late_scaling ? TRUE : FALSE;

  /* the processed sensor dimensions crop's v2 repair and its sensor aspect read */
  if(cfg->img_w > 0 && cfg->img_h > 0)
  {
    dt_image_t *im = dt_image_cache_get(id, 'w');
    if(im)
    {
      im->p_width = cfg->img_w;
      im->p_height = cfg->img_h;
      g_dev.image_storage.p_width = cfg->img_w;
      g_dev.image_storage.p_height = cfg->img_h;
      dt_image_cache_write_release(im, DT_IMAGE_CACHE_RELAXED);
    }
  }
  /* the stored orientation flip's AUTO commit and crop's repair read; -1 is a
     real value here (stored -1 means "no orientation recorded") */
  if(cfg->stored_orientation != -9999)
  {
    dt_image_t *im = dt_image_cache_get(id, 'w');
    if(im)
    {
      im->orientation = (dt_image_orientation_t)cfg->stored_orientation;
      g_dev.image_storage.orientation = im->orientation;
      dt_image_cache_write_release(im, DT_IMAGE_CACHE_RELAXED);
    }
  }

  dt_dev_pixelpipe_t *pipe = calloc(1, sizeof(dt_dev_pixelpipe_t));
  dt_dev_pixelpipe_iop_t *piece = calloc(1, sizeof(dt_dev_pixelpipe_iop_t));
  c->pipe = pipe;
  c->piece = piece;
  /* 0 is a real pipe type here (DT_DEV_PIXELPIPE_NONE), so FULL is spelled out */
  pipe->type = cfg->pipe_type >= 0 ? (dt_dev_pixelpipe_type_t)cfg->pipe_type
                                   : DT_DEV_PIXELPIPE_FULL;
  pipe->image = g_dev.image_storage;
  pipe->iop_order_list = g_dev.iop_order_list;
  pipe->iwidth = cfg->buf_w;
  pipe->iheight = cfg->buf_h;
  pipe->mask_display = (dt_dev_pixelpipe_display_mask_t)cfg->mask_display;
  pipe->icc_type = cfg->icc_type >= 0 ? (dt_colorspaces_color_profile_type_t)cfg->icc_type
                                      : DT_COLORSPACE_NONE;
  if(cfg->icc_filename && cfg->icc_filename[0])
  {
    c->icc_name = g_strdup(cfg->icc_filename);
    pipe->icc_filename = c->icc_name;
  }
  pipe->icc_intent = (dt_iop_color_intent_t)(cfg->icc_intent >= 0 ? cfg->icc_intent : 0);
  /* the piece hash includes these pointers, so a per-capture identity keeps
     darktable's file-static render caches from leaking across cases */
  pipe->input_profile_info = salt_for(cfg->salt_slot);

  if(cfg->work_profile >= 0)
    pipe->work_profile_info = dt_ioppr_add_profile_info_to_list(
        &g_dev, (dt_colorspaces_color_profile_type_t)cfg->work_profile, "", DT_INTENT_PERCEPTUAL);
  if(!pipe->work_profile_info && cfg->work_profile != -2)
    pipe->work_profile_info =
        dt_ioppr_add_profile_info_to_list(&g_dev, DT_COLORSPACE_LIN_REC2020, "", DT_INTENT_PERCEPTUAL);
  if(cfg->out_profile >= 0)
    pipe->output_profile_info = dt_ioppr_add_profile_info_to_list(
        &g_dev, (dt_colorspaces_color_profile_type_t)cfg->out_profile, "", DT_INTENT_PERCEPTUAL);

  memset(&c->in_dsc, 0, sizeof c->in_dsc);
  c->in_dsc.channels = cfg->in_channels > 0 ? cfg->in_channels : 4;
  c->in_dsc.datatype = TYPE_FLOAT;
  c->in_dsc.cst = (dt_iop_colorspace_type_t)cfg->in_cst;
  for(int i = 0; i < 4; i++) c->in_dsc.processed_maximum[i] = 1.0f;
  pipe->dsc = c->in_dsc;

  piece->module = m;
  piece->pipe = pipe;
  piece->enabled = hist->enabled ? TRUE : FALSE;
  piece->colors = cfg->in_channels > 0 ? cfg->in_channels : 4;
  piece->iscale = cfg->iscale > 0 ? cfg->iscale : 1.0f;
  piece->iwidth = cfg->buf_w;
  piece->iheight = cfg->buf_h;
  piece->dsc_in = piece->dsc_out = c->in_dsc;
  piece->buf_in.x = piece->buf_out.x = 0;
  piece->buf_in.y = piece->buf_out.y = 0;
  piece->buf_in.width = piece->buf_out.width = cfg->buf_w;
  piece->buf_in.height = piece->buf_out.height = cfg->buf_h;
  piece->buf_in.scale = piece->buf_out.scale = cfg->scale > 0 ? cfg->scale : 1.0f;
  /* a live pipe starts the piece ready; commit_params may clear it */
  piece->process_cl_ready = TRUE;

  if(cfg->cache_entries > 0)
  {
    if(!dt_dev_pixelpipe_cache_init(pipe, cfg->cache_entries, 0, 1))
    {
      free(piece);
      free(pipe);
      c->pipe = NULL;
      c->piece = NULL;
      return fail("cache init");
    }
    c->cache_inited = 1;
  }
  return 0;
}

static void p434_finish(p434_t *c)
{
  if(!c->pipe) return;
  if(c->m && c->m->cleanup_pipe) c->m->cleanup_pipe(c->m, c->pipe, c->piece);
  else if(c->piece && c->piece->data) free(c->piece->data);
  if(c->cache_inited) dt_dev_pixelpipe_cache_cleanup(c->pipe);
  free(c->piece);
  free(c->pipe);
  free(c->icc_name);
  g_dev.gui_module = c->saved_gui_module;
  g_dev.gui_attached = c->saved_gui_attached;
  darktable.develop->late_scaling.enabled = c->saved_late;
  c->pipe = NULL;
  c->piece = NULL;
  c->icc_name = NULL;
}

/* commit_params, then the input descriptor re-asserted and output_format asked,
   exactly as _dev_pixelpipe_process_rec does before handing the piece on. */
static int p434_commit(p434_t *c)
{
  dt_iop_module_t *m = c->m;
  if(m->init_pipe) m->init_pipe(m, c->pipe, c->piece);
  if(!c->piece->data && m->init_pipe) return fail("no piece data");
  if(m->commit_params) m->commit_params(m, c->hist->params, c->pipe, c->piece);
  c->pipe->dsc = c->in_dsc;
  c->piece->dsc_in = c->in_dsc;
  if(m->output_format) m->output_format(m, c->pipe, c->piece, &c->piece->dsc_out);
  else
  {
    c->piece->dsc_out = c->in_dsc;
    c->piece->dsc_out.channels = 4;
  }
  return 0;
}

/* x, y, width, height as integers and the scale as its exact f32 bits, since a
   scale is only ever compared bit for bit in these fixtures. */
static void p434_roi_io(const dt_iop_roi_t *a, const dt_iop_roi_t *b, const dt_iop_roi_t *c,
                        float *info)
{
  const dt_iop_roi_t *v[3] = { a, b, c };
  for(int k = 0; k < 3; k++)
  {
    float *o = info + 5 * k;
    if(!v[k])
    {
      for(int i = 0; i < 5; i++) o[i] = -12345.f;
      continue;
    }
    o[0] = (float)v[k]->x;
    o[1] = (float)v[k]->y;
    o[2] = (float)v[k]->width;
    o[3] = (float)v[k]->height;
    o[4] = *(const float *)&v[k]->scale;
  }
}

/* mode 0: modify_roi_out(roi_in) then modify_roi_in() on the roi_out it produced
   (the order the pipe negotiates them in); 1: modify_roi_out only; 2: the
   cfg rectangle IS the roi_out and only modify_roi_in runs. */
DTB_API int dtb_p434_roi(int32_t id, const char *module, const dtb_p434_t *cfg, int mode,
                         float *info, int ninfo)
{
  if(!info || ninfo < 22) return fail("roi info buffer too small");
  p434_t c;
  if(p434_setup(id, module, cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  dt_iop_module_t *m = c.m;
  dt_iop_roi_t in = { cfg->x, cfg->y, cfg->w, cfg->h, cfg->scale > 0 ? cfg->scale : 1.0f };
  dt_iop_roi_t out = in;
  dt_iop_roi_t derived = { 0, 0, 0, 0, 0 };
  if(mode == 0 || mode == 1) m->modify_roi_out(m, c.piece, &out, &in);
  if(mode == 2)
  {
    m->modify_roi_in(m, c.piece, &out, &derived);
    c.piece->buf_in = derived;
    c.piece->buf_out = out;
  }
  else if(mode == 0)
  {
    c.piece->buf_in = in;
    c.piece->buf_out = out;
    m->modify_roi_in(m, c.piece, &out, &derived);
  }
  else
  {
    c.piece->buf_in = in;
    c.piece->buf_out = out;
  }
  p434_roi_io(&in, &out, (mode == 0 || mode == 2) ? &derived : NULL, info);
  info[15] = c.piece->enabled ? 1.f : 0.f;
  info[16] = c.piece->process_cl_ready ? 1.f : 0.f;
  info[17] = (float)c.pipe->type;
  info[18] = (float)c.piece->colors;
  info[19] = (float)c.piece->buf_in.width;
  info[20] = (float)c.piece->buf_in.height;
  info[21] = (float)c.piece->buf_out.width;
  if(ninfo > 22) info[22] = (float)c.piece->buf_out.height;
  p434_finish(&c);
  return 0;
}

DTB_API int dtb_p434_commit(int32_t id, const char *module, const dtb_p434_t *cfg, uint8_t *out,
                            int nbytes, float *info, int ninfo)
{
  p434_t c;
  if(p434_setup(id, module, cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  if(out && nbytes > 0) memcpy(out, c.piece->data, (size_t)nbytes);
  if(info)
  {
    if(ninfo > 0) info[0] = c.piece->enabled ? 1.f : 0.f;
    if(ninfo > 1) info[1] = c.piece->process_cl_ready ? 1.f : 0.f;
    if(ninfo > 2) info[2] = (float)c.m->iop_order;
    if(ninfo > 3) info[3] = (float)c.m->input_colorspace(c.m, c.pipe, c.piece);
    if(ninfo > 4) info[4] = (float)c.m->output_colorspace(c.m, c.pipe, c.piece);
    if(ninfo > 5) info[5] = (float)c.piece->colors;
    if(ninfo > 6) info[6] = (float)c.piece->dsc_out.channels;
    if(ninfo > 7) info[7] = c.piece->dsc_out.datatype == TYPE_UINT16 ? 1.f : 0.f;
    if(ninfo > 8) info[8] = (float)c.piece->dsc_out.cst;
    if(ninfo > 9) info[9] = (float)c.m->params_size;
    /* P4-48: the tiling readiness flag commit_params can clear. bilat clears it for
     its local-Laplacian mode (bilat.c:307-308), which is what makes "normal mode 1 is
     excluded from tiling" observable rather than asserted. */
    if(ninfo > 10) info[10] = c.piece->process_tiling_ready ? 1.f : 0.f;
  }
  p434_finish(&c);
  return 0;
}

/* distort_transform (dir 0) / distort_backtransform (dir 1). Both read
   piece->buf_in as the pipe leaves it, so the geometry is the module's own. */
DTB_API int dtb_p434_points(int32_t id, const char *module, const dtb_p434_t *cfg, float *xy,
                            int npoints, int dir, float *info, int ninfo)
{
  if(!xy && npoints > 0) return fail("null points");
  p434_t c;
  if(p434_setup(id, module, cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  dt_iop_module_t *m = c.m;
  dt_iop_roi_t in = { cfg->x, cfg->y, cfg->w, cfg->h, cfg->scale > 0 ? cfg->scale : 1.0f };
  dt_iop_roi_t out = in;
  m->modify_roi_out(m, c.piece, &out, &in);
  c.piece->buf_in = in;
  c.piece->buf_out = out;
  gboolean ret = FALSE;
  if(dir == 0)
  {
    if(!m->distort_transform)
    {
      p434_finish(&c);
      return fail("module has no distort_transform");
    }
    ret = m->distort_transform(m, c.piece, xy, (size_t)npoints);
  }
  else
  {
    if(!m->distort_backtransform)
    {
      p434_finish(&c);
      return fail("module has no distort_backtransform");
    }
    ret = m->distort_backtransform(m, c.piece, xy, (size_t)npoints);
  }
  if(info && ninfo > 0) info[0] = ret ? 1.f : 0.f;
  p434_finish(&c);
  return 0;
}

/* process_plain (or process_cl when the case asks and the device allows it) on a
   caller buffer. gamma's output is 4 bytes per pixel, so exactly one of out_b /
   out_f is used; the caller prefills byte 3 of every pixel as a canary.
   With `cache_entries` set the input is served from a seeded cache line, which is
   the only way gamma's deliberate invalidation of its own input is observable. */
#include "p460_capture.h"

static int p434_process(int32_t id, const char *module, const dtb_p434_t *cfg,
                             const void *in_ptr, size_t in_cap, float *out_f, void *out_b,
                             size_t out_cap, float *info, int ninfo, FILE *snapshot)
{
  if(!in_ptr) return fail("null input");
  p434_t c;
  if(p434_setup(id, module, cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  dt_iop_module_t *m = c.m;
  dt_iop_roi_t roi_out = { cfg->x, cfg->y, cfg->w, cfg->h, cfg->scale > 0 ? cfg->scale : 1.0f };
  dt_iop_roi_t roi_in = roi_out;
  if(cfg->ri_set)
  {
    /* the case states the input rectangle its buffer actually holds, which is
       what the ROI callback reported in a previous capture */
    roi_in.x = cfg->ri_x;
    roi_in.y = cfg->ri_y;
    roi_in.width = cfg->ri_w;
    roi_in.height = cfg->ri_h;
    roi_in.scale = cfg->ri_scale > 0 ? cfg->ri_scale : roi_out.scale;
  }
  else if(cfg->derive_roi == 1)
  {
    c.piece->buf_in.scale = roi_out.scale;
    c.piece->buf_out.scale = roi_out.scale;
    m->modify_roi_in(m, c.piece, &roi_out, &roi_in);
  }
  else if(cfg->derive_roi == 2)
  {
    c.piece->buf_in.scale = roi_out.scale;
    c.piece->buf_out.scale = roi_out.scale;
    m->modify_roi_out(m, c.piece, &roi_out, &roi_in);
  }
  c.piece->processed_roi_in = roi_in;
  c.piece->processed_roi_out = roi_out;
  const size_t in_need = (size_t)roi_in.width * (size_t)roi_in.height
                         * (size_t)c.in_dsc.channels * sizeof(float);
  if(in_cap < in_need)
  {
    p434_finish(&c);
    snprintf(g_err, sizeof g_err, "input buffer too small: roi_in is %dx%d x%dch (%zu B)",
             roi_in.width, roi_in.height, c.in_dsc.channels, in_need);
    return fail(g_err);
  }

  const int out_ch = c.piece->dsc_out.channels > 0 ? c.piece->dsc_out.channels : 4;
  const gboolean bytes = (out_b != NULL);
  const size_t need =
      (size_t)roi_out.width * (size_t)roi_out.height * (bytes ? 4u : (size_t)out_ch * sizeof(float));
  if(need > out_cap)
  {
    p434_finish(&c);
    return fail("output buffer too small");
  }
  if(snapshot && p460_snapshot(snapshot, &c, FALSE))
  {
    p434_finish(&c);
    return -1;
  }

  const void *src = in_ptr;
  dt_hash_t seeded = DT_INVALID_HASH;
  if(cfg->cache_entries > 0)
  {
    dt_iop_buffer_dsc_t dsc = c.in_dsc;
    dt_iop_buffer_dsc_t *pdsc = &dsc;
    void *buf = NULL;
    seeded = dt_dev_pixelpipe_cache_hash(&roi_in, c.pipe, 1);
    dt_dev_pixelpipe_cache_get(c.pipe, seeded, in_cap, &buf, &pdsc, m, TRUE);
    if(buf)
    {
      memcpy(buf, in_ptr, in_cap);
      src = buf;
    }
  }

  int ran_gpu = 0;
  int clerr = 0;
  int devid = DT_DEVICE_CPU;
  if(cfg->use_opencl)
  {
    devid = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
    if(devid > DT_DEVICE_CPU) dt_opencl_check_tuning(devid);
    const int bpp = bytes ? 4 : out_ch * (int)sizeof(float);
    if(devid <= DT_DEVICE_CPU)
      clerr = DT_OPENCL_NODEVICE;
    else if(!m->process_cl)
      clerr = DT_OPENCL_PROCESS_CL;
    else
    {
      cl_mem din = dt_opencl_alloc_device(devid, roi_in.width, roi_in.height, bpp);
      cl_mem dout = dt_opencl_alloc_device(devid, roi_out.width, roi_out.height, bpp);
      if(!din || !dout)
        clerr = CL_MEM_OBJECT_ALLOCATION_FAILURE;
      else
      {
        clerr = dt_opencl_write_host_to_image(devid, src, din, roi_in.width, roi_in.height, bpp);
        if(clerr == CL_SUCCESS)
        {
          c.pipe->devid = devid;
          clerr = m->process_cl(m, c.piece, din, dout, &roi_in, &roi_out);
        }
        if(clerr == CL_SUCCESS)
        {
          clerr = dt_opencl_copy_image_to_host(devid, bytes ? out_b : (void *)out_f, dout,
                                               roi_out.width, roi_out.height, bpp);
          if(clerr == CL_SUCCESS) ran_gpu = 1;
        }
      }
      if(din) dt_opencl_release_mem_object(din);
      if(dout) dt_opencl_release_mem_object(dout);
    }
    dt_opencl_unlock_device(devid);
  }
  else if(bytes)
    m->process_plain(m, c.piece, src, out_b, &roi_in, &roi_out);
  else
    m->process_plain(m, c.piece, src, out_f, &roi_in, &roi_out);

  /* did the module drop the cache line it was given? gamma does, for any
     nonzero display flag (gamma.c:328-329). */
  gboolean invalidated = FALSE;
  if(cfg->cache_entries > 0 && seeded != DT_INVALID_HASH)
  {
    gboolean still = FALSE;
    for(int k = DT_PIPECACHE_MIN; k < c.pipe->cache.entries; k++)
      if(c.pipe->cache.hash[k] == seeded) still = TRUE;
    invalidated = !still;
  }
  if(info)
  {
    // The ROI block occupies info[0..15): three 5-float rectangles, with an absent
    // one filled in. The process outcome therefore starts at 15, never inside it.
    p434_roi_io(&roi_in, &roi_out, NULL, info);
    if(ninfo > 15) info[15] = (float)ran_gpu;
    if(ninfo > 16) info[16] = (float)clerr;
    if(ninfo > 17) info[17] = (float)devid;
    if(ninfo > 18) info[18] = c.piece->enabled ? 1.f : 0.f;
    if(ninfo > 19) info[19] = invalidated ? 1.f : 0.f;
    if(ninfo > 20) info[20] = (float)out_ch;
    if(ninfo > 21) info[21] = (float)roi_in.width;
    if(ninfo > 22) info[22] = (float)roi_in.height;
    if(ninfo > 23) info[23] = cfg->use_opencl ? 1.f : 0.f;
  }
  const int snapshot_error = snapshot && (!cfg->use_opencl || ran_gpu)
                             ? p460_snapshot(snapshot, &c, TRUE) : 0;
  p434_finish(&c);
  if(cfg->use_opencl && !ran_gpu)
  {
    snprintf(g_err, sizeof g_err,
             "process_cl did not run: device %d, cl error %d (%s)", devid, clerr,
             clerr == DT_OPENCL_NODEVICE ? "no device"
             : clerr == DT_OPENCL_PROCESS_CL
                 ? (m->process_cl ? "the module declined to run it, which is how finalscale rejects an "
                                    "upscale on the device path (finalscale.c:145-153) and how a module "
                                    "with no device path answers"
                                  : "module has no process_cl")
             : clerr == CL_MEM_OBJECT_ALLOCATION_FAILURE ? "device allocation failed"
             : "kernel/queue error");
    return -3;
  }
  return snapshot_error;
}

DTB_API int dtb_p434_process(int32_t id, const char *module, const dtb_p434_t *cfg,
                            const void *in_ptr, size_t in_cap, float *out_f, void *out_b,
                            size_t out_cap, float *info, int ninfo)
{
  return p434_process(id, module, cfg, in_ptr, in_cap, out_f, out_b, out_cap, info, ninfo, NULL);
}

DTB_API int dtb_p460_process(int32_t id, const char *module, const dtb_p460_t *cfg,
                            const float *in, float *out, size_t nbytes, const char *path)
{
  if(strcmp(module, "colorbalancergb") != 0 && strcmp(module, "rgbcurve") != 0)
    return fail("unsupported p460 module");
  FILE *file = g_fopen(path, "wb");
  if(!file) return fail("cannot open p460 piece output");
  const dtb_p434_t direct = {
    .pipe_type = -1, .use_opencl = cfg->opencl, .w = cfg->w, .h = cfg->h,
    .x = cfg->x, .y = cfg->y, .scale = cfg->scale, .iscale = cfg->iscale,
    .buf_w = cfg->full_w, .buf_h = cfg->full_h, .in_channels = 4,
    .in_cst = IOP_CS_RGB, .work_profile = cfg->profile,
    .out_profile = -1, .icc_type = -1, .salt_slot = -1, .stored_orientation = -9999
  };
  const int status = p434_process(id, module, &direct, in, nbytes, out, NULL, nbytes,
                                  NULL, 0, file);
  if(fclose(file) && status == 0) return fail("closing p460 piece output failed");
  return status;
}

/* distort_mask: the one-channel copy/resample path (crop's plain copy, flip's
   byte permutation on a float lane, finalscale's masking resampler). */
DTB_API int dtb_p434_mask(int32_t id, const char *module, const dtb_p434_t *cfg, const float *in,
                          float *out, size_t out_cap, float *info, int ninfo)
{
  if(!in || !out) return fail("null buffer");
  p434_t c;
  if(p434_setup(id, module, cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  dt_iop_module_t *m = c.m;
  dt_iop_roi_t roi_out = { cfg->x, cfg->y, cfg->w, cfg->h, cfg->scale > 0 ? cfg->scale : 1.0f };
  dt_iop_roi_t roi_in = roi_out;
  if(cfg->ri_set)
  {
    roi_in.x = cfg->ri_x;
    roi_in.y = cfg->ri_y;
    roi_in.width = cfg->ri_w;
    roi_in.height = cfg->ri_h;
    roi_in.scale = cfg->ri_scale > 0 ? cfg->ri_scale : roi_out.scale;
  }
  else if(cfg->derive_roi == 1)
  {
    c.piece->buf_in.scale = roi_out.scale;
    c.piece->buf_out.scale = roi_out.scale;
    m->modify_roi_in(m, c.piece, &roi_out, &roi_in);
  }
  else if(cfg->derive_roi == 2)
  {
    c.piece->buf_in.scale = roi_out.scale;
    c.piece->buf_out.scale = roi_out.scale;
    m->modify_roi_out(m, c.piece, &roi_out, &roi_in);
  }
  c.piece->processed_roi_in = roi_in;
  c.piece->processed_roi_out = roi_out;
  const size_t need = (size_t)roi_out.width * (size_t)roi_out.height * sizeof(float);
  if(need > out_cap)
  {
    p434_finish(&c);
    return fail("mask output too small");
  }
  if(!m->distort_mask)
  {
    p434_finish(&c);
    return fail("module has no distort_mask");
  }
  m->distort_mask(m, c.piece, in, out, &roi_in, &roi_out);
  if(info)
  {
    /* the mask call reports geometry only; the third rectangle is absent, so the
       bridge leaves its placeholder in place rather than a zero a reader could
       mistake for a real rectangle */
    p434_roi_io(&roi_in, &roi_out, NULL, info);
  }
  p434_finish(&c);
  return 0;
}

DTB_API int dtb_p434_tiling(int32_t id, const char *module, const dtb_p434_t *cfg, float *info,
                            int ninfo)
{
  if(!info || ninfo < 7) return fail("tiling buffer too small");
  p434_t c;
  if(p434_setup(id, module, cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  dt_iop_module_t *m = c.m;
  dt_iop_roi_t in = { cfg->x, cfg->y, cfg->w, cfg->h, cfg->scale > 0 ? cfg->scale : 1.0f };
  dt_iop_roi_t out = in;
  m->modify_roi_out(m, c.piece, &out, &in);
  dt_iop_roi_t got = out;
  c.piece->buf_in = in;
  c.piece->buf_out = out;
  m->modify_roi_in(m, c.piece, &out, &got);
  dt_develop_tiling_t t;
  memset(&t, 0, sizeof t);
  t.factor_cl = t.maxbuf_cl = -1.0f;
  if(!m->tiling_callback)
  {
    p434_finish(&c);
    return fail("module has no tiling_callback");
  }
  m->tiling_callback(m, c.piece, &got, &out, &t);
  info[0] = t.factor;
  info[1] = t.factor_cl;
  info[2] = t.maxbuf;
  info[3] = t.maxbuf_cl;
  info[4] = (float)t.overhead;
  info[5] = (float)t.overlap;
  info[6] = (float)t.align;
  p434_finish(&c);
  return 0;
}

/* colorout's piece data, read with the layout the source declares
   (colorout.c:49-57): type, mode, three 65536-entry f32 LUTs, a `dt_colormatrix_t`,
   the LCMS transform and three triples of extrapolation coefficients.

   The struct is file-private, so it is replicated here. P4-45: the matrix member is
   a real `dt_colormatrix_t`, which carries `DT_ALIGNED_ARRAY` = `aligned(64)`
   (`DT:56,63`); spelling it as a plain `float[4][4]` (as P4-34 did) put `cmatrix`,
   `xform` and `unbounded_coeffs` 56 bytes - fourteen floats - short of the real
   offsets, so every `builtins-*` capture recorded the *inverse* where the fit should
   be.  The offsets below are asserted rather than trusted: a drift in darktable's
   own layout is a compile error here, not a silently mis-read fixture. */
typedef struct
{
  int type;
  int mode;
  float lut[3][0x10000];
  dt_colormatrix_t cmatrix;
  void *xform;
  float unbounded_coeffs[3][3];
} p434_colorout_piece_t;

_Static_assert(sizeof(dt_colormatrix_t) == 64, "dt_colormatrix_t is the DT_ALIGNED_ARRAY one");
_Static_assert(_Alignof(dt_colormatrix_t) == 64, "dt_colormatrix_t carries aligned(64)");
_Static_assert(sizeof(p434_colorout_piece_t) == 786624, "colorout piece size");
_Static_assert(offsetof(p434_colorout_piece_t, lut) == 8, "lut offset");
_Static_assert(offsetof(p434_colorout_piece_t, cmatrix) == 786496, "cmatrix offset");
_Static_assert(offsetof(p434_colorout_piece_t, xform) == 786560, "xform offset");
_Static_assert(offsetof(p434_colorout_piece_t, unbounded_coeffs) == 786568, "fit-triple offset");

/* The bug this replaces, pinned by its size so it cannot come back quietly: a plain
   `float cmatrix[4][4]` has alignment 4, so the compiler is free to place it two bytes
   after `lut`'s end, and every field behind it moves 56 bytes - fourteen floats -
   earlier. `builtins-*` then recorded `cmatrix[3][2..3]` (the inverse's first two
   entries) where the inverse should start and the inverse's flat 4..12 where the fit
   belongs. */
typedef struct
{
  int type;
  int mode;
  float lut[3][0x10000];
  float cmatrix_unaligned[4][4];
  void *xform;
  float unbounded_coeffs[3][3];
} p434_colorout_buggy_piece_t;

_Static_assert(_Alignof(float[4][4]) == 4, "an unaligned 4x4 float matrix has alignment 4");
_Static_assert((offsetof(p434_colorout_piece_t, cmatrix) - offsetof(p434_colorout_buggy_piece_t, cmatrix_unaligned)) / 4 == 14,
               "the misaligned replica was fourteen floats short, not some other distance");

/* The other replicas, audited in P4-45 against the size each module's own `init_pipe`
   actually asks the allocator for (the immediate in the shipped plugin DLL, read by
   `p445/p445_pieces.sh`):

     flip        malloc(0x4)              = 4      the harness reads 4
     crop        malloc(0x1c)             = 28     the harness reads 28
     finalscale  calloc(1, 0x4)           = 4      the harness reads 4
     colorout    calloc(1, 0xc00c0)       = 786624 the replica above is 786624
     gamma       no `init_pipe` at all: the allocation line is commented out
                 (`gamma.c:332`), so `piece->data` stays NULL and nothing reads it

   None of the other four is an aligned aggregate, so the defect above had no counterpart
   there; these pins keep it that way. `flip` and `finalscale` alias their params
   structs (`flip.c:49`, `finalscale.c:33`), each a single 32-bit field; `crop`'s is
   `{aspect, cx, cy, cw, ch, ratio_n, ratio_d}` (`crop.c:112-118`). */
typedef struct
{
  float aspect;
  float cx, cy, cw, ch;
  int ratio_n;
  int ratio_d;
} p434_crop_piece_t;

_Static_assert(sizeof(p434_crop_piece_t) == 28, "crop piece size, as its init_pipe allocates");
_Static_assert(offsetof(p434_crop_piece_t, aspect) == 0, "crop piece aspect offset");
_Static_assert(offsetof(p434_crop_piece_t, cx) == 4, "crop piece cx offset");
_Static_assert(offsetof(p434_crop_piece_t, ch) == 16, "crop piece ch offset");
_Static_assert(offsetof(p434_crop_piece_t, ratio_n) == 20, "crop piece ratio_n offset");
_Static_assert(offsetof(p434_crop_piece_t, ratio_d) == 24, "crop piece ratio_d offset");
_Static_assert(sizeof(int) == 4, "flip/finalscale pieces are one 32-bit field");

/* The offsets the fields really sit at, from `offsetof` on the replica above. The piece
   data `calloc` hands out is not 64-byte aligned (the source's own `init_pipe` is
   `calloc(1, sizeof(dt_iop_colorout_data_t))`), so every read is a `memcpy` from a byte
   base rather than through a 64-byte-aligned pointer type: the layout is what matters
   here, and forming a stronger-aligned lvalue would be the undefined part. */
#define P434_CO_TYPE_OFF ((size_t)offsetof(p434_colorout_piece_t, type))
#define P434_CO_MODE_OFF ((size_t)offsetof(p434_colorout_piece_t, mode))
#define P434_CO_LUT_OFF ((size_t)offsetof(p434_colorout_piece_t, lut))
#define P434_CO_CMATRIX_OFF ((size_t)offsetof(p434_colorout_piece_t, cmatrix))
#define P434_CO_XFORM_OFF ((size_t)offsetof(p434_colorout_piece_t, xform))
#define P434_CO_UNB_OFF ((size_t)offsetof(p434_colorout_piece_t, unbounded_coeffs))

/* One channel's 65536-entry shaper, which is `lut[k]` in the source's layout. */
#define P434_CO_LUT_CHANNEL(base, k)                                                                 \
  ((const char *)(base) + P434_CO_LUT_OFF + sizeof(float) * (size_t)0x10000 * (size_t)(k))

DTB_API int dtb_p434_piece_profile(int32_t id, const char *module, const dtb_p434_t *cfg,
                                   float *info, int ninfo, float *luts, int lut_n)
{
  if(!info || ninfo < 31) return fail("profile info buffer too small");
  p434_t c;
  if(p434_setup(id, module, cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  const char *base = (const char *)c.piece->data;
  if(!base)
  {
    p434_finish(&c);
    return fail("no piece data");
  }
  int type, mode;
  void *xform;
  memcpy(&type, base + P434_CO_TYPE_OFF, sizeof type);
  memcpy(&mode, base + P434_CO_MODE_OFF, sizeof mode);
  memcpy(&xform, base + P434_CO_XFORM_OFF, sizeof xform);
  info[0] = (float)type;
  info[1] = (float)mode;
  info[2] = xform ? 1.f : 0.f;
  /* the padded inverse, `dt_colormatrix_t` rows and all */
  memcpy(&info[3], base + P434_CO_CMATRIX_OFF, sizeof(float) * 16);
  /* the fit triples, `unbounded_coeffs[3][3]`, which is what `dt_iop_eval_exp` reads */
  memcpy(&info[19], base + P434_CO_UNB_OFF, sizeof(float) * 9);
  /* `d->lut[k][0]`, the per-channel linearity sentinel */
  for(int k = 0; k < 3; k++)
    memcpy(&info[28 + k], P434_CO_LUT_CHANNEL(base, k), sizeof(float));
  if(luts && lut_n > 0)
    for(int k = 0; k < 3; k++)
      memcpy(luts + (size_t)k * lut_n, P434_CO_LUT_CHANNEL(base, k), sizeof(float) * (size_t)lut_n);
  p434_finish(&c);
  return 0;
}

/* The ICC bytes the commit actually resolved. which 0 = the effective output
   profile the pipe publishes (pipe->output_profile_info), 1 = the export profile
   info taken from the pre-override params, 2 = the params' own requested type. */
DTB_API int dtb_p434_profile_bytes(int32_t id, const char *module, const dtb_p434_t *cfg,
                                   int which, uint8_t *out, int cap, float *info, int ninfo)
{
  p434_t c;
  if(p434_setup(id, module, cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  dt_colorspaces_color_profile_type_t type = DT_COLORSPACE_NONE;
  const char *filename = "";
  const dt_iop_order_iccprofile_info_t *pi = NULL;
  if(which == 0) pi = c.pipe->output_profile_info;
  else if(which == 1) pi = c.pipe->export_profile_info;
  if(pi)
  {
    type = pi->type;
    filename = pi->filename;
  }
  else if(which == 2 && c.m->params)
  {
    /* params are { enum type; char filename[512]; enum intent; } */
    const uint8_t *p = (const uint8_t *)c.m->params;
    memcpy(&type, p, sizeof(int));
    filename = (const char *)(p + 4);
  }
  const dt_colorspaces_color_profile_t *cp =
      dt_colorspaces_get_profile(type, filename, DT_PROFILE_DIRECTION_ANY);
  int written = 0;
  if(info) memset(info, 0, sizeof(float) * (size_t)ninfo);
  if(cp && cp->profile && out && cap > 0)
  {
    cmsUInt32Number size = 0;
    if(cmsSaveProfileToMem(cp->profile, NULL, &size) && size > 0 && (int)size <= cap
       && cmsSaveProfileToMem(cp->profile, out, &size))
    {
      written = (int)size;
      /* lcms stamps the creation date and the profile ID from the wall clock when
         it builds an in-memory profile, so the same capture run twice would differ
         in those header bytes alone. Both are replaced with the same fixed values
         the synthetic ICCs use, which makes the saved bytes a function of the
         profile's content. A profile that came from a file already has fixed bytes,
         so it is saved verbatim. */
      if(type != DT_COLORSPACE_FILE && size >= 100)
      {
        uint8_t *b = out;
        b[24] = 0x07; b[25] = 0xEA; /* 2026 */
        b[26] = 0x00; b[27] = 0x0C; /* December */
        b[28] = 0x00; b[29] = 0x0E; /* 14th */
        b[30] = b[31] = b[32] = b[33] = b[34] = b[35] = 0;
        memset(b + 84, 0, 16);
      }
      if(info)
      {
        if(ninfo > 0) info[0] = (float)written;
        if(ninfo > 1) info[1] = cmsIsMatrixShaper(cp->profile) ? 1.f : 0.f;
        if(ninfo > 2)
          info[2] = (cmsIsCLUT(cp->profile, INTENT_PERCEPTUAL, LCMS_USED_AS_OUTPUT)
                     || cmsIsCLUT(cp->profile, INTENT_RELATIVE_COLORIMETRIC, LCMS_USED_AS_OUTPUT)
                     || cmsIsCLUT(cp->profile, INTENT_ABSOLUTE_COLORIMETRIC, LCMS_USED_AS_OUTPUT)
                     || cmsIsCLUT(cp->profile, INTENT_SATURATION, LCMS_USED_AS_OUTPUT)) ? 1.f : 0.f;
        if(ninfo > 3) info[3] = (float)cmsGetColorSpace(cp->profile);
        if(ninfo > 4) info[4] = (float)cmsGetPCS(cp->profile);
        if(ninfo > 5) info[5] = (float)cmsGetDeviceClass(cp->profile);
        if(ninfo > 6) info[6] = (float)type;
        if(ninfo > 10) info[10] = 1.f;
      }
    }
  }
  if(info && ninfo > 7) info[7] = cp ? 1.f : 0.f;
  if(info && ninfo > 8) info[8] = (float)c.m->params_size;
  if(info && ninfo > 9) info[9] = (float)filename[0];
  p434_finish(&c);
  if(written <= 0)
  {
    snprintf(g_err, sizeof g_err, "profile bytes unavailable (type %d, '%s')", (int)type,
             filename ? filename : "");
    return -1;
  }
  return 0;
}

/* The active history row's params and the facts the framework reports about it,
   which is what a history version/size gate case needs. */
DTB_API int dtb_p434_history(int32_t id, const char *module, uint8_t *out, int cap, float *info,
                             int ninfo)
{
  if(ensure_dev(id)) return -1;
  int count = 0;
  dt_dev_history_item_t *h = active_hist(module, &count);
  if(info)
  {
    memset(info, 0, sizeof(float) * (size_t)ninfo);
    if(ninfo > 0) info[0] = (h && h->enabled) ? 1.f : 0.f;
    if(ninfo > 1) info[1] = (float)count;
    if(ninfo > 2) info[2] = (float)(h && h->module ? h->module->version() : -1);
    if(ninfo > 3) info[3] = (float)g_dev.history_end;
    if(ninfo > 4) info[4] = g_dev.history_updating ? 1.f : 0.f;
  }
  if(!h || !h->module) return fail("module not in history");
  const int n = (int)h->module->params_size;
  if(!out || cap < n) return fail("history buffer too small");
  memcpy(out, h->params, (size_t)n);
  return n;
}

DTB_API int dtb_p434_exif_bits(int exif)
{
  return (int)dt_image_orientation_to_flip_bits(exif);
}

DTB_API int dtb_p434_set_orientation(int32_t id, int value)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *im = dt_image_cache_get(id, 'w');
  if(!im) return fail("image cache miss");
  im->orientation = (dt_image_orientation_t)value;
  g_dev.image_storage.orientation = im->orientation;
  dt_image_cache_write_release(im, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

DTB_API int dtb_p434_get_orientation(int32_t id)
{
  if(!dt_is_valid_imgid(id)) return -1000;
  const dt_image_t *im = dt_image_cache_get(id, 'r');
  if(!im) return -1000;
  const int v = (int)im->orientation;
  dt_image_cache_read_release(im);
  return v;
}

DTB_API int dtb_p434_set_image_geom(int32_t id, int p_w, int p_h, int orient)
{
  if(ensure_dev(id)) return -1;
  dt_image_t *im = dt_image_cache_get(id, 'w');
  if(!im) return fail("image cache miss");
  if(p_w > 0 && p_h > 0)
  {
    im->p_width = p_w;
    im->p_height = p_h;
    g_dev.image_storage.p_width = p_w;
    g_dev.image_storage.p_height = p_h;
  }
  if(orient != -9999)
  {
    im->orientation = (dt_image_orientation_t)orient;
    g_dev.image_storage.orientation = im->orientation;
  }
  dt_image_cache_write_release(im, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

/* dt_image_t.usercrop is stored as [top, left, bottom, right], which is the order
   crop's reload_defaults reads it in (crop.c:882-893): dp->cx = usercrop[1],
   dp->cy = usercrop[0], dp->cw = usercrop[3], dp->ch = usercrop[2]. */
DTB_API int dtb_p434_get_usercrop(int32_t id, float *box, int n)
{
  if(!box || n < 4) return fail("usercrop buffer too small");
  if(!dt_is_valid_imgid(id)) return fail("invalid image id");
  const dt_image_t *im = dt_image_cache_get(id, 'r');
  if(!im) return fail("image cache miss");
  for(int i = 0; i < 4; i++) box[i] = im->usercrop[i];
  dt_image_cache_read_release(im);
  return 0;
}

DTB_API int dtb_p434_set_usercrop(int32_t id, const float *box, int n)
{
  if(!box || n < 4) return fail("usercrop buffer too small");
  if(ensure_dev(id)) return -1;
  dt_image_t *im = dt_image_cache_get(id, 'w');
  if(!im) return fail("image cache miss");
  for(int i = 0; i < 4; i++)
  {
    im->usercrop[i] = box[i];
    g_dev.image_storage.usercrop[i] = box[i];
  }
  dt_image_cache_write_release(im, DT_IMAGE_CACHE_RELAXED);
  return 0;
}

/* develop.c:2650 always hands the live module (self->dev is valid there), while
   the preset-migration path passes NULL. Both are reachable, so the choice is a
   case parameter rather than a harness assumption. The loop is
   dt_iop_legacy_params' own (imageop.c:1364-1414): a multi-step chain such as
   crop's v1 -> v2 -> v3 keeps calling until the current version is reached, and
   `out_info[5]` reports how many steps ran. */
static int p434_legacy_body(dt_iop_module_so_t *so, dt_iop_module_t *live,
                            const uint8_t *old_bytes, int old_n, int old_version, int with_dev,
                            uint8_t *out, int out_cap, float *out_info);

DTB_API int dtb_legacy_params_dev(const char *module, const uint8_t *old_bytes, int old_n,
                                  int old_version, int with_dev, uint8_t *out, int out_cap,
                                  float *out_info)
{
  if(!module || !old_bytes || !out) return fail("null argument");
  if(!g_inited) return fail("dtb_init has not been called");
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(strcmp(so->op, module)) continue;
    if(!so->legacy_params) return fail("module has no legacy_params");
    /* the module is always handed over (develop.c:2650 passes hist->module, and
       the preset and style paths pass their own instance); what differs between
       those call sites is whether the instance has a dev, so with_dev 1 runs it as
       the history reader does and with_dev 0 runs it with self->dev NULL, which is
       the preset-migration state flip's own legacy_params tests. */
    dt_iop_module_t *live = NULL;
    if(g_dev_open)
      for(GList *i = g_dev.iop; i; i = g_list_next(i))
      {
        dt_iop_module_t *cc = i->data;
        if(!strcmp(cc->op, module))
        {
          live = cc;
          break;
        }
      }
    if(!live) return fail("module instance not in the develop");
    dt_develop_t *saved_dev = live->dev;
    if(!with_dev) live->dev = NULL;
    const int rc = p434_legacy_body(so, live, old_bytes, old_n, old_version, with_dev, out, out_cap,
                                    out_info);
    live->dev = saved_dev;
    return rc;
  }
  snprintf(g_err, sizeof g_err, "unknown module: %s", module);
  return -1;
}

/* The conversion itself, with the module instance already prepared. Kept separate
   so dtb_legacy_params_dev can restore self->dev on every exit path. */
static int p434_legacy_body(dt_iop_module_so_t *so, dt_iop_module_t *live,
                            const uint8_t *old_bytes, int old_n, int old_version, int with_dev,
                            uint8_t *out, int out_cap, float *out_info)
{
  {
    float cur[2] = { 0.f, 0.f };
    dtb_module_info(so->op, cur);
    const int current = (int)cur[0];

    /* A direct probe bypasses the framework's version gate: the plan asks for the
       module's own answer to a version it never had ("other direct legacy requests
       return 1") separately from what the history reader does with the same bytes.
       with_dev = 2 selects that; 0/1 reproduce develop.c's two call sites. */
    if(with_dev == 2)
    {
      void *np = NULL;
      int32_t nsize = 0;
      int nver = -1;
      const int rc = so->legacy_params(live, old_bytes, old_version, &np, &nsize, &nver);
      if(out_info)
      {
        out_info[0] = (float)rc;
        out_info[1] = (float)nver;
        out_info[2] = (float)(rc == 0 ? nsize : 0);
        out_info[3] = (float)current;
        out_info[4] = live ? 1.f : 0.f;
        out_info[5] = -3.f;
      }
      if(rc != 0 || !np) return 0;
      if(nsize > out_cap)
      {
        free(np);
        return fail("legacy params buffer too small");
      }
      memcpy(out, np, (size_t)nsize);
      const int n = nsize;
      free(np);
      return n;
    }

    /* For a blob at the current version develop.c copies it (2630) and never calls
       the module; for one from a newer darktable it installs the module defaults
       (2638-2647). Neither is a legacy conversion, so both are reported by
       out_info[5] = -1 (copy through) and -2 (future version, defaults) rather
       than being folded into the chain below. */
    if(old_version >= current)
    {
      const int copy = old_version == current;
      const int n = copy ? (old_n < out_cap ? old_n : out_cap) : 0;
      if(copy) memcpy(out, old_bytes, (size_t)n);
      if(out_info)
      {
        out_info[0] = 0.f;
        out_info[1] = (float)current;
        out_info[2] = (float)n;
        out_info[3] = (float)current;
        out_info[4] = live ? 1.f : 0.f;
        out_info[5] = copy ? -1.f : -2.f;
      }
      return n;
    }

    /* the framework's loop: keep converting until the requested version is the
       current one, which for crop's v1 means running the v2 repair as well */
    void *oparams = malloc((size_t)old_n);
    memcpy(oparams, old_bytes, (size_t)old_n);
    int32_t osize = old_n;
    int cversion = old_version;
    int steps = 0;
    int ret = 0;
    void *params = NULL;
    int32_t params_size = 0;
    int version = current;
    if(out_info)
    {
      out_info[0] = 0.f;
      out_info[1] = (float)old_version;
      out_info[2] = 0.f;
      out_info[3] = (float)current;
      out_info[4] = live ? 1.f : 0.f;
      out_info[5] = 0.f;
    }
    while(cversion < current)
    {
      params = NULL;
      params_size = 0;
      version = current;
      ret = so->legacy_params(live, oparams, cversion, &params, &params_size, &version);
      steps++;
      if(ret == 1)
      {
        free(oparams);
        if(out_info)
        {
          out_info[0] = 1.f;
          out_info[1] = (float)version;
        }
        return 0;
      }
      if(ret == -1) { free(oparams); if(out_info) out_info[0] = -1.f; return 0; }
      cversion = version;
      free(oparams);
      oparams = params;
      osize = params_size;
    }
    if(out_info)
    {
      out_info[0] = (float)ret;
      out_info[1] = (float)version;
      out_info[2] = (float)(params ? params_size : 0);
      out_info[3] = (float)current;
      out_info[4] = live ? 1.f : 0.f;
      out_info[5] = (float)steps;
    }
    if(!params)
    {
      free(oparams);
      return 0;
    }
    if(params_size > out_cap)
    {
      free(params);
      snprintf(g_err, sizeof g_err, "legacy params need %d bytes, buffer is %d", (int)params_size,
               out_cap);
      return -1;
    }
    memcpy(out, params, (size_t)params_size);
    const int n = params_size;
    free(params);
    return n;
  }
}

DTB_API int dtb_conf_set(const char *name, const char *value, double number, int kind)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!name) return fail("null conf name");
  switch(kind)
  {
    case 0: dt_conf_set_string(name, value ? value : ""); break;
    case 1: dt_conf_set_float(name, (float)number); break;
    case 2: dt_conf_set_int(name, (int)number); break;
    case 3: dt_conf_set_bool(name, number != 0.0); break;
    default: return fail("bad conf kind");
  }
  return 0;
}

DTB_API int dtb_conf_get(const char *name, char *buf, size_t n, double *number)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!name) return fail("null conf name");
  const char *s = dt_conf_get_string_const(name);
  if(buf && n > 1) g_strlcpy(buf, s ? s : "", n);
  if(number) *number = s ? dt_calculator_solve(1, s) : 0.0;
  return 0;
}

/* The global profile state colorout's commit reads. -999 leaves a field alone,
   which is how a case sets only one of the two monitor slots. */
DTB_API int dtb_p434_color_profiles(int display_type, const char *display_name, int display_intent,
                                    int display2_type, const char *display2_name, int display2_intent,
                                    int softproof_type, const char *softproof_name,
                                    int softproof_intent, int mode)
{
  if(!g_inited) return fail("dtb_init has not been called");
  dt_colorspaces_t *cp = darktable.color_profiles;
  if(!cp) return fail("no color profiles");
  if(display_type != -999) cp->display_type = (dt_colorspaces_color_profile_type_t)display_type;
  if(display_name) g_strlcpy(cp->display_filename, display_name, sizeof cp->display_filename);
  if(display_intent != -999) cp->display_intent = (dt_iop_color_intent_t)display_intent;
  if(display2_type != -999) cp->display2_type = (dt_colorspaces_color_profile_type_t)display2_type;
  if(display2_name) g_strlcpy(cp->display2_filename, display2_name, sizeof cp->display2_filename);
  if(display2_intent != -999) cp->display2_intent = (dt_iop_color_intent_t)display2_intent;
  if(softproof_type != -999) cp->softproof_type = (dt_colorspaces_color_profile_type_t)softproof_type;
  if(softproof_name) g_strlcpy(cp->softproof_filename, softproof_name, sizeof cp->softproof_filename);
  if(softproof_intent != -999) cp->softproof_intent = (dt_iop_color_intent_t)softproof_intent;
  if(mode != -999) cp->mode = (dt_colorspaces_color_mode_t)mode;
  return 0;
}

/* Which interpolator DT_INTERPOLATION_USERPREF resolves to right now: the
   preference finalscale's sampling reads, with the factory fallback included. */
DTB_API int dtb_p434_interpolator(float *out, int n, char *name, size_t nn)
{
  if(!g_inited) return fail("dtb_init has not been called");
  const dt_interpolation_t *itor = dt_interpolation_new(DT_INTERPOLATION_USERPREF);
  if(!itor) return fail("no interpolator");
  if(out)
  {
    if(n > 0) out[0] = (float)itor->id;
    if(n > 1) out[1] = (float)itor->width;
  }
  if(name && nn > 1) g_strlcpy(name, itor->name ? itor->name : "?", nn);
  return 0;
}

/* The module's introspection fields in declaration order, as
   "offset\tsize\ttype\tname\tdescription" lines. The harness uses this to
   confirm the params layout it packs rather than assuming one. */
DTB_API int dtb_p434_fields(const char *module, char *buf, size_t n)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(!module || !buf || n < 2) return fail("bad argument");
  buf[0] = 0;
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(strcmp(so->op, module)) continue;
    if(!so->get_introspection_linear) return fail("module has no introspection");
    dt_introspection_field_t *i = so->get_introspection_linear();
    if(!i) return fail("no introspection");
    size_t used = 0;
    for(; i->header.type != DT_INTROSPECTION_TYPE_NONE; i++)
    {
      if(i->header.type == DT_INTROSPECTION_TYPE_STRUCT) continue;
      char line[512];
      snprintf(line, sizeof line, "%u\t%u\t%s\t%s\t%s\n", (unsigned)i->header.offset,
               (unsigned)i->header.size, i->header.type_name,
               i->header.field_name ? i->header.field_name : "",
               i->header.description ? i->header.description : "");
      const size_t len = strlen(line);
      if(used + len + 1 >= n) break;
      memcpy(buf + used, line, len + 1);
      used += len;
    }
    return (int)used;
  }
  snprintf(g_err, sizeof g_err, "unknown module: %s", module);
  return -1;
}

/* ---- synthetic ICCs for colorout's LUT-sentinel and LCMS cases ------------ */

/* Stamp reproducible header bytes (fixed date, no profile ID) and write. */
static int p434_write_icc(cmsHPROFILE h, const char *path, int *size_out)
{
  cmsUInt32Number size = 0;
  if(!cmsSaveProfileToMem(h, NULL, &size) || size == 0) return fail("lcms2: size");
  void *mem = malloc(size);
  if(!mem) return fail("lcms2: no memory");
  if(!cmsSaveProfileToMem(h, mem, &size))
  {
    free(mem);
    return fail("lcms2: serialize");
  }
  if(size >= 100)
  {
    uint8_t *b = mem;
    b[24] = 0x07; b[25] = 0xEA; /* 2026 */
    b[26] = 0x00; b[27] = 0x0C; /* December */
    b[28] = 0x00; b[29] = 0x0E; /* 14th */
    b[30] = b[31] = b[32] = b[33] = b[34] = b[35] = 0;
    memset(b + 84, 0, 16);
  }
  FILE *f = fopen(path, "wb");
  if(!f)
  {
    free(mem);
    return fail("cannot write ICC");
  }
  fwrite(mem, 1, size, f);
  fclose(f);
  free(mem);
  if(size_out) *size_out = (int)size;
  return 0;
}

/* kind 0/3 = gamma 1.0 (linear: lcms flags the LUT as linear either way),
   kind 1 = gamma 2.2 (a recognized parametric curve), kind 2 = a monotone
   sampled table lcms cannot invert analytically (nonlinear, not parametric). */
static cmsToneCurve *p434_trc(int kind)
{
  if(kind == 1) return cmsBuildGamma(NULL, 2.2);
  if(kind == 0 || kind == 3) return cmsBuildGamma(NULL, 1.0);
  const int n = 1024;
  cmsUInt16Number tab[1024];
  for(int i = 0; i < n; i++)
  {
    const double x = i / (double)(n - 1);
    const double y = 0.5 * pow(x, 0.9) + 0.5 * pow(x, 0.5);
    double v = y * 65535.0;
    if(v < 0) v = 0;
    if(v > 65535) v = 65535;
    tab[i] = (cmsUInt16Number)(v + 0.5);
  }
  return cmsBuildTabulatedToneCurve16(NULL, n, tab);
}

DTB_API int dtb_p434_write_matrix_shaper_icc(const char *path, const char *desc, int r, int g,
                                             int b, int narrow, int *size_out)
{
  cmsCIExyY wp = { 0.3127, 0.3290, 1.0 };
  cmsCIExyYTRIPLE tri = { { 0.6400, 0.3300, 1.0 }, { 0.3000, 0.6000, 1.0 },
                          { 0.1500, 0.0600, 1.0 } };
  if(narrow)
  {
    /* pull the three primaries toward the white point, which shrinks the gamut
       while keeping it a valid matrix shaper: a saturated Rec.2020 colour then
       lands outside it */
    const double k = 0.35, gx = 0.3127, gy = 0.3290;
    cmsCIExyY *dst[3] = { &tri.Red, &tri.Green, &tri.Blue };
    for(int i = 0; i < 3; i++)
    {
      dst[i]->x = gx + k * (dst[i]->x - gx);
      dst[i]->y = gy + k * (dst[i]->y - gy);
      dst[i]->Y = 1.0;
    }
  }
  cmsToneCurve *curves[3] = { p434_trc(r), p434_trc(g), p434_trc(b) };
  if(!curves[0] || !curves[1] || !curves[2])
  {
    for(int i = 0; i < 3; i++)
      if(curves[i]) cmsFreeToneCurve(curves[i]);
    return fail("lcms2: trc");
  }
  cmsHPROFILE h = cmsCreateRGBProfile(&wp, &tri, curves);
  for(int i = 0; i < 3; i++) cmsFreeToneCurve(curves[i]);
  if(!h) return fail("lcms2: cmsCreateRGBProfile");
  cmsSetProfileVersion(h, 2.1);
  {
    cmsMLU *mlu = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(mlu, "en", "US", desc ? desc : "LUMINEXIS P4-34 matrix shaper");
    cmsWriteTag(h, cmsSigProfileDescriptionTag, mlu);
    cmsMLUfree(mlu);
    mlu = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(mlu, "en", "US", "CC0 / generated by tools/module_oracle");
    cmsWriteTag(h, cmsSigCopyrightTag, mlu);
    cmsMLUfree(mlu);
  }
  const int rc = p434_write_icc(h, path, size_out);
  cmsCloseProfile(h);
  return rc;
}

DTB_API int dtb_p434_write_clut_icc(const char *path, const char *desc, int intent_clut,
                                    int size_out_bits, int *size_out)
{
  /* v4, Lab PCS, RGB device space, output class, no colorant/TRC tags at all:
     cmsIsMatrixShaper is false and only an output-direction LUT makes it usable.
     intent_clut selects which BToA tag is written; -1 writes all of them. */
  (void)size_out_bits;
  cmsHPROFILE h = cmsCreateProfilePlaceholder(NULL);
  if(!h) return fail("lcms2: no profile");
  cmsSetProfileVersion(h, 4.3);
  cmsSetDeviceClass(h, cmsSigOutputClass);
  cmsSetColorSpace(h, cmsSigRgbData);
  cmsSetPCS(h, cmsSigLabData);
  cmsSetHeaderRenderingIntent(h, INTENT_PERCEPTUAL);
  {
    cmsMLU *mlu = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(mlu, "en", "US", desc ? desc : "LUMINEXIS P4-34 CLUT only");
    cmsWriteTag(h, cmsSigProfileDescriptionTag, mlu);
    cmsMLUfree(mlu);
    mlu = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(mlu, "en", "US", "CC0 / generated by tools/module_oracle");
    cmsWriteTag(h, cmsSigCopyrightTag, mlu);
    cmsMLUfree(mlu);
  }
  {
    cmsCIEXYZ wp = { 0.9642, 1.0, 0.8249 };
    cmsWriteTag(h, cmsSigMediaWhitePointTag, &wp);
  }
  cmsPipeline *pl = cmsPipelineAlloc(NULL, 3, 3);
  if(!pl)
  {
    cmsCloseProfile(h);
    return fail("lcms2: no pipeline");
  }
  {
    const int n = 2;
    const size_t grid = (size_t)n * n * n;
    cmsUInt16Number *tab = calloc(3 * grid, sizeof(cmsUInt16Number));
    size_t k = 0;
    for(int rr = 0; rr < n; rr++)
      for(int gg = 0; gg < n; gg++)
        for(int bb = 0; bb < n; bb++)
        {
          tab[3 * k + 0] = (cmsUInt16Number)(rr ? 60000 : 4000);
          tab[3 * k + 1] = (cmsUInt16Number)(gg ? 60000 : 4000);
          tab[3 * k + 2] = (cmsUInt16Number)(bb ? 60000 : 4000);
          k++;
        }
    cmsStage *clut = cmsStageAllocCLut16bit(NULL, n, 3, 3, tab);
    free(tab);
    if(!clut || !cmsPipelineInsertStage(pl, cmsAT_BEGIN, clut))
    {
      cmsPipelineFree(pl);
      cmsCloseProfile(h);
      return fail("lcms2: CLUT stage failed");
    }
  }
  const cmsTagSignature tags[3] = { cmsSigBToA0Tag, cmsSigBToA1Tag, cmsSigBToA2Tag };
  int wrote = 0;
  for(int i = 0; i < 3; i++)
  {
    if(intent_clut >= 0 && i != intent_clut) continue;
    if(cmsWriteTag(h, tags[i], pl)) wrote++;
  }
  cmsPipelineFree(pl);
  if(!wrote)
  {
    cmsCloseProfile(h);
    return fail("lcms2: no BToA tag written");
  }
  const int rc = p434_write_icc(h, path, size_out);
  cmsCloseProfile(h);
  return rc;
}

/* develop.c's post-read decisions for one history row, driven through the same
   dt_iop_legacy_params() the file uses (imageop.c:1364-1414). See the header for
   which lines each step reproduces and why the sidecar reader itself is not
   driven from here. */
DTB_API int dtb_p434_history_row(const char *module, const uint8_t *old_bytes, int old_n,
                                 int modversion, int row_enabled, uint8_t *out_params,
                                 int out_cap, float *info, int ninfo)
{
  if(!module || !old_bytes || !out_params) return fail("null argument");
  if(!g_inited) return fail("dtb_init has not been called");
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(strcmp(so->op, module)) continue;
    dt_iop_module_t *m = NULL;
    if(g_dev_open)
      for(GList *i = g_dev.iop; i; i = g_list_next(i))
      {
        dt_iop_module_t *cc = i->data;
        if(!strcmp(cc->op, module))
        {
          m = cc;
          break;
        }
      }
    if(!m) return fail("module instance not in the develop");
    const int current = m->version();
    const int32_t psize = (int32_t)m->params_size;
    if(out_cap < psize) return fail("history row buffer too small");

    float f_enabled = row_enabled ? 1.f : 0.f;
    float f_survived = 1.f;
    float f_legacy = 0.f;
    float f_flip_repair = 0.f;
    float f_always_on = 0.f;

    /* the version+size gate at develop.c:2628-2637: an exact match is a plain
       copy and the module is never called */
    const gboolean exact = (modversion == current && old_n == psize);
    if(exact)
      memcpy(out_params, old_bytes, (size_t)psize);
    else if(modversion > current)
    {
      /* 2638-2647: an unknown newer version falls back to the defaults */
      memcpy(out_params, m->default_params, (size_t)psize);
    }
    else
    {
      /* 2649-2686: the framework's conversion loop */
      void *np = out_params;
      const int rc = dt_iop_legacy_params(m, old_bytes, old_n, modversion, &np, current);
      if(rc == 1)
      {
        f_survived = 0.f;
        if(info)
        {
          memset(info, 0, sizeof(float) * (size_t)ninfo);
          if(ninfo > 0) info[0] = 0.f;
          if(ninfo > 1) info[1] = 0.f;
          if(ninfo > 5) info[5] = (float)current;
        }
        return 0;
      }
      f_legacy = 1.f;
      /* 2688-2696: a disabled migrated v1 flip row is replaced with the defaults
         and enabled */
      if(!strcmp(module, "flip") && !row_enabled && labs(modversion) == 1)
      {
        memcpy(out_params, m->default_params, (size_t)psize);
        f_enabled = 1.f;
        f_flip_repair = 1.f;
      }
    }

    /* 2699-2701: an always-on module is always on */
    if(m->default_enabled && m->hide_enable_button && f_enabled < 0.5f)
    {
      f_enabled = 1.f;
      f_always_on = 1.f;
    }

    if(info)
    {
      memset(info, 0, sizeof(float) * (size_t)ninfo);
      if(ninfo > 0) info[0] = f_enabled;
      if(ninfo > 1) info[1] = f_survived;
      if(ninfo > 2) info[2] = f_legacy;
      if(ninfo > 3) info[3] = f_flip_repair;
      if(ninfo > 4) info[4] = f_always_on;
      if(ninfo > 5) info[5] = (float)current;
      if(ninfo > 6) info[6] = (float)m->default_enabled;
      if(ninfo > 7) info[7] = (float)m->hide_enable_button;
    }
    return psize;
  }
  snprintf(g_err, sizeof g_err, "unknown module: %s", module);
  return -1;
}

/* ================= P4-48: shadhi / bilat / atrous =========================== */

/* The piece layouts these three modules declare, replicated with the offsets they
   really have. Following P4-45, every size and offset is asserted rather than
   trusted: a drift in darktable's own layout is then a compile error here, not a
   fixture that silently read the wrong bytes. */

/* iop/shadhi.c:94-108. Every member is 4 bytes, so the struct is 44 with no padding.
   Note commit_params stores highlights ahead of whitepoint (shadhi.c:635-636), which
   is the order this replica uses - the order of the *piece*, not of the params. */
typedef struct
{
  int order;
  float radius;
  float shadows;
  float highlights;
  float whitepoint;
  float compress;
  float shadows_ccorrect;
  float highlights_ccorrect;
  unsigned int flags;
  float low_approximation;
  int shadhi_algo;
} p448_shadhi_piece_t;

_Static_assert(sizeof(p448_shadhi_piece_t) == 44, "shadhi piece size");
_Static_assert(offsetof(p448_shadhi_piece_t, highlights) == 12, "shadhi piece highlights offset");
_Static_assert(offsetof(p448_shadhi_piece_t, whitepoint) == 16, "shadhi piece whitepoint offset");
_Static_assert(offsetof(p448_shadhi_piece_t, flags) == 32, "shadhi piece flags offset");
_Static_assert(offsetof(p448_shadhi_piece_t, shadhi_algo) == 40, "shadhi piece algo offset");

/* iop/bilat.c:58: the piece data IS the params struct. */
typedef struct
{
  int mode;
  float sigma_r;
  float sigma_s;
  float detail;
  float midtone;
} p448_bilat_piece_t;

_Static_assert(sizeof(p448_bilat_piece_t) == 20, "bilat piece size");
_Static_assert(offsetof(p448_bilat_piece_t, sigma_r) == 4, "bilat piece sigma_r offset");
_Static_assert(offsetof(p448_bilat_piece_t, midtone) == 16, "bilat piece midtone offset");

/* iop/atrous.c:112-117: an int32 and five curve pointers. The curves themselves are
   darktable's `dt_draw_curve_t`, whose fields this file only reports verbatim - the
   anchors, the tangent array's presence, and the sampled table's resolution. */
typedef struct
{
  int32_t octaves;
  const void *curve[5];
} p448_atrous_piece_t;

_Static_assert(sizeof(p448_atrous_piece_t) == 48, "atrous piece size on x64");
_Static_assert(offsetof(p448_atrous_piece_t, curve) == 8, "atrous piece curve offset");

/* P4-48 needs the built-in preset table, which lives in darktable's own SQLite
   database. libdarktable links libsqlite3-0.dll (objdump -p shows it in the import
   table), and so does this bridge, so both share one implementation and one
   connection - the alternative, vendoring a second SQLite, would put two
   implementations on one handle. `sqlite3_stmt` comes from that same header. */
#define P448_ROW SQLITE_ROW
#define P448_TRANSIENT SQLITE_TRANSIENT

/* shadhi's committed piece, as the module's own commit_params leaves it. */
DTB_API int dtb_p448_shadhi_piece(int32_t id, const dtb_p434_t *cfg, float *out, int n)
{
  if(!cfg || !out || n < 11) return fail("piece buffer too small");
  p434_t c;
  if(p434_setup(id, "shadhi", cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  const p448_shadhi_piece_t *d = (const p448_shadhi_piece_t *)c.piece->data;
  if(!d)
  {
    p434_finish(&c);
    return fail("shadhi: no piece data");
  }
  out[0] = (float)d->order;
  out[1] = d->radius;
  out[2] = d->shadows;
  out[3] = d->highlights;
  out[4] = d->whitepoint;
  out[5] = d->compress;
  out[6] = d->shadows_ccorrect;
  out[7] = d->highlights_ccorrect;
  out[8] = (float)d->flags; /* exact: these flags are small integers */
  out[9] = d->low_approximation;
  out[10] = (float)d->shadhi_algo;
  if(n > 11) out[11] = c.piece->process_cl_ready ? 1.f : 0.f;
  if(n > 12) out[12] = c.piece->process_tiling_ready ? 1.f : 0.f;
  p434_finish(&c);
  return 0;
}

/* bilat's committed piece, the same way. out[0..4] mode, sigma_r, sigma_s, detail,
   midtone; out[5] process_cl_ready, out[6] process_tiling_ready. */
DTB_API int dtb_p448_bilat_piece(int32_t id, const dtb_p434_t *cfg, float *out, int n)
{
  if(!cfg || !out || n < 7) return fail("piece buffer too small");
  p434_t c;
  if(p434_setup(id, "bilat", cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  const p448_bilat_piece_t *d = (const p448_bilat_piece_t *)c.piece->data;
  if(!d)
  {
    p434_finish(&c);
    return fail("bilat: no piece data");
  }
  out[0] = (float)d->mode;
  out[1] = d->sigma_r;
  out[2] = d->sigma_s;
  out[3] = d->detail;
  out[4] = d->midtone;
  out[5] = c.piece->process_cl_ready ? 1.f : 0.f;
  out[6] = c.piece->process_tiling_ready ? 1.f : 0.f;
  p434_finish(&c);
  return 0;
}

/* atrous' committed piece and the anchors its five curves carry after commit_params
   has applied the mix in place (atrous.c:679-693). out[0] octaves as committed,
   [1] process_cl_ready, [2] process_tiling_ready, then per curve (five of them) the
   six (x, y) pairs in its anchor array - 60 floats - and finally each curve's
   spline type, anchor count, box and sample resolution. The anchor count is read
   from darktable's own `dt_draw_curve_t`, so a change to the commit's anchor handling
   shows up as a different count rather than as silently shifted values. */
DTB_API int dtb_p448_atrous_piece(int32_t id, const dtb_p434_t *cfg, float *out, int n)
{
  /* three header floats, then sixteen per curve (spline type, anchor count, two box
     values and six x/y pairs), then five per curve for the sample table: 108 in all.
     The count is spelled out here and in the header, because a short buffer would be
     written past its end - which is exactly what a first version of this function did
     and what made the process crash later. */
  const int need = 3 + 5 * 16 + 5 * 5;
  if(!cfg || !out || n < need) return fail("atrous piece buffer too small (needs 108 floats)");
  _Static_assert(sizeof(dt_draw_curve_t) > 0, "gui/draw.h must be included for the curve layout");
  p434_t c;
  if(p434_setup(id, "atrous", cfg, &c)) return -1;
  if(p434_commit(&c))
  {
    p434_finish(&c);
    return -1;
  }
  const p448_atrous_piece_t *d = (const p448_atrous_piece_t *)c.piece->data;
  if(!d)
  {
    p434_finish(&c);
    return fail("atrous: no piece data");
  }
  out[0] = (float)d->octaves;
  out[1] = c.piece->process_cl_ready ? 1.f : 0.f;
  out[2] = c.piece->process_tiling_ready ? 1.f : 0.f;
  int o = 3;
  for(int ch = 0; ch < 5; ch++)
  {
    const dt_draw_curve_t *cv = (const dt_draw_curve_t *)d->curve[ch];
    if(!cv)
    {
      for(int k = 0; k < 16; k++) out[o++] = -1.f;
      continue;
    }
    /* CurveData at the head of dt_draw_curve_t: spline type, the box, the anchor
       count, then the anchors (common/curve_tools.h:63-74, gui/draw.h:41-45) */
    out[o++] = (float)cv->c.m_spline_type;
    out[o++] = (float)cv->c.m_numAnchors;
    out[o++] = cv->c.m_min_x;
    out[o++] = cv->c.m_max_y;
    for(int k = 0; k < 6; k++)
    {
      out[o++] = cv->c.m_anchors[k].x;
      out[o++] = cv->c.m_anchors[k].y;
    }
  }
  for(int ch = 0; ch < 5; ch++)
  {
    const dt_draw_curve_t *cv = (const dt_draw_curve_t *)d->curve[ch];
    out[o++] = cv ? (float)cv->csample.m_samplingRes : -1.f;
    out[o++] = cv ? (float)cv->csample.m_outputRes : -1.f;
    out[o++] = cv && cv->csample.m_Samples ? 1.f : 0.f;
    out[o++] = 0.f;
    out[o++] = 0.f;
  }
  p434_finish(&c);
  return 0;
}

/* The shipped module's own `process()`, with the module's committed piece and the
   ROI state a real pipe presents, on a caller buffer: the same direct path P4-22
   used, for these three (all four-lane Lab, no profiles, no geometry callbacks).
   Its output is the oracle every stage replica is validated against.
   w/h is the ROI, `scale` the ROI scale, `iscale` the piece's, buf_w/buf_h the full
   buffer - the three numbers these modules' sigma arithmetic reads
   (shadhi.c:354, bilat.c:341, atrous.c:237). */
DTB_API int dtb_p448_process(int32_t id, const char *module, const void *in_ptr, int w, int h,
                             float scale, float iscale, int buf_w, int buf_h, float *out_ptr,
                             size_t out_cap, float *info, int ninfo)
{
  if(!module || !in_ptr || !out_ptr || w <= 0 || h <= 0) return fail("bad argument");
  dtb_direct_in_t cfg;
  memset(&cfg, 0, sizeof cfg);
  cfg.w = w;
  cfg.h = h;
  cfg.x = 0;
  cfg.y = 0;
  cfg.scale = scale > 0 ? scale : 1.0f;
  cfg.iscale = iscale > 0 ? iscale : 1.0f;
  cfg.buf_w = buf_w > 0 ? buf_w : w;
  cfg.buf_h = buf_h > 0 ? buf_h : h;
  cfg.work_profile = -1;
  cfg.out_profile = -1;
  cfg.in_channels = 4;
  cfg.in_datatype = 0;
  cfg.in_cst = 1; /* Lab: what these three modules take */
  cfg.pipe = 0;
  cfg.salt_slot = -1;
  cfg.derive_roi = 0;
  cfg.derive_profiles = 0;
  cfg.use_opencl = 0;
  dtb_desc_t din, dout;
  memset(&din, 0, sizeof din);
  memset(&dout, 0, sizeof dout);
  int roi_io[10] = { 0 };
  const int rc = dtb_process_direct_prof(id, module, in_ptr, &cfg, out_ptr, out_cap, &din, &dout,
                                         roi_io, NULL);
  if(rc != 0) return rc;
  if(info)
  {
    if(ninfo > 0) info[0] = (float)din.channels;
    if(ninfo > 1) info[1] = (float)din.cst;
    if(ninfo > 2) info[2] = (float)dout.channels;
    if(ninfo > 3) info[3] = (float)dout.cst;
    if(ninfo > 4) info[4] = (float)roi_io[2];
    if(ninfo > 5) info[5] = (float)roi_io[3];
    if(ninfo > 6) info[6] = (float)roi_io[7];
    if(ninfo > 7) info[7] = (float)roi_io[8];
  }
  return 0;
}

/* The OpenCL half of the same call: process_cl() on the device, with the same
   descriptor. A case that asked for OpenCL and did not get it is a recorded
   failure (-3 with the reason), never a silent CPU capture. */
DTB_API int dtb_p448_process_cl(int32_t id, const char *module, const void *in_ptr, int w, int h,
                                float scale, float iscale, int buf_w, int buf_h, float *out_ptr,
                                size_t out_cap, float *cl_state, int ncl)
{
  if(!module || !in_ptr || !out_ptr || w <= 0 || h <= 0) return fail("bad argument");
  dtb_direct_in_t cfg;
  memset(&cfg, 0, sizeof cfg);
  cfg.w = w;
  cfg.h = h;
  cfg.scale = scale > 0 ? scale : 1.0f;
  cfg.iscale = iscale > 0 ? iscale : 1.0f;
  cfg.buf_w = buf_w > 0 ? buf_w : w;
  cfg.buf_h = buf_h > 0 ? buf_h : h;
  cfg.work_profile = -1;
  cfg.out_profile = -1;
  cfg.in_channels = 4;
  cfg.in_datatype = 0;
  cfg.in_cst = 1;
  cfg.salt_slot = -1;
  cfg.use_opencl = 1;
  float cl[3] = { 0.f, 0.f, 0.f };
  const int rc = dtb_process_direct_prof(id, module, in_ptr, &cfg, out_ptr, out_cap, NULL, NULL,
                                         NULL, cl);
  if(cl_state)
    for(int i = 0; i < ncl && i < 3; i++) cl_state[i] = cl[i];
  return rc;
}

/* The OpenMP thread count darktable is running with, and a setter for it. The
   bilateral splat and the EAW residue loop both divide their work by this number
   (bilateral.c:186-188, atrous.c:341), so a fixture records it and the plan's
   `threads` axis is driven through darktable's own variable, not invented here. */
DTB_API int dtb_threads(int nthreads)
{
  if(!g_inited) return fail("dtb_init has not been called");
  if(nthreads > 0)
  {
    darktable.num_openmp_threads = nthreads;
#ifdef _OPENMP
    omp_set_num_threads(nthreads);
#endif
  }
  return (int)dt_get_num_threads();
}

/* The module's own commit_params, driven exactly as the pipe does, with the piece
   geometry the case asks for: tiling_callback needs the ROIs and the piece's own
   iscale, which dtb_p434_tiling already presents, so this only adds the shadhi,
   bilat and atrous piece readers above and the process path. */

/* The module's history version and params size, so the harness can assert them
   against what these dossiers document (shadhi v5/48, bilat v3/20, atrous v2/248). */
DTB_API int dtb_p448_params(const char *module, float *out, int n)
{
  if(!module || !out || n < 4) return fail("bad argument");
  if(!g_inited) return fail("dtb_init has not been called");
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(strcmp(so->op, module)) continue;
    if(!so->get_introspection) return fail("module has no introspection");
    dt_introspection_t *in = so->get_introspection();
    out[0] = (float)in->params_version;
    out[1] = (float)in->size;
    return 0;
  }
  snprintf(g_err, sizeof g_err, "unknown module: %s", module);
  return -1;
}

/* A built-in preset's params, read from darktable's own preset table after its
   init_presets() ran at module load, so a fixture records what the shipped preset
   really contains rather than a re-derivation of the generator's formulas.
   `name` is the untranslated built-in name; the table stores "_builtin_<name>".
   out: [0] found, [1] the enabled flag, [2] the blend colourspace, then the params
   blob. Returns the params byte count, or negative. */
DTB_API int dtb_p448_preset(const char *module, const char *name, uint8_t *out_params,
                            int params_cap, float *info, int ninfo)
{
  if(!module || !name || !out_params) return fail("bad argument");
  if(!g_inited) return fail("dtb_init has not been called");
  int psize = 0;
  const char *op = NULL;
  for(GList *l = darktable.iop; l; l = g_list_next(l))
  {
    dt_iop_module_so_t *so = l->data;
    if(strcmp(so->op, module)) continue;
    if(!so->get_introspection) return fail("module has no introspection");
    psize = (int)so->get_introspection()->size;
    op = so->op;
    break;
  }
  if(!op) return fail("unknown module");
  if(psize > params_cap) return fail("preset buffer too small");
  if(info)
    for(int i = 0; i < ninfo; i++) info[i] = 0.f;
  gchar *key = g_strdup_printf("_builtin_%s", name);
  sqlite3_stmt *stmt = NULL;
  const int rc = sqlite3_prepare_v2(dt_database_get(darktable.db),
                                    "SELECT op_params, enabled, op_version FROM data.presets"
                                    " WHERE operation = ?1 AND name = ?2"
                                    " ORDER BY rowid DESC LIMIT 1",
                                    -1, &stmt, NULL);
  if(rc != SQLITE_OK)
  {
    g_free(key);
    snprintf(g_err, sizeof g_err, "preset query failed: sqlite3 %d", rc);
    return -1;
  }
  sqlite3_bind_text(stmt, 1, op, -1, P448_TRANSIENT);
  sqlite3_bind_text(stmt, 2, key, -1, P448_TRANSIENT);
  int found = 0, bytes = 0;
  if(sqlite3_step(stmt) == P448_ROW)
  {
    const void *blob = sqlite3_column_blob(stmt, 0);
    const int len = sqlite3_column_bytes(stmt, 0);
    if(blob && len == psize)
    {
      memcpy(out_params, blob, (size_t)len);
      bytes = len;
      found = 1;
    }
    if(info)
    {
      if(ninfo > 0) info[0] = 1.f;
      if(ninfo > 1) info[1] = (float)sqlite3_column_int(stmt, 1);
      if(ninfo > 2) info[2] = (float)sqlite3_column_int(stmt, 2);
    }
  }
  sqlite3_finalize(stmt);
  if(!found)
  {
    if(info && ninfo > 0) info[0] = 0.f;
    snprintf(g_err, sizeof g_err, "preset not found: %s %s", module, key);
  }
  g_free(key);
  return found ? bytes : -1;
}

/* Which built-in presets the module registered, in the table's own order, as a
   newline-separated list. A plan case names presets by their user-visible name; this
   is how the harness proves it found the one the module really added. */
DTB_API int dtb_p448_presets(const char *module, char *buf, size_t n)
{
  if(!module || !buf || n < 2) return fail("bad argument");
  if(!g_inited) return fail("dtb_init has not been called");
  buf[0] = 0;
  sqlite3_stmt *stmt = NULL;
  if(sqlite3_prepare_v2(dt_database_get(darktable.db),
                        "SELECT name FROM data.presets WHERE operation = ?1"
                        " ORDER BY writeprotect DESC, rowid",
                        -1, &stmt, NULL)
     != SQLITE_OK)
    return fail("preset list query");
  sqlite3_bind_text(stmt, 1, module, -1, P448_TRANSIENT);
  size_t used = 0;
  while(sqlite3_step(stmt) == P448_ROW)
  {
    const char *row = (const char *)sqlite3_column_text(stmt, 0);
    if(!row) continue;
    const size_t len = strlen(row);
    if(used + len + 2 >= n) break;
    memcpy(buf + used, row, len);
    used += len;
    buf[used++] = '\n';
    buf[used] = 0;
  }
  sqlite3_finalize(stmt);
  return 0;
}

/* The commit-time history-row decision for a legacy blob of these three modules,
   reusing P4-34's `dtb_p434_history_row` (same develop.c lines). Nothing extra is
   needed: `legacy_params()` itself is `dtb_legacy_params`, which drives the module's
   own callback. */

