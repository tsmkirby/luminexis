/* Benchmark driver linked against the shipped darktable and JPEG libraries. */
#include <glib/gstdio.h>
#include <stdio.h>
#include <jpeglib.h>
#include <lcms2.h>
#include <omp.h>
#include <setjmp.h>
#include "common/darktable.h"
#include "common/film.h"
#include "common/history.h"
#include "common/image_cache.h"
#include "common/opencl.h"
#include "control/conf.h"
#include "develop/pixelpipe_hb.h"
#include "imageio/imageio_common.h"

static dt_imageio_module_format_t *jpeg_format;
static const char *calibration;
static gint64 encode_start;
static gboolean used_opencl;

static int observe_write(dt_imageio_module_data_t *params, const char *filename,
                         const void *input, dt_colorspaces_color_profile_type_t profile,
                         const char *profile_file, void *exif, int exif_size, dt_imgid_t id,
                         int num, int total, dt_dev_pixelpipe_t *pipe, gboolean masks)
{
  used_opencl = pipe && pipe->opencl_enabled;
  if(calibration)
  {
    FILE *raw = g_fopen(calibration, "wb");
    if(!raw) return 1;
    const uint8_t *rgba = input;
    uint8_t *rgb = g_malloc((size_t)params->width * 3);
    gboolean ok = TRUE;
    for(int y = 0; y < params->height && ok; ++y)
    {
      for(int x = 0; x < params->width; ++x)
        memcpy(rgb + (size_t)x * 3, rgba + ((size_t)y * params->width + x) * 4, 3);
      ok = fwrite(rgb, 3, params->width, raw) == (size_t)params->width;
    }
    g_free(rgb);
    if(fclose(raw) || !ok) return 1;
  }
  encode_start = g_get_monotonic_time();
  return jpeg_format->write_image(params, filename, input, profile, profile_file,
                                  exif, exif_size, id, num, total, pipe, masks);
}

static dt_imgid_t import_edit(const char *photo, const char *xmp)
{
  dt_film_t film;
  char *parent = g_path_get_dirname(photo);
  const dt_filmid_t film_id = dt_film_new(&film, parent);
  g_free(parent);
  const dt_imgid_t id = dt_image_import(film_id, photo, TRUE, FALSE);
  if(!dt_is_valid_imgid(id) || dt_history_load_and_apply(id, xmp, TRUE)) return NO_IMGID;
  return id;
}

static gboolean export_photo(const dt_imgid_t id, const char *file, double scale,
                             gboolean record, gboolean gpu)
{
  dt_imageio_module_data_t *params = jpeg_format->get_params(jpeg_format);
  if(!params) return FALSE;
  dt_imageio_module_format_t observed = *jpeg_format;
  observed.write_image = observe_write;
  dt_export_metadata_t metadata = { .flags = DT_META_EXIF | DT_META_METADATA | DT_META_GEOTAG | DT_META_TAG };
  encode_start = 0;
  used_opencl = FALSE;
  dt_mipmap_cache_evict_at_size(id, DT_MIPMAP_FULL);
  const gint64 start = g_get_monotonic_time();
  // Split the shipped mipmap decode from render, within the total. Release
  // the read lock so the shipped exporter can reacquire the newly decoded mip.
  dt_mipmap_buffer_t raw;
  dt_mipmap_cache_get(&raw, id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
  const gboolean have_raw = raw.buf && raw.width && raw.height;
  dt_mipmap_cache_release(&raw);
  const gint64 decoded = g_get_monotonic_time();
  const int prior_errors = gpu ? darktable.opencl->error_count : 0;
  const gboolean failed = !have_raw || dt_imageio_export(id, file, &observed, params,
      TRUE, FALSE, scale != 1.0, scale, TRUE, FALSE,
      DT_COLORSPACE_SRGB, NULL, DT_INTENT_RELATIVE_COLORIMETRIC,
      NULL, NULL, 1, 1, &metadata);
  const gint64 done = g_get_monotonic_time();
  const gboolean ok = !failed && encode_start >= decoded && used_opencl == gpu
      && (!gpu || prior_errors == darktable.opencl->error_count);
  if(ok && record)
    printf("P863_DT_JPEG\t%" G_GINT64_FORMAT "\t%" G_GINT64_FORMAT "\t%" G_GINT64_FORMAT
           "\t%" G_GINT64_FORMAT "\t%d\t%d\t%s\n", (done-start)*1000, (decoded-start)*1000,
           (encode_start-decoded)*1000, (done-encode_start)*1000, params->width, params->height, file);
  jpeg_format->free_params(jpeg_format, params);
  return ok;
}

static gboolean raw_signature(const dt_imgid_t id)
{
  dt_mipmap_buffer_t raw;
  dt_mipmap_cache_get(&raw, id, DT_MIPMAP_FULL, DT_MIPMAP_BLOCKING, 'r');
  const dt_image_t *img = dt_image_cache_get(id, 'r');
  const gboolean ok = img && raw.buf && raw.width && raw.height
    && img->buf_dsc.datatype == TYPE_UINT16 && img->buf_dsc.channels == 1;
  if(ok)
  {
    char *sum = g_compute_checksum_for_data(G_CHECKSUM_SHA256, raw.buf,
                                           (gsize)raw.width * raw.height * sizeof(uint16_t));
    printf("P863_RAW\t%d\t%d\t%s\n", raw.width, raw.height, sum);
    g_free(sum);
  }
  if(img) dt_image_cache_read_release(img);
  dt_mipmap_cache_release(&raw);
  return ok;
}

/* An error in libjpeg must fail the proof even if it managed to decode rows. */
typedef struct
{
  struct jpeg_error_mgr base;
  jmp_buf jump;
} jpeg_failure;

static void fail_jpeg(j_common_ptr c)
{
  jpeg_failure *failure = (jpeg_failure *)c->err;
  (*c->err->output_message)(c);
  longjmp(failure->jump, 1);
}

typedef struct
{
  struct jpeg_decompress_struct jpeg;
  FILE *file;
  unsigned char *icc;
  cmsUInt32Number icc_size;
  cmsHPROFILE profile;
  cmsHTRANSFORM to_lab;
  unsigned char *rgb;
  cmsCIELab *lab;
} jpeg_input;

static gboolean open_jpeg(jpeg_input *input, const char *path, jpeg_failure *failure, cmsHPROFILE lab)
{
  input->file = g_fopen(path, "rb");
  if(!input->file) return FALSE;
  input->jpeg.err = &failure->base;
  jpeg_create_decompress(&input->jpeg);
  jpeg_stdio_src(&input->jpeg, input->file);
  jpeg_save_markers(&input->jpeg, JPEG_APP0 + 2, 0xffff);
  if(jpeg_read_header(&input->jpeg, TRUE) != JPEG_HEADER_OK || input->jpeg.num_components != 3)
    return FALSE;
  for(int i = 0; i < 3; ++i)
    if(input->jpeg.comp_info[i].h_samp_factor != 1 || input->jpeg.comp_info[i].v_samp_factor != 1)
      return FALSE;
  if(!jpeg_read_icc_profile(&input->jpeg, &input->icc, &input->icc_size)) return FALSE;
  input->profile = cmsOpenProfileFromMem(input->icc, input->icc_size);
  if(!input->profile) return FALSE;
  input->to_lab = cmsCreateTransform(input->profile, TYPE_RGB_8, lab, TYPE_Lab_DBL,
                                      INTENT_RELATIVE_COLORIMETRIC, 0);
  if(!input->to_lab) return FALSE;
  input->jpeg.out_color_space = JCS_RGB;
  if(!jpeg_start_decompress(&input->jpeg)) return FALSE;
  input->rgb = g_malloc((size_t)input->jpeg.output_width * 3);
  input->lab = g_new(cmsCIELab, input->jpeg.output_width);
  return TRUE;
}

static void close_jpeg(jpeg_input *input)
{
  g_free(input->lab);
  g_free(input->rgb);
  if(input->to_lab) cmsDeleteTransform(input->to_lab);
  if(input->profile) cmsCloseProfile(input->profile);
  free(input->icc);
  if(input->jpeg.mem) jpeg_destroy_decompress(&input->jpeg);
  if(input->file) fclose(input->file);
}

static int compare_jpeg(const char *left, const char *right, const double threshold)
{
  jpeg_input *images = g_new0(jpeg_input, 2);
  jpeg_failure *failure = g_new0(jpeg_failure, 1);
  cmsHPROFILE lab = cmsCreateLab4Profile(NULL);
  jpeg_std_error(&failure->base);
  failure->base.error_exit = fail_jpeg;
  int status = 20;
  if(setjmp(failure->jump)) goto cleanup;
  if(!lab || !open_jpeg(&images[0], left, failure, lab) || !open_jpeg(&images[1], right, failure, lab))
    goto cleanup;
  const unsigned w = images[0].jpeg.output_width, h = images[0].jpeg.output_height;
  if(w != images[1].jpeg.output_width || h != images[1].jpeg.output_height) goto cleanup;
  double maximum = 0.0;
  double profile_maximum = 0.0;
  const unsigned char grid[] = {0, 16, 32, 64, 128, 192, 255};
  for(unsigned r = 0; r < G_N_ELEMENTS(grid); ++r)
    for(unsigned g = 0; g < G_N_ELEMENTS(grid); ++g)
      for(unsigned b = 0; b < G_N_ELEMENTS(grid); ++b)
      {
        const unsigned char rgb[3] = {grid[r], grid[g], grid[b]};
        cmsCIELab a, z;
        cmsDoTransform(images[0].to_lab, rgb, &a, 1);
        cmsDoTransform(images[1].to_lab, rgb, &z, 1);
        const double error = cmsCIE2000DeltaE(&a, &z, 1., 1., 1.);
        if(!isfinite(error)) goto cleanup;
        profile_maximum = MAX(profile_maximum, error);
      }
  guint64 over = 0;
  for(unsigned y = 0; y < h; ++y)
  {
    for(int i = 0; i < 2; ++i)
    {
      if(jpeg_read_scanlines(&images[i].jpeg, &images[i].rgb, 1) != 1) goto cleanup;
      cmsDoTransform(images[i].to_lab, images[i].rgb, images[i].lab, w);
    }
    for(unsigned x = 0; x < w; ++x)
    {
      const double error = cmsCIE2000DeltaE(&images[0].lab[x], &images[1].lab[x], 1., 1., 1.);
      if(!isfinite(error)) goto cleanup;
      maximum = MAX(maximum, error);
      over += error >= threshold;
    }
  }
  if(!jpeg_finish_decompress(&images[0].jpeg) || !jpeg_finish_decompress(&images[1].jpeg)
     || failure->base.num_warnings) goto cleanup;
  printf("P863_JPEG_PROOF\t%u\t%u\t%" G_GUINT64_FORMAT "\t%.17g\t%.17g\n",
         w, h, over, maximum, profile_maximum);
  status = 0;
cleanup:
  close_jpeg(&images[0]);
  close_jpeg(&images[1]);
  if(lab) cmsCloseProfile(lab);
  g_free(failure);
  g_free(images);
  return status;
}

int main(int argc, char **argv)
{
  if(argc == 5 && !strcmp(argv[1], "compare"))
    return compare_jpeg(argv[2], argv[3], g_ascii_strtod(argv[4], NULL));
  if(argc != 13)
  {
    fprintf(stderr, "usage: p863-dt-jpeg DATADIR MODULEDIR CONFIG CACHE cpu|gpu 100|50 "
                    "WARM WARM_XMP RAW RAW_XMP OUTPUT_DIR sample|reference|trace\n");
    return 2;
  }
  const gboolean gpu = !strcmp(argv[5], "gpu");
  const gboolean trace = !strcmp(argv[12], "trace");
  const double scale = !strcmp(argv[6], "50") ? 0.5 : 1.0;
  char *args[29] = { argv[0], "--datadir", argv[1], "--moduledir", argv[2],
      "--configdir", argv[3], "--cachedir", argv[4], "--library", ":memory:", "--threads", "32",
      "--conf", "write_sidecar_files=never", "--conf", "resourcelevel=large",
      "--conf", gpu ? "opencl=TRUE" : "opencl=FALSE",
      "--conf", "plugins/lighttable/export/pixel_interpolator=lanczos3",
      "--conf", "plugins/imageio/format/jpeg/quality=95",
      "--conf", "plugins/imageio/format/jpeg/subsample=1" };
  int n = g_strv_length(args);
  if(!gpu) args[n++] = "--disable-opencl";
  if(dt_init(n, args, FALSE, FALSE, NULL)) return 3;
  int workers = 0;
  #pragma omp parallel
  {
    #pragma omp single
    workers = omp_get_num_threads();
  }
  jpeg_format = dt_imageio_get_format_by_name("jpeg");
  gboolean ok = FALSE;
  if(workers != 32 || !jpeg_format || (gpu && !dt_opencl_running())) goto done;
  const dt_imgid_t warm = import_edit(argv[7], argv[8]), photo = import_edit(argv[9], argv[10]);
  if(!dt_is_valid_imgid(warm) || !dt_is_valid_imgid(photo) || photo == warm) goto done;
  char *warm_output = g_build_filename(argv[11], "warm.jpg", NULL);
  char *output = g_build_filename(argv[11], "timed.jpg", NULL);
  char *rgb = g_build_filename(argv[11], "encoder.rgb", NULL);
  ok = export_photo(warm, warm_output, scale, FALSE, gpu);
  g_unlink(warm_output);
  if(ok)
  {
    if(!strcmp(argv[12], "reference")) calibration = rgb;
    darktable.unmuted = trace ? DT_DEBUG_PERF | DT_DEBUG_PIPE : 0;
    ok = export_photo(photo, output, scale, TRUE, gpu);
    darktable.unmuted = 0;
    if(ok && calibration) ok = raw_signature(photo);
  }
  g_free(rgb);
  g_free(output);
  g_free(warm_output);
done:
  dt_cleanup();
  return ok ? 0 : 4;
}
