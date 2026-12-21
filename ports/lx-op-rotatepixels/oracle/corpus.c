/* Capture the input received by rotatepixels in a default-history RAW pixelpipe. */
#include <omp.h>
#include <stdio.h>
#include "common/darktable.h"
#include "common/film.h"
#include "common/image.h"
#include "common/iop_order.h"
#include "common/mipmap_cache.h"
#include "control/conf.h"
#include "develop/develop.h"
#include "develop/imageop.h"
#include "develop/pixelpipe_hb.h"
#include "imageio/imageio_module.h"

static const char *capture_file;
static int captured;
static __typeof__(((dt_iop_module_t *)0)->process_plain) original;

static void put(FILE *file, const void *data, size_t size)
{
  if(fwrite(data, 1, size, file) != size) exit(3);
}

static void capture(dt_iop_module_t *module, dt_dev_pixelpipe_iop_t *piece,
                    const void *input, void *output,
                    const dt_iop_roi_t *roi_in, const dt_iop_roi_t *roi_out)
{
  if(captured || piece->colors != 4) exit(4);
  const dt_image_t *image = &module->dev->image_storage;
  FILE *file = fopen(capture_file, "wb");
  if(!file) exit(3);
  put(file, &image->fuji_rotation_pos, 4);
  put(file, &image->pixel_aspect_ratio, 4);
  put(file, &piece->iscale, 4);
  put(file, &piece->buf_in, sizeof(*roi_in));
  put(file, roi_in, sizeof(*roi_in));
  put(file, roi_out, sizeof(*roi_out));
  const uint32_t options[] = { 0, 0, 0, 0, (uint32_t)piece->enabled, 137 };
  put(file, options, sizeof(options));
  for(int i = 0; i < 137; i++)
  {
    const float point[] = { (float)(i * 13 % 159 - 51) / 8.0f,
                            (float)(i * 37 % 181 - 59) / 7.0f };
    put(file, point, sizeof(point));
  }
  put(file, input, (size_t)roi_in->width * roi_in->height * 4 * sizeof(float));
  fclose(file);
  printf("raw rotation=%u aspect=%.9g full=%dx%d supplied=%dx%d output=%dx%d\n",
         image->fuji_rotation_pos, image->pixel_aspect_ratio,
         piece->buf_in.width, piece->buf_in.height,
         roi_in->width, roi_in->height, roi_out->width, roi_out->height);
  captured++;
  original(module, piece, input, output, roi_in, roi_out);
}

int main(int argc, char **argv)
{
  if(argc != 7)
  {
    fprintf(stderr, "usage: corpus raw input-capture datadir moduledir configdir cachedir\n");
    return 2;
  }
  capture_file = argv[2];
  char *args[] = {argv[0], "--datadir", argv[3], "--moduledir", argv[4],
                  "--configdir", argv[5], "--cachedir", argv[6], "--library", ":memory:",
                  "--conf", "write_sidecar_files=never", "--disable-opencl", NULL};
  if(dt_init(14, args, FALSE, FALSE, NULL)) return 3;
  darktable.num_openmp_threads = 4;
  omp_set_dynamic(0);
  omp_set_num_threads(4);
  dt_conf_set_string("plugins/lighttable/export/pixel_interpolator", "lanczos3");

  gchar *dir = g_path_get_dirname(argv[1]);
  dt_film_t film;
  dt_filmid_t fid = dt_film_new(&film, dir);
  g_free(dir);
  if(fid <= 0) return 3;
  dt_imgid_t id = dt_image_import(fid, argv[1], TRUE, FALSE);
  if(!dt_is_valid_imgid(id)) return 3;

  dt_develop_t dev;
  dt_dev_init(&dev, FALSE);
  dt_dev_load_image(&dev, id);
  dt_mipmap_buffer_t mip;
  dt_mipmap_cache_get(&mip, id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
  if(!mip.buf) return 3;
  dt_dev_pixelpipe_t pipe = {0};
  if(!dt_dev_pixelpipe_init_cached(&pipe, 0, 40, 4)) return 3;
  pipe.type = DT_DEV_PIXELPIPE_EXPORT;
  pipe.levels = IMAGEIO_RGB | IMAGEIO_FLOAT;
  dt_ioppr_resync_modules_order(&dev);
  dt_dev_pixelpipe_set_icc(&pipe, DT_COLORSPACE_LIN_REC2020, NULL, DT_INTENT_RELATIVE_COLORIMETRIC);
  dt_dev_pixelpipe_set_input(&pipe, &dev, (float *)mip.buf, mip.width, mip.height, mip.iscale);
  dt_dev_pixelpipe_create_nodes(&pipe, &dev);
  dt_dev_pixelpipe_synch_all(&pipe, &dev);

  dt_iop_module_t *rotate = NULL;
  for(GList *item = pipe.nodes; item; item = g_list_next(item))
  {
    dt_dev_pixelpipe_iop_t *piece = item->data;
    if(!strcmp(piece->module->op, "rotatepixels"))
    {
      if(!piece->enabled) return 4;
      rotate = piece->module;
      break;
    }
  }
  if(!rotate || !rotate->process_plain) return 4;
  for(GList *item = g_list_last(pipe.nodes); item; item = g_list_previous(item))
  {
    dt_dev_pixelpipe_iop_t *piece = item->data;
    if(piece->module == rotate) break;
    piece->enabled = FALSE;
  }
  original = rotate->process_plain;
  rotate->process_plain = capture;

  int width, height;
  dt_dev_pixelpipe_get_dimensions(&pipe, &dev, pipe.iwidth, pipe.iheight, &width, &height);
  const gboolean failed = dt_dev_pixelpipe_process_no_gamma(&pipe, &dev, 0, 0, width, height, 1.0f);
  rotate->process_plain = original;
  dt_dev_pixelpipe_cleanup(&pipe);
  dt_mipmap_cache_release(&mip);
  dt_dev_cleanup(&dev);
  dt_cleanup();
  return failed || captured != 1 ? 4 : 0;
}
