/* Option-B stub: drive darktable's pixelpipe headless from C via libdarktable (no GUI, no darktable-cli).
   usage: dt_stub.exe <raw> <xmp|-> <out.f32> <configdir> <cachedir>
   Exports through a custom in-memory "format" module whose write_image() receives the 32-bit float
   RGB buffer (linear Rec.2020) straight from the pixelpipe; the stub dumps it as raw float32 + prints dims. */
#include <stdio.h>
#include <string.h>
#include "common/darktable.h"
#include "common/film.h"
#include "common/image.h"
#include "common/image_cache.h"
#include "common/exif.h"
#include "imageio/imageio_common.h"
#include "imageio/imageio_module.h"

static float *g_buf = NULL; static int g_w, g_h;
static const char *g_out;

static const char *f_name(void) { return "stub"; }
static void f_noop(dt_imageio_module_format_t *s) { (void)s; }
static size_t f_params_size(dt_imageio_module_format_t *s) { (void)s; return sizeof(dt_imageio_module_data_t); }
static void *f_get_params(dt_imageio_module_format_t *s) { (void)s; return calloc(1, sizeof(dt_imageio_module_data_t)); }
static void f_free_params(dt_imageio_module_format_t *s, dt_imageio_module_data_t *d) { (void)s; free(d); }
static int f_set_params(dt_imageio_module_format_t *s, const void *p, const int n) { (void)s;(void)p;(void)n; return 0; }
static const char *f_mime(dt_imageio_module_data_t *d) { (void)d; return "application/x-raw"; }
static const char *f_ext(dt_imageio_module_data_t *d) { (void)d; return "f32"; }
static int f_bpp(dt_imageio_module_data_t *d) { (void)d; return 32; }
static int f_levels(dt_imageio_module_data_t *d) { (void)d; return IMAGEIO_RGB | IMAGEIO_FLOAT; }
static int f_flags(dt_imageio_module_data_t *d) { (void)d; return FORMAT_FLAGS_NO_TMPFILE; }
static int f_write(dt_imageio_module_data_t *d, const char *fn, const void *in, dt_colorspaces_color_profile_type_t ot,
                   const char *of, void *exif, int el, dt_imgid_t id, int n, int t, struct dt_dev_pixelpipe_t *p, const gboolean em)
{
  (void)fn;(void)ot;(void)of;(void)exif;(void)el;(void)id;(void)n;(void)t;(void)p;(void)em;
  g_w = d->width; g_h = d->height;
  FILE *f = fopen(g_out, "wb"); fwrite(in, sizeof(float) * 4, (size_t)g_w * g_h, f); fclose(f); /* RGBA float stride */
  return 0;
}

int main(int argc, char **argv)
{
  if(argc < 6) return 2;
  g_out = argv[3];
  char *dtargs[] = { "dt_stub", "--configdir", argv[4], "--cachedir", argv[5], "--library", ":memory:",
                     "--conf", "write_sidecar_files=never", "--disable-opencl", NULL };
  int dtc = 10;
  if(dt_init(dtc, dtargs, FALSE, FALSE, NULL)) { fprintf(stderr, "dt_init failed\n"); return 1; }
  gchar *dir = g_path_get_dirname(argv[1]);
  dt_film_t film; dt_filmid_t fid = dt_film_new(&film, dir);
  dt_imgid_t id = dt_image_import(fid, argv[1], TRUE, FALSE);
  if(!dt_is_valid_imgid(id)) { fprintf(stderr, "import failed\n"); return 1; }
  if(strcmp(argv[2], "-"))
  {
    dt_image_t *im = dt_image_cache_get(id, 'w');
    if(dt_exif_xmp_read(im, argv[2], FALSE)) { fprintf(stderr, "xmp failed\n"); return 1; }
    dt_image_cache_write_release(im, DT_IMAGE_CACHE_RELAXED);
  }
  dt_imageio_module_format_t fmt; memset(&fmt, 0, sizeof fmt);
  fmt.name = f_name; fmt.gui_cleanup = f_noop; fmt.gui_reset = f_noop; fmt.init = f_noop; fmt.cleanup = f_noop;
  fmt.params_size = f_params_size; fmt.get_params = f_get_params; fmt.free_params = f_free_params; fmt.set_params = f_set_params;
  fmt.mime = f_mime; fmt.extension = f_ext; fmt.bpp = f_bpp; fmt.levels = f_levels; fmt.flags = f_flags; fmt.write_image = f_write;
  dt_imageio_module_data_t *fd = fmt.get_params(&fmt);
  dt_export_metadata_t md; md.flags = dt_lib_export_metadata_default_flags(); md.list = NULL;
  gboolean fail = dt_imageio_export_with_flags(id, "stub.f32", &fmt, fd, TRUE, FALSE, TRUE, FALSE, FALSE, 1.0, FALSE, NULL,
                      FALSE, FALSE, DT_COLORSPACE_LIN_REC2020, NULL, DT_INTENT_RELATIVE_COLORIMETRIC, NULL, NULL, 1, 1, &md, -1);
  printf("export fail=%d w=%d h=%d\n", fail, g_w, g_h);
  dt_cleanup();
  return fail ? 1 : 0;
}
