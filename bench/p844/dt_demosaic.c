/* SPDX-License-Identifier: GPL-3.0-or-later */
#include <glib/gstdio.h>
#include "common/darktable.h"
#include "common/film.h"
#include "common/image.h"
#include "common/mipmap_cache.h"
#include "common/opencl.h"
#include "develop/develop.h"
#include "develop/imageop.h"
#include "develop/imageop_math.h"
#include "develop/pixelpipe_hb.h"
#include "imageio/imageio_module.h"

static __typeof__(((dt_iop_module_t *)0)->process_plain) shipped_process;
static const char *fixture_path, *output_path;
static gboolean sample, gpu, resident;
static gint64 resident_ns;
static int device = DT_DEVICE_CPU;
static int calls, succeeded, team_size;

static gboolean invoke(dt_iop_module_t *module, dt_dev_pixelpipe_iop_t *piece,
                       const void *input, void *output,
                       const dt_iop_roi_t *in, const dt_iop_roi_t *out)
{
  if(!gpu)
  {
    shipped_process(module, piece, input, output, in, out);
    return TRUE;
  }
  if(!module->process_cl) return FALSE;
  const int prior = piece->pipe->devid;
  piece->pipe->devid = device;
  const gboolean was_enabled = darktable.opencl->enabled;
  darktable.opencl->enabled = TRUE;
  dt_opencl_events_reset(device);
  cl_mem src = dt_opencl_copy_host_to_image(device, (void *)input, in->width, in->height, sizeof(float));
  cl_mem dst = dt_opencl_alloc_device(device, out->width, out->height, 4 * sizeof(float));
  gboolean ok = src && dst && dt_opencl_finish(device);
  const gint64 start = g_get_monotonic_time();
  ok = ok && module->process_cl(module, piece, src, dst, in, out) == CL_SUCCESS;
  if(resident)
  {
    /* Resident input to resident output, without the two transfers. */
    ok = dt_opencl_finish(device) && ok;
    resident_ns = 1000 * (g_get_monotonic_time() - start);
  }
  if(ok) ok = dt_opencl_copy_image_to_host(device, output, dst, out->width, out->height, 4 * sizeof(float)) == CL_SUCCESS;
  ok = dt_opencl_finish(device) && ok;
  ok = dt_opencl_events_flush(device, TRUE) == CL_SUCCESS && ok;
  dt_opencl_release_mem_object(src);
  dt_opencl_release_mem_object(dst);
  darktable.opencl->enabled = was_enabled;
  piece->pipe->devid = prior;
  return ok;
}
static void capture(dt_iop_module_t *module, dt_dev_pixelpipe_iop_t *piece,
                    const void *input, void *output,
                    const dt_iop_roi_t *in, const dt_iop_roi_t *out)
{
  ++calls;
  const uint32_t filters = piece->filters;
  if(calls != 1 || in->x || in->y || out->x || out->y
     || in->scale != 1.0f || out->scale != 1.0f || in->width != out->width
     || in->height != out->height || in->width < 24 || in->height < 24
     || !filters || (module->dev->image_storage.flags & DT_IMAGE_4BAYER)
     || piece->dsc_in.datatype != TYPE_FLOAT || piece->dsc_in.channels != 1
     || piece->dsc_out.datatype != TYPE_FLOAT || piece->dsc_out.channels != 4)
  {
    fprintf(stderr, "P844 unsupported demosaic input or tiled callback\n");
    return;
  }

  /* Probe actual OpenMP team width outside the timed call. */
  #pragma omp parallel
  {
    #pragma omp single
    team_size = omp_get_num_threads();
  }
  if(team_size != 32 || darktable.num_openmp_threads != 32) return;
  const size_t pixels = (size_t)in->width * in->height;
  const size_t bytes = pixels * sizeof(float);
  /* The shipped stage may tile. Record that branch without changing the input. */
  const size_t required = bytes * (5 + (filters == 9 ? 25 : gpu ? 10 : 2));
  const size_t available = gpu ? dt_opencl_get_device_available(device) : dt_get_available_mem();
  if(!available) { fprintf(stderr, "P844 no resolved memory budget\n"); return; }
  printf("P844_STAGE_MEMORY available=%zu direct_need=%zu\n", available, required);
  uint32_t header[4] = { in->width, in->height, filters, 0 };
  const float maximum = dt_iop_get_processed_maximum(piece);
  memcpy(header + 3, &maximum, sizeof(maximum));

  memset(output, 0, bytes * 4);
  if(!invoke(module, piece, input, output, in, out)) return;
  memset(output, 0, bytes * 4);
  const gint64 start = sample ? g_get_monotonic_time() : 0;
  if(!invoke(module, piece, input, output, in, out)) return;
  const gint64 ns = resident ? resident_ns : sample ? 1000 * (g_get_monotonic_time() - start) : 0;
  if(sample && ns <= 0) return;

  GChecksum *checksum = g_checksum_new(G_CHECKSUM_SHA256);
  g_checksum_update(checksum, (const guchar *)header, sizeof(header));
  g_checksum_update(checksum, (const guchar *)piece->xtrans, 36);
  g_checksum_update(checksum, input, bytes);
  if(strcmp(fixture_path, "-"))
  {
    FILE *file = g_fopen(fixture_path, "wb");
    if(!file) return;
    const gboolean written = fwrite(header, sizeof(header), 1, file) == 1
        && fwrite(piece->xtrans, 36, 1, file) == 1 && fwrite(input, bytes, 1, file) == 1;
    if(fclose(file) || !written) return;
  }
  if(!g_file_set_contents(output_path, output, bytes * 4, NULL)) return;

  printf("P844\tdemosaic\t%s\t%s\t%d\t0,0,%d,%d,1\tf32-mosaic-to-camera-rgb\twarm-once"
         "\tgreen=off,smooth=off,capture=off\t%s\n",
         filters == 9 ? "markesteijn-1" : "rcd", gpu ? "gpu" : "cpu", team_size, in->width, in->height,
         g_checksum_get_string(checksum));
  g_checksum_free(checksum);
  if(sample) printf("P844_NS\t%" G_GINT64_FORMAT "\n", ns);
  succeeded = 1;
}

int main(int argc, char **argv)
{
  if((argc != 9 && argc != 10) || (strcmp(argv[8], "proof") && strcmp(argv[8], "sample") && strcmp(argv[8], "resident")))
  {
    fprintf(stderr, "usage: p844-dt RAW DATADIR MODULEDIR CONFIG CACHE FIXTURE|- OUTPUT proof|sample\n");
    return 2;
  }
  fixture_path = argv[6];
  output_path = argv[7];
  gpu = argc == 10 && !strcmp(argv[9], "gpu");
  resident = gpu && !strcmp(argv[8], "resident");
  sample = resident || !strcmp(argv[8], "sample");
  char *args[] = {
    argv[0], "--datadir", argv[2], "--moduledir", argv[3], "--configdir", argv[4],
    "--cachedir", argv[5], "--library", ":memory:", "--threads", "32",
    "--conf", gpu ? "opencl=TRUE" : "opencl=FALSE", "--conf", "write_sidecar_files=never",
    "--conf", "resourcelevel=large", NULL, NULL
  };
  int n = g_strv_length(args);
  if(!gpu) args[n++] = "--disable-opencl";
  if(dt_init(n, args, FALSE, FALSE, NULL)) return 3;
  if(gpu)
  {
    if(!dt_opencl_running()) return 3;
    device = dt_opencl_lock_device(DT_DEV_PIXELPIPE_EXPORT);
    if(device <= DT_DEVICE_CPU) return 3;
    dt_opencl_check_tuning(device);
    printf("P844_ADAPTER\t%s\n", darktable.opencl->dev[device].cname);
    /* The fixture must be taken at exactly the same host-side callback. */
    darktable.opencl->enabled = FALSE;
  }
  dt_film_t film;
  char *dir = g_path_get_dirname(argv[1]);
  const dt_filmid_t filmid = dt_film_new(&film, dir);
  g_free(dir);
  const dt_imgid_t id = dt_image_import(filmid, argv[1], TRUE, FALSE);
  if(!dt_is_valid_imgid(id)) return 4;

  dt_develop_t dev;
  dt_dev_init(&dev, FALSE);
  dt_dev_load_image(&dev, id);
  dt_mipmap_buffer_t raw;
  dt_mipmap_cache_get(&raw, id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
  if(!raw.buf || !raw.width || !raw.height) return 5;
  dt_dev_pixelpipe_t pipe;
  if(!dt_dev_pixelpipe_init_export(&pipe, raw.width, raw.height, IMAGEIO_RGB | IMAGEIO_FLOAT, FALSE))
    return 6;
  dt_ioppr_resync_modules_order(&dev);
  dt_dev_pixelpipe_set_input(&pipe, &dev, (float *)raw.buf, raw.width, raw.height, raw.iscale);
  dt_dev_pixelpipe_create_nodes(&pipe, &dev);
  dt_dev_pixelpipe_synch_all(&pipe, &dev);
  dt_dev_pixelpipe_disable_after(&pipe, "demosaic");

  dt_iop_module_t *module = NULL;
  for(const GList *it = pipe.nodes; it; it = it->next)
  {
    dt_dev_pixelpipe_iop_t *piece = it->data;
    if(!piece->enabled || strcmp(piece->module->op, "demosaic")) continue;
    module = piece->module;
    void *params = g_memdup2(module->default_params, module->params_size);
    /* Method IDs from iop/demosaic.c: RCD = 5, Markesteijn 1-pass = 1025. */
    const int method = dev.image_storage.buf_dsc.filters == 9 ? 1025 : 5;
    *(int *)module->get_p(params, "demosaicing_method") = method;
    *(int *)module->get_p(params, "green_eq") = 0;
    *(int *)module->get_p(params, "color_smoothing") = 0;
    *(gboolean *)module->get_p(params, "cs_enabled") = FALSE;
    module->commit_params(module, params, &pipe, piece);
    g_free(params);
    shipped_process = module->process_plain;
    module->process_plain = capture;
    break;
  }
  if(!shipped_process) return 7;
  dt_dev_pixelpipe_get_dimensions(&pipe, &dev, pipe.iwidth, pipe.iheight,
                                 &pipe.processed_width, &pipe.processed_height);
  const gboolean error = dt_dev_pixelpipe_process_no_gamma(&pipe, &dev, 0, 0,
                                       pipe.processed_width, pipe.processed_height, 1.0f);
  module->process_plain = shipped_process;
  dt_dev_pixelpipe_cleanup(&pipe);
  dt_mipmap_cache_release(&raw);
  dt_dev_cleanup(&dev);
  if(gpu) dt_opencl_unlock_device(device);
  dt_cleanup();
  if(error || calls != 1 || !succeeded)
  {
    fprintf(stderr, "P844 capture incomplete: calls=%d team=%d\n", calls, team_size);
    return 8;
  }
  return 0;
}

